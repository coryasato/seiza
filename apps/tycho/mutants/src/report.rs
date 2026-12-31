//! What a run says: the gaps, a function at a time, those that must be
//! answered apart from those to read.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Fate, Mutant};

/// A mutant that changes nothing, or whose gap is known, and why (the
/// comment above its line in `skip.txt`): `file ¦ change ¦ the line's text`.
/// By its text, so that it holds when the lines above it move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub file: String,
    pub change: String,
    pub text: String,
}

pub fn skips(text: &str) -> Result<Vec<Skip>, String> {
    let lines = text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    lines
        .map(|line| {
            let parts: Vec<_> = line.splitn(3, " ¦ ").map(str::to_owned).collect();
            let [file, change, text] = <[String; 3]>::try_from(parts)
                .map_err(|_| format!("skip.txt: not `file ¦ change ¦ text`: {line}"))?;
            Ok(Skip { file, change, text })
        })
        .collect()
}

impl Skip {
    /// The line that would skip a mutant.
    pub fn of(mutant: &Mutant) -> Self {
        Self {
            file: mutant.file.clone(),
            change: mutant.change.clone(),
            text: mutant.text.clone(),
        }
    }

    fn line(&self) -> String {
        format!("{} ¦ {} ¦ {}", self.file, self.change, self.text)
    }
}

/// What a gap in a file asks for (`files.txt`), or none where it isn't said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ask {
    Answer,
    Read,
}

pub fn ask(file: &str, files: &str) -> Option<Ask> {
    files.lines().find_map(|line| {
        let (ask, named) = line.split_once(' ')?;
        let ask = match ask {
            "answer" => Ask::Answer,
            "read" => Ask::Read,
            _ => return None,
        };
        let of = file == named || (named.ends_with('/') && file.starts_with(named));
        of.then_some(ask)
    })
}

pub struct Report {
    pub text: String,
    /// What the run fails on: a gap that must be answered, a line of
    /// `skip.txt` that no longer holds, a file `files.txt` doesn't say.
    pub open: usize,
}

/// Mutants by their file and function.
type ByFunction<'m> = BTreeMap<(&'m str, &'m str), Vec<&'m Mutant>>;

/// `mutants` are those run, `listed` every one in their files.
pub fn report(
    mutants: &[Mutant],
    fates: &BTreeMap<usize, Fate>,
    listed: &[Mutant],
    skips: &[Skip],
    files: &str,
) -> Report {
    let mut counts: BTreeMap<Fate, usize> = BTreeMap::new();
    let (mut skipped, mut open) = (0, 0);
    let mut stale = vec![];
    // Must be answered or not, then unreached before lived, by function.
    let mut gaps: BTreeMap<(Ask, Fate), ByFunction> = BTreeMap::new();
    let mut timed_out = vec![];
    for mutant in mutants {
        let Some(&fate) = fates.get(&mutant.id) else {
            continue;
        };
        if skips.contains(&Skip::of(mutant)) {
            skipped += 1;
            // Unreached, its reason may still be true.
            let now = match fate {
                Fate::Caught => Some("caught now"),
                Fate::TimedOut => Some("past the time limit now"),
                Fate::Unviable => Some("doesn't compile now"),
                Fate::Wasm => Some("built for the wasm alone now"),
                Fate::Lived | Fate::Unreached => None,
            };
            stale.extend(now.map(|now| format!("{now}: {}", Skip::of(mutant).line())));
            continue;
        }
        *counts.entry(fate).or_default() += 1;
        if fate == Fate::TimedOut {
            timed_out.push(format!("{}  {}", mutant.place(), mutant.change));
        }
        if matches!(fate, Fate::Lived | Fate::Unreached) {
            // A file not said is answered until it is.
            let ask = ask(&mutant.file, files).unwrap_or(Ask::Answer);
            let of = gaps.entry((ask, fate)).or_default();
            of.entry((&mutant.file, &mutant.function))
                .or_default()
                .push(mutant);
        }
    }
    for skip in skips {
        let here = listed.iter().any(|mutant| mutant.file == skip.file);
        if here && !listed.iter().any(|mutant| Skip::of(mutant) == *skip) {
            stale.push(format!("matches nothing: {}", skip.line()));
        }
    }

    let count = |fate| counts.get(&fate).copied().unwrap_or(0);
    let mut text = format!(
        "{} mutants: {} caught, {} by the time limit alone, {} lived, {} that no test reaches, \
         {} that don't compile, {} in code built for the wasm alone (the browser checks hold it), \
         {skipped} skipped\n",
        mutants.len(),
        count(Fate::Caught),
        count(Fate::TimedOut),
        count(Fate::Lived),
        count(Fate::Unreached),
        count(Fate::Unviable),
        count(Fate::Wasm),
    );
    for ((ask, fate), functions) in &gaps {
        let what = match fate {
            Fate::Unreached => "no test reaches",
            _ => "changed with every test passing",
        };
        text.push_str(&format!(
            "\n{ask:?}, by function ({}): {what}\n",
            functions.len()
        ));
        for ((file, function), mutants) in functions {
            let line = mutants[0].lines.start();
            text.push_str(&format!(
                "  {file}:{line}  {function}  ({})\n",
                mutants.len()
            ));
            if *fate == Fate::Unreached {
                let mut lines: Vec<_> = mutants.iter().map(|of| *of.lines.start()).collect();
                lines.dedup();
                let lines: Vec<_> = lines.iter().map(usize::to_string).collect();
                text.push_str(&format!("      at {}\n", lines.join(", ")));
            }
            if *fate == Fate::Lived {
                for mutant in mutants {
                    let place = format!("{}:{}", mutant.lines.start(), mutant.column);
                    let change = mutant.change.split(" in ").next().unwrap_or_default();
                    text.push_str(&format!("      {place}  {change}  | {}\n", mutant.text));
                }
            }
        }
        if *ask == Ask::Answer {
            open += functions.len();
        }
    }
    if !timed_out.is_empty() {
        text.push_str("\nCaught by the time limit alone: read one that isn't a loop\n");
        for line in &timed_out {
            text.push_str(&format!("  {line}\n"));
        }
    }
    let unsaid: BTreeSet<&str> = (listed.iter())
        .map(|mutant| mutant.file.as_str())
        .filter(|file| ask(file, files).is_none())
        .collect();
    for file in &unsaid {
        text.push_str(&format!(
            "\nfiles.txt says neither `answer` nor `read` of {file}\n"
        ));
    }
    open += unsaid.len();
    if !stale.is_empty() {
        text.push_str(&format!(
            "\nskip.txt: {} lines that no longer hold\n",
            stale.len()
        ));
        for line in &stale {
            text.push_str(&format!("  {line}\n"));
        }
        open += stale.len();
    }
    Report { text, open }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mutant(id: usize, file: &str, function: &str, text: &str) -> Mutant {
        Mutant {
            id,
            package: "p".into(),
            file: file.into(),
            genre: "BinaryOperator".into(),
            function: function.into(),
            returns: String::new(),
            change: format!("replace < with <= in {function}"),
            replacement: "<=".into(),
            start: 0,
            end: 1,
            lines: id..=id,
            column: 1,
            text: text.into(),
        }
    }

    const FILES: &str = "# why\nanswer rows.rs\nanswer written/\nread panel.rs\nread view.rs\n";

    #[test]
    fn a_gap_fails_the_run_only_where_it_must_be_answered() {
        let mutants = [
            mutant(1, "rows.rs", "a", "a < b"),
            mutant(2, "rows.rs", "a", "c < d"),
            mutant(3, "panel.rs", "b", "e < f"),
            mutant(4, "written/keep.rs", "c", "g < h"),
        ];
        let fates = [Fate::Lived, Fate::Lived, Fate::Lived, Fate::Unreached];
        let fates = (1..).zip(fates).collect();
        let said = report(&mutants, &fates, &mutants, &[], FILES);
        assert_eq!(said.open, 2, "two functions, not three mutants");
        assert!(said.text.contains("Read, by function (1)"), "{}", said.text);
    }

    #[test]
    fn a_skip_holds_by_its_text_and_says_when_it_doesnt() {
        let moved = mutant(9, "rows.rs", "a", "a < b");
        let skip = skips("# why\nrows.rs ¦ replace < with <= in a ¦ a < b\n").unwrap();
        let run = |fate| {
            report(
                std::slice::from_ref(&moved),
                &[(9, fate)].into(),
                std::slice::from_ref(&moved),
                &skip,
                FILES,
            )
        };
        assert_eq!(run(Fate::Lived).open, 0);
        assert_eq!(run(Fate::Caught).open, 1, "its reason is no longer true");
        let changed = mutant(9, "rows.rs", "a", "a < c");
        let said = report(&[], &BTreeMap::new(), &[changed], &skip, FILES);
        assert!(said.text.contains("matches nothing"), "{}", said.text);
        let elsewhere = mutant(9, "view.rs", "a", "a < c");
        assert_eq!(
            report(&[], &BTreeMap::new(), &[elsewhere], &skip, FILES).open,
            0
        );
        assert!(skips("rows.rs ¦ only two").is_err());
    }

    #[test]
    fn a_file_said_neither_way_fails_the_run() {
        let new = [mutant(1, "new.rs", "a", "a < b")];
        let said = report(&new, &[(1, Fate::Caught)].into(), &new, &[], FILES);
        assert_eq!(said.open, 1);
        assert!(said.text.contains("of new.rs"), "{}", said.text);
        assert_eq!(ask("written/keep.rs", FILES), Some(Ask::Answer));
        assert_eq!(ask("panel.rs", FILES), Some(Ask::Read));
    }
}
