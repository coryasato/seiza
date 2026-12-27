# A session temp folder for every project

A plan, not built. It takes what this repo does with throwaway files and makes it work in any project Claude Code runs in, as a plugin. Written 2026-12-27 against Claude Code 2.1.358, for a fresh session to start from.

**Starting that session:** read this file, then `shared-web/scripts/clean-temp.ts` and its test. Settle "Decisions for the owner" one at a time, run "Test these first", and only then build. Nothing here approves a change to `~/.claude/settings.json`: ask for each one.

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

## A possible shape

```
session-temp/
  .claude-plugin/plugin.json
  hooks/hooks.json            # SessionStart → the script below
  scripts/session-start       # reads session_id from stdin, writes to $CLAUDE_ENV_FILE
  bin/session-temp-clean      # the cleanup command, no arguments
  skills/session-temp/SKILL.md
  test/
  README.md
```

The names are placeholders. The marketplace is a git repo with `.claude-plugin/marketplace.json`; a private one uses the git credentials already on the machine. Third-party marketplaces don't update by themselves unless that's turned on, which suits a tool that deletes.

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

## Test these first

The design stands on the first two. If either fails, stop and rethink.

1. **The hook reaches the shell.** `TMPDIR` set by the hook shows in a later Bash command, in Node's `tmpdir()`, and in a program it starts.
2. **The exact rule runs unasked in auto mode** for a command from a plugin's `bin/`. (It does today for `just clean-temp`.)
3. **The IDs agree.** The hook's `session_id` equals the shell's `CLAUDE_CODE_SESSION_ID` after a start, `/clear`, `--resume`, a fork, and compaction. Claude Code's own task folder was seen under a different ID from the shell's, so don't assume it.
4. **Subagents and background commands** get the same `TMPDIR`. The docs don't say.
5. **The sandbox.** With it on, Claude Code sets its own `TMPDIR`. Find out which one wins, and whether the folder is writable.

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

## Decisions for the owner

1. **Plugin from the start,** or the personal setup first? (Recommended: plugin.)
2. **Marketplace repo:** private or public? (Recommended: private until it has held up.)
3. **Platforms:** macOS only at first? (Recommended: yes, and say so in its README.)
4. **After a cleanup:** remove the folder, or empty and keep it? (Recommended: keep it. It's simpler and nothing breaks later.)
5. **Abandoned folders:** list only, or offer to remove those over some age? (Recommended: list only.)
6. **Every project, or only those that opt in?** (Recommended: every project, with a way to opt out.)
7. **This repo afterwards:** drop its copy, or keep it? (Recommended: keep it. The repo is public, and `just clean-temp` works for someone without the plugin. The justfile's `TMPDIR` would win inside recipes, so check that the two agree on one folder.)

## Order of work

1. Use this repo's version for a few sessions, and note here anything that goes wrong.
2. Settle the decisions, and run the tests above with a throwaway hook.
3. Move the script and its tests over, made general. Every guarantee above keeps a test.
4. Add the hook, the skill, and the manifest. Try it with `--plugin-dir` in this repo and in one that has no `just`.
5. Review it as code that deletes files: a code review, and a read by the owner.
6. Publish to the marketplace, install at user scope, and add the one allow rule, with the owner's OK.
7. Update this repo's `CLAUDE.md` and `docs/DECISIONS.md`, then delete this file.

**Done when:** in two projects, one of them without `just`, a session's temp files land in its own folder; the cleanup runs unasked and removes only that; a second session's running check is untouched; and turning the plugin off puts everything back as it was.
