//! A nested type's name read into a tree (`docs/DECISIONS.md`, "Scope",
//! 2026-12-21, "The Row tab reads a nested value whole and draws it as a
//! tree"): what each leaf of a value is, a struct's keys, and the same type
//! with every leaf `VARCHAR`, which a value is cast to so that each leaf is
//! written as DuckDB's own text of it.
//!
//! DuckDB writes a name bare or in quotes, its quotes doubled; a map as
//! `MAP(K, V)`, a list as `T[]`, an array as `T[3]`; an `ENUM`'s values in
//! single quotes, theirs doubled. A name it doesn't write (an unnamed
//! struct's, one nested past [`DEPTH`]) reads as none, and its column has no
//! tree and no keys, never wrong ones.

use seiza_duckdb::sql::ColumnInfo;

use crate::filter::Kind;

/// What a value of a type holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    /// A list or an array, each item of one type.
    List(Box<Type>),
    /// A struct's fields, or a union's members, in the type's order.
    Object(Vec<(String, Type)>),
    /// A map's values; its keys are text as JSON writes one.
    Map(Box<Type>),
    /// `JSON`, whose own text says what it holds.
    Json,
    /// A number, NaN and the infinities among them.
    Number,
    Boolean,
    /// Any other leaf: text, a time, bytes, a UUID, an `ENUM`.
    Text,
}

/// The most levels a type is read to: past any file made to be read, and
/// far under what the stack takes.
const DEPTH: usize = 100;

/// DuckDB's type name `name` read: its tree, and its name with every leaf
/// `VARCHAR`. None for one this doesn't read.
pub fn read(name: &str) -> Option<(Type, String)> {
    let mut reader = Reader { rest: name };
    let read = reader.one(0)?;
    reader.rest.is_empty().then_some(read)
}

/// A struct's keys, in its type's order; none for any other type.
pub fn struct_keys(name: &str) -> Option<Vec<String>> {
    if !name.starts_with("STRUCT(") {
        return None;
    }
    match read(name)?.0 {
        Type::Object(fields) => Some(fields.into_iter().map(|(key, _)| key).collect()),
        _ => None,
    }
}

struct Reader<'a> {
    rest: &'a str,
}

impl<'a> Reader<'a> {
    fn take(&mut self, text: &str) -> bool {
        match self.rest.strip_prefix(text) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    /// The next `bytes` bytes.
    fn next(&mut self, bytes: usize) -> &'a str {
        let (text, rest) = self.rest.split_at(bytes);
        self.rest = rest;
        text
    }

    fn one(&mut self, depth: usize) -> Option<(Type, String)> {
        if depth > DEPTH {
            return None;
        }
        let (mut kind, mut text) = if self.take("STRUCT(") {
            let (fields, text) = self.fields(depth)?;
            (Type::Object(fields), format!("STRUCT({text})"))
        } else if self.take("UNION(") {
            let (fields, text) = self.fields(depth)?;
            (Type::Object(fields), format!("UNION({text})"))
        } else if self.take("MAP(") {
            let (_, key) = self.one(depth + 1)?;
            let comma = self.take(", ");
            let (value, value_text) = self.one(depth + 1)?;
            if !comma || !self.take(")") {
                return None;
            }
            (
                Type::Map(Box::new(value)),
                format!("MAP({key}, {value_text})"),
            )
        } else {
            (self.leaf()?, "VARCHAR".into())
        };
        // Each `[]` or `[3]` after it, a list of what's read so far.
        let mut lists = depth;
        while self.rest.starts_with('[') {
            let end = self.rest.find(']')?;
            let suffix = self.next(end + 1);
            lists += 1;
            if lists > DEPTH || !suffix[1..end].bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            text.push_str(suffix);
            kind = Type::List(Box::new(kind));
        }
        Some((kind, text))
    }

    /// A struct's or a union's fields, to past its `)`.
    fn fields(&mut self, depth: usize) -> Option<(Vec<(String, Type)>, String)> {
        let (mut fields, mut text) = (Vec::new(), String::new());
        loop {
            let (key, written) = self.name()?;
            if !self.take(" ") {
                return None;
            }
            let (kind, kind_text) = self.one(depth + 1)?;
            if !fields.is_empty() {
                text.push_str(", ");
            }
            text.push_str(written);
            text.push(' ');
            text.push_str(&kind_text);
            fields.push((key, kind));
            if self.take(")") {
                return Some((fields, text));
            }
            if !self.take(", ") {
                return None;
            }
        }
    }

    /// A field's name, and as the type writes it.
    fn name(&mut self) -> Option<(String, &'a str)> {
        if !self.rest.starts_with('"') {
            // An unnamed struct's field is a type alone, ended by a comma.
            let end = self.rest.find([' ', ',', '(', ')', '['])?;
            let name = self.next(end);
            return (!name.is_empty()).then(|| (name.to_owned(), name));
        }
        let bytes = self.rest.as_bytes();
        let mut at = 1;
        loop {
            match (bytes.get(at)?, bytes.get(at + 1)) {
                (b'"', Some(b'"')) => at += 2,
                (b'"', _) => break,
                _ => at += 1,
            }
        }
        let written = self.next(at + 1);
        Some((written[1..at].replace("\"\"", "\""), written))
    }

    /// A leaf's type, to a comma, a closing bracket, or a list's `[`, past
    /// its own parentheses (`DECIMAL(9,2)`) and what they quote (an
    /// `ENUM`'s values).
    fn leaf(&mut self) -> Option<Type> {
        let (mut open, mut quoted) = (0usize, false);
        let mut end = self.rest.len();
        for (at, byte) in self.rest.bytes().enumerate() {
            match byte {
                // A doubled quote closes and opens again.
                b'\'' => quoted = !quoted,
                _ if quoted => {}
                b',' | b')' | b'[' if open == 0 => {
                    end = at;
                    break;
                }
                b'(' => open += 1,
                b')' => open -= 1,
                _ => {}
            }
        }
        let name = self.next(end);
        // `STRUCT(TIMESTAMP WITH TIME ZONE)` is an unnamed field's type, not
        // a field named `TIMESTAMP`.
        if quoted || open > 0 || name.is_empty() || name == "WITH TIME ZONE" {
            return None;
        }
        Some(if name == "JSON" {
            Type::Json
        } else {
            match Kind::of(&ColumnInfo::new("", name)) {
                Kind::Number => Type::Number,
                Kind::Boolean => Type::Boolean,
                Kind::Text | Kind::Time | Kind::Nested => Type::Text,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textual(name: &str) -> Option<String> {
        read(name).map(|(_, text)| text)
    }

    #[test]
    fn every_nested_type_reads_with_its_leaves_as_text() {
        for (name, text) in [
            ("VARCHAR[]", "VARCHAR[]"),
            ("FLOAT[768]", "VARCHAR[768]"),
            ("DECIMAL(9,2)[][3]", "VARCHAR[][3]"),
            ("TIMESTAMP WITH TIME ZONE[]", "VARCHAR[]"),
            (
                "STRUCT(\"role\" VARCHAR, content VARCHAR)[]",
                "STRUCT(\"role\" VARCHAR, content VARCHAR)[]",
            ),
            (
                "STRUCT(d DATE, \"at\" TIMESTAMP WITH TIME ZONE, p DECIMAL(9,2)[])",
                "STRUCT(d VARCHAR, \"at\" VARCHAR, p VARCHAR[])",
            ),
            (
                "MAP(STRUCT(k INTEGER), STRUCT(v JSON)[])",
                "MAP(STRUCT(k VARCHAR), STRUCT(v VARCHAR)[])",
            ),
            (
                "UNION(n INTEGER, s VARCHAR[])",
                "UNION(n VARCHAR, s VARCHAR[])",
            ),
            // Names that need quotes, brackets, a comma, and a quote in them.
            (
                "STRUCT(\"a b\" INTEGER, \"B\"\"q\" VARCHAR, \"É,(\" INTEGER[], \"2\" INTEGER, \"]) x\" BOOLEAN)",
                "STRUCT(\"a b\" VARCHAR, \"B\"\"q\" VARCHAR, \"É,(\" VARCHAR[], \"2\" VARCHAR, \"]) x\" VARCHAR)",
            ),
            // An `ENUM`'s values, brackets, commas, and quotes in them.
            (
                "STRUCT(e ENUM('a', 'b, )', 'it''s', '[x]'), n INTEGER)[]",
                "STRUCT(e VARCHAR, n VARCHAR)[]",
            ),
            ("ENUM('a', 'b, ]', 'it''s')[]", "VARCHAR[]"),
            ("JSON", "VARCHAR"),
        ] {
            assert_eq!(textual(name).as_deref(), Some(text), "{name}");
        }
        for name in crate::nested::TYPES {
            assert!(read(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_leaf_is_a_number_a_boolean_json_or_text() {
        for (name, leaf) in [
            ("INTEGER[]", Type::Number),
            ("UHUGEINT[]", Type::Number),
            ("DECIMAL(38,0)[]", Type::Number),
            ("FLOAT[3]", Type::Number),
            ("BOOLEAN[]", Type::Boolean),
            ("JSON[]", Type::Json),
            ("VARCHAR[]", Type::Text),
            ("DATE[]", Type::Text),
            ("BLOB[]", Type::Text),
            ("UUID[]", Type::Text),
            ("INTERVAL[]", Type::Text),
            ("ENUM('1', '2')[]", Type::Text),
        ] {
            assert_eq!(read(name).unwrap().0, Type::List(Box::new(leaf)), "{name}");
        }
    }

    #[test]
    fn a_structs_keys_are_its_types_in_order() {
        assert_eq!(
            struct_keys(
                "STRUCT(source VARCHAR, \"B\"\"q\" STRUCT(inner_ INTEGER), \"select\" DOUBLE[])"
            ),
            Some(vec!["source".into(), "B\"q".into(), "select".into()])
        );
        for other in [
            "STRUCT(a INTEGER)[]",
            "MAP(VARCHAR, INTEGER)",
            "UNION(a INTEGER)",
            "VARCHAR",
        ] {
            assert_eq!(struct_keys(other), None, "{other}");
        }
    }

    #[test]
    fn a_name_it_doesnt_know_reads_as_none() {
        for name in [
            "",
            "STRUCT(INTEGER, INTEGER)",
            "STRUCT(TIMESTAMP WITH TIME ZONE)",
            "STRUCT(TIME WITH TIME ZONE[], INTEGER)",
            "STRUCT(a INTEGER",
            "STRUCT(a INTEGER) x",
            "STRUCT(\"a INTEGER)",
            "MAP(VARCHAR)",
            "INTEGER[x]",
            "INTEGER[",
            "ENUM('a[]",
        ] {
            assert_eq!(read(name), None, "{name}");
        }
        // Hostile depth ends in none, not in the stack.
        assert_eq!(read(&format!("INTEGER{}", "[]".repeat(100_000))), None);
        let deep = format!(
            "{}INTEGER{}",
            "STRUCT(a ".repeat(100_000),
            ")".repeat(100_000)
        );
        assert_eq!(read(&deep), None);
        assert!(read(&format!("INTEGER{}", "[]".repeat(DEPTH))).is_some());
    }
}
