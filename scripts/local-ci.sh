#!/usr/bin/env bash
# Local-only CI gate for bilkrnl (zero hosted CI minutes).
# Usage: ./scripts/local-ci.sh [--strict] [--full]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

STRICT=0
FULL=0
for arg in "$@"; do
  case "$arg" in
    --strict) STRICT=1 ;;
    --full) FULL=1 ;;
    *) echo "usage: local-ci.sh [--strict] [--full]" >&2; exit 2 ;;
  esac
done

# Track whether assets/ and docs/assets/ were clean before verify.sh churns them.
ASSETS_CLEAN=0
if git diff --quiet -- assets docs/assets 2>/dev/null; then
  ASSETS_CLEAN=1
fi

echo "==> [local-ci] docs manifest check"
python3 scripts/gen-docs-manifest.py --check

echo "==> [local-ci] bilkrnl-core unit tests"
cargo test -p bilkrnl-core --lib -q

echo "==> [local-ci] verify.sh"
if [[ "$FULL" -eq 1 ]]; then
  STRICT_CI="$STRICT" ./scripts/verify.sh
else
  STRICT_CI="$STRICT" ./scripts/verify.sh --quick
fi

# Restore generated asset churn if assets were clean before this run.
if [[ "$ASSETS_CLEAN" -eq 1 ]]; then
  git checkout -- assets docs/assets 2>/dev/null || true
fi

echo "==> [local-ci] ALL CHECKS PASSED (strict=$STRICT, full=$FULL)"
