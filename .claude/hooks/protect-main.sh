#!/usr/bin/env bash
# PreToolUse hook: block `git commit` while on main and any `git push` to main.
# All changes must reach main through a pull request (/ship a or /ship b).
# Exit code 2 blocks the tool call and shows the message to Claude.

input="$(cat)"

if command -v jq >/dev/null 2>&1; then
  cmd="$(printf '%s' "$input" | jq -r '.tool_input.command // empty')"
  cwd="$(printf '%s' "$input" | jq -r '.cwd // empty')"
else
  cmd="$(printf '%s' "$input" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("tool_input",{}).get("command",""))' 2>/dev/null)"
  cwd="$(printf '%s' "$input" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("cwd",""))' 2>/dev/null)"
fi

[ -z "$cmd" ] && exit 0

# Only care about git commit / git push.
printf '%s' "$cmd" | grep -Eq '\bgit\b([^;&|]*)\b(commit|push)\b' || exit 0

# Work out which repo the command targets: `git -C <dir>` or `cd <dir> &&`, else cwd.
dir="$(printf '%s' "$cmd" | sed -nE 's/.*git[[:space:]]+-C[[:space:]]+("([^"]+)"|([^[:space:]]+)).*/\2\3/p' | head -n1)"
if [ -z "$dir" ]; then
  dir="$(printf '%s' "$cmd" | sed -nE 's/^[[:space:]]*cd[[:space:]]+("([^"]+)"|([^[:space:];&]+)).*/\2\3/p' | head -n1)"
fi
[ -z "$dir" ] && dir="${cwd:-$PWD}"

branch="$(git -C "$dir" branch --show-current 2>/dev/null)"

block() {
  echo "Blocked by protect-main hook: $1" >&2
  echo "Create a branch first: git fetch origin main && git checkout -B feat/<slug> origin/main" >&2
  echo "Changes reach main only through a pull request (/ship a or /ship b)." >&2
  exit 2
}

if printf '%s' "$cmd" | grep -Eq '\bgit\b([^;&|]*)\bcommit\b' && [ "$branch" = "main" ]; then
  block "committing directly on main is not allowed."
fi

if printf '%s' "$cmd" | grep -Eq '\bgit\b([^;&|]*)\bpush\b'; then
  # Explicit push to main (e.g. `origin main`, `HEAD:main`, `:main`).
  if printf '%s' "$cmd" | grep -Eq '\bpush\b[^;&|]*([[:space:]:]|refs/heads/)main([[:space:];&|]|$)'; then
    block "pushing to main is not allowed."
  fi
  # Bare `git push` while on main.
  if [ "$branch" = "main" ]; then
    block "pushing from main is not allowed."
  fi
fi

exit 0
