#!/bin/sh
# Fails when a change touches anything other than documentation without also updating
# CHANGELOG.md. Reads the changed paths (one per line) from stdin.
#
#   git diff --cached --name-only | scripts/check-changelog.sh        # pre-commit hook
#   git diff --name-only BASE HEAD | scripts/check-changelog.sh       # CI
#
# Documentation-only changes (docs/**, *.md) do not need an entry.
set -eu

changed=$(cat)
[ -z "$changed" ] && exit 0

if printf '%s\n' "$changed" | grep -qx 'CHANGELOG.md'; then
    exit 0
fi

needs_entry=$(printf '%s\n' "$changed" | grep -v -e '^docs/' -e '\.md$' || true)
if [ -n "$needs_entry" ]; then
    echo "error: these changes are not documented in CHANGELOG.md:" >&2
    printf '%s\n' "$needs_entry" | sed 's/^/  /' >&2
    echo "Add an entry under '## [Unreleased]' (see README.md, "Contributing")." >&2
    exit 1
fi
