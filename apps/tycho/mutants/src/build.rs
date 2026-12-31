//! The builds: the one with every switch, made again without what its errors
//! name, and one for each mutant no switch can hold.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::run::{Ended, Tests, finish};
use crate::switch::{Around, Mark, PROBES, Sources};
use crate::{Fate, Mutant};

/// More goes than any change has needed: a mutant whose type is wrong is
/// found in the first, one that breaks a borrow only once the types pass.
const MOST_BUILDS: usize = 40;

/// The first build of all takes some 3 minutes.
const LONGEST_BUILD: Duration = Duration::from_secs(1800);

/// Errors that may be the switch's and not the mutant's: it stands where only
/// a `const fn` may be asked (E0015), or in a block of its own, where a value
/// that lives to the statement's end written in place is gone sooner.
const PERHAPS_THE_SWITCH: [&str; 8] = [
    "E0015", "E0382", "E0499", "E0502", "E0505", "E0515", "E0597", "E0716",
];

pub struct Built {
    pub program: PathBuf,
    /// The crate's files that are in it.
    pub files: BTreeSet<String>,
}

/// The crate's tests built: the program, or the errors' messages.
fn cargo(root: &Path, package: &str) -> Result<Result<Built, Vec<Value>>, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_BUILD_JOBS", "2")
        .env("CARGO_TARGET_DIR", root.join("target"))
        .args(["test", "--no-run", "--lib", "--offline", "-p", package])
        .arg("--message-format=json");
    let said = finish(&mut command, LONGEST_BUILD)?;
    let (mut program, mut errors) = (None, vec![]);
    for line in said.out.lines() {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if message["reason"] == "compiler-artifact" {
            program = message["executable"]
                .as_str()
                .map(PathBuf::from)
                .or(program);
        } else if message["message"]["level"] == "error" {
            errors.push(message["message"].clone());
        }
    }
    match program {
        Some(program) if said.ended == Ended::Passed => {
            let files = files_in(root, &program)?;
            Ok(Ok(Built { program, files }))
        }
        _ if errors.is_empty() => Err(format!("the build failed:\n{}", said.errors)),
        _ => Ok(Err(errors)),
    }
}

/// The sources a program was built of, by the list rustc leaves beside it.
fn files_in(root: &Path, program: &Path) -> Result<BTreeSet<String>, String> {
    let list = program.with_extension("d");
    let text =
        std::fs::read_to_string(&list).map_err(|error| format!("{}: {error}", list.display()))?;
    let root = root.to_string_lossy();
    let files = text
        .split_whitespace()
        .map(|file| file.trim_end_matches(':'));
    Ok(files
        .map(|file| {
            file.strip_prefix(&*root)
                .unwrap_or(file)
                .trim_start_matches('/')
        })
        .filter(|file| file.ends_with(".rs"))
        .map(str::to_owned)
        .collect())
}

/// Every mutant in one program, but for those that don't compile.
pub fn switched(root: &Path, package: &str, sources: &mut Sources) -> Result<Built, String> {
    for _ in 0..MOST_BUILDS {
        let marks = sources.write(root)?;
        let errors = match cargo(root, package)? {
            Ok(built) => return Ok(built),
            Err(errors) => errors,
        };
        let mut dropped = BTreeSet::new();
        for error in &errors {
            let Some(mark) = blamed(error, &marks) else {
                continue;
            };
            let ids = match mark.around {
                // Without its last arm it covers its values again, most often.
                Around::Match => &mark.ids[mark.ids.len() - 1..],
                _ => &mark.ids[..],
            };
            dropped.extend(ids.iter().copied());
            // One that fails in its own text would fail by itself too, and
            // so would a match missing an arm. A switch that fails says
            // nothing of the mutants in it: each is built alone.
            let code = error["code"]["code"].as_str().unwrap_or_default();
            if mark.around != Around::Switch && !PERHAPS_THE_SWITCH.contains(&code) {
                let unviable = ids.iter().filter(|id| **id < PROBES);
                sources
                    .fates
                    .extend(unviable.map(|id| (*id, Fate::Unviable)));
            }
        }
        if dropped.is_empty() {
            let said: Vec<_> = errors
                .iter()
                .filter_map(|e| e["rendered"].as_str())
                .collect();
            return Err(format!(
                "no mutant is behind these errors:\n{}",
                said.join("\n")
            ));
        }
        sources.live.retain(|id| !dropped.contains(id));
    }
    Err(format!("still errors after {MOST_BUILDS} builds"))
}

/// The mark an error is about: the smallest around where it points, or
/// around what it only mentions.
fn blamed<'m>(error: &Value, marks: &'m HashMap<String, Vec<Mark>>) -> Option<&'m Mark> {
    let spans = error["spans"].as_array()?;
    // E0004: a match that doesn't cover its values.
    let uncovered = error["code"]["code"] == "E0004";
    [true, false].into_iter().find_map(|primary| {
        (spans.iter())
            .filter(|span| span["is_primary"] == primary)
            .filter_map(|span| {
                let mut span = span;
                while span["expansion"]["span"].is_object() {
                    span = &span["expansion"]["span"];
                }
                let at = |side: &str| span[side].as_u64().map(|at| at as usize);
                let (start, end) = (at("byte_start")?, at("byte_end")?);
                (marks.get(span["file_name"].as_str()?)?.iter())
                    .filter(|mark| (mark.around == Around::Match) == uncovered)
                    .filter(|mark| mark.range.start <= start && end <= mark.range.end)
                    .min_by_key(|mark| (mark.around, mark.range.len()))
            })
            .min_by_key(|mark| (mark.around, mark.range.len()))
    })
}

/// One mutant written in by itself, built, and run by the tests that reach
/// its function: all of them, where that isn't known.
pub fn alone(
    root: &Path,
    package: &str,
    folder: &str,
    mutant: &Mutant,
    sources: &Sources,
    tests: &Tests,
    reaching: Option<Vec<String>>,
) -> Result<Fate, String> {
    let path = root.join(&mutant.file);
    let written = std::fs::write(&path, sources.with_alone(mutant)).map_err(|e| e.to_string());
    let built = written.and_then(|()| cargo(root, package));
    let restored = sources.restore(root);
    let built = built?;
    restored?;
    match built {
        Ok(built) => {
            let reaching = reaching.unwrap_or_else(|| tests.all());
            tests.run(&built.program, &root.join(folder), None, &reaching)
        }
        Err(_) => Ok(Fate::Unviable),
    }
}
