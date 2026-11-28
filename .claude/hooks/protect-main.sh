#!/usr/bin/env bash
# PreToolUse hook: protect main.
# - Blocks `git commit` while on main.
# - Blocks any `git push` that names main (`origin main`, `HEAD:main`, `:main`,
#   `--delete main`, `refs/heads/main`), from any branch.
# - Blocks `git push --all` / `--mirror` (and `--branches`) from any branch,
#   because they can overwrite or delete main.
# - Allows deleting remote non-main branches (`git push origin --delete <b>`,
#   `git push -d origin <b>`, `git push origin :<b>`) from any branch.
# - Blocks every other push while on main.
# The command is split on `&&`, `||`, `;`, `|`, `&` and newlines, and each
# segment is checked on its own, so an allowed push cannot hide a blocked one.
# When unsure, it blocks. All changes must reach main through a pull request
# (/ship a or /ship b). Exit code 2 blocks the tool call and shows the message
# to Claude.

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

# Return 0 if the push segment "$1" only deletes remote refs: `--delete`/`-d`
# is present, or every ref after the remote starts with `:`. At least one ref
# must be named. Anything that cannot be parsed counts as "not deletion-only".
is_delete_only() {
  local -a words
  local w i push_at=-1 seen_git=0 has_delete=0 remote_seen=0 refs=0 colon_refs=0
  read -ra words <<<"$1"
  for i in "${!words[@]}"; do
    w="${words[$i]}"
    if [ "$seen_git" -eq 0 ]; then
      case "$w" in git | */git) seen_git=1 ;; esac
    elif [ "$w" = "push" ]; then
      push_at="$i"
      break
    fi
  done
  [ "$push_at" -lt 0 ] && return 1
  for w in "${words[@]:$((push_at + 1))}"; do
    case "$w" in
      --delete | -d) has_delete=1 ;;
      -*) ;;
      *'>'* | *'<'*) ;; # redirections such as 2>/dev/null
      *)
        if [ "$remote_seen" -eq 0 ]; then
          remote_seen=1
        else
          refs=$((refs + 1))
          case "$w" in :?*) colon_refs=$((colon_refs + 1)) ;; esac
        fi
        ;;
    esac
  done
  [ "$refs" -ge 1 ] || return 1
  [ "$has_delete" -eq 1 ] && return 0
  [ "$colon_refs" -eq "$refs" ] && return 0
  return 1
}

# Return 0 if the push segment "$1" uses --all, --mirror or --branches.
pushes_everything() {
  local -a words
  local w after=0
  read -ra words <<<"$1"
  for w in "${words[@]}"; do
    if [ "$after" -eq 0 ]; then
      [ "$w" = "push" ] && after=1
      continue
    fi
    case "$w" in
      --all | --mirror | --branches | --all=* | --mirror=* | --branches=*) return 0 ;;
    esac
  done
  return 1
}

nl=$'\n'
segments="${cmd//'&&'/$nl}"
segments="${segments//'||'/$nl}"
segments="${segments//';'/$nl}"
segments="${segments//'|'/$nl}"
segments="${segments//'&'/$nl}"

while IFS= read -r seg || [ -n "$seg" ]; do
  if printf '%s' "$seg" | grep -Eq '\bgit\b.*\bcommit\b' && [ "$branch" = "main" ]; then
    block "committing directly on main is not allowed."
  fi

  printf '%s' "$seg" | grep -Eq '\bgit\b.*\bpush\b' || continue

  # Explicit push to (or deletion of) main, from any branch.
  if printf '%s' "$seg" | grep -Eq "\\bpush\\b.*([[:space:]:\"'+]|refs/heads/)main([\"'[:space:]]|\$)"; then
    block "pushing to main is not allowed."
  fi

  # --all / --mirror push every ref and can overwrite or delete main.
  if pushes_everything "$seg"; then
    block "git push --all/--mirror can overwrite or delete main."
  fi

  # Deleting remote non-main branches is allowed from any branch.
  if is_delete_only "$seg"; then
    continue
  fi

  # Any other push while on main.
  if [ "$branch" = "main" ]; then
    block "pushing from main is not allowed."
  fi
done <<<"$segments"

exit 0
