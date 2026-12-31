//! Mutation testing in one build. `cargo mutants` builds the crate again for
//! every mutant, which is nearly all of its time; here each of its mutants is
//! written into the source behind a switch, all of them are built once, and
//! each is run by the tests that reach it, its number in the environment.
//!
//! `cargo mutants --list` still says what the mutants are. What a switch
//! can't hold (a `const`, a `let` chain, a function returning `impl Trait`)
//! is written into the source by itself and built, as it would do.

pub mod build;
pub mod list;
pub mod report;
pub mod run;
pub mod switch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub use list::Mutant;

/// What became of a mutant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    /// A test failed.
    Caught,
    /// The tests ran past their time: a loop with no end, most often.
    TimedOut,
    /// Tests reach it, and all of them passed.
    Lived,
    /// No test reaches it.
    Unreached,
    /// It doesn't compile.
    Unviable,
    /// Its code is built for the wasm alone, so no native test can.
    Wasm,
}

/// Each mutant's fate, in a crate at `folder` (under `root`), whose files are
/// put back as they were.
pub fn try_all(
    root: &Path,
    package: &str,
    folder: &str,
    mutants: &[Mutant],
) -> Result<BTreeMap<usize, Fate>, String> {
    let mut sources = switch::Sources::read(root, folder, mutants)?;
    let built = build::switched(root, package, &mut sources);
    let restored = sources.restore(root);
    let built = built?;
    restored?;
    let mut fates = sources.fates.clone();
    for mutant in mutants {
        if !built.files.contains(&mutant.file) {
            fates.insert(mutant.id, Fate::Wasm);
        }
    }
    // Kept aside: a mutant built alone is written over it, and cargo empties
    // its folder.
    let program = root.join(format!("target/{package}-switched"));
    std::fs::copy(&built.program, &program).map_err(|error| error.to_string())?;
    let tests = run::Tests::measure(&program, &root.join(folder))?;
    let switched: Vec<usize> = (sources.live.iter().copied())
        .filter(|id| *id < switch::PROBES && !fates.contains_key(id))
        .collect();
    fates.extend(run::each(&program, &root.join(folder), &tests, &switched)?);
    let alone: Vec<&Mutant> = (mutants.iter())
        .filter(|mutant| !fates.contains_key(&mutant.id))
        .collect();
    let mut left = BTreeSet::new();
    for mutant in alone {
        match sources.probe_of(mutant).map(|probe| tests.reaching(probe)) {
            Some(reaching) if reaching.is_empty() => {
                fates.insert(mutant.id, Fate::Unreached);
            }
            reaching => {
                left.insert(mutant.id);
                let fate = build::alone(root, package, folder, mutant, &sources, &tests, reaching);
                fates.insert(mutant.id, fate?);
            }
        }
    }
    tests.hold_alone(&program, &root.join(folder))?;
    if !left.is_empty() {
        println!(
            "  {} that no switch can hold, each built by itself",
            left.len()
        );
    }
    Ok(fates)
}
