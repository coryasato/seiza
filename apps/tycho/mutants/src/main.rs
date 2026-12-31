//! `just tycho mutants`: the mutants of what changed since a commit (the last
//! one, unless `--since` names another), of the files named by `--files`, or
//! of everything (`--all`). `apps/tycho/mutants/CLAUDE.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use tycho_mutants::{list, report, run, try_all};

const CRATES: [(&str, &str); 2] = [
    ("tycho", "apps/tycho/crate"),
    ("tycho-xlsx", "apps/tycho/xlsx"),
];

/// Not mutated: `cargo test` doesn't run the workbench, the browser checks do.
const WORKBENCH: &str = "apps/tycho/crate/src/workbench";

/// What the copy holds: every member of the workspace, and what they read.
const COPIED: [&str; 9] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "shared",
    "shared-web/fonts",
    "components",
    "engines",
    "apps/tycho",
    "apps/kirkwood/crate",
];
const COPIED_TOO: &str = "apps/observatory/contenders/tall-table/gpui/crate";

const USAGE: &str = "just tycho mutants [--since <commit> | --files <file or folder> … | --all]";

enum Which {
    Since(String),
    Files(Vec<String>),
    All,
}

fn which(args: &[String]) -> Result<Which, String> {
    match args {
        [] => Ok(Which::Since("HEAD".to_owned())),
        [all] if all == "--all" => Ok(Which::All),
        [since, commit] if since == "--since" && !commit.starts_with('-') => {
            Ok(Which::Since(commit.clone()))
        }
        [files, named @ ..] if files == "--files" && !named.is_empty() => {
            Ok(Which::Files(named.to_vec()))
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match mutants(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

/// Whether nothing is left to answer.
fn mutants(args: &[String]) -> Result<bool, String> {
    let which = which(args)?;
    let begun = Instant::now();
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = own.ancestors().nth(3).ok_or("no workspace")?;
    let read = |name: &str| {
        std::fs::read_to_string(own.join(name)).map_err(|error| format!("{name}: {error}"))
    };
    let (skips, asks) = (report::skips(&read("skip.txt")?)?, read("files.txt")?);

    let folders: Vec<String> = CRATES
        .iter()
        .map(|(_, crate_)| format!("{crate_}/src"))
        .collect();
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    let sources: Vec<String> = (tracked(root, &folders)?.into_iter())
        .filter(|file| file.ends_with(".rs") && !file.starts_with(WORKBENCH))
        .collect();
    let changed = match &which {
        Which::Since(commit) => Some(list::changed(root, commit, &folders)?),
        _ => None,
    };
    let files: Vec<String> = match &which {
        Which::All => sources,
        Which::Since(_) => (sources.into_iter())
            .filter(|file| {
                changed
                    .as_ref()
                    .is_some_and(|changed| changed.contains_key(file))
            })
            .collect(),
        Which::Files(named) => {
            let named: Vec<String> = named.iter().map(|name| from_root(name)).collect();
            let of = |file: &String, name: &String| {
                file == name || file.starts_with(&format!("{}/", name.trim_end_matches('/')))
            };
            if let Some(none) = named
                .iter()
                .find(|name| !sources.iter().any(|file| of(file, name)))
            {
                return Err(format!("no source of Tycho's crates: {none}"));
            }
            (sources.into_iter())
                .filter(|file| named.iter().any(|name| of(file, name)))
                .collect()
        }
    };
    if files.is_empty() {
        println!("No Rust outside workbench/ changed: no mutants to run.");
        return Ok(true);
    }
    let packages = CRATES.map(|(package, _)| package);
    let listed = list::all(root, &packages, &files)?;
    let mutants: Vec<_> = (listed.iter())
        .filter(|mutant| {
            changed
                .as_ref()
                .is_none_or(|changed| list::touched(mutant, changed))
        })
        .cloned()
        .collect();
    println!("{} mutants in {} files", mutants.len(), files.len());

    let copy = root.join("target/mutants/one-build");
    // One run at a time: two would write over each other's copy.
    let lock = root.join("target/mutants/one-build.lock");
    std::fs::create_dir_all(&copy).map_err(|error| error.to_string())?;
    let lock = std::fs::File::create(&lock).map_err(|error| error.to_string())?;
    if lock.try_lock().is_err() {
        return Err("another `just tycho mutants` is running".to_owned());
    }
    run::watch_memory();
    copied(root, &copy)?;
    let mut fates = std::collections::BTreeMap::new();
    for (package, folder) in CRATES {
        let these: Vec<_> = mutants
            .iter()
            .filter(|of| of.package == package)
            .cloned()
            .collect();
        if !these.is_empty() {
            println!("{package}: {} to build in and run", these.len());
            fates.extend(try_all(&copy, package, folder, &these)?);
        }
    }
    let said = report::report(&mutants, &fates, &listed, &skips, &asks);
    println!("\n{}\n{} s", said.text, begun.elapsed().as_secs());
    Ok(said.open == 0)
}

/// A name as typed, from the workspace's root: `crate/src/rows.rs` is Tycho's.
fn from_root(name: &str) -> String {
    if name.starts_with("apps/") {
        name.to_owned()
    } else {
        format!("apps/tycho/{name}")
    }
}

/// The files git knows, and the new ones it doesn't yet.
fn tracked(root: &Path, folders: &[&str]) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(folders)
        .output()
        .map_err(|error| error.to_string())?;
    let files = String::from_utf8_lossy(&output.stdout).into_owned();
    let files: BTreeSet<&str> = files.split('\0').filter(|file| !file.is_empty()).collect();
    // One deleted and not yet committed is still listed.
    Ok(files
        .into_iter()
        .filter(|file| root.join(file).is_file())
        .map(str::to_owned)
        .collect())
}

/// The workspace copied, its own `target/` with it, so the checkout is never
/// written to. Only what changed is written, or cargo builds it all again.
fn copied(root: &Path, copy: &Path) -> Result<(), String> {
    let failed = |path: &Path| {
        let path = path.display().to_string();
        move |error: std::io::Error| format!("{path}: {error}")
    };
    let folders: Vec<&str> = COPIED.into_iter().chain([COPIED_TOO]).collect();
    let files = tracked(root, &folders)?;
    for file in &files {
        let (from, to) = (root.join(file), copy.join(file));
        let bytes = std::fs::read(&from).map_err(failed(&from))?;
        if std::fs::read(&to).is_ok_and(|there| there == bytes) {
            continue;
        }
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(failed(folder))?;
        }
        std::fs::write(&to, bytes).map_err(failed(&to))?;
    }
    // What the checkout no longer has.
    let files: BTreeSet<PathBuf> = files.iter().map(|file| copy.join(file)).collect();
    let mut folders = vec![copy.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)
            .map_err(failed(&folder))?
            .flatten()
        {
            let path = entry.path();
            if path == copy.join("target") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if !files.contains(&path) {
                std::fs::remove_file(&path).map_err(failed(&path))?;
            }
        }
    }
    Ok(())
}
