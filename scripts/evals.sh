#!/bin/zsh
# Tries the prompts on this Mac with Apple's model (macOS 26, Apple Intelligence).
# evals.sh [note…]: cards and reminders, for a person to judge
# evals.sh reminders [held-out]: how many of app/Evals/reminders.tsv it gets right. The held-out ones
# are not to be looked at while the prompts or `Spoken` are changed: they show whether a change helps in general
set -euo pipefail
ROOT="${0:A:h:h}"
APP="$ROOT/app"
mkdir -p "$ROOT/target/evals"
swiftc -O -target arm64-apple-macos26.0 "$APP"/Evals/main.swift "$APP"/Core/*.swift "$APP/App/AppleModel.swift" "$APP/Shared/Inbox.swift" \
  -o "$ROOT/target/evals/evals"
if [[ "${1:-}" == reminders ]]; then
  exec "$ROOT/target/evals/evals" --count "$APP/Evals/reminders${2:+-$2}.tsv"
fi
exec "$ROOT/target/evals/evals" "$@"
