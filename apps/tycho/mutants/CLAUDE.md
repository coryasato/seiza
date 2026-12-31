# Tycho's mutation testing (`mutants/`)

`just tycho mutants` makes small changes ("mutants") to the crates' Rust, one at a time (a `<` made `<=`, a function's return value made empty), and runs the tests that reach each one. A mutant that no test notices is a gap in the tests. The tool is a crate of its own, `tycho-mutants`, in no app's build. Why it is built this way, and why these rules: `docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-31. Paths are relative to `apps/tycho/`.

## When to run it, and what to do with the result

- **At the end of each part that changed the crates' Rust,** after its code review and that review's fixes: `just tycho mutants` for what isn't committed yet, or `--since <the commit before the part>`. About 750 mutants take 2 to 3 minutes, and 3 more the first time, when the copy builds every dependency. Run it without asking the owner. Its counts go under the part in `PLAN.md`.
- **Over whole files** (`--files crate/src/rows.rs crate/src/export`) or both crates (`--all`), only when the owner wants it, before a release or after a large refactor. A diff can't show an older gap, a test that was removed, or code moved unchanged to another file. No milestone needs it to close. Ask the owner first, and give the time: 2,500 mutants took 7 minutes; `--all`, about 12,600, hasn't been run.
- **Start with "no test reaches".** The report lists that code by function, with its lines, and runs none of its mutants. Write a case that reaches it before looking at anything finer. A function that tests reach only in part can appear under both headings.
- **A gap under "Answer" fails the run.** `files.txt` marks a file `answer` where a fault would show a wrong value or lose a visitor's work. Write **one case for the function,** not one for each mutant, with its expected answer written out by hand: a case that computes its expected answer with the module's own functions proves nothing. If no case can show the gap, check that against every caller, then add a line to `skip.txt` with the reason.
- **A gap under "Read" doesn't fail the run.** Write a case if it breaks a rule a visitor would notice; otherwise leave it, and record nothing.
- **Every file must be marked `answer` or `read` in `files.txt`.** One that isn't fails the run, so a new file is decided when it's written.
- **It finds gaps, not faults.** It shows whether the tests hold what the code does, never whether that is right; the code review and the model tests look for that. No score is kept, and none is a goal.

Two kinds of code are left out, since the browser checks hold them: `workbench.rs` with `workbench/`, and an item or a statement under `#[cfg(target_family = "wasm")]`. A `cfg` with `not` or `any` in it isn't recognized as wasm-only, so its code is treated like any other: `not(target_family = "wasm")` is native code and is tested as usual, while wasm-only code behind such a `cfg` would be reported as unreached.

## How it works

1. `cargo mutants --list` says what the mutants are, and those that touch a changed line are kept (`list.rs`).
2. Each is written into a copy of the workspace (`target/mutants/one-build`, kept for the next run) behind a switch, `crate::__mutant::on(<its number>)` (`switch.rs`, `runtime.txt`). The checkout is never written to.
3. The copy is built. If mutants cause errors, they are taken out and it is built again (`build.rs`).
4. The tests run once with no mutant on, recording which tests reach each switch.
5. The program runs once for each mutant, with `MUTANT=<number>`, over only the tests that reach it, the quick ones first (`run.rs`).

What to know when reading a result or changing the tool:

- **Some mutants can't go behind a switch,** and each is built by itself, as `cargo mutants` does: one in a `const`, in a condition with `let` in it, or in a function that returns `impl Trait`, and one whose switch would drop a borrowed value too soon. About one in 50, some 7 s each.
- **A few verdicts differ from `cargo mutants`',** because a switch keeps the expression's grouping. Changing the first operator of `a && b && c` gives `(a || b) && c` here; `cargo mutants` edits the text, which gives `a || (b && c)`.
- **"By the time limit alone"** means the tests were still running at about 4 times their usual time, most often because the mutant made a loop endless. It counts as caught, and each one is named. Read any that isn't a loop, since a busy laptop could cause the same.
- **What makes a "caught" trustworthy:** each test that caught a mutant is run again by itself with no mutant on, and must pass. If a test program is killed from outside, the run stops instead of counting a catch. A switch reached from a thread that belongs to no test is run over every test.
- **`skip.txt` matches a line by its text,** so a skip survives its line moving. The run fails on a skip that matches nothing, or whose mutant is now caught, times out, or doesn't compile. It checks only the files in that run, so a skip made stale by a change to the tests alone is found the next time its file is in one.
- **Memory:** the build is a normal test build (about 2 GB, 2 jobs). Then two test programs run at once, each ending itself past 1 GiB (`xlsx/src/memory_cap.rs`), since a mutant can fill a list without end. The tool reads macOS's memory level each second. At critical (4) it stops everything and prints no report: close something, and run it again. Below that, nothing needs closing. On another system the level isn't read.
- **One run at a time:** a second is refused, since both would write to the same copy.
- **After a change to the tool, or a new nightly** (it reads rustc's errors), run `just tycho mutants-check`, about 10 s: it runs the tool over a small crate whose mutants' fates are written by hand (`tests/one_build.rs`).
