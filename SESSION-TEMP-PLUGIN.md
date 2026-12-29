# A session temp folder for every project

Built and tried, not installed ("Where it stands"). It takes what this repo does with throwaway files and makes it work in any project Claude Code runs in, as a plugin. Written 2026-12-27 against Claude Code 2.1.358, for a fresh session to start from.

## Where it stands (2026-12-28)

The plugin is version 0.1.0 in `~/Code/session-temp`, a repo of its own with nothing committed or pushed. Its README says what it does and its limits. All 39 tests pass, a code review's six findings are fixed, and it worked in real sessions loaded with `--plugin-dir`: a cleanup, one blocked by a running shell script, one in the sandbox, and one across a `/clear`. Nothing is installed, and seiza still runs its own version.

**On hold for the owner's read of the code.** Their worry: the script deletes through Node, so Claude Code's own guards on `rm`, and the `rm` deny rules, never see what it deletes. Whether it gets the allow rule is open again. An ask rule, `Bash(session-temp-clean)`, would have it approved each time instead. Don't install anything or add either rule until they say so.

**Left:** steps 5 to 7 of "Order of work". Nothing here approves a change to `~/.claude/settings.json`: ask for each one.

## The problem

Checks, builds, and browsers leave files in the system's temp folder. Cleaning up meant a new list of paths every session, each delete approved by hand. A wide permission for `rm` or `find` isn't the answer: a rule matches a command's text, not where it reaches.

## What this repo does today

| Piece | Where |
|---|---|
| Temp files go to `~/.cache/seiza-tmp/<session id>`; a run outside Claude uses `by-hand` | `TMPDIR`, exported by the root `justfile` |
| One command removes that folder and nothing else | `just clean-temp`, which runs `shared-web/scripts/clean-temp.ts` |
| It runs without asking | allow rule `Bash(just clean-temp)` in `~/.claude/settings.json` |
| Editing the script with the edit tools asks first | ask rule on that file, same settings |
| Claude knows when to run it | root `CLAUDE.md`, "Working agreements" |

Why it's built this way: `docs/DECISIONS.md`, "Toolchain and build", 2026-12-27.

**The script's guarantees, which any version must keep:**

- It takes no path. It works the folder out itself, and stops unless `TMPDIR` agrees and the folder is real, not a link, and this user's.
- It never follows a link, crosses onto another disk, or forces a delete.
- It deletes nothing while a process of this session is still running on the folder, and keeps anything a process has open.
- If it can't tell what's running or open, it deletes nothing.
- It never touches another session's folder. It lists those over a week old.
- It prints what it removed, kept, and failed to remove.

Only the `seiza-tmp` name and the "run it as `just clean-temp`" wording are specific to this repo.

## The pieces to build

| Piece | Job |
|---|---|
| **SessionStart hook** | Sets `TMPDIR` to the session's folder for every later shell command. Replaces the `justfile` line, so a project needs no `just` |
| **Cleanup command** | The script, renamed and made general |
| **Permission rule** | One exact allow rule, for the cleanup command alone |
| **Skill** | Short: when to clean up, what to report, what to move out first. Replaces the paragraph in each `CLAUDE.md` |

A skill alone can't do this. It is instructions: it can't move temp files, and its `allowed-tools` doesn't settle the prompt either (it lasts only for the turn that invoked it, and auto mode can still block the command).

## Ways to package it

| | For | Against |
|---|---|---|
| **Copy into each project** (today's way) | Works for anyone who clones the repo. Reviewed with the code. Touches nothing outside the project | A copy to keep in step in each project. Needs `just` or an equivalent. Covers only what runs through a recipe |
| **Personal setup** in `~/.claude/` | Quickest to try. One copy, every project | Spread over a hook, a script, a skill, and settings, installed by hand on each machine. No versions, no clean uninstall. The script needs a fixed path or a `PATH` edit |
| **Plugin** | One install, versioned, easy to turn off or remove. The command is on `PATH` by itself | More to set up (a manifest and a marketplace repo). The permission rule is still added by hand. Runs code with the user's full rights, so it must be reviewed |

### Why a plugin makes sense

1. **It ships the parts together.** The hook, the command, and the skill only work as a set. A plugin installs, updates, disables, and removes them as one.
2. **It gives the permission rule a stable name.** A plugin's `bin/` is on the Bash tool's `PATH`, so the command is a bare word and the rule can be exact, such as `Bash(session-temp-clean)`. The plugin's own path changes with each version, so a rule holding a path would break at every update.
3. **It has versions.** A script that deletes files should change on purpose: a version bump, a changelog line, and a way back.
4. **It works on a second machine, or for someone else,** with two commands and one settings line.
5. **It can be tried safely.** `--plugin-dir` loads it for one session without installing it.
6. **It sits outside the projects,** so ordinary project work doesn't touch it.

### What a plugin doesn't solve

- **The allow rule.** The docs don't list permission rules among what a plugin can ship, so plan on one settings line added by hand, which also keeps the approval with the owner. A plugin's PreToolUse hook could approve its own command instead. That hides the permission inside the plugin, so it isn't recommended.
- **Trust.** Hooks run with the user's rights, outside the sandbox, and permission rules don't cover them.
- **Wider effect.** It would reach every project where it's enabled, not only this repo.

**Recommendation:** build it as a plugin from the start, tried with `--plugin-dir`. The personal setup looks simpler, but it needs the same hook, script, and skill, and has no good answer for the command's path. Install at user scope only once it has held up in two or three projects.

## What's known, and how

| Fact | Source |
|---|---|
| A SessionStart hook can append `export` lines to `$CLAUDE_ENV_FILE`; the file is run as shell code before each Bash command | docs, hooks |
| The hook's input has `session_id`, and `source`: startup, resume, clear, compact, or fork | docs, hooks |
| Bash commands have `CLAUDE_CODE_SESSION_ID` | seen here; the changelog mentions it; not found in the docs pages read |
| `/clear` starts a new session ID | seen here: transcripts that open with `/clear` have IDs of their own |
| The ID stays the same through compaction | seen here, once |
| The variables are kept right after `/resume`, `/clear`, and `/branch` | changelog fixes, so they depend on the version |
| A plugin can hold skills, agents, hooks, MCP servers, and a `bin/` on `PATH` | docs, plugins |
| `${CLAUDE_PLUGIN_ROOT}` changes on update, and isn't set in Bash commands | docs, plugins |
| A project's committed settings can't set `TMPDIR` through `env` | changelog |

Docs: `https://code.claude.com/docs/en/hooks.md`, `…/en/skills.md`, `…/en/permissions.md`, `…/en/plugins/components.md`, `…/en/plugins/manifest-reference.md`, `…/en/plugins/create-marketplace.md`, `…/en/plugins/security.md`. Read them again before building: this changes quickly.

## What the tests found (2026-12-28, Claude Code 2.1.358)

1. **The hook reaches the shell,** Node's `tmpdir()`, and the programs a command starts.
2. **The exact rule runs unasked** in default and auto mode. Without it, the command is refused.
3. **The IDs agree** after a start, compaction, `/clear`, `--resume`, and a fork. `/clear` keeps Claude's process and changes the ID.
4. **Subagents and background commands** get the same `TMPDIR`.
5. **In the sandbox the hook's `TMPDIR` wins, and the folder can't be written.** So the hook's line tries a write first, and leaves `TMPDIR` alone if that fails. `ps` can't run there either, so the cleanup refuses.

And two things the plan didn't foresee:

- **macOS hides the environment of its own programs from `ps`.** A run made only of `/bin/sh`, `bash`, or `sleep` shows no `TMPDIR`. The plugin also writes down each Bash command's process group, and counts what is alive in those. Today's `clean-temp.ts` has this gap, mostly covered since `just` and Node show theirs.
- **macOS's `mktemp` ignores `TMPDIR`** unless it's given a full path.

## Edge cases

**Setting the folder**

- **The folder is gone after a cleanup, but `TMPDIR` still points to it.** Later commands would fail. Today `just` makes it again on every run. The line written to `$CLAUDE_ENV_FILE` should run `mkdir -p` too, or the cleanup should empty the folder and keep it.
- **The hook runs again** on resume and compaction. Its lines must be safe to run twice.
- **A failing hook or line** could break every Bash command in the session. It should fall back to the system's temp folder and say so.
- **A malformed session ID** must never become a path. An early version of this repo's `justfile` line made a folder in the home directory from `../../x`. Accept letters, digits, dashes, and underscores only.
- **Long paths break Unix sockets.** macOS allows about 104 bytes for a socket's path. This repo's session folder is already 70 characters, against 49 for the system's. Claude Code has had bugs from exactly this. Use a short base folder, and perhaps a shortened ID (then check for two sessions sharing one).
- **Some tools dislike a changed `TMPDIR`.** Claude Code once overrode it for every command and broke Bazel and some Go setups. There must be a way to turn this off for one project.
- **Caches in the temp folder** (Node's compile cache is one) are lost at each cleanup, so the next run is a little slower.

**Cleaning**

- **The "still running" check gets harder.** Today only recipes have the session's `TMPDIR`. With the hook, anything Claude starts may have it: the shell running the cleanup, a dev server, a compiler or build daemon that never exits. The check must leave out its own parent processes, and must name what blocks it. Decide whether a long-lived daemon should block at all.
- **Two sessions at once,** in worktrees or one checkout, each have their own folder. Keep a test where one cleans while the other runs.
- **Resuming an old session** may find its folder cleaned. That's expected: anything worth keeping is moved out first.
- **A session that never cleaned up** (a crash, a `/clear`) leaves its folder. Today the week-old ones are listed and never removed.
- **Runs outside Claude** have no session ID. Today they share `by-hand`; with a hook they'd keep the system's temp folder.
- **Files the script can't remove** (another user's, read-only, a mounted disk) are reported, never forced.

**Platforms**

- The process check uses macOS's `ps -E` and `lsof`. Linux needs another way (`/proc/<pid>/environ`), and `lsof` may not be installed. Windows would be separate work.
- The script is TypeScript run directly by Node, tested on v26. A project without Node, or with an older one, can't run it. Plain JavaScript lowers the version needed; a shell script drops Node but is harder to make safe.

**Permissions**

- **Never widen the rule.** Exact command, no `*`, no arguments. The script refuses arguments as well.
- The rule matches the command alone, so it can't be joined to others with `&&` or `;`.
- **A bare name can be shadowed** by another program of the same name earlier on `PATH`. Pick a distinctive one.
- **An ask rule for edits** should cover the plugin's source. A shell command can still change a file that an edit rule covers, so changes are caught in review.

## Decisions (the owner's, 2026-12-28)

1. **A plugin from the start.**
2. **A private marketplace repo** at first. Public is decided again once it has held up.
3. **macOS only** at first. Anywhere else the hook does nothing, the command refuses, and the README says so.
4. **A cleanup empties the session's folder and keeps it,** so nothing later in the session breaks.
5. **Other sessions' folders are judged by whether their session is open, not by age:**
   - The hook records Claude's process ID and start time with the session's ID. A folder is in use while its recorded process lives and still has that session, or while any process has the folder as its `TMPDIR` or something in it open. Those are skipped. (An idle session may have no process on its folder, so the processes alone don't tell.)
   - A dead folder with files in it is listed with its size, and a total. It is never deleted.
   - Dead empty folders are removed, with `rmdir` alone, and reported as a count.
   - Where it can't tell, the folder is listed as unknown and left alone.
6. **Off by default; a project opts in.** So it isn't installed at user scope for everything.
7. **In seiza the plugin replaces today's version, and seiza is where it's tested first.** Today's version is switched off but kept, so going back is easy. It's deleted only when the owner says the plugin is better.

## Order of work

1. ~~Use this repo's version for a few sessions.~~ Done: 14 cleanups in five sessions, about 160 GB freed, none failed.
2. ~~Settle the decisions and run the tests.~~ Done.
3. ~~Move the script and its tests over, made general.~~ Done.
4. ~~Add the hook, the skill, and the manifest, and try it with `--plugin-dir`.~~ Done, in throwaway projects.
5. Review it as code that deletes files: ~~a code review~~ (done, six findings fixed), and a read by the owner.
6. Push it to a private repo, install it in seiza alone (`--scope local`), and add the one allow rule, each with the owner's OK.
7. In the same change, switch this repo's version off: the justfile's `TMPDIR` line, which would win inside recipes, and `just clean-temp`. Point `CLAUDE.md` at the plugin. Keep the script and its tests until the owner says the plugin is better; then delete them, update `docs/DECISIONS.md`, and delete this file.

**Done when:** in two projects, one of them without `just`, a session's temp files land in its own folder; the cleanup runs unasked and removes only that; a second session's running check is untouched; and turning the plugin off puts everything back as it was.
