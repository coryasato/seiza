//! The mutants, by `cargo mutants --list`, and those a change touches.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// One change to one place, as `cargo mutants` lists it.
#[derive(Debug, Clone)]
pub struct Mutant {
    /// Its number, from 1: what turns it on.
    pub id: usize,
    pub package: String,
    /// Its file, from the workspace's root.
    pub file: String,
    pub genre: String,
    pub function: String,
    pub returns: String,
    /// What it does: `replace == with != in Machine::reread`.
    pub change: String,
    pub replacement: String,
    /// The bytes it replaces.
    pub start: usize,
    pub end: usize,
    pub lines: RangeInclusive<usize>,
    pub column: usize,
    /// Its first line's text, by which `skip.txt` names it.
    pub text: String,
}

impl Mutant {
    pub fn place(&self) -> String {
        format!("{}:{}:{}", self.file, self.lines.start(), self.column)
    }
}

/// Every mutant in `files`, numbered.
pub fn all(root: &Path, packages: &[&str], files: &[String]) -> Result<Vec<Mutant>, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(["mutants", "--list", "--json", "--no-config"]);
    for package in packages {
        command.args(["-p", package]);
    }
    for file in files {
        command.args(["-f", file]);
    }
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "`cargo mutants --list` failed (`cargo install --locked cargo-mutants` installs it):\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let list: Vec<Value> =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut mutants = vec![];
    for (index, entry) in list.iter().enumerate() {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let file = text(&entry["file"]);
        if !texts.contains_key(&file) {
            let read = std::fs::read_to_string(root.join(&file));
            texts.insert(
                file.clone(),
                read.map_err(|error| format!("{file}: {error}"))?,
            );
        }
        let source = &texts[&file];
        let at = |side: &str| {
            let number = |of: &str| entry["span"][side][of].as_u64().unwrap_or(1) as usize;
            (number("line"), number("column"))
        };
        let ((first, column), (last, end)) = (at("start"), at("end"));
        let name = text(&entry["name"]);
        mutants.push(Mutant {
            id: index + 1,
            package: text(&entry["package"]),
            genre: text(&entry["genre"]),
            function: text(&entry["function"]["function_name"]),
            returns: text(&entry["function"]["return_type"]),
            change: name
                .split_once(": ")
                .map_or(&*name, |(_, change)| change)
                .to_owned(),
            replacement: text(&entry["replacement"]),
            start: offset(source, first, column),
            end: offset(source, last, end),
            lines: first..=last,
            column,
            text: source
                .lines()
                .nth(first - 1)
                .unwrap_or_default()
                .trim()
                .to_owned(),
            file,
        });
    }
    Ok(mutants)
}

/// The byte at a line and a column, both from 1, the column in characters.
fn offset(source: &str, line: usize, column: usize) -> usize {
    let from: usize = source
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    let mut characters = source[from..].char_indices();
    (characters.nth(column - 1)).map_or(source.len(), |(at, _)| from + at)
}

/// The lines each file gained or changed since a commit; a file git doesn't
/// know yet, all of them.
pub type Changed = BTreeMap<String, Vec<RangeInclusive<usize>>>;

pub fn changed(root: &Path, since: &str, folders: &[&str]) -> Result<Changed, String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let output = Command::new("git")
            .current_dir(root)
            .args(args)
            .arg("--")
            .args(folders)
            .output();
        let output = output.map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let diff = git(&[
        "diff",
        "-U0",
        "--no-ext-diff",
        "--no-color",
        "--no-prefix",
        since,
    ])?;
    let mut changed = hunks(&diff);
    for file in git(&["ls-files", "--others", "--exclude-standard"])?.lines() {
        let whole = 1..=usize::MAX;
        changed.insert(file.to_owned(), vec![whole]);
    }
    changed.retain(|file, _| file.ends_with(".rs"));
    Ok(changed)
}

fn hunks(diff: &str) -> Changed {
    let mut changed = Changed::new();
    let mut file = None;
    for line in diff.lines() {
        if let Some(name) = line.strip_prefix("+++ ") {
            file = (name != "/dev/null").then(|| name.to_owned());
        } else if let (Some(file), Some(hunk)) = (&file, line.strip_prefix("@@ ")) {
            let Some(new) = hunk.split(' ').find_map(|part| part.strip_prefix('+')) else {
                continue;
            };
            let (from, count) = new.split_once(',').unwrap_or((new, "1"));
            let (from, count) = (from.parse().unwrap_or(1), count.parse().unwrap_or(1));
            // Lines only taken out: what is on each side of them changed.
            let to: usize = if count == 0 {
                from + 1
            } else {
                from + count - 1
            };
            changed.entry(file.clone()).or_default().push(from..=to);
        }
    }
    changed
}

/// Whether a change touches any line of what the mutant replaces.
pub fn touched(mutant: &Mutant, changed: &Changed) -> bool {
    changed.get(&mutant.file).is_some_and(|ranges| {
        (ranges.iter())
            .any(|range| range.start() <= mutant.lines.end() && mutant.lines.start() <= range.end())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diffs_lines_are_the_new_files() {
        let diff = "--- a.rs\n+++ a.rs\n@@ -3 +3 @@ fn a\n-x\n+y\n@@ -9,2 +10,3 @@\n+1\n\
                    --- b.rs\n+++ /dev/null\n@@ -1,4 +0,0 @@\n--- c.rs\n+++ c.rs\n@@ -7,2 +6,0 @@\n";
        let changed = hunks(diff);
        assert_eq!(changed["a.rs"], [3..=3, 10..=12]);
        assert_eq!(changed["c.rs"].first(), Some(&(6..=7)));
        assert_eq!(changed.len(), 2, "a file taken out has no lines");
    }

    #[test]
    fn a_column_counts_characters() {
        assert_eq!(offset("a\né = 1;\n", 2, 3), 5);
        assert_eq!(offset("a\n", 1, 1), 0);
    }
}
