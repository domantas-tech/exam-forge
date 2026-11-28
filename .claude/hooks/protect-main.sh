#!/usr/bin/env bash
# PreToolUse hook: protect main.
# - Blocks `git commit`, `git merge`, `git cherry-pick`, `git revert`, `git am`
#   and `git rebase` while on main (`git pull` stays allowed).
# - Blocks any `git push` that names main (`origin main`, `HEAD:main`, `:main`,
#   `--delete main`, `heads/main`, `refs/heads/main`), from any branch.
# - Blocks pushes that can touch every branch, from any branch: `--all`,
#   `--mirror`, `--branches`, `--prune`, a bare `:` refspec, any refspec with
#   `*`, `push.default=matching|upstream|tracking`, `remote.*.mirror` or
#   `remote.*.push` (inline via `-c` or in the repo config).
# - Blocks push commands that contain `$` or a backtick: use literal names.
# - Blocks commit/push after `git checkout` / `git switch` in the same command,
#   and when the command changes directory in a way it cannot follow (more than
#   one `cd` / `-C`, or a `cd` that is not at the very start).
# - Allows deleting remote non-main branches (`git push origin --delete <b>`,
#   `git push -d origin <b>`, `git push origin :<b>`) from any branch.
# - Blocks every other push while on main.
# Backslash-newline continuations are joined first. The command is then split
# on `&&`, `||`, `;`, `|`, `&` and newlines, and each segment is checked on its
# own, so an allowed push cannot hide a blocked one.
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

# Join backslash-newline continuations (`git \<newline>push`) before matching.
cmd="${cmd//$'\\\n'/ }"

# Only care about commands that commit, push or rewrite history.
printf '%s' "$cmd" | grep -Eq '\bgit\b.*\b(commit|push|merge|cherry-pick|revert|am|rebase)\b' || exit 0

start_dir="${cwd:-$PWD}"

block() {
  echo "Blocked by protect-main hook: $1" >&2
  echo "Create a branch first: git fetch origin main && git checkout -B feat/<slug> origin/main" >&2
  echo "Changes reach main only through a pull request (/ship a or /ship b)." >&2
  exit 2
}

# Split "$1" into shell-like words in the global array W: single and double
# quotes are removed and backslash escapes are resolved, so `ma"in"` and
# `m\ain` both become `main`. Unterminated quotes simply run to the end.
split_words() {
  local s="$1" c q="" cur="" have=0 i n
  W=()
  n=${#s}
  for ((i = 0; i < n; i++)); do
    c="${s:i:1}"
    if [ "$q" = "'" ]; then
      if [ "$c" = "'" ]; then q=""; else cur+="$c"; fi
      continue
    fi
    if [ "$q" = '"' ]; then
      if [ "$c" = '"' ]; then
        q=""
      elif [ "$c" = '\' ] && [ $((i + 1)) -lt "$n" ]; then
        i=$((i + 1))
        cur+="${s:i:1}"
      else
        cur+="$c"
      fi
      continue
    fi
    case "$c" in
      "'" | '"')
        q="$c"
        have=1
        ;;
      '\')
        i=$((i + 1))
        cur+="${s:i:1}"
        have=1
        ;;
      ' ' | $'\t' | $'\r')
        if [ "$have" -eq 1 ]; then
          W+=("$cur")
          cur=""
          have=0
        fi
        ;;
      *)
        cur+="$c"
        have=1
        ;;
    esac
  done
  [ "$have" -eq 1 ] && W+=("$cur")
  return 0
}

# Strip leading blanks and `$ ( { ! \`` from segment "$1" into STRIPPED.
# GROUPED=1 if a subshell, group or command substitution starts there.
lead_strip() {
  local s="$1"
  GROUPED=0
  while [ -n "$s" ]; do
    case "${s:0:1}" in
      ' ' | $'\t' | $'\r' | '$' | '!') ;;
      '(' | '{' | '`') GROUPED=1 ;;
      *) break ;;
    esac
    s="${s:1}"
  done
  STRIPPED="$s"
}

# Resolve path "$1" against directory "$2" (`~` means $HOME).
resolve_dir() {
  local d="$1"
  case "$d" in
    '~') d="$HOME" ;;
    '~/'*) d="$HOME/${d#'~/'}" ;;
  esac
  case "$d" in
    /*) ;;
    *) d="$2/$d" ;;
  esac
  printf '%s' "$d"
}

# From W, find the first `git` word and read its global options: GIT_AT is
# its index (-1 if none), GIT_SUB the subcommand, GIT_CDIRS the `-C` dirs.
git_info() {
  local i n=${#W[@]}
  GIT_AT=-1
  GIT_SUB=""
  GIT_CDIRS=()
  for ((i = 0; i < n; i++)); do
    case "${W[$i]}" in
      git | */git)
        GIT_AT=$i
        break
        ;;
    esac
  done
  [ "$GIT_AT" -lt 0 ] && return 0
  for ((i = GIT_AT + 1; i < n; i++)); do
    case "${W[$i]}" in
      -C)
        i=$((i + 1))
        GIT_CDIRS+=("${W[$i]-}")
        ;;
      -c | --git-dir | --work-tree | --namespace | --config-env) i=$((i + 1)) ;;
      -*) ;;
      *)
        GIT_SUB="${W[$i]}"
        return 0
        ;;
    esac
  done
  return 0
}

# Return 0 if the push words in W only delete remote refs: `--delete`/`-d`
# is present, or every ref after the remote starts with `:`. At least one ref
# must be named, and no ref may be `HEAD`/`@` (which resolve to the current
# branch). Anything that cannot be parsed counts as "not deletion-only".
is_delete_only() {
  local w i push_at=-1 seen_git=0 has_delete=0 remote_seen=0 refs=0 colon_refs=0
  for i in "${!W[@]}"; do
    w="${W[$i]}"
    if [ "$seen_git" -eq 0 ]; then
      case "$w" in git | */git) seen_git=1 ;; esac
    elif [ "$w" = "push" ]; then
      push_at="$i"
      break
    fi
  done
  [ "$push_at" -lt 0 ] && return 1
  for w in "${W[@]:$((push_at + 1))}"; do
    case "$w" in
      --delete | -d) has_delete=1 ;;
      -*) ;;
      *'>'* | *'<'*) ;; # redirections such as 2>/dev/null
      *)
        if [ "$remote_seen" -eq 0 ]; then
          remote_seen=1
        else
          refs=$((refs + 1))
          case "${w#:}" in HEAD* | @*) return 1 ;; esac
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

# Return 0 if the push words in W can push or delete every branch: --all,
# --mirror, --branches, --prune, a bare `:` refspec or a refspec with `*`.
pushes_everything() {
  local w after=0
  for w in "${W[@]}"; do
    if [ "$after" -eq 0 ]; then
      [ "$w" = "push" ] && after=1
      continue
    fi
    case "$w" in
      --all | --mirror | --branches | --all=* | --mirror=* | --branches=*) return 0 ;;
      --prune*) return 0 ;;
      : | +:) return 0 ;;
      *'*'*) return 0 ;;
    esac
  done
  return 1
}

# Push config (inline `-c` or in the repo) that can push to main or every branch.
re_inline_cfg='push\.default=(matching|upstream|tracking)|remote\.[^[:space:]]*\.(mirror|push)='
re_repo_cfg='^push\.default (matching|upstream|tracking)$|^remote\..*\.mirror (true|yes|on|1)$|^remote\..*\.push '
# A push that names main: `main` after a separator, not followed by more of a
# ref name (so `feat/main-menu` and `main-backup` pass).
re_main="\\bpush\\b.*(^|[[:space:]:\"'+/(=])main([^A-Za-z0-9._/~^:@{-]|\$)"
re_commit='\bgit\b.*\bcommit\b'
re_rewrite="\\bgit\\b.*(^|[[:space:]\"'])(merge|cherry-pick|revert|am|rebase)([\"'[:space:]]|\$)"
re_push='\bgit\b.*\bpush\b'

nl=$'\n'
segments="${cmd//'&&'/$nl}"
segments="${segments//'||'/$nl}"
segments="${segments//';'/$nl}"
segments="${segments//'|'/$nl}"
segments="${segments//'&'/$nl}"
mapfile -t SEGS <<<"$segments"

# Pass 1: directory changes. Only a single plain `cd <dir>` in the first
# segment, or a single `git -C <dir>`, can be followed.
dir_changes=0
dir_unclear=0
first_seg=-1
base_dir="$start_dir"
for i in "${!SEGS[@]}"; do
  lead_strip "${SEGS[$i]}"
  split_words "$STRIPPED"
  [ "${#W[@]}" -eq 0 ] && continue
  [ "$first_seg" -lt 0 ] && first_seg=$i
  k=0
  case "${W[0]}" in builtin | command) k=1 ;; esac
  case "${W[$k]-}" in
    cd | pushd | popd)
      dir_changes=$((dir_changes + 1))
      if [ "$i" -ne "$first_seg" ] || [ "$GROUPED" -eq 1 ] || [ "${W[$k]}" != "cd" ]; then
        dir_unclear=1
      else
        target=""
        for w in "${W[@]:$((k + 1))}"; do
          case "$w" in
            -L | -P | -e | -@ | --) ;;
            *)
              target="$w"
              break
              ;;
          esac
        done
        if [ -z "$target" ]; then
          base_dir="$HOME"
        elif [ "$target" = "-" ]; then
          dir_unclear=1
        else
          base_dir="$(resolve_dir "$target" "$start_dir")"
        fi
      fi
      ;;
  esac
  git_info
  dir_changes=$((dir_changes + ${#GIT_CDIRS[@]}))
done

# Pass 2: check every segment.
switched=0
for i in "${!SEGS[@]}"; do
  seg="${SEGS[$i]}"
  lead_strip "$seg"
  split_words "$STRIPPED"
  git_info
  joined="${W[*]}"

  is_commit=0
  is_rewrite=0
  is_push=0
  printf '%s' "$seg" | grep -Eq "$re_commit" && is_commit=1
  printf '%s' "$seg" | grep -Eq "$re_rewrite" && is_rewrite=1
  printf '%s' "$seg" | grep -Eq "$re_push" && is_push=1

  if [ "$is_commit" -eq 1 ] || [ "$is_rewrite" -eq 1 ] || [ "$is_push" -eq 1 ]; then
    if [ "$dir_unclear" -eq 1 ] || [ "$dir_changes" -gt 1 ]; then
      block "the command changes directory more than once, or not at the start, before commit/push; run cd and the git command separately (or use one git -C <dir>)."
    fi
    if [ "$switched" -eq 1 ]; then
      block "branch changes inside one command are not allowed before commit/push; run them separately."
    fi

    segdir="$base_dir"
    [ "${#GIT_CDIRS[@]}" -eq 1 ] && segdir="$(resolve_dir "${GIT_CDIRS[0]}" "$base_dir")"
    if ! git -C "$segdir" rev-parse --git-dir >/dev/null 2>&1; then
      block "could not determine the current branch of $segdir."
    fi
    branch="$(git -C "$segdir" branch --show-current 2>/dev/null)"

    if [ "$is_commit" -eq 1 ] && [ "$branch" = "main" ]; then
      block "committing directly on main is not allowed."
    fi
    if [ "$is_rewrite" -eq 1 ] && [ "$branch" = "main" ]; then
      block "git merge/cherry-pick/revert/am/rebase directly on main is not allowed."
    fi
  fi

  case "$GIT_SUB" in checkout | switch) switched=1 ;; esac

  [ "$is_push" -eq 1 ] || continue

  # Variables or command substitution could hide the target branch.
  case "$seg" in
    *'$'* | *'`'*) block "use the literal branch name in push commands (no \$ or backticks)." ;;
  esac

  # Explicit push to (or deletion of) main, from any branch.
  if printf '%s' "$seg" | grep -Eq "$re_main" || printf '%s' "$joined" | grep -Eq "$re_main"; then
    block "pushing to main is not allowed."
  fi

  # Pushes that can overwrite or delete every branch, main included.
  if pushes_everything; then
    block "git push --all/--mirror/--prune, ':' or '*' refspecs can overwrite or delete main."
  fi
  if printf '%s\n%s' "$seg" "$joined" | grep -Eiq "$re_inline_cfg"; then
    block "this push config (push.default=matching/upstream, remote.*.mirror/push) can push to main."
  fi
  if git -C "$segdir" config --get-regexp '^(push\.default|remote\..*\.(mirror|push))$' 2>/dev/null | grep -Eiq "$re_repo_cfg"; then
    block "the repo config (push.default=matching/upstream, remote.*.mirror/push) can push to main; remove it first."
  fi

  # Deleting remote non-main branches is allowed from any branch.
  if is_delete_only; then
    continue
  fi

  # Any other push while on main.
  if [ "$branch" = "main" ]; then
    block "pushing from main is not allowed."
  fi
done

exit 0
