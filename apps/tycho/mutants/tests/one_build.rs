//! A crate small enough to know every mutant's fate, tried whole.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tycho_mutants::{Fate, list, try_all};

const LIB: &str = r#"
pub mod sum;

#[cfg(target_family = "wasm")]
mod web {
    pub fn only() -> bool {
        true
    }
}

pub const LIMIT: u32 = 1 << 4;

/// Held at its edge.
pub fn within(a: u32) -> bool {
    a < LIMIT
}

/// Not held at its edge.
pub fn loose(a: u32) -> bool {
    a < 10
}

pub fn unasked(a: u32) -> bool {
    !(a == 1)
}

pub fn chained(a: Option<u32>) -> bool {
    if let Some(a) = a && a > 2 { true } else { false }
}

pub fn listed() -> impl Iterator<Item = u32> {
    vec![1, 2].into_iter()
}

pub const fn fixed(a: u32) -> u32 {
    a + 2
}

pub fn named(a: &str) -> u32 {
    match a {
        "one" => 1,
        "two" => 2,
        _ => a.len() as u32,
    }
}

pub fn ends(mut a: u32) -> u32 {
    while a > 0 {
        a -= 1;
    }
    a
}

#[derive(Default, PartialEq, Debug)]
pub struct Pair {
    pub a: u32,
    pub b: u32,
}

pub fn paired() -> Pair {
    Pair {
        a: 7,
        ..Pair::default()
    }
}

/// Its `_` has a guard, so without `other` the match isn't whole.
pub fn guarded(a: u32) -> u32 {
    match a {
        0 if a < 1 => 10,
        _ if a > 5 => 20,
        other => other,
    }
}

pub fn negative(a: i32) -> i32 {
    -a
}

pub fn threaded(a: u32) -> bool {
    a > 1
}

/// Under a `cfg` of its own, in a function that isn't.
pub fn measured(a: u32) -> u32 {
    #[cfg(target_family = "wasm")]
    if a > 100 {
        return 0;
    }
    a
}

pub fn joined(a: &str, b: &str) -> String {
    a.to_owned() + b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_holds() {
        assert!(within(15) && !within(16));
        assert!(loose(3) && !loose(30));
        assert!(chained(Some(3)) && !chained(Some(2)) && !chained(Some(1)) && !chained(None));
        assert_eq!(listed().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(fixed(3), 5);
        assert_eq!(named("one") + named("two") + named("three"), 8);
        assert_eq!(ends(3), 0);
        assert_eq!(joined("a", "b"), "ab");
        assert_eq!(paired(), Pair { a: 7, b: 0 });
        assert_eq!((guarded(0), guarded(9), guarded(3)), (10, 20, 3));
        assert_eq!(negative(4), -4);
        assert!(std::thread::spawn(|| threaded(2)).join().unwrap());
        assert_eq!(measured(3), 3);
        assert_eq!(sum::sum(&[1, 2, 3]), 6);
    }
}
"#;

const SUM: &str = "pub fn sum(of: &[u32]) -> u32 {\n    let mut all = 0;\n    for one in of {\n        \
                   all += one;\n    }\n    all\n}\n";

/// A workspace of one crate, `small`, under this name.
fn small(name: &str, lib: &str, sum: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    for (file, text) in [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"small\"]\nresolver = \"3\"\n",
        ),
        (
            "small/Cargo.toml",
            "[package]\nname = \"small\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        ),
        ("small/src/lib.rs", lib),
        ("small/src/sum.rs", sum),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

#[test]
fn every_kind_of_mutant_meets_its_fate() {
    let root = small("one-build", LIB, SUM);
    let mutants = list::all(&root, &["small"], &["small/src/*.rs".to_owned()]).unwrap();
    let fates = try_all(&root, "small", "small", &mutants).unwrap();
    let mut said: BTreeMap<&str, Fate> = BTreeMap::new();
    for mutant in &mutants {
        assert!(fates.contains_key(&mutant.id), "no fate: {}", mutant.change);
        said.insert(&mutant.change, fates[&mutant.id]);
    }
    for (change, fate) in [
        ("replace < with == in within", Fate::Caught),
        ("replace < with <= in within", Fate::Caught),
        ("replace < with <= in loose", Fate::Lived),
        ("replace < with > in loose", Fate::Caught),
        ("delete ! in unasked", Fate::Unreached),
        ("replace unasked -> bool with true", Fate::Unreached),
        ("replace > with >= in chained", Fate::Caught),
        (
            "replace listed -> impl Iterator<Item = u32> with ::std::iter::empty()",
            Fate::Caught,
        ),
        ("replace fixed -> u32 with 1", Fate::Caught),
        ("replace + with * in fixed", Fate::Caught),
        ("delete match arm \"two\" in named", Fate::Caught),
        ("replace -= with /= in ends", Fate::TimedOut),
        ("replace + with - in joined", Fate::Unviable),
        ("replace web::only -> bool with false", Fate::Wasm),
        ("replace += with *= in sum", Fate::Caught),
        (
            "delete field a from struct Pair expression in paired",
            Fate::Caught,
        ),
        (
            "replace match guard a > 5 with true in guarded",
            Fate::Caught,
        ),
        (
            "replace match guard a > 5 with false in guarded",
            Fate::Caught,
        ),
        (
            "replace match guard a < 1 with true in guarded",
            Fate::Lived,
        ),
        ("replace > with >= in guarded", Fate::Lived),
        ("delete - in negative", Fate::Caught),
        ("replace > with < in threaded", Fate::Caught),
        ("replace > with >= in threaded", Fate::Lived),
        ("replace > with == in measured", Fate::Wasm),
    ] {
        assert_eq!(said.get(change), Some(&fate), "{change}, of {said:#?}");
    }
    // The files are as they were.
    assert_eq!(
        std::fs::read_to_string(root.join("small/src/lib.rs")).unwrap(),
        LIB
    );
}

#[test]
fn a_test_that_needs_the_others_is_refused() {
    let root = small(
        "beside",
        "pub fn two() -> u32 {\n    2\n}\n\n#[cfg(test)]\nmod tests {\n    use std::sync::atomic::{AtomicBool, Ordering};\n\n    static FIRST: AtomicBool = AtomicBool::new(false);\n\n    #[test]\n    fn a_first() {\n        FIRST.store(true, Ordering::SeqCst);\n    }\n\n    #[test]\n    fn b_after() {\n        std::thread::sleep(std::time::Duration::from_millis(50));\n        assert!(FIRST.load(Ordering::SeqCst));\n        assert_eq!(super::two(), 2);\n    }\n}\n",
        "",
    );
    let mutants = list::all(&root, &["small"], &["small/src/*.rs".to_owned()]).unwrap();
    let said = try_all(&root, "small", "small", &mutants).unwrap_err();
    assert!(said.contains("tests::b_after fails by itself"), "{said}");
}
