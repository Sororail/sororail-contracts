#!/usr/bin/env bash
# Lists every public entry point of every contract, one sorted line per function:
#   <contract>: <fn>(<args>) -> <return>
# Client-facing changes (names, argument lists, return types) show up as one-line diffs.
#
# Usage:
#   scripts/spec_manifest.sh > docs/spec-manifest.txt   # regenerate
#   scripts/spec_manifest.sh --check                     # fail if the committed file is stale
set -euo pipefail

cd "$(dirname "$0")/.."
generate() {
  for f in contracts/*/src/contract.rs; do
    name="$(basename "$(dirname "$(dirname "$f")")")"
    awk -v crate="$name" '
      /^#\[contractimpl\]/ { inimpl = 1; next }
      inimpl && /^}/ { inimpl = 0 }
      inimpl && /^[ \t]*pub fn / { sig = ""; collecting = 1 }
      collecting {
        line = $0
        sub(/\{.*$/, "", line)
        sub(/\/\/.*$/, "", line)
        sig = sig " " line
        if ($0 ~ /\{/) {
          collecting = 0
          gsub(/[ \t]+/, " ", sig)
          gsub(/\( /, "(", sig)
          gsub(/ \)/, ")", sig)
          gsub(/,\)/, ")", sig)
          gsub(/^ +| +$/, "", sig)
          sub(/^pub fn /, "", sig)
          print crate ": " sig
        }
      }' "$f"
  done | LC_ALL=C sort
}

if [[ "${1:-}" == "--check" ]]; then
  if ! diff -u docs/spec-manifest.txt <(generate); then
    echo "docs/spec-manifest.txt is stale. Run: scripts/spec_manifest.sh > docs/spec-manifest.txt" >&2
    exit 1
  fi
  echo "spec manifest is up to date"
else
  generate
fi
