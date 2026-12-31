//! A registered file as the frame shows it: schema, row count, size,
//! row groups, and the data credit, all read from Parquet metadata with SQL
//! (the engine's rule 2: no bridge call beyond the three; the queries are
//! `seiza_duckdb::tall_table`'s).

use seiza_duckdb::sql::ColumnInfo;
use seiza_duckdb::tall_table::ParquetSummary;

/// The sample: GCAT, every object launched to orbit (`docs/data.md`),
/// built by `just tycho data` and served by the host as a hashed asset,
/// whose URL it passes to `start`.
pub mod sample {
    /// The name the frame shows. Its row's words are the page's
    /// (`web/src/frame/view.tsx`).
    pub const NAME: &str = "gcat.parquet";

    /// The sample's URL, from the host.
    pub struct Url(pub gpui_kit::SharedString);
    impl gpui_kit::Global for Url {}
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileSummary {
    pub name: String,
    /// Bytes, when the host knows them.
    pub bytes: Option<u64>,
    pub rows: u64,
    /// Parquet only.
    pub row_groups: Option<u64>,
    pub columns: Vec<ColumnInfo>,
    /// From the file's own key/value metadata ([`CREDIT_KEY`],
    /// [`FETCHED_KEY`]), which a sample's build writes. Files from
    /// elsewhere have none.
    pub credit: Option<String>,
}

/// The Parquet metadata keys a sample's build writes the data's credit and
/// the date it was fetched under.
const CREDIT_KEY: &str = "tycho.credit";
const FETCHED_KEY: &str = "tycho.fetched";

impl FileSummary {
    /// A Parquet file's summary, shown as `name`, with its credit where it
    /// is Tycho's `sample`: a credit in any other file's metadata is the
    /// file's own claim, which Tycho never shows as its own
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-10, "Where the rows come
    /// from, said").
    pub fn parquet(name: &str, summary: ParquetSummary, sample: bool) -> Self {
        let credit = shown_credit(
            summary.metadata(CREDIT_KEY),
            summary.metadata(FETCHED_KEY),
            sample,
        );
        Self {
            name: name.to_owned(),
            bytes: summary.bytes,
            rows: summary.rows,
            row_groups: Some(summary.row_groups),
            columns: summary.columns,
            credit,
        }
    }
}

/// The credit line [`FileSummary::parquet`] shows of a file's metadata:
/// Tycho's `sample`'s alone.
fn shown_credit(given: Option<&str>, fetched: Option<&str>, sample: bool) -> Option<String> {
    sample.then(|| credit(given, fetched)).flatten()
}

/// The credit line: the data's credit, and when it was fetched if known.
fn credit(credit: Option<&str>, fetched: Option<&str>) -> Option<String> {
    credit.map(|credit| match fetched {
        Some(date) => format!("{credit}, fetched {date}."),
        None => format!("{credit}."),
    })
}

/// A Parquet file registered and its summary read ([`read`]).
#[cfg(target_family = "wasm")]
pub struct Opened {
    pub summary: ParquetSummary,
    pub counter: Option<crate::sources::ReadCounter>,
    /// A URL's size and facts, as registering it read them.
    pub remote: Option<(u64, crate::sources::RemoteFacts)>,
    /// A URL's row groups and column chunks, from the footer DuckDB holds
    /// (`crate::fetch::layout_sql`): what a step or a page fetches
    /// (`crate::fetch`, `crate::remote::ask`). None for a file from the
    /// device, or where the read failed (each step's figure is then the
    /// file's size).
    pub footer: Option<crate::fetch::Layout>,
}

/// Why a file wasn't opened ([`register`], [`read`], [`open`]).
#[derive(Debug)]
pub enum Unopened {
    /// The engine's answer: DuckDB couldn't read the file, the engine
    /// stopped, or the open was given up (`Cancelled`).
    Engine(seiza_duckdb::EngineError),
    /// A URL's host refused, as it was registered (`crate::sources`).
    Host(crate::sources::Refusal),
    /// A URL's two ends say it isn't a Parquet file Tycho reads, or its
    /// host didn't answer in the open's time (`crate::remote::Deadline`).
    Told(crate::remote::Refused),
    /// A URL's file is past the limit (`crate::limits`), in its words.
    TooLarge(String),
    /// A URL's footer isn't allowed, in an open with no press to ask for it
    /// (DuckDB's reopen).
    NotNow,
}

/// Why DuckDB couldn't read a Parquet file's footer: a URL's (`remote`)
/// host refused the read, with a `status` or no answer; anything else is
/// DuckDB's own to say.
pub fn unread(error: seiza_duckdb::EngineError, remote: bool, status: Option<u16>) -> Unopened {
    if !(remote && crate::sources::read_refused(&error)) {
        return Unopened::Engine(error);
    }
    match status {
        Some(status) => Unopened::Host(crate::sources::Refusal::Status(status)),
        None => Unopened::Told(crate::remote::Refused::LetGo),
    }
}

/// Registers `source` under the SQL name `name` and reads its summary
/// (shown as `display_name`; [`FileSummary::parquet`] makes it the frame's):
/// [`register`], then [`read`]. A URL's footer is `gate`d before DuckDB
/// reads it: given the file's size and the footer's length its tail
/// claims, it answers what reads the file where the read may go on (the
/// ledger's `Step::Open`), and the open ends [`Unopened::NotNow`] where it
/// may not. The recovery's way to open the file again; a file chosen takes
/// the two steps apart (`crate::opening`).
#[cfg(target_family = "wasm")]
pub async fn open(
    engine: &seiza_duckdb::Engine,
    name: &str,
    display_name: &str,
    source: crate::sources::FileSource,
    gate: impl AsyncFnOnce(u64, u64) -> Option<crate::consent::Read>,
) -> Result<Opened, Unopened> {
    let probed = register(engine, name, display_name, source).await?;
    // Nothing has read the footer yet: the probe read the file's ends.
    let granted = match &probed.remote {
        Some((size, _, footer)) => match gate(*size, *footer).await {
            Some(read) => Some(read),
            None => {
                let _ = engine.drop_file(name).await;
                return Err(Unopened::NotNow);
            }
        },
        None => None,
    };
    read(engine, name, probed, granted, |_| {}).await
}

/// A file registered and its two ends read, before DuckDB is asked
/// anything of it ([`register`], [`probe`]): what [`read`] goes on from.
#[cfg(target_family = "wasm")]
pub struct Probed {
    info: crate::sources::FileInfo,
    /// A URL's size, facts, and the footer's length its tail claims.
    remote: Option<(u64, crate::sources::RemoteFacts, u64)>,
}

#[cfg(target_family = "wasm")]
impl Probed {
    /// A URL's size, and the footer's length its last bytes claim.
    pub fn footer(&self) -> Option<crate::opening::Footer> {
        let (size, _, length) = self.remote.as_ref()?;
        Some(crate::opening::Footer {
            size: *size,
            length: *length,
        })
    }
}

/// Registers a URL's `source` under `name` and reads what its host
/// answered of the file's size and two ends, asking DuckDB nothing: an
/// address that reads nothing (refused, not Parquet, past the limit, no
/// answer in the probe's wait) is refused here, its name dropped. An open
/// over a file still shown asks this first (`crate::opening`'s `Probe`), so
/// the file stays where the address reads nothing.
#[cfg(target_family = "wasm")]
pub async fn probe(
    engine: &seiza_duckdb::Engine,
    name: &str,
    display_name: &str,
    source: crate::sources::FileSource,
) -> Result<Probed, Unopened> {
    let url = matches!(source, crate::sources::FileSource::Remote(_));
    let registered = crate::sources::register_file(engine, name, source).await;
    let probed = checked(registered, display_name);
    if probed.is_err() && url {
        // A refused URL leaves no name behind; while the engine is down
        // this fails as any call does, with nothing to drop.
        let _ = engine.drop_file(name).await;
    }
    probed
}

/// [`probe`], for a file DuckDB reads next: its Parquet extension's
/// download, independent, overlaps the registration.
#[cfg(target_family = "wasm")]
pub async fn register(
    engine: &seiza_duckdb::Engine,
    name: &str,
    display_name: &str,
    source: crate::sources::FileSource,
) -> Result<Probed, Unopened> {
    let url = matches!(source, crate::sources::FileSource::Remote(_));
    let parquet = engine.load_parquet();
    let probed = probe(engine, name, display_name, source).await;
    let parquet = parquet.await;
    let probed = probed?;
    if let Err(error) = parquet {
        if url {
            let _ = engine.drop_file(name).await;
        }
        return Err(Unopened::Engine(error));
    }
    Ok(probed)
}

/// What a registration answered, read: a URL's two ends and its size
/// checked before DuckDB is asked anything.
#[cfg(target_family = "wasm")]
fn checked(
    info: Result<crate::sources::FileInfo, crate::sources::Unregistered>,
    display_name: &str,
) -> Result<Probed, Unopened> {
    let info = info.map_err(|error| match error {
        crate::sources::Unregistered::Engine(error) => Unopened::Engine(error),
        crate::sources::Unregistered::Host(refusal) => Unopened::Host(refusal),
    })?;
    let remote = match &info.remote {
        Some(facts) => {
            let size = info.size.unwrap_or(0);
            let footer = crate::remote::told(display_name, size, &facts.head, &facts.tail)
                .map_err(Unopened::Told)?;
            if let Some(words) =
                crate::limits::too_large(display_name, size, crate::limits::Format::Parquet)
            {
                return Err(Unopened::TooLarge(words));
            }
            Some((size, facts.clone(), footer))
        }
        None => None,
    };
    Ok(Probed { info, remote })
}

/// Reads the summary of the file registered as `name` ([`register`], or
/// [`probe`]), `granted` what reads a URL's, held until the last query
/// answers. Each query's id goes to `sent` as it's sent. A URL's that fails
/// is dropped from the engine, so nothing of it stays.
#[cfg(target_family = "wasm")]
pub async fn read(
    engine: &seiza_duckdb::Engine,
    name: &str,
    probed: Probed,
    granted: Option<crate::consent::Read>,
    sent: impl Fn(seiza_duckdb::RequestId),
) -> Result<Opened, Unopened> {
    let Probed { info, remote } = probed;
    let url = remote.is_some();
    let opened = async {
        // A probe over a file shown loaded nothing; else it's loaded.
        engine.load_parquet().await.map_err(Unopened::Engine)?;
        let remote = remote.map(|(size, facts, _)| (size, facts));
        let summary = seiza_duckdb::tall_table::read_parquet_summary(
            engine,
            name,
            info.size,
            &[CREDIT_KEY, FETCHED_KEY],
            &sent,
        )
        .await
        .map_err(|error| {
            let status = info
                .bytes_read
                .as_ref()
                .and_then(crate::sources::ReadCounter::refused_status);
            unread(error, remote.is_some(), status)
        })?;
        if let Some(why) = unnamable(&summary.columns) {
            return Err(Unopened::Engine(seiza_duckdb::EngineError::Engine(
                why.into(),
            )));
        }
        // The footer is held already: this asks the host nothing.
        let footer = match remote {
            Some((size, _)) => {
                let (id, read) = engine.query(&crate::fetch::layout_sql(name));
                sent(id);
                let names: Vec<&str> = summary.columns.iter().map(|c| c.name.as_str()).collect();
                read.await
                    .ok()
                    .and_then(|read| crate::fetch::Layout::read(&read, &names, size).ok())
            }
            None => None,
        };
        Ok(Opened {
            summary,
            counter: info.bytes_read.clone(),
            remote,
            footer,
        })
    }
    .await;
    drop(granted);
    if opened.is_err() && url {
        // Unreadable: as a refused one, no name is left behind.
        let _ = engine.drop_file(name).await;
    }
    opened
}

/// Why a Parquet file whose `columns` are these can't be opened: a name
/// holding a NUL, which no SQL Tycho sends can hold (the engine's text
/// ends at it), so every page would fail in DuckDB's words. A CSV's is
/// refused at its sniff (`csv::names_not_utf8`). None for any other.
pub fn unnamable(columns: &[ColumnInfo]) -> Option<&'static str> {
    columns
        .iter()
        .any(|column| column.name.contains('\0'))
        .then_some(NUL_NAME)
}

/// [`unnamable`]'s words, after "Couldn't open {name}: ".
pub const NUL_NAME: &str = "a column's name holds a NUL character, which Tycho can't name in SQL";

/// `1567523` → `1,567,523`.
pub fn format_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Binary units, one decimal from KiB up: `35456966` → `33.8 MiB`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    /// Moves up a unit at what would print as `1024.0`.
    const NEXT: f64 = 1023.95;
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= NEXT && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_named_with_a_nul_is_refused() {
        let columns = |names: &[&str]| -> Vec<ColumnInfo> {
            names
                .iter()
                .map(|name| ColumnInfo::new(*name, "BIGINT"))
                .collect()
        };
        assert_eq!(unnamable(&columns(&["id", "a\0b"])), Some(NUL_NAME));
        assert_eq!(unnamable(&columns(&["id", "naïve", "a b"])), None);
    }

    #[test]
    fn credit_line() {
        assert_eq!(
            credit(
                Some("Asteroid data: NASA/JPL Small-Body Database"),
                Some("2026-09-24")
            )
            .as_deref(),
            Some("Asteroid data: NASA/JPL Small-Body Database, fetched 2026-09-24.")
        );
        assert_eq!(
            credit(Some("Data: ESA"), None).as_deref(),
            Some("Data: ESA.")
        );
        assert_eq!(credit(None, Some("2026-09-24")), None);
    }

    /// A credit in a file's own metadata is shown for the sample alone: a
    /// dropped or remote file that writes Tycho's keys is shown none.
    #[test]
    fn credit_for_the_sample_alone() {
        let (credit, fetched) = (Some("Data: someone"), Some("2026-12-10"));
        assert_eq!(
            shown_credit(credit, fetched, true).as_deref(),
            Some("Data: someone, fetched 2026-12-10.")
        );
        assert_eq!(shown_credit(credit, fetched, false), None);
    }

    #[test]
    fn formats() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1,000");
        assert_eq!(format_count(1_567_523), "1,567,523");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(35_456_966), "33.8 MiB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GiB");
        // Just under a unit boundary: never "1024.0 KiB".
        assert_eq!(format_bytes(1_048_575), "1.0 MiB");
        assert_eq!(format_bytes(1_048_524), "1023.9 KiB");
        assert_eq!(format_bytes(1024 * 1024 * 1024 - 1), "1.0 GiB");
    }
}
