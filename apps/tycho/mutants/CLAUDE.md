# Tycho's mutation testing (`mutants/`)

`just tycho mutants` makes small changes to the crates' Rust, one at a time (a `<` made `<=`, a function's answer made empty), and runs the tests that reach each: one that no test notices is a gap in the tests. A crate of its own, `tycho-mutants`, in no app's build. Why it is built this way, and why these rules: `docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-31. Paths are relative to `apps/tycho/`.

## When, and what to do with it

- **At the end of each part that changed the crates' Rust,** after its code review and that review's fixes: `just tycho mutants` (what isn't committed yet), or `--since <the commit before the part>`. A part of about 750 mutants takes some 2 minutes, and 3 more the first time, when its copy builds every dependency. It isn't asked about first. Its counts go under the part in `PLAN.md`.
- **Whole files** (`--files crate/src/rows.rs crate/src/export`), or both crates (`--all`), only when the owner wants one (before a release, after a large refactor), since a diff can't show an older gap, a test taken away, or code moved unchanged to another file. No milestone's close needs it. The owner is asked first, told the time: 2,500 mutants took 7 minutes; `--all`, some 12,600, hasn't been run.
- **"No test reaches" comes first:** listed by function, with its lines, and no mutant of it is run. A case that reaches them, before looking at anything finer. A function some tests reach can be under both headings, for the lines they don't.
- **"Answer" fails the run:** a gap in a file `files.txt` says to answer, where a fault shows a wrong value or loses a visitor's work. Write **one case for the function,** not one a mutant, its expected answer written out by hand: a case that computes what it expects with the module's own functions holds nothing. A gap that no case can show is a line in `skip.txt` with its reason, checked against every caller first.
- **"Read" doesn't:** anywhere else, a gap gets a case if it breaks a rule a visitor would notice, and is left, with nothing written, if not. **Every file is said one way or the other in `files.txt`,** and one that isn't fails the run, so a new file is decided as it's written.
- **It finds gaps, not faults.** It asks whether the tests hold what the code does, never whether that is right: the code review and the model tests are what find that. No score is kept, and none is a goal.

`workbench.rs` and `workbench/` are left out, since the browser checks hold them, and so is code under `#[cfg(target_family = "wasm")]`: an item, or a statement. A `cfg` with a `not` or an `any` in it isn't read, and its mutants are said to be unreached.

## How it works

`cargo mutants --list` says what the mutants are (`list.rs`), those that touch a changed line are kept, and each is written into a copy of the workspace (`target/mutants/one-build`, kept for the next run; the checkout is never written to) behind `crate::__mutant::on(<its number>)` (`switch.rs`, `runtime.txt`). The copy is built, again without what each build's errors name (`build.rs`), and its tests run once with nothing on, noting which reach each switch. Then the program is run once a mutant with `MUTANT=<number>`, over those tests alone, the quick ones first (`run.rs`).

- **What a switch can't hold is built by itself,** as `cargo mutants` does: a `const`, a condition with `let` in it, a function that returns `impl Trait`, a value a switch's own block would let go of too soon. About one in 50, some 7 s each.
- **A mutant of `a && b && c` keeps its grouping:** `cargo mutants` changes the text, so its `a || b && c` means another thing. A few verdicts differ between the two for it.
- **"By the time limit alone"** is a mutant whose tests were still running at about 4 times their usual time, a loop with no end most often. It counts as caught, and each is named: read one that isn't a loop, since a busy laptop could do the same.
- **A "caught" is trusted because** every test that catches one is run by itself with no mutant on, and must pass; a program killed from outside ends the run, never a mutant. A switch asked from a thread that is no test's is run over every test.
- **`skip.txt` goes by the line's text,** so a line that only moves keeps its skip; the run fails on one that no longer matches, or whose mutant is caught, runs past its time, or doesn't compile now. A change to the tests alone lists no mutants, so such a line is found when its file is next in a run.
- **Memory:** a normal test build (about 2 GB, 2 jobs), then two test programs at once, each ending itself past 1 GiB (`xlsx/src/memory_cap.rs`), since a mutant can fill a list for ever. macOS's memory level is read each second, and at critical (4) what is running is ended and the run with it, with no report: run it again. Nothing needs closing first. On another system the level isn't read.
- **One run at a time:** a second is refused, since both would write to the one copy.
- **After a change to it, or a new nightly** (it reads rustc's errors), `just tycho mutants-check`: a small crate built whole, each kind of mutant and its fate written by hand (`tests/one_build.rs`), about 10 s.
