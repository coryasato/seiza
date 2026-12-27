# seiza: one module per app (and per component or engine with a host of its own). `just --list --list-submodules` shows every recipe.

# Every recipe's temp files, the modules' too, land in one folder outside the
# repo, a Claude Code session's in one of its own by its id and any other run's
# in `by-hand`: made here if it's missing, removed by `just clean-temp`
# (shared-web/scripts/clean-temp.ts, which works out the same path).
session := env("CLAUDE_CODE_SESSION_ID", "")
export TMPDIR := shell('mkdir -p "$1" && echo "$1"', home_directory() / ".cache/seiza-tmp" / if session =~ '^[0-9A-Za-z][0-9A-Za-z_-]*$' { session } else { "by-hand" })

mod tycho 'apps/tycho/justfile'
mod observatory 'apps/observatory/justfile'
mod kirkwood 'apps/kirkwood/justfile'
mod tall-table 'components/tall-table/justfile'
mod duckdb 'engines/duckdb/justfile'

default:
    @just --list --list-submodules

# Remove this session's temp folder, once the runs that filled it are done,
# and nothing of another session's (header of
# shared-web/scripts/clean-temp.ts).
clean-temp:
    @node shared-web/scripts/clean-temp.ts

# Install JS dependencies for every app host, from the lockfile alone.
setup:
    npm ci
