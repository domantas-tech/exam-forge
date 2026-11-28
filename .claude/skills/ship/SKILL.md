---
name: ship
description: Review, fix and ship the current exam-forge branch to GitHub. "/ship a" opens a pull request for the user to merge; "/ship b" opens the pull request and merges it automatically, then updates local main.
argument-hint: a | b
disable-model-invocation: true
---

# /ship — review → fix → approve → push

Mode: **$ARGUMENTS**

- `a` → push and open a pull request; the user merges it on GitHub.
- `b` → push, open a pull request, merge it automatically, update local `main`.
- Anything else (or empty) → ask the user whether they meant `a` or `b` and stop.

You (the main session) are the orchestrator.

## 0. Preconditions

- The current branch must **not** be `main`. If it is, stop and tell the user
  to run `/feature` first.
- If there are uncommitted changes, show them and ask whether to commit them
  into this branch first.
- Run `git fetch origin main`. If `main` has moved ahead, rebase this branch
  onto `origin/main`; if that conflicts, stop and ask the user.
- If `git diff origin/main...HEAD` is empty, there is nothing to ship. Stop.

## 1. Review loop (max 3 rounds)

Each round:

1. Launch the `verifier`. If it FAILs, send the failures to the `coder`,
   then verify again before reviewing.
2. Launch **three `reviewer` subagents in parallel**, one per focus:
   `correctness`, `rust-quality`, `spec-conformance`. (Skip
   `spec-conformance` if the diff touches no parsing, exam data or spec code.)
3. Merge their findings and remove duplicates.
4. If there are no `important` findings → the round is **approved**; go to step 2.
5. Otherwise send the `important` findings (and any cheap `minor` ones) to the
   `coder`, commit the fixes on the branch, and start the next round.

If round 3 still has `important` findings, stop. Show the user what remains
and ask whether to ship anyway, keep fixing, or stop.

## 2. Push and open the pull request

All GitHub calls use `gh api` (REST). `gh pr …` is avoided on purpose: it
uses GraphQL, which is blocked in Claude Code cloud sessions, while `gh api`
REST calls work both locally and in the cloud.

Repo coordinates:

```bash
repo="$(git remote get-url origin | sed -E 's#\.git$##; s#.*[:/]([^/]+)/([^/]+)$#\1/\2#')"   # e.g. domantas-tech/exam-forge
owner="${repo%%/*}"
branch="$(git branch --show-current)"
```

Push the branch (if the push stalls on negotiation, retry as
`git -c push.negotiate=true push -u origin "$branch"`):

```bash
git push -u origin "$branch"
```

Write the PR body to a temp file, then create the PR or update the existing
one:

```bash
body_file="$(mktemp)"   # write the PR body into this file

n="$(gh api "repos/$repo/pulls?head=$owner:$branch&state=open" --jq '.[0].number // empty')"

if [ -z "$n" ]; then
  # Create: prints the PR number, then its URL.
  gh api "repos/$repo/pulls" -f title="<title>" -f head="$branch" -f base=main \
    -f body="$(cat "$body_file")" --jq '.number, .html_url'
else
  # Update the existing PR instead of creating a new one.
  gh api -X PATCH "repos/$repo/pulls/$n" -f title="<title>" \
    -f body="$(cat "$body_file")" --jq .html_url
fi
```

After creating, set `n` to the PR number it printed; step 3 needs `$n`.
Use `-f` (raw string), not `-F`, so the title and body are never parsed as
numbers, booleans or `@file` references.

The PR body should contain: a summary of the change, the verifier result,
the review rounds and what was fixed, and any `minor` findings left open.
If a PR already exists for this branch, update it instead of creating a new one.

## 3. Finish

### Mode `a`
Stop. Give the user the PR link and tell them to merge it on GitHub. After
they merge, the next `/feature` will start from the updated `main`
automatically.

### Mode `b`
Run these in order:

1. **Merge** (squash):

   ```bash
   gh api -X PUT "repos/$repo/pulls/$n/merge" -f merge_method=squash \
     -f commit_title="<title> (#$n)" --jq .merged
   ```

   This must print `true`. If it fails (for example HTTP 405 "not mergeable"
   or 409 "head branch was modified"), or the merge is blocked by failing
   checks, conflicts or branch protection, stop and report why — never force
   it.

2. **Delete the remote branch** (best effort), while still on the feature
   branch:

   ```bash
   git push origin --delete "$branch"
   ```

   If this fails, continue anyway and tell the user they can click
   "Delete branch" on the PR page (give the PR link). Do not use the REST
   `DELETE repos/$repo/git/refs/...` endpoint; the proxy returns 403 for it.

3. **Update local `main`**:

   ```bash
   git checkout main
   git pull --ff-only origin main
   git branch -D "$branch"   # optional: squash merges leave the local branch behind
   ```

Confirm the merge succeeded, then tell the user: the PR link, that it is
merged, whether the remote branch was deleted, and that local `main` is up to
date.

## Never

- Never push directly to `main`, never force-push to `main`, and never merge
  with failing verifier results.
