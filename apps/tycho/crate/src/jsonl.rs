//! JSON Lines files: one object a line, read as a CSV is, in chunks, each a
//! table of `tycho_csv` (`crate::csv`'s load), with a reading of its own:
//! the options, the sniff's answer read into columns, each column's guard,
//! a misfit's widening, a key that arrives late, DuckDB's errors in words,
//! the scanner's line ends, and the checkpoint after every chunk. Pure and
//! natively tested; the load that sends it is the web build's.
//!
//! Why each choice: `docs/DECISIONS.md`, "Scope" and "Files and CSV",
//! 2026-12-20 (the reader is DuckDB's JSON extension, loaded before the
//! lock; a late key becomes a column, shown when the load ends; a nested
//! value is kept as the file's own JSON; ISO timestamps are read as times;
//! keys DuckDB can't tell apart are refused by name; a key with no value in
//! the first chunk is typed when one comes); what DuckDB answers to each
//! case, the notes (`docs/research/tycho-jsonl.md` at the repo root).
//!
//! **The first chunk is sniffed whole** ([`sniff_sql`]), its keys read
//! beside it ([`keys_sql`]): keys DuckDB can't name apart refuse the open
//! ([`Unnamable`]). Its text and `JSON` columns are then read once more
//! ([`typing_sql`]) for which hold a value, which are all ISO times, and
//! which are numbers beside the words `"NaN"`, `"Infinity"`, and
//! `"-Infinity"` ([`Held`], [`typed`]; `docs/DECISIONS.md`, "Scope",
//! 2026-12-22). **Every chunk is read with its columns fixed**
//! ([`create_sql`]), and a fixed read changes some values with no error
//! (`7.5` read as `8` by an integer, `5` as true by a boolean, `true` as 1
//! by a decimal), so each such column is read as its JSON and cast under a
//! guard ([`Read`]), whose error names the column ([`misfit`]); DuckDB's
//! own transform error names none, so its column is found by sniffing the
//! chunk again ([`by_sniff`]). **A key the columns don't have** is found by
//! the keys read beside each chunk ([`late`]) and read into that chunk's
//! table, typed as a first chunk's would be.

use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, column, quote_identifier, same_name, string_literal, text};

use crate::chunked::{
    ChunkEnd, Created, Ended, Ending, First, Host, Made, Making, OwnNames, Scan, Sizer, WINDOW,
    Widening, schema_sql,
};
use crate::command::said;

/// The options every read of a chunk names: lines, each an object. A line
/// that isn't an object is refused, never read as a column of `JSON`.
pub const LINES: &str = "format = 'newline_delimited', records = true";

/// The first chunk's sniff, beside [`LINES`]: every line sampled (DuckDB's
/// sample counts only some), and a wide file kept as its columns rather
/// than read as one `MAP` (`records = true` needs it beside it).
pub const SNIFF: &str = "map_inference_threshold = -1, sample_size = -1";

/// Chunk `index` of open `open`: the name its bytes are registered under.
pub fn chunk_file(open: u64, index: u64) -> String {
    crate::engine::path(&format!("file-{open}-{index}.jsonl"))
}

/// The columns DuckDB reads from `file`, every line sampled: `DESCRIBE`'s
/// `column_name` and `column_type`, a column a key, in the order the keys
/// first appear.
pub fn sniff_sql(file: &str) -> String {
    format!(
        "DESCRIBE SELECT * FROM read_json({}, {LINES}, {SNIFF})",
        string_literal(file)
    )
}

/// [`sniff_sql`]'s answer.
pub fn sniffed(result: &QueryResult) -> Result<Vec<ColumnInfo>, String> {
    let (name, data_type) = (
        column(result, "column_name")?,
        column(result, "column_type")?,
    );
    (0..result.num_rows())
        .map(|row| {
            Ok(ColumnInfo::new(
                text(result, row, name)?,
                text(result, row, data_type)?,
            ))
        })
        .collect()
}

/// Every key of `file`'s lines and the first row it appears in (from 0,
/// a blank line no row): what DuckDB's names can't say (a key that differs
/// from another only by case, an empty one) and what a fixed read drops (a
/// key the columns don't have).
pub fn keys_sql(file: &str) -> String {
    format!(
        "SELECT key, min(line) AS line FROM (SELECT row_number() OVER () - 1 AS line, \
         unnest(json_keys(json)) AS key FROM read_ndjson_objects({})) GROUP BY key ORDER BY line, key",
        string_literal(file)
    )
}

/// A key of a chunk's lines, and the first of its rows that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub row: u64,
}

/// [`keys_sql`]'s answer.
pub fn keys(result: &QueryResult) -> Result<Vec<Key>, String> {
    let (name, line) = (column(result, "key")?, column(result, "line")?);
    (0..result.num_rows())
        .map(|row| {
            let at = match result.value(row, line) {
                Some(Value::Int(at)) if at >= 0 => at as u64,
                Some(Value::UInt(at)) => at,
                other => return Err(format!("expected a row, got {other:?}")),
            };
            Ok(Key {
                name: text(result, row, name)?,
                row: at,
            })
        })
        .collect()
}

/// Keys DuckDB can't name as columns apart, which refuse the open
/// (`docs/DECISIONS.md`, "Scope", 2026-12-20, "Three cases the decisions
/// above left open…"): with the columns fixed, the second of two keys that
/// differ only by case, and an empty key, read as NULL in every row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unnamable {
    /// Keys that differ only by their case, the file's spelling of each.
    Case(Vec<String>),
    /// A key that is empty.
    Empty,
    /// A key that holds a NUL, which no SQL can name.
    Nul(String),
}

/// The first of `keys` DuckDB can't name apart, in order: an empty key, a
/// key holding a NUL, then the keys that share another's name but for case.
pub fn unnamable<'a>(keys: impl IntoIterator<Item = &'a str>) -> Option<Unnamable> {
    let keys: Vec<&str> = keys.into_iter().collect();
    if keys.contains(&"") {
        return Some(Unnamable::Empty);
    }
    if let Some(key) = keys.iter().find(|key| key.contains('\0')) {
        return Some(Unnamable::Nul((*key).to_owned()));
    }
    for (at, key) in keys.iter().enumerate() {
        let twins: Vec<String> = keys[at..]
            .iter()
            .filter(|other| same_name(key, other))
            .map(|other| (*other).to_owned())
            .collect();
        if twins.len() > 1 {
            return Some(Unnamable::Case(twins));
        }
    }
    None
}

impl Unnamable {
    /// What the keys are, in a sentence's end: each the file's text,
    /// said.
    fn what(&self) -> String {
        match self {
            Self::Case(keys) => {
                let all = if keys.len() == 2 { "both" } else { "them all" };
                let keys: Vec<String> = keys.iter().map(|key| said(key)).collect();
                format!(
                    "keys that differ only by their case: {}. Tycho can't show {all}",
                    keys.join(", ")
                )
            }
            Self::Empty => "a key that is empty. Tycho can't show it as a column".into(),
            Self::Nul(key) => format!(
                "a key holding a NUL character, {}. Tycho can't show it as a column",
                said(key)
            ),
        }
    }

    /// The first screen's refusal of `name`, whose first chunk holds them.
    pub fn refusal(&self, name: &str) -> String {
        format!("{name} has {}.", self.what())
    }
}

/// How a column is read from a chunk, and what it is stored as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// As its type: DuckDB's reader holds it to it, with an error that
    /// names no column ([`by_sniff`]). Text, a UUID, and a nested key's
    /// `JSON`.
    Typed,
    /// Whole numbers: read as JSON, `BIGINT` where the value is one, and a
    /// decimal a misfit that widens it to `DOUBLE` (a fixed read rounds
    /// `7.5` to `8`).
    Integer,
    /// Numbers: read as JSON, `DOUBLE` where the value is a number (a fixed
    /// read takes `true` and `"5"`) or one of [`WORDS`].
    Decimal,
    /// True and false: read as JSON, `BOOLEAN` where the value is one (a
    /// fixed read takes `5`, `2.5`, and `"yes"` as true).
    Boolean,
    /// Times: read as text and cast, an offset applied and the time stored
    /// at UTC, so a later value with a `T`, a `Z`, or an offset reads as
    /// the first chunk's did. DuckDB's sniffer reads some forms as
    /// `TIMESTAMP` and leaves others text ([`typing_sql`] finds those), and
    /// its fixed read of a `TIMESTAMP` drops an offset with no error.
    Time,
    /// Dates: read as text, `DATE` where the value is a date alone (a
    /// fixed read takes a timestamp and drops its time) or an infinite one.
    Date,
    /// Times of day: read as text, `TIME` where the value is one alone (a
    /// fixed read drops an offset, and takes a date as midnight).
    Clock,
    /// No value yet: read as JSON, empty, and any value a misfit that types
    /// it as its chunk's sniff does.
    Pending,
    /// Values of mixed kinds in the first chunk (a number, text, true):
    /// kept as `JSON`, each value as the file wrote it, which any value
    /// fits.
    Mixed,
}

/// A column of a JSON Lines file: its key, the type its tables hold it as,
/// and how a chunk reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// The type its chunk tables store, the page's.
    pub data_type: String,
    pub read: Read,
    /// Whether a value of it is one of [`WORDS`] as text: numbers with it
    /// are named in the file's facts, and a chunk's guard takes the words.
    pub words: bool,
    /// Whether the words were all it held where it was typed: nothing yet
    /// said its numbers are decimals, so a whole number a double would
    /// round widens it to text ([`Column::guard`]).
    pub words_alone: bool,
    /// How it was read before each widening, oldest first: the rows before
    /// each are stored as that read stored them, and a page reads them
    /// cast to its type now ([`earlier_text`]).
    pub earlier: Vec<Earlier>,
}

/// How a column was read in the rows before a widening: its read, the type
/// it stored, and the file's rows before the chunk that widened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub read: Read,
    pub data_type: String,
    /// Its [`Column::words`] then: its text keeps them as the file wrote
    /// them ([`spelled_sql`]).
    pub words: bool,
    pub until: u64,
}

/// What a sniffed chunk's text, `JSON`, or date column holds, counted
/// ([`typing_sql`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    pub values: u64,
    /// Of a text column, its values that read as an ISO time.
    pub times: u64,
    /// Of a text column, its values that are a date alone or `inf`, which
    /// casts to a time: one of nothing else holds no times.
    pub days: u64,
    /// Its values that are one of [`WORDS`], spelled exactly so.
    pub words: u64,
    /// Of a `JSON` column, its values that are numbers.
    pub numbers: u64,
    /// Those of them written as decimals: not in whole digits alone.
    pub decimals: u64,
}

impl Held {
    /// Whether they're decimals but for the words, or the words alone: read
    /// as numbers (`docs/DECISIONS.md`, "Scope", 2026-12-22, "In a JSON
    /// Lines export NaN and the infinities are text…"). Whole numbers beside
    /// a word aren't: as decimals they'd lose digits.
    fn numbers_and_words(&self) -> bool {
        self.words > 0
            && self.words + self.numbers == self.values
            && (self.numbers == 0 || self.decimals > 0)
    }
}

impl Column {
    /// A column read as DuckDB sniffed it, `held` what its sniffed chunk
    /// holds of it, where that was counted ([`typing_sql`]). **The words
    /// are looked for before a time or a date is:** `"Infinity"` alone is
    /// sniffed as a `DATE`, and casts to a time. A nested key is kept as `JSON`, the file's
    /// own text (`docs/DECISIONS.md`, "Scope", 2026-12-20, "A JSON Lines
    /// file's nested value is kept as the file's own JSON…"); one of mixed
    /// kinds is `JSON` already.
    pub fn of(sniffed: &ColumnInfo, held: &Held) -> Self {
        let name = sniffed.name.clone();
        let (data_type, read) = match sniffed.data_type.as_str() {
            _ if held.numbers_and_words() => ("DOUBLE", Read::Decimal),
            "JSON" if held.values == 0 => ("JSON", Read::Pending),
            "JSON" => ("JSON", Read::Mixed),
            "VARCHAR" if held.days < held.values && held.times == held.values => {
                ("TIMESTAMP", Read::Time)
            }
            "TIMESTAMP" => ("TIMESTAMP", Read::Time),
            "DATE" => ("DATE", Read::Date),
            "TIME" => ("TIME", Read::Clock),
            "DOUBLE" | "FLOAT" => ("DOUBLE", Read::Decimal),
            "BOOLEAN" => ("BOOLEAN", Read::Boolean),
            integer if whole(integer) => ("BIGINT", Read::Integer),
            nested if crate::nested::nested(nested) => ("JSON", Read::Typed),
            other => (other, Read::Typed),
        };
        Self {
            name,
            data_type: data_type.into(),
            read,
            words: held.words > 0,
            words_alone: held.words > 0 && held.words == held.values,
            earlier: Vec::new(),
        }
    }

    /// Its read and type until the file's row `until`, before a widening
    /// changes them; none kept of a key with no value yet.
    fn widened_at(&mut self, until: u64) {
        if self.read != Read::Pending {
            self.earlier.push(Earlier {
                read: self.read,
                data_type: self.data_type.clone(),
                words: self.spells(),
                until,
            });
        }
    }

    /// Whether it's numbers, some of them written as [`WORDS`].
    fn spells(&self) -> bool {
        self.read == Read::Decimal && self.words
    }

    /// The type `read_json`'s `columns` names for it.
    fn read_type(&self) -> &str {
        match self.read {
            Read::Integer | Read::Decimal | Read::Boolean | Read::Pending | Read::Mixed => "JSON",
            Read::Time | Read::Date | Read::Clock => "VARCHAR",
            Read::Typed => &self.data_type,
        }
    }

    /// Its guard, as the `REPLACE` of the chunk's read writes it, `index`
    /// its place among the columns; none for a column DuckDB holds to its
    /// type.
    fn guard(&self, index: usize) -> Option<String> {
        let name = quote_identifier(&self.name);
        let misfit = |kind: &str| format!("error('{GUARD} {kind} {index}')");
        let kind = format!("json_type({name})");
        let cases = match self.read {
            Read::Typed | Read::Mixed => return None,
            Read::Integer => format!(
                "WHEN {kind} IN ('UBIGINT', 'BIGINT') THEN coalesce(TRY_CAST({name} AS BIGINT), {}) \
                 WHEN {kind} = 'DOUBLE' THEN {} ELSE {}",
                misfit("value"),
                misfit("decimal"),
                misfit("value")
            ),
            // The first word of a column is a misfit of its own, which
            // changes no type: the file's facts name the column.
            Read::Decimal => format!(
                "{}WHEN {kind} IN ('UBIGINT', 'BIGINT', 'DOUBLE') THEN CAST({name} AS DOUBLE) \
                 WHEN {} THEN {} ELSE {}",
                if self.words_alone {
                    format!("WHEN {} THEN {} ", rounded_sql(&name), misfit("value"))
                } else {
                    String::new()
                },
                json_word_sql(&name),
                if self.words {
                    format!("CAST({name} AS DOUBLE)")
                } else {
                    misfit("word")
                },
                misfit("value")
            ),
            Read::Boolean => format!(
                "WHEN {kind} = 'BOOLEAN' THEN CAST({name} AS BOOLEAN) ELSE {}",
                misfit("value")
            ),
            Read::Time => format!("ELSE coalesce({}, {})", time_sql(&name), misfit("value")),
            Read::Date | Read::Clock => {
                let (form, data_type) = if self.read == Read::Date {
                    (DATE_FORM, "DATE")
                } else {
                    (CLOCK_FORM, "TIME")
                };
                format!(
                    "ELSE coalesce(CASE WHEN regexp_full_match(trim({name}), '{form}') \
                     THEN TRY_CAST({name} AS {data_type}) END, {})",
                    misfit("value")
                )
            }
            // A `CASE` of a NULL and an error alone takes no type: its
            // NULL is the column's.
            Read::Pending => {
                return Some(format!(
                    "CASE WHEN {name} IS NULL THEN CAST(NULL AS JSON) ELSE {} END AS {name}",
                    misfit("pending")
                ));
            }
        };
        Some(format!(
            "CASE WHEN {name} IS NULL THEN NULL {cases} END AS {name}"
        ))
    }
}

/// The texts read as numbers in a column of decimals, or alone, spelled
/// exactly so: what a JSONL export writes for NaN and the infinities, which
/// JSON has no form for.
pub const WORDS: [&str; 3] = [
    crate::nested::tree::NAN,
    crate::nested::tree::INFINITY,
    crate::nested::tree::NEGATIVE_INFINITY,
];

/// Whether `name`, a column read as `JSON`, holds one of [`WORDS`] as text:
/// its JSON's own text, so a bare `NaN` (a number to DuckDB) isn't one.
fn json_word_sql(name: &str) -> String {
    let words = WORDS.map(|word| format!("'\"{word}\"'")).join(", ");
    format!("CAST({name} AS VARCHAR) IN ({words})")
}

/// Whether `name`, a column read as `JSON`, is a whole number past 2^53,
/// which a double may round (`9007199254740993`), by its own digits.
fn rounded_sql(name: &str) -> String {
    let text = format!("CAST({name} AS VARCHAR)");
    format!(
        "regexp_full_match({text}, '-?[0-9]{{16,}}') AND \
         coalesce(abs(TRY_CAST({text} AS HUGEINT)) > 9007199254740992, true)"
    )
}

/// `text`, DuckDB's text of a number (an SQL expression), with NaN and the
/// infinities as [`WORDS`] spells them: what a column of numbers with the
/// words holds once it's widened to text.
pub fn spelled_sql(text: &str) -> String {
    let [nan, infinity, negative] = WORDS;
    format!(
        "CASE {text} WHEN 'nan' THEN '{nan}' WHEN 'inf' THEN '{infinity}' \
         WHEN '-inf' THEN '{negative}' ELSE {text} END"
    )
}

/// A date alone, as DuckDB's sniffer reads one (`2026-01-05`, `2026-1-5`),
/// or an infinite one, in any case (`infinity`; never `inf`).
const DATE_FORM: &str = "[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}|-?(?i:infinity)";
/// A time of day alone, as DuckDB's sniffer reads one (`08:30:00`,
/// `8:30`, `08:30:00.123`).
const CLOCK_FORM: &str = "[0-9]{1,2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?";

/// `text` (an SQL expression) as a time, or NULL: with a `Z` or an offset
/// the offset applied, without one read as UTC, stored as a `TIMESTAMP` at
/// UTC, never a `TIMESTAMPTZ` (the engine has no ICU, and a period over a
/// zoned time fails: its `CLAUDE.md`). With no ICU, DuckDB reads a time
/// with no offset as UTC and casts a zoned time to UTC; a native check sets
/// `TimeZone` to UTC to read as it does.
pub fn time_sql(text: &str) -> String {
    format!("CAST(TRY_CAST({text} AS TIMESTAMPTZ) AS TIMESTAMP)")
}

/// The columns as a chunk table's page reads them: their names and stored
/// types.
pub fn infos(columns: &[Column]) -> Vec<ColumnInfo> {
    columns
        .iter()
        .map(|column| ColumnInfo::new(column.name.clone(), column.data_type.clone()))
        .collect()
}

/// Whether a column sniffed as `data_type` is read once more for what it
/// holds: text, `JSON`, and a date, which `"Infinity"` alone is sniffed as.
fn asked(data_type: &str) -> bool {
    matches!(data_type, "VARCHAR" | "JSON" | "DATE")
}

/// What a sniffed chunk's text, `JSON`, and date columns hold ([`Held`]),
/// read once more with them fixed, a date as its text. None where no column
/// is one of them.
pub fn typing_sql(file: &str, sniffed: &[ColumnInfo]) -> Option<String> {
    let asked: Vec<&ColumnInfo> = sniffed
        .iter()
        .filter(|column| asked(&column.data_type))
        .collect();
    if asked.is_empty() {
        return None;
    }
    let mut counts = Vec::new();
    let mut fixed = Vec::new();
    for (at, column) in asked.iter().enumerate() {
        let name = quote_identifier(&column.name);
        counts.push(format!("count({name}) AS v{at}"));
        let read_type = if column.data_type == "JSON" {
            let kind = format!("json_type({name})");
            counts.push(format!(
                "count(*) FILTER ({}) AS w{at}",
                json_word_sql(&name)
            ));
            counts.push(format!(
                "count(*) FILTER ({kind} IN ('UBIGINT', 'BIGINT', 'DOUBLE')) AS n{at}"
            ));
            // A whole number past 64 bits is a `DOUBLE` to DuckDB too.
            counts.push(format!(
                "count(*) FILTER ({kind} = 'DOUBLE' AND \
                 NOT regexp_full_match(CAST({name} AS VARCHAR), '-?[0-9]+')) AS d{at}"
            ));
            "JSON"
        } else {
            let words = WORDS.map(string_literal).join(", ");
            counts.push(format!("count(*) FILTER ({name} IN ({words})) AS w{at}"));
            if column.data_type == "VARCHAR" {
                counts.push(format!("count({}) AS t{at}", time_sql(&name)));
                counts.push(format!(
                    "count(*) FILTER (regexp_full_match(trim({name}), '{DATE_FORM}|-?(?i:inf)')) AS d{at}"
                ));
            }
            "VARCHAR"
        };
        fixed.push(format!(
            "{}: {}",
            string_literal(&column.name),
            string_literal(read_type)
        ));
    }
    Some(format!(
        "SELECT {} FROM read_json({}, {LINES}, columns = {{{}}})",
        counts.join(", "),
        string_literal(file),
        fixed.join(", ")
    ))
}

/// The columns of `sniffed`, read as [`typing_sql`]'s `answer` says (none
/// where it asked nothing).
pub fn typed(sniffed: &[ColumnInfo], answer: Option<&QueryResult>) -> Result<Vec<Column>, String> {
    let mut at = 0;
    sniffed
        .iter()
        .map(|column| {
            if !asked(&column.data_type) {
                return Ok(Column::of(column, &Held::default()));
            }
            let answer = answer.ok_or("the values weren't read")?;
            let count = |name: char| {
                let name = format!("{name}{at}");
                seiza_duckdb::sql::count(answer, seiza_duckdb::sql::column(answer, &name)?)
            };
            let mut held = Held {
                values: count('v')?,
                words: count('w')?,
                ..Held::default()
            };
            match column.data_type.as_str() {
                "JSON" => (held.numbers, held.decimals) = (count('n')?, count('d')?),
                "VARCHAR" => (held.times, held.days) = (count('t')?, count('d')?),
                _ => {}
            }
            at += 1;
            Ok(Column::of(column, &held))
        })
        .collect()
}

/// The relation the copied SQL reads `name` as (`crate::export::as_sql`):
/// a JSON Lines file with `columns` fixed as the load ended with them, each
/// read as a chunk reads it and cast to the type its tables hold, with no
/// guard (every value the load kept fits its type). A time is cast through
/// `TIMESTAMPTZ` as the load casts it, so it reads at UTC where DuckDB's
/// time zone is UTC (a build with ICU reads a time with no offset in its
/// own zone). `compression` is the option its name needs, if any.
/// Parenthesized, so it stands where a table's name does.
pub fn copied_sql(name: &str, columns: &[Column], compression: &str) -> String {
    let casts: Vec<String> = columns
        .iter()
        .filter_map(|column| {
            let quoted = quote_identifier(&column.name);
            if let Some(text) = earlier_text(column, &quoted, "(row_number() OVER () - 1)", 0) {
                return Some(format!("{text} AS {quoted}"));
            }
            let cast = match column.read {
                Read::Typed | Read::Pending | Read::Mixed => return None,
                Read::Time => time_sql(&quoted),
                Read::Integer | Read::Decimal | Read::Boolean | Read::Date | Read::Clock => {
                    format!("CAST({quoted} AS {})", column.data_type)
                }
            };
            Some(format!("{cast} AS {quoted}"))
        })
        .collect();
    let star = if casts.is_empty() {
        "*".to_owned()
    } else {
        format!("* REPLACE ({})", casts.join(", "))
    };
    format!(
        "(SELECT {star} FROM read_json({}, {LINES}, columns = {{{}}}{compression}))",
        string_literal(name),
        fixed(columns)
    )
}

/// The copied SQL's line over a JSON Lines file that starts with UTF-8's
/// byte-order mark: DuckDB's JSON reader refuses it ("byte order mark
/// (BOM) is not supported"), where the load reads past it.
pub const MARK_NOTE: &str = "-- The file starts with a byte-order mark, which DuckDB's JSON reader refuses: save it without one, then run this.";

/// `read_json`'s `columns`, each as a chunk reads it ([`Column::read_type`]).
fn fixed(columns: &[Column]) -> String {
    columns
        .iter()
        .map(|column| {
            format!(
                "{}: {}",
                string_literal(&column.name),
                string_literal(column.read_type())
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A chunk copied into `table` from `file`, its columns fixed and each
/// guarded as it's read ([`Read`]); with a `number`, each row also gets
/// its place in the chunk under that name, as a CSV's does
/// ([`OwnNames::number`]). DuckDB answers with a `Count` column. The chunk
/// is the file's first; [`create_sql_at`] for one past it.
pub fn create_sql(table: &str, file: &str, columns: &[Column], number: Option<&str>) -> String {
    create_sql_at(table, file, columns, number, 0)
}

/// [`create_sql`] for a chunk whose first row is the file's row `from`: a
/// column widened to text after it (a read again's, its columns fixed as
/// its load ended) reads the rows before its widening as they were stored
/// then ([`earlier_text`]).
pub fn create_sql_at(
    table: &str,
    file: &str,
    columns: &[Column],
    number: Option<&str>,
    from: u64,
) -> String {
    let row = format!("({from} + row_number() OVER () - 1)");
    let guards: Vec<String> = columns
        .iter()
        .enumerate()
        .filter_map(|(index, column)| {
            let quoted = quote_identifier(&column.name);
            match earlier_text(column, &quoted, &row, from) {
                Some(text) => Some(format!("{text} AS {quoted}")),
                None => column.guard(index),
            }
        })
        .collect();
    let star = if guards.is_empty() {
        "*".to_owned()
    } else {
        format!("* REPLACE ({})", guards.join(", "))
    };
    let number = match number {
        Some(name) => format!("row_number() OVER () - 1 AS {name}, "),
        None => String::new(),
    };
    format!(
        "CREATE TABLE {table} AS SELECT {number}{star} FROM read_json({}, {LINES}, columns = {{{}}})",
        string_literal(file),
        fixed(columns)
    )
}

/// A column widened to text, as `raw` (its text, as a read names it) in
/// the rows before its widening: each as the read before it stored it,
/// then cast to text as a page casts those rows' tables
/// (`crate::chunked::Chunks`), so a read again with the column fixed as
/// text, or the copied SQL, gives the text the load showed (`2026-01-05`
/// where the file wrote `2026-1-5`, `1000.0` for `1000` read as decimals,
/// `Infinity` where it wrote that).
/// `row` is the file's row (an SQL expression); none where no earlier
/// read's rows lie at or past `from`, or the column isn't text.
pub fn earlier_text(column: &Column, raw: &str, row: &str, from: u64) -> Option<String> {
    if column.data_type != "VARCHAR" {
        return None;
    }
    let cases: Vec<String> = column
        .earlier
        .iter()
        .filter(|earlier| earlier.until > from)
        .map(|earlier| {
            let stored = match earlier.read {
                Read::Time => time_sql(raw),
                _ => format!("TRY_CAST({raw} AS {})", earlier.data_type),
            };
            let text = format!("CAST({stored} AS VARCHAR)");
            let text = if earlier.words {
                spelled_sql(&text)
            } else {
                text
            };
            format!("WHEN {row} < {} THEN {text}", earlier.until)
        })
        .collect();
    (!cases.is_empty()).then(|| format!("CASE {} ELSE {raw} END", cases.join(" ")))
}

/// What the guards' errors start with.
const GUARD: &str = "tycho-json";

/// What a guard found in a chunk, naming its column by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misfit {
    /// A decimal in a column of whole numbers: widened to decimals.
    Decimal(usize),
    /// A value its column can't hold: widened to text.
    Value(usize),
    /// A value in a column that had none: typed by its chunk's sniff.
    Pending(usize),
    /// The first of [`WORDS`] in a column of decimals: noted, no type
    /// changed ([`Column::words`]).
    Word(usize),
}

impl Misfit {
    pub fn column(self) -> usize {
        match self {
            Self::Decimal(column)
            | Self::Value(column)
            | Self::Pending(column)
            | Self::Word(column) => column,
        }
    }
}

/// The guard's misfit in DuckDB's error, if it's one: its first line,
/// `Invalid Input Error: tycho-json decimal 3`. Only there: DuckDB's own
/// errors quote the file's line after their first words.
pub fn misfit(message: &str) -> Option<Misfit> {
    let first = message.lines().next()?;
    let rest = first.strip_prefix(GUARD).or_else(|| {
        first
            .split_once(": ")
            .and_then(|(_, rest)| rest.strip_prefix(GUARD))
    })?;
    let mut words = rest.split_whitespace();
    let kind = words.next()?;
    let digits: String = words
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let column = digits.parse().ok()?;
    match kind {
        "decimal" => Some(Misfit::Decimal(column)),
        "value" => Some(Misfit::Value(column)),
        "pending" => Some(Misfit::Pending(column)),
        "word" => Some(Misfit::Word(column)),
        _ => None,
    }
}

/// A column widened as a chunk was read: its name, the type it holds from
/// that chunk on, and the file's rows before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widened {
    pub column: String,
    pub data_type: String,
    pub rows: u64,
}

/// Whether DuckDB's `data_type` holds whole numbers.
fn whole(data_type: &str) -> bool {
    data_type.ends_with("INT") || data_type.ends_with("INTEGER")
}

/// The type a column of `current` takes for a value `found` doesn't fit:
/// whole numbers to decimals, anything else to text (a time back to text
/// too, its earlier rows then their UTC text). None where it fits as it is
/// (a whole number among decimals, a date among times, anything in a
/// column of text or `JSON`).
pub fn widened_type(current: &str, found: &str) -> Option<&'static str> {
    match (current, found) {
        ("VARCHAR" | "JSON", _) => None,
        (current, found) if current == found => None,
        ("DOUBLE", found) if whole(found) => None,
        ("TIMESTAMP", "DATE") => None,
        (current, "DOUBLE") if whole(current) => Some("DOUBLE"),
        _ => Some("VARCHAR"),
    }
}

/// `columns[misfit]` widened for its misfit in a chunk after `rows` rows:
/// to decimals, to text, or typed as `sniffed` (its chunk's sniff) reads
/// it. Returns what changed; none where nothing would (the column text
/// already, a word among decimals, or no sniff for a pending one).
pub fn widen(
    columns: &mut [Column],
    misfit: Misfit,
    sniffed: Option<&Column>,
    rows: u64,
) -> Option<Widened> {
    let column = columns.get_mut(misfit.column())?;
    let (data_type, read): (String, Read) = match misfit {
        Misfit::Decimal(_) => ("DOUBLE".to_owned(), Read::Decimal),
        Misfit::Word(_) => return None,
        Misfit::Value(_) if column.data_type == "VARCHAR" => return None,
        Misfit::Value(_) => ("VARCHAR".to_owned(), Read::Typed),
        Misfit::Pending(_) => {
            let sniffed = sniffed.filter(|sniffed| sniffed.read != Read::Pending)?;
            column.words = sniffed.words;
            column.words_alone = sniffed.words_alone;
            (sniffed.data_type.clone(), sniffed.read)
        }
    };
    column.widened_at(rows);
    column.data_type = data_type;
    column.read = read;
    Some(Widened {
        column: column.name.clone(),
        data_type: column.data_type.clone(),
        rows,
    })
}

/// The columns a chunk DuckDB refused names none of, found by its sniff
/// (`chunk`, its columns [`typed`]): each column DuckDB holds to its type
/// ([`Read::Typed`]: the others are read as JSON or text, which take any
/// value) whose type the chunk's values don't fit ([`widened_type`]), with
/// the type it takes. A column the chunk holds no value of (`Pending`
/// there), or doesn't hold at all, fits.
pub fn by_sniff(columns: &[Column], chunk: &[Column]) -> Vec<(usize, &'static str)> {
    columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.read == Read::Typed)
        .filter_map(|(index, column)| {
            let found = chunk.iter().find(|found| found.name == column.name)?;
            if found.read == Read::Pending {
                return None;
            }
            Some((index, widened_type(&column.data_type, &found.data_type)?))
        })
        .collect()
}

/// `columns[index]` widened to `data_type` (from [`by_sniff`]) in a chunk
/// after `rows` rows.
pub fn widen_to(
    columns: &mut [Column],
    index: usize,
    data_type: &str,
    rows: u64,
) -> Option<Widened> {
    let column = columns.get_mut(index)?;
    column.widened_at(rows);
    (column.read, column.data_type) = match data_type {
        "DOUBLE" => (Read::Decimal, "DOUBLE".into()),
        other => (Read::Typed, other.into()),
    };
    Some(Widened {
        column: column.name.clone(),
        data_type: column.data_type.clone(),
        rows,
    })
}

/// The columns of decimals that hold one of [`WORDS`] in a chunk, noted at
/// its first (`found`'s): every one of them that `chunk`, its sniff, found
/// words in, so a chunk is read again once for them all.
pub fn note_words(columns: &mut [Column], found: usize, chunk: &[Column]) {
    for (index, column) in columns.iter_mut().enumerate() {
        column.words |= index == found
            || (column.read == Read::Decimal
                && chunk
                    .iter()
                    .any(|sniffed| sniffed.words && sniffed.name == column.name));
    }
}

/// What DuckDB's refusal of a chunk is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// A line that isn't an object (a list, a number, one array): at the
    /// first chunk, the file isn't JSON Lines.
    NotLines,
    /// The first line ends before its value does: a pretty-printed object
    /// or array, at the first chunk.
    FirstLineCut,
    /// A line that isn't JSON, at `line` of the chunk (DuckDB writes one
    /// more than the line).
    NotJson { line: Option<u64> },
    /// Bytes that aren't UTF-8.
    NotUtf8,
    /// A line holding a key twice.
    Repeated(String),
    /// A line past DuckDB's limit on one object.
    TooLong,
    /// A value a fixed column can't hold, its column unnamed: found by the
    /// chunk's sniff ([`by_sniff`]).
    Misfit,
    /// Anything else, in DuckDB's first words.
    Other(String),
}

/// What DuckDB's `message`, refusing a chunk's read or its sniff, is. The
/// guard's own misfits are read first ([`misfit`]). Each of DuckDB's words
/// is read only where DuckDB writes it: a transform error quotes the
/// file's value after its line, and a key's duplicate its whole object
/// (`docs/DECISIONS.md`, "Files and CSV", 2026-12-13, "…DuckDB's words are
/// read only where it writes them").
pub fn refused(message: &str) -> Refused {
    let first = message.lines().next().unwrap_or(message);
    // DuckDB's class of error (`Invalid Input Error: `), then its words.
    let words = first.split_once(": ").map_or(first, |(_, words)| words);
    if words.starts_with("JSON transform error") {
        // `… in line 1: Object {…} has duplicate key "a"`: the key is the
        // last quoted words, after the object the file wrote.
        return match words.rsplit_once(" has duplicate key \"") {
            Some((_, key)) if key.ends_with('"') => {
                Refused::Repeated(key[..key.len() - 1].to_owned())
            }
            _ => Refused::Misfit,
        };
    }
    if words.starts_with("json_read expected records") {
        return Refused::NotLines;
    }
    if words.starts_with("UTF-16 encoding is not supported") {
        return Refused::NotUtf8;
    }
    if words.starts_with("\"maximum_object_size\"") {
        return Refused::TooLong;
    }
    if words.starts_with("Malformed JSON in file ") {
        // `… at byte 1 in line 4: invalid literal.`: the file's name is
        // Tycho's own, and the reason DuckDB's.
        let (place, reason) = words.rsplit_once(": ").unwrap_or((words, ""));
        if reason.starts_with("invalid UTF-8") {
            return Refused::NotUtf8;
        }
        let line = place
            .rsplit_once(" in line ")
            .and_then(|(_, line)| line.parse::<u64>().ok())
            .map(|line| line.saturating_sub(1));
        return match line {
            Some(1) if reason.starts_with("unexpected end of data") => Refused::FirstLineCut,
            line => Refused::NotJson { line },
        };
    }
    Refused::Other(first.trim_end_matches('.').to_owned())
}

/// The longest line DuckDB reads, said: twice its `maximum_object_size`
/// (16 MiB), which Tycho leaves as it is.
pub const LONGEST_LINE: &str = "32 MiB";

impl Refused {
    /// The first screen's refusal of `name`, whose first chunk DuckDB
    /// refused so (JSONL 4 on the design canvas for a file that isn't
    /// JSON Lines). `object_first`: whether the file's first character past
    /// a mark and white space is `{` (DuckDB's "expected records" names no
    /// line: a first line of `[` is the first line's, any other a later
    /// one's).
    pub fn refusal(&self, name: &str, object_first: bool) -> String {
        use crate::files::JSON_LINES_ARE;
        match self {
            Self::FirstLineCut => format!(
                "{name} isn't JSONL. Its first line isn't one whole object. {JSON_LINES_ARE}"
            ),
            Self::NotLines if !object_first => Self::FirstLineCut.refusal(name, object_first),
            Self::NotLines => {
                format!("{name} isn't JSONL. Some of its lines aren't objects. {JSON_LINES_ARE}")
            }
            Self::NotJson { line: Some(line) } => format!(
                "{name} isn't JSONL. Its line {} isn't JSON. {JSON_LINES_ARE}",
                crate::dataset::format_count(*line)
            ),
            Self::NotJson { line: None } => {
                format!("{name} isn't JSONL. A line isn't JSON. {JSON_LINES_ARE}")
            }
            Self::NotUtf8 => crate::files::json_lines_not_utf8_refusal(name, None),
            Self::Repeated(key) => format!(
                "{name} has a line that holds the key {} twice. Tycho reads a key once in each line.",
                said(key)
            ),
            Self::TooLong => format!(
                "{name} has a line longer than {LONGEST_LINE}, the most DuckDB reads as one object."
            ),
            Self::Misfit => format!("{name} couldn't be read: a value doesn't fit its column."),
            Self::Other(words) => format!("Couldn't open {name}: {words}"),
        }
    }

    /// Why a load stopped at a later chunk, after `rows` rows: the file's
    /// note, and the log's.
    pub fn stopped(&self, rows: u64) -> String {
        let why = match self {
            Self::NotLines => "a line after it isn't an object".to_owned(),
            Self::FirstLineCut | Self::NotJson { .. } => "a line after it isn't JSON".to_owned(),
            Self::NotUtf8 => {
                return stopped_words(
                    rows,
                    crate::csv::NOT_UTF8,
                    Some(crate::files::SAVE_JSON_LINES_AS_UTF8),
                );
            }
            Self::Repeated(key) => format!("a line after it holds the key {} twice", said(key)),
            Self::TooLong => format!(
                "a line after it is longer than {LONGEST_LINE}, the most DuckDB reads as one object"
            ),
            Self::Misfit => "a value after it doesn't fit its column".to_owned(),
            Self::Other(words) => words.clone(),
        };
        stopped_words(rows, &why, None)
    }
}

/// The file's note for a load that stopped after `rows` rows for `why`,
/// with `way_on` where there is one; else the rows before it are said to
/// be shown.
pub fn stopped_words(rows: u64, why: &str, way_on: Option<&str>) -> String {
    let rows = crate::dataset::format_count(rows);
    match way_on {
        Some(way_on) => format!("Stopped reading after row {rows}: {why}. {way_on}"),
        None => format!("Stopped reading after row {rows}: {why}. The rows before it are shown."),
    }
}

/// What the first screen says of a JSON Lines file whose open failed with
/// `message` before its first rows: a refusal of the file, worded by this
/// module (every one starts with its name, and is shown where a JSON
/// array's is: JSONL 4), or why it couldn't open, said after "Couldn't
/// open {name}: " (a read refused in DuckDB's words is that whole line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstFailed {
    Refused(String),
    Failed(String),
}

pub fn first_failed(name: &str, message: &str) -> FirstFailed {
    match message.strip_prefix(&format!("Couldn't open {name}: ")) {
        Some(why) => FirstFailed::Failed(why.to_owned()),
        None if message.starts_with(name) => FirstFailed::Refused(message.to_owned()),
        None => FirstFailed::Failed(message.to_owned()),
    }
}

/// The file's note for a load that stopped after `rows` rows with
/// `message`: the reader's own words where it stopped the read
/// ([`Refused::stopped`], [`LateStop::stopped`]), else the load's reason
/// (the memory budget's, a part that couldn't be read) in them.
pub fn stopped_note(rows: u64, message: &str) -> String {
    if message.starts_with(crate::chunked::STOPPED) {
        message.to_owned()
    } else {
        stopped_words(rows, message.trim_end_matches('.'), None)
    }
}

/// What a value of `data_type` is, in a sentence: "whole numbers".
fn values_said(data_type: &str) -> String {
    match data_type {
        "VARCHAR" => "text".into(),
        "DOUBLE" => "decimals".into(),
        "BOOLEAN" => "true and false".into(),
        "TIMESTAMP" => "times".into(),
        "DATE" => "dates".into(),
        "TIME" => "times of day".into(),
        "JSON" => "JSON".into(),
        whole_numbers if whole(whole_numbers) => "whole numbers".into(),
        other => other.to_lowercase(),
    }
}

/// What the log's entry says of `column` widened from `was` to `to` by a
/// chunk after `rows` rows: its words and its reply, in a widened CSV
/// column's ("Scope", 2026-12-20). A key with no value in the first lines
/// (`was` `JSON`, the only `JSON` that is ever typed) is read as its first
/// value's type.
pub fn widened_said(column: &str, was: &str, to: &str, rows: u64) -> (String, String) {
    let column = crate::command::said(column);
    let place = crate::dataset::format_count(rows);
    if was == "JSON" {
        return (
            format!("{column} is read as {}", values_said(to)),
            format!("The first lines hold no value of it. Its first value is after row {place}."),
        );
    }
    let shown = match to {
        "DOUBLE" => "decimals",
        _ => "text",
    };
    (
        format!("{column} is shown as {shown}"),
        format!("A value after row {place} isn't {}.", value_said(was)),
    )
}

/// One value of `data_type`, in a sentence: "a whole number".
fn value_said(data_type: &str) -> String {
    match data_type {
        "DOUBLE" => "a number".into(),
        "BOOLEAN" => "true or false".into(),
        "TIMESTAMP" => "a time".into(),
        "DATE" => "a date".into(),
        "TIME" => "a time of day".into(),
        whole_number if whole(whole_number) => "a whole number".into(),
        other => format!("a {}", other.to_lowercase()),
    }
}

/// Why a key a chunk's lines hold stops the read (`docs/DECISIONS.md`,
/// "Scope", 2026-12-20, "Three cases…"): one DuckDB can't name apart from a
/// column or from another late key, or one that takes a name Tycho gave a
/// column of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LateStop {
    /// The key, and the column it differs from only by case.
    Case {
        key: String,
        column: String,
    },
    Unnamable(Unnamable),
    /// The key, which a name of Tycho's own takes.
    Own(String),
}

impl LateStop {
    /// The file's note for a load that stopped here, after `rows` rows.
    pub fn stopped(&self, rows: u64) -> String {
        let why = match self {
            Self::Case { key, column } => format!(
                "a line after it has the key {}, which differs from the column {} only by its case. Tycho can't show both",
                said(key),
                said(column)
            ),
            Self::Unnamable(unnamable) => format!("a line after it has {}", unnamable.what()),
            Self::Own(key) => format!(
                "a line after it has the key {}, a name Tycho gave a column of its own",
                said(key)
            ),
        };
        stopped_words(rows, &why, None)
    }
}

/// The keys of a chunk's lines (`keys`, [`keys`]'s answer) that `columns`
/// don't have: each a late column, in the order its first row has it, or
/// why the read stops there. `own` names what the chunk tables give
/// columns of their own; `rowid`, DuckDB's, is taken where they're paged
/// by it.
pub fn late(columns: &[Column], keys: &[Key], own: &OwnNames) -> Result<Vec<Key>, LateStop> {
    let new: Vec<&Key> = keys
        .iter()
        .filter(|key| !columns.iter().any(|column| column.name == key.name))
        .collect();
    if let Some(unnamable) = unnamable(new.iter().map(|key| key.name.as_str())) {
        return Err(LateStop::Unnamable(unnamable));
    }
    for key in &new {
        if let Some(column) = columns
            .iter()
            .find(|column| same_name(&column.name, &key.name))
        {
            return Err(LateStop::Case {
                key: key.name.clone(),
                column: column.name.clone(),
            });
        }
        if own.names().any(|name| same_name(name, &key.name)) {
            return Err(LateStop::Own(key.name.clone()));
        }
    }
    let mut new: Vec<Key> = new.into_iter().cloned().collect();
    new.sort_by_key(|key| key.row);
    Ok(new)
}

/// A column found after the first chunk, and the file's row it first
/// appears in (from 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Late {
    pub column: String,
    pub row: u64,
}

/// How a JSON Lines file was read, for the file's facts, the log, and a
/// read again: its columns as they are now, which arrived late, and which
/// widened. Shown, never corrected (`docs/DECISIONS.md`, "Scope",
/// 2026-12-20, "A JSON Lines file's reading is shown and not corrected…").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    pub columns: Vec<Column>,
    pub late: Vec<Late>,
    pub widened: Vec<Widened>,
}

/// The facts' foot (JSONL 5 on the design canvas).
pub const FACTS_FOOT: &str = "Each key's type is the file's own. Nothing here is corrected.";

/// The facts' label for the columns of numbers with some written as
/// [`WORDS`].
const WORDS_FACT: &str = "Numbers, NaN and Infinity read from text";

/// `names` in one line, as the facts list a CSV's.
fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    names.into_iter().collect::<Vec<_>>().join(", ")
}

/// A row of the file as a visitor counts it, from 1.
fn row_said(row: u64) -> String {
    crate::dataset::format_count(row + 1)
}

impl Reading {
    /// The columns the first chunk read.
    pub fn new(columns: Vec<Column>) -> Self {
        Self {
            columns,
            ..Self::default()
        }
    }

    /// `keys` of a chunk whose first row is the file's `start`, added as
    /// columns read as `typed` reads them (the chunk's sniff of them, in
    /// the order their first rows hold them).
    pub fn add_late(&mut self, start: u64, keys: &[Key], typed: Vec<Column>) {
        for column in typed {
            let row = keys
                .iter()
                .find(|key| key.name == column.name)
                .map_or(start, |key| start + key.row);
            self.late.push(Late {
                column: column.name.clone(),
                row,
            });
            self.columns.push(column);
        }
    }

    /// The columns that arrived late, in the order they did, each with the
    /// type its tables hold now: what the table gains at the load's end.
    pub fn late_columns(&self) -> Vec<ColumnInfo> {
        infos(
            &self
                .columns
                .iter()
                .filter(|column| self.late.iter().any(|late| late.column == column.name))
                .cloned()
                .collect::<Vec<_>>(),
        )
    }

    /// Where `column` first appears, if it arrived late: its profile's
    /// line and the facts' (JSONL 7).
    pub fn first_appears(&self, column: &str) -> Option<String> {
        let late = self.late.iter().find(|late| late.column == column)?;
        Some(format!(
            "First appears at row {}; empty before.",
            row_said(late.row)
        ))
    }

    /// What the load's end says of the late columns, in the notice and the
    /// log (JSONL 6): the notice's line, the log entry's words, and its
    /// reply, naming up to three and the count. None where none arrived.
    pub fn late_said(&self) -> Option<(String, String, String)> {
        let count = self.late.len();
        if count == 0 {
            return None;
        }
        let mut names = listed(self.late.iter().take(3).map(|late| late.column.as_str()));
        if count > 3 {
            names.push_str(&format!(
                ", and {} more",
                crate::dataset::format_count(count as u64 - 3)
            ));
        }
        let (keys, columns, were) = if count == 1 {
            (
                "1 key".to_owned(),
                "1 column".to_owned(),
                "was added as a column",
            )
        } else {
            let count = crate::dataset::format_count(count as u64);
            (
                format!("{count} keys"),
                format!("{count} columns"),
                "were added as columns",
            )
        };
        let notice = format!("{keys} appeared after the first lines and {were}: {names}.");
        let head = format!("{columns} added: {names}");
        let first = self.late.iter().map(|late| late.row).min().unwrap_or(0);
        let at = if self.late.iter().all(|late| late.row == first) {
            format!("at row {}", row_said(first))
        } else {
            format!("the first at row {}", row_said(first))
        };
        let (them, are) = if count == 1 {
            ("A key that first appears", "It is the last column")
        } else {
            ("Keys that first appear", "They are the last columns")
        };
        let reply = format!("{them} after the first lines, {at}. {are}, empty in the rows before.");
        Some((notice, head, reply))
    }

    /// The facts the menu under the file's name shows (JSONL 5), the read
    /// having stopped after `stopped` rows where it did.
    pub fn facts(&self, stopped: Option<u64>) -> crate::read::Facts {
        use crate::read::{Fact, Facts};

        let fact = |label: String, value: String| Fact { label, value };
        let widened = |name: &str| self.widened.iter().any(|widened| widened.column == name);
        let named = |test: &dyn Fn(&Column) -> bool| {
            listed(
                self.columns
                    .iter()
                    .filter(|column| test(column))
                    .map(|column| column.name.as_str()),
            )
        };
        let mut rows = vec![fact(
            crate::read::READ_AS.into(),
            "JSONL, one object on each line".into(),
        )];
        for (label, value) in [
            (
                "Nested, kept as JSON",
                named(&|column| column.data_type == "JSON" && column.read == Read::Typed),
            ),
            (
                "Mixed kinds, kept as JSON",
                named(&|column| column.read == Read::Mixed),
            ),
            (
                "Times, read from ISO text",
                named(&|column| column.read == Read::Time && !widened(&column.name)),
            ),
            (WORDS_FACT, named(&Column::spells)),
        ] {
            if !value.is_empty() {
                rows.push(fact(label.into(), value));
            }
        }
        // The late columns, those first held by one row in one fact.
        let mut places: Vec<u64> = self.late.iter().map(|late| late.row).collect();
        places.sort_unstable();
        places.dedup();
        for place in places {
            let names: Vec<&str> = self
                .late
                .iter()
                .filter(|late| late.row == place)
                .map(|late| late.column.as_str())
                .collect();
            let verb = if names.len() == 1 {
                "appears"
            } else {
                "appear"
            };
            rows.push(fact(
                format!("First {verb} at row {}", row_said(place)),
                listed(names),
            ));
        }
        // The widened ones, by the row and the type they widened to.
        let mut places: Vec<(u64, &str)> = self
            .widened
            .iter()
            .map(|widened| (widened.rows, widened.data_type.as_str()))
            .collect();
        places.sort_unstable();
        places.dedup();
        for (rows_before, data_type) in places {
            let names: Vec<&str> = self
                .widened
                .iter()
                .filter(|widened| widened.rows == rows_before && widened.data_type == data_type)
                .map(|widened| widened.column.as_str())
                .collect();
            let what = match data_type {
                "DOUBLE" => "Decimals".to_owned(),
                "VARCHAR" => "Text".to_owned(),
                other => format!("Read as {}", other.to_lowercase()),
            };
            rows.push(fact(
                format!("{what} from row {} on", row_said(rows_before)),
                listed(names),
            ));
        }
        if let Some(rows_read) = stopped {
            rows.push(fact(
                "Read".into(),
                format!(
                    "The first {} rows · stopped",
                    crate::dataset::format_count(rows_read)
                ),
            ));
        }
        Facts {
            rows,
            foot: FACTS_FOOT.into(),
        }
    }
}

/// Where the last line in `bytes` ends: just past its last line end, if
/// there is one. A JSON string can't hold a raw line break, so a record
/// ends at every one, and a chunk's end is found from the end of the bytes
/// before the size aimed at backward (`docs/DECISIONS.md`, "Files and
/// CSV", 2026-12-20, "A JSON Lines file loads as a CSV does…").
pub fn last_line_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map(|at| at + 1)
}

/// Where the first line in `bytes` ends, just past its line end: a line
/// longer than the bytes before the aim is followed forward, and the chunk
/// is as long as it.
pub fn first_line_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .iter()
        .position(|&byte| byte == b'\n')
        .map(|at| at + 1)
}

/// Where the first chunk starts in a file whose first bytes are `head`:
/// past UTF-8's byte-order mark, which DuckDB's JSON reader refuses ("byte
/// order mark (BOM) is not supported", the sniff alone reading past it),
/// where a CSV's reader takes it.
pub fn first_chunk_start(head: &[u8]) -> u64 {
    crate::csv::mark_len(head) as u64
}

/// How far back from the size aimed at the scanner reads for a line end.
pub const BACK: u64 = 64 << 10;

/// Sent after every chunk: DuckDB compacts the tables when it chooses, and
/// on long text that was one chunk of 5 s; with it the longest is 142 ms
/// (`docs/DECISIONS.md`, "Files and CSV", 2026-12-20).
pub const CHECKPOINT_SQL: &str = "CHECKPOINT tycho_csv";

/// How many times [`checkpoint`] sends it while a write in flight refuses
/// it, as a view's build does (`crate::view_rows::checkpoint`).
pub const CHECKPOINT_TRIES: usize = 3;

/// Sends [`CHECKPOINT_SQL`] through `send` until it's taken, tried again
/// while a write in flight refuses it (another view's `DROP`), at most
/// [`CHECKPOINT_TRIES`] times. Whatever its answer, the load goes on: the
/// next chunk's checkpoint writes what this one couldn't. Says whether it
/// was taken.
pub async fn checkpoint<F, A>(mut send: F) -> bool
where
    F: FnMut(&'static str) -> A,
    A: Future<Output = Result<(), EngineError>>,
{
    for _ in 0..CHECKPOINT_TRIES {
        match send(CHECKPOINT_SQL).await {
            Ok(()) => return true,
            Err(EngineError::Engine(message)) if message.contains("other write transactions") => {}
            Err(_) => return false,
        }
    }
    false
}

/// Finds where a JSON Lines file's chunks end: at the last line end in
/// the [`BACK`] bytes before the size aimed at; past it, where the line it
/// is in ends (a line longer than a chunk makes the chunk that long); the
/// file's size at its end, a last line with no line end included.
#[derive(Debug, Clone, Copy, Default)]
pub struct LineScan;

impl Scan for LineScan {
    const RECORD: &'static str = "a line";

    async fn end<H: Host>(
        &self,
        host: &H,
        start: f64,
        target: f64,
    ) -> Result<ChunkEnd, EngineError> {
        if let Some(ending) = host.reach(target).await? {
            return last_end(host, start, ending).await;
        }
        let back = (target - BACK as f64).max(start);
        let bytes = host.read(back, target).await?;
        if let Some(end) = last_line_end(&bytes) {
            return Ok(ChunkEnd::At {
                at: back + end as f64,
                last: false,
            });
        }
        let mut position = target;
        while position - start < host.most() {
            let to = position + WINDOW;
            let ending = host.reach(to).await?;
            let end = ending.map_or(to, |ending| ending.at);
            let bytes = host.read(position, end).await?;
            if let Some(line) = first_line_end(&bytes) {
                let at = position + line as f64;
                return Ok(ChunkEnd::At {
                    at,
                    last: ending.is_some_and(|ending| at >= ending.at),
                });
            }
            if let Some(ending) = ending {
                return last_end(host, start, ending).await;
            }
            position = end;
        }
        // The line has no end in reach: the whole ones before it are a chunk.
        let line = line_start(host, start, target).await?;
        Ok(if line > start {
            ChunkEnd::At {
                at: line,
                last: false,
            }
        } else {
            ChunkEnd::Never { read: position }
        })
    }
}

/// Where the line that holds the byte before `at` starts, looked for back to
/// `start`, where one does.
async fn line_start<H: Host>(host: &H, start: f64, at: f64) -> Result<f64, EngineError> {
    let mut line = at;
    while line > start {
        let back = (line - BACK as f64).max(start);
        let bytes = host.read(back, line).await?;
        if let Some(end) = last_line_end(&bytes) {
            return Ok(back + end as f64);
        }
        line = back;
    }
    Ok(line)
}

/// Where the chunk from `start` ends in a file that ends at `ending`: there,
/// a last line with no line end included. Where the file is cut, that line
/// is one only if it's whole, else the lines before it are the chunk.
async fn last_end<H: Host>(host: &H, start: f64, ending: Ending) -> Result<ChunkEnd, EngineError> {
    let at = |at: f64| Ok(ChunkEnd::At { at, last: true });
    if !matches!(ending.how, Ended::Cut(_)) {
        return at(ending.at);
    }
    let line = line_start(host, start, ending.at).await?;
    let tail = host.read(line, ending.at).await?;
    at(if whole_object(&tail) { ending.at } else { line })
}

/// Whether `line` is an object that closes, which no part of a longer line
/// is.
fn whole_object(line: &[u8]) -> bool {
    crate::files::first_character(line) == Some(b'{')
        && serde_json::from_slice::<serde::de::IgnoredAny>(line).is_ok()
}

impl Reader {
    /// `chunk`'s own columns, as a first chunk's would be read
    /// ([`sniff_typed`]), DuckDB's refusal of them in words.
    async fn sniff_chunk<H: Host>(
        &self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Vec<Column>, EngineError> {
        match sniff_typed(host, chunk.file).await {
            Ok(columns) => Ok(columns),
            Err(Sniffed::Query(EngineError::Engine(message))) => {
                Err(self.refused(&message, chunk.index, chunk.rows_before))
            }
            Err(Sniffed::Query(error)) => Err(error),
            Err(Sniffed::Read(error)) => Err(EngineError::Engine(error)),
        }
    }
}

/// A JSON Lines file's reading of its chunks: its name (for the first
/// chunk's refusals), whether its first character is `{`, and how it's
/// read so far ([`Reading`]: its columns, the late and the widened).
#[derive(Debug, Clone)]
pub struct Reader {
    name: String,
    object_first: bool,
    /// Whether the file starts with UTF-8's byte-order mark, which the
    /// load reads past.
    marked: bool,
    reading: Reading,
}

impl Reader {
    /// Whether the file starts with UTF-8's byte-order mark: the copied
    /// SQL says DuckDB's JSON reader refuses it ([`MARK_NOTE`]).
    pub fn marked(&self) -> bool {
        self.marked
    }

    /// How it was read so far: its columns now, which arrived late, which
    /// widened.
    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// DuckDB's `message`, refusing chunk `index` after `rows` rows, in
    /// words: the first screen's refusal at the first chunk, the file's
    /// note of a stopped read past it.
    fn refused(&self, message: &str, index: u64, rows: u64) -> EngineError {
        let refused = refused(message);
        EngineError::Engine(if index == 0 {
            refused.refusal(&self.name, self.object_first)
        } else {
            refused.stopped(rows)
        })
    }
}

/// `file`'s columns as a first chunk's would be read: its sniff (every
/// line sampled), then its text and `JSON` columns read once more for
/// which hold a value and which are all ISO times ([`typed`]).
async fn sniff_typed<H: Host>(host: &H, file: &str) -> Result<Vec<Column>, Sniffed> {
    let sniff = host.query(&sniff_sql(file)).await.map_err(Sniffed::Query)?;
    let sniffed = sniffed(&sniff).map_err(Sniffed::Read)?;
    let answer = match typing_sql(file, &sniffed) {
        Some(sql) => Some(host.query(&sql).await.map_err(Sniffed::Query)?),
        None => None,
    };
    typed(&sniffed, answer.as_ref()).map_err(Sniffed::Read)
}

/// Why [`sniff_typed`] failed: DuckDB's refusal, or its answer unread.
enum Sniffed {
    Query(EngineError),
    Read(String),
}

/// Finds the first chunk (past UTF-8's mark), sniffs it whole, reads the
/// keys of its lines (keys DuckDB can't name apart refuse the open, by
/// name), reads its text and `JSON` columns once more for how each is
/// stored, and sets up the tables' schema. The load's first `next` then
/// makes chunk 0. `name` is the file's, for the refusals' words.
pub async fn start<H: Host>(
    host: &H,
    open: u64,
    name: &str,
) -> Result<(Reader, First), EngineError> {
    let (mut reader, first) = first_chunk(host, open, name).await?;
    let started = sniff_first(host, open, name, &mut reader, &first.file).await;
    if started.is_err() {
        host.unregister(&first.file).await;
    }
    started.map(|()| (reader, first))
}

/// [`start`]'s reading of its first chunk, registered as `file`.
async fn sniff_first<H: Host>(
    host: &H,
    open: u64,
    name: &str,
    reader: &mut Reader,
    file: &str,
) -> Result<(), EngineError> {
    let failed = |error: String| EngineError::Engine(error);
    let columns = match sniff_typed(host, file).await {
        Ok(columns) => columns,
        Err(Sniffed::Query(EngineError::Engine(message))) => {
            return Err(reader.refused(&message, 0, 0));
        }
        Err(Sniffed::Query(error)) => return Err(error),
        Err(Sniffed::Read(error)) => return Err(failed(error)),
    };
    let keys = keys(&host.query(&keys_sql(file)).await?).map_err(failed)?;
    if let Some(unnamable) = unnamable(keys.iter().map(|key| key.name.as_str())) {
        return Err(failed(unnamable.refusal(name)));
    }
    host.query(&schema_sql(open)).await?;
    reader.reading = Reading::new(columns);
    Ok(())
}

/// The first chunk found past UTF-8's mark and registered, and a reader
/// of the file with no columns yet.
async fn first_chunk<H: Host>(
    host: &H,
    open: u64,
    name: &str,
) -> Result<(Reader, First), EngineError> {
    let head = crate::files::HEAD_BYTES as f64;
    let ending = host.reach(head).await?;
    let head = host
        .read(0.0, ending.map_or(head, |ending| ending.at))
        .await?;
    let start = first_chunk_start(&head) as f64;
    let reader = Reader {
        name: name.to_owned(),
        object_first: crate::files::first_character(&head) == Some(b'{'),
        marked: start > 0.0,
        reading: Reading::default(),
    };
    let end = LineScan
        .end(host, start, start + Sizer::FIRST as f64)
        .await?;
    let at = match (end.refusal(host, start, name, LineScan::RECORD), end) {
        (None, ChunkEnd::At { at, .. }) => at,
        (refusal, _) => return Err(EngineError::Engine(refusal.unwrap_or_default())),
    };
    let file = chunk_file(open, 0);
    host.register(&file, start, at).await?;
    Ok((reader, First { start, end, file }))
}

/// Why a JSON Lines file couldn't be read again with its columns fixed
/// ([`start_again`]).
#[derive(Debug)]
pub enum Unread {
    /// Its first chunk holds a key its columns don't: it isn't the file
    /// read before.
    Changed,
    Failed(EngineError),
}

impl From<EngineError> for Unread {
    fn from(error: EngineError) -> Self {
        Self::Failed(error)
    }
}

/// Starts reading a JSON Lines file again, after DuckDB's stop, with
/// `reading` (how its last load ended: its columns, the late and the
/// widened among them, with their types) fixed from the first chunk on, so
/// nothing arrives late twice (`docs/DECISIONS.md`, "Scope", 2026-12-20,
/// "The rest of a JSON Lines file, as a CSV's"). Nothing is sniffed: the
/// first chunk's keys are read, and one the columns don't have is the file
/// changed. A later chunk that widens a column or adds one ends the read
/// with other columns than the file's, which the recovery closes as
/// changed too. The reading's facts (where a column first appeared, where
/// one widened) are the last load's, kept.
pub async fn start_again<H: Host>(
    host: &H,
    open: u64,
    name: &str,
    reading: Reading,
) -> Result<(Reader, First), Unread> {
    let (mut reader, first) = first_chunk(host, open, name).await?;
    let fits = same_keys(host, open, &reader, &first.file, &reading).await;
    if fits.is_err() {
        host.unregister(&first.file).await;
    }
    fits?;
    reader.reading = reading;
    Ok((reader, first))
}

/// Whether the first chunk, registered as `file`, holds no key `reading`'s
/// columns don't; then the tables' schema.
async fn same_keys<H: Host>(
    host: &H,
    open: u64,
    reader: &Reader,
    file: &str,
    reading: &Reading,
) -> Result<(), Unread> {
    let found = match host.query(&keys_sql(file)).await {
        Ok(answer) => keys(&answer).map_err(EngineError::Engine)?,
        Err(EngineError::Engine(message)) => return Err(reader.refused(&message, 0, 0).into()),
        Err(error) => return Err(error.into()),
    };
    let fits = found
        .iter()
        .all(|key| reading.columns.iter().any(|column| column.name == key.name));
    if !fits {
        return Err(Unread::Changed);
    }
    host.query(&schema_sql(open)).await?;
    Ok(())
}

impl crate::chunked::Reader for Reader {
    type Scan = LineScan;

    fn scan(&self) -> LineScan {
        LineScan
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        chunk_file(open, index)
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        infos(&self.reading.columns)
    }

    /// Past the first chunk, its lines' keys first: a key the columns
    /// don't have is a late column, typed as a first chunk's would be by
    /// the chunk's sniff, or why the read stops there ([`late`]). Then its
    /// `CREATE`, guarded ([`create_sql`]), sent again as a misfit widens
    /// its column: the guard's from its own words ([`misfit`]), DuckDB's
    /// by the chunk's sniff ([`by_sniff`]). Its time is the whole chunk's,
    /// the keys' read with it.
    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        let began = host.now();
        let rows = chunk.rows_before;
        let failed = |error: String| EngineError::Engine(error);
        let mut created = Created::default();
        // What the chunk adds to the reading (its late keys, its widened
        // columns) is kept only once its `CREATE` is taken: a chunk that
        // stops the read leaves no column its tables don't hold.
        let mut reading = self.reading.clone();
        // The chunk's own columns, sniffed once where a late key or a
        // misfit DuckDB names no column of needs them.
        let mut sniffed: Option<Vec<Column>> = None;
        if chunk.index > 0 {
            let keys = match host.query(&keys_sql(chunk.file)).await {
                Ok(answer) => keys(&answer).map_err(failed)?,
                Err(EngineError::Engine(message)) => {
                    return Err(self.refused(&message, chunk.index, rows));
                }
                Err(error) => return Err(error),
            };
            let new = late(&reading.columns, &keys, chunk.own)
                .map_err(|stop| failed(stop.stopped(rows)))?;
            if !new.is_empty() {
                let own = self.sniff_chunk(host, chunk).await?;
                let typed: Vec<Column> = new
                    .iter()
                    .filter_map(|key| own.iter().find(|column| column.name == key.name).cloned())
                    .collect();
                created.late = infos(&typed);
                reading.add_late(rows, &new, typed);
                sniffed = Some(own);
            }
        }
        loop {
            let sql = create_sql_at(
                chunk.table,
                chunk.file,
                &reading.columns,
                chunk.own.number(),
                rows,
            );
            let message = match host.query(&sql).await {
                Ok(answer) => {
                    created.rows = crate::chunked::created_rows(&answer).map_err(failed)?;
                    created.ms = host.now() - began;
                    self.reading = reading;
                    return Ok(created);
                }
                Err(EngineError::Engine(message)) => message,
                Err(error) => return Err(error),
            };
            let found = misfit(&message);
            let needs_sniff = matches!(found, Some(Misfit::Pending(_) | Misfit::Word(_)))
                || (found.is_none() && refused_misfit(&message));
            if needs_sniff && sniffed.is_none() {
                sniffed = Some(self.sniff_chunk(host, chunk).await?);
            }
            let own = sniffed.as_deref().unwrap_or_default();
            if let Some(Misfit::Word(index)) = found
                && reading
                    .columns
                    .get(index)
                    .is_some_and(|column| !column.words)
            {
                note_words(&mut reading.columns, index, own);
                continue;
            }
            // What was spelled in words before it's widened.
            let spelled: Vec<String> = reading
                .columns
                .iter()
                .filter(|column| column.spells())
                .map(|column| column.name.clone())
                .collect();
            let widened: Vec<Widened> = match found {
                Some(found) => {
                    let pending = match found {
                        Misfit::Pending(index) => reading.columns.get(index).and_then(|column| {
                            own.iter()
                                .find(|sniffed| sniffed.name == column.name)
                                .cloned()
                        }),
                        _ => None,
                    };
                    widen(&mut reading.columns, found, pending.as_ref(), rows)
                        .into_iter()
                        .collect()
                }
                None if needs_sniff => by_sniff(&reading.columns, own)
                    .into_iter()
                    .filter_map(|(index, data_type)| {
                        widen_to(&mut reading.columns, index, data_type, rows)
                    })
                    .collect(),
                None => return Err(self.refused(&message, chunk.index, rows)),
            };
            // A misfit nothing widens would fail the same way again.
            if widened.is_empty() {
                return Err(self.refused(&message, chunk.index, rows));
            }
            for widened in widened {
                created.widened.push(Widening {
                    column: widened.column.clone(),
                    data_type: widened.data_type.clone(),
                    why: crate::read::Why::Value,
                    words: spelled.contains(&widened.column),
                });
                reading.widened.push(widened);
            }
        }
    }

    /// Every chunk is followed by a checkpoint of the tables: DuckDB
    /// compacts them when it chooses, and on long text that was one chunk
    /// of 5 s. Whatever its answer, the load goes on.
    async fn after<H: Host>(&mut self, host: &H, _made: Made) -> Result<(), EngineError> {
        checkpoint(|sql| async move { host.query(sql).await.map(drop) }).await;
        Ok(())
    }
}

/// Whether DuckDB's `message` is its own misfit, which names no column.
fn refused_misfit(message: &str) -> bool {
    refused(message) == Refused::Misfit
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod check;
