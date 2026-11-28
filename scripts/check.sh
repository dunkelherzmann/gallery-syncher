#!/bin/sh
# Checks this checkout on the Mac: the tests and clippy. The Linux and Windows workers run `cargo test --workspace` on
# their own clones through Master Control (CLAUDE.md, Linux and Windows).
# Clippy fails only on its deny-level lints (real bugs); warnings are left alone, so there is no `-D warnings`.
#
#   scripts/check.sh
#
# First, security: `gitleaks detect` scans the whole git history for secrets and fails on any finding (a false
# positive goes in .gitleaksignore, with a comment), and `cargo audit` checks Cargo.lock against the RustSec
# advisories and fails on a vulnerability (warnings such as unmaintained crates are only printed). Both are installed
# on the Mac from ~/.agents/config/tools.json (`python3 ~/.agents/sync/agents.py tools --install`).
#
# Prints a security line and a Mac line, passed or FAILED, and exits non-zero on failure. The logs go to
# .build/check/security.log and mac.log.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 2
LOGS="$ROOT/.build/check"
mkdir -p "$LOGS"
COMMIT="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
[ -n "$(git status --porcelain 2>/dev/null)" ] && COMMIT="$COMMIT+changes"

(PATH="$HOME/.local/bin:$PATH"; gitleaks detect --no-banner --no-color --redact 2>&1 \
    && cargo audit 2>&1) >"$LOGS/security.log" 2>&1
security=$?
if [ "$security" = 0 ]; then
    echo "security: passed (gitleaks, cargo audit) at $COMMIT"
else
    echo "security: FAILED (exit $security) at $COMMIT; see .build/check/security.log"
    grep -E 'leaks found|^(RuleID|File|Commit|Crate|ID):|^error|not found' "$LOGS/security.log" | head -12 | sed 's/^/    /'
fi

(cargo test --workspace 2>&1 && cargo clippy --workspace --all-targets 2>&1) >"$LOGS/mac.log" 2>&1
code=$?
passed="$(grep -E 'test result: ok' "$LOGS/mac.log" | sed -E 's/.* ([0-9]+) passed.*/\1/' | paste -sd+ - | bc 2>/dev/null)"
if [ "$code" = 0 ]; then
    echo "mac: passed (${passed:-0} tests, clippy clean of errors) at $COMMIT"
else
    echo "mac: FAILED (exit $code) at $COMMIT; see .build/check/mac.log"
    grep -E 'panicked|FAILED|^error' "$LOGS/mac.log" | head -12 | sed 's/^/    /'
fi
[ "$code" = 0 ] && [ "$security" != 0 ] && code=1
exit $code
