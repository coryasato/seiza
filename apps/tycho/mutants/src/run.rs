//! The tests: which reach each mutant, and what they say with it on.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::Fate;

/// Test programs at once: each may hold up to 1 GiB before it ends itself
/// (`apps/tycho/xlsx/src/memory_cap.rs`).
const AT_ONCE: usize = 2;
const THREADS: usize = 4;

/// The tests run in this order, by the seconds each takes: a slow one only
/// for a mutant the quicker ones let live.
const TIERS: [std::ops::Range<f64>; 3] = [0.0..0.1, 0.1..1.0, 1.0..f64::INFINITY];

/// Set once macOS says memory is critically short (4; 2 is its warning), and
/// never taken back: what runs is ended, and the run with it. Read once a
/// second for as long as the program runs; on another system, never set.
static SHORT: AtomicBool = AtomicBool::new(false);
pub const STOPPED: &str = "Stopped: macOS says memory is critically short. Nothing is lost but \
                           the run: close something, and run it again.";

pub fn watch_memory() {
    std::thread::spawn(|| {
        loop {
            let level = Command::new("sysctl")
                .args(["-n", "kern.memorystatus_vm_pressure_level"])
                .output();
            if level.is_ok_and(|level| level.stdout.trim_ascii() == b"4") {
                SHORT.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

pub struct Tests {
    /// Each test's seconds, all of them run together.
    seconds: BTreeMap<String, f64>,
    /// The tests that reach a switch, by its number.
    reach: HashMap<usize, BTreeSet<String>>,
    /// Those reached from a thread that is no test's: any test may.
    unknown: BTreeSet<usize>,
    /// The tests that caught a mutant (`Tests::hold_alone`).
    failed: Mutex<BTreeSet<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Passed,
    Failed,
    TimedOut,
}

/// What a program said, and how it ended.
pub struct Said {
    pub ended: Ended,
    pub out: String,
    pub errors: String,
}

/// Runs a program to its end; ended past `limit`, or when memory is short.
pub fn finish(command: &mut Command, limit: Duration) -> Result<Said, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let out = read(child.stdout.take());
    let errors = read(child.stderr.take());
    let from = Instant::now();
    let ended = loop {
        if SHORT.load(Ordering::Relaxed) {
            end(&mut child);
            return Err(STOPPED.to_owned());
        }
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) if status.success() => break Ended::Passed,
            // No mutant sends itself a kill: the system did, or somebody.
            Some(status) if status.signal() == Some(9) => {
                return Err(
                    "Stopped: a program was killed from outside, so its tests say \
                            nothing. Run it again."
                        .to_owned(),
                );
            }
            Some(_) => break Ended::Failed,
            None if from.elapsed() > limit => {
                end(&mut child);
                break Ended::TimedOut;
            }
            None => std::thread::sleep(Duration::from_millis(4)),
        }
    };
    let said = |reader: JoinHandle<String>| reader.join().map_err(|_| "its output wasn't read");
    Ok(Said {
        ended,
        out: said(out)?,
        errors: said(errors)?,
    })
}

fn read(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut said = vec![];
        let _ = pipe.map(|mut pipe| pipe.read_to_end(&mut said));
        String::from_utf8_lossy(&said).into_owned()
    })
}

/// Ends a program and what it started: cargo's compilers outlive it.
fn end(child: &mut Child) {
    let _ = Command::new("pkill")
        .args(["-P", &child.id().to_string()])
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

fn program(program: &Path, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(folder)
        .env("CARGO_MANIFEST_DIR", folder)
        .env_remove("MUTANT")
        .args(["-Z", "unstable-options"]);
    command
}

impl Tests {
    /// Every test run with no mutant on, which all must pass.
    pub fn measure(built: &Path, folder: &Path) -> Result<Self, String> {
        let reached = built.with_extension("reached");
        let _ = std::fs::remove_file(&reached);
        let mut command = program(built, folder);
        command
            .env("MUTANTS_REACHED", &reached)
            .arg("--report-time");
        let Said { ended, out, .. } = finish(&mut command, Duration::from_secs(600))?;
        if ended != Ended::Passed {
            return Err(format!("the tests don't pass with no mutant on:\n{out}"));
        }
        let mut tests = Self {
            seconds: out.lines().filter_map(timed).collect(),
            reach: HashMap::new(),
            unknown: BTreeSet::new(),
            failed: Mutex::default(),
        };
        for line in std::fs::read_to_string(&reached)
            .unwrap_or_default()
            .lines()
        {
            let Some((id, name)) = line.split_once(' ') else {
                continue;
            };
            let Ok(id) = id.parse() else { continue };
            if tests.seconds.contains_key(name) {
                tests.reach.entry(id).or_default().insert(name.to_owned());
            } else {
                tests.unknown.insert(id);
            }
        }
        Ok(tests)
    }

    pub fn all(&self) -> Vec<String> {
        self.seconds.keys().cloned().collect()
    }

    pub fn reaching(&self, id: usize) -> Vec<String> {
        if self.unknown.contains(&id) {
            return self.all();
        }
        self.reach.get(&id).into_iter().flatten().cloned().collect()
    }

    /// The program run over these tests, the quick ones first, with the
    /// mutant on, or with the one already in its source.
    pub fn run(
        &self,
        built: &Path,
        folder: &Path,
        on: Option<usize>,
        tests: &[String],
    ) -> Result<Fate, String> {
        for tier in TIERS {
            let these: Vec<_> = (tests.iter())
                .filter(|test| tier.contains(&self.seconds[*test]))
                .collect();
            if these.is_empty() {
                continue;
            }
            let seconds = these.iter().map(|test| self.seconds[*test]);
            let longest = seconds.clone().fold(0.0, f64::max);
            let limit = 5.0 + 4.0 * longest.max(seconds.sum::<f64>() / THREADS as f64);
            let mut command = program(built, folder);
            if let Some(id) = on {
                command.env("MUTANT", id.to_string());
            }
            command
                .args([
                    "--exact",
                    "--fail-fast",
                    "--test-threads",
                    &THREADS.to_string(),
                ])
                .args(these);
            let said = finish(&mut command, Duration::from_secs_f64(limit))?;
            match said.ended {
                Ended::Passed => {}
                Ended::Failed => {
                    let failed = said.out.lines().filter_map(failed);
                    self.failed
                        .lock()
                        .map_err(|error| error.to_string())?
                        .extend(failed);
                    return Ok(Fate::Caught);
                }
                Ended::TimedOut => return Ok(Fate::TimedOut),
            }
        }
        Ok(if tests.is_empty() {
            Fate::Unreached
        } else {
            Fate::Lived
        })
    }
}

impl Tests {
    /// Each test that caught a mutant, run by itself with none on: one that
    /// passes only beside others would catch whatever reaches it.
    pub fn hold_alone(&self, built: &Path, folder: &Path) -> Result<(), String> {
        let failed = self.failed.lock().map_err(|error| error.to_string())?;
        for test in &*failed {
            let mut command = program(built, folder);
            command.args(["--exact", test]);
            let limit = 5.0 + 4.0 * self.seconds.get(test).copied().unwrap_or(0.0);
            if finish(&mut command, Duration::from_secs_f64(limit))?.ended != Ended::Passed {
                return Err(format!(
                    "{test} fails by itself with no mutant on, so what it caught says nothing: \
                     make it stand alone, and run this again."
                ));
            }
        }
        Ok(())
    }
}

/// A failed test's name, from its line.
fn failed(line: &str) -> Option<String> {
    let name = line.strip_prefix("test ")?.strip_suffix(" ... FAILED")?;
    Some(
        name.split_once(" - ")
            .map_or(name, |(name, _)| name)
            .to_owned(),
    )
}

/// A test's name and seconds, from its line.
fn timed(line: &str) -> Option<(String, f64)> {
    let (name, rest) = line.strip_prefix("test ")?.split_once(" ... ")?;
    let seconds = rest.split_once('<')?.1.strip_suffix("s>")?.parse().ok()?;
    let name = name.split_once(" - ").map_or(name, |(name, _)| name);
    Some((name.to_owned(), seconds))
}

/// Each mutant's fate, two at a time.
pub fn each(
    built: &Path,
    folder: &Path,
    tests: &Tests,
    mutants: &[usize],
) -> Result<BTreeMap<usize, Fate>, String> {
    let next = AtomicUsize::new(0);
    let fates = Mutex::new(Ok(BTreeMap::new()));
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&id) = mutants.get(index) else {
                        return;
                    };
                    let fate = tests.run(built, folder, Some(id), &tests.reaching(id));
                    let Ok(mut fates) = fates.lock() else { return };
                    match (&mut *fates, fate) {
                        (Ok(fates), Ok(fate)) => {
                            fates.insert(id, fate);
                        }
                        (Ok(_), Err(error)) => *fates = Err(error),
                        (Err(_), _) => return,
                    }
                }
            });
        }
    });
    fates.into_inner().map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tests_line_is_its_name_and_its_seconds() {
        let ok = |name: &str, seconds| Some((name.to_owned(), seconds));
        assert_eq!(timed("test a::b ... ok <0.012s>"), ok("a::b", 0.012));
        assert_eq!(timed("test a - should panic ... ok <1.5s>"), ok("a", 1.5));
        assert_eq!(timed("test a ... ignored, by hand"), None);
        assert_eq!(timed("running 3 tests"), None);
        assert_eq!(failed("test a::b ... FAILED"), Some("a::b".to_owned()));
        assert_eq!(failed("test a::b ... ok"), None);
    }

    /// One test, since the memory's word is the whole program's.
    #[test]
    fn a_program_ended_from_outside_says_nothing_of_a_mutant() {
        let shell = |does: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", does]);
            finish(&mut command, Duration::from_secs(20)).map(|said| said.ended)
        };
        assert_eq!(shell("exit 0"), Ok(Ended::Passed));
        assert_eq!(shell("exit 101"), Ok(Ended::Failed));
        // An endless recursion ends itself so: a mutant's own doing.
        assert_eq!(shell("kill -ABRT $$"), Ok(Ended::Failed));
        assert!(shell("kill -KILL $$").is_err());
        let from = Instant::now();
        let stops = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            SHORT.store(true, Ordering::Relaxed);
        });
        assert_eq!(shell("sleep 15"), Err(STOPPED.to_owned()));
        assert!(from.elapsed() < Duration::from_secs(5), "ended as it ran");
        stops.join().unwrap();
    }
}
