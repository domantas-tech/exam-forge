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

Each Bash tool call starts a fresh shell, so shell variables do not carry
over from one command to the next. First run this **one** command, which
prints the values every later command needs:

```bash
git remote get-url origin | sed -E 's#/$##; s#\.git$##; s#.*[:/]([^/]+)/([^/]+)$#\1/\2#'; git branch --show-current
```

It prints `<owner>/<repo>` (e.g. `domantas-tech/exam-forge`) and then
`<branch>`. In every command below, fill in the literal values printed above
in place of `<owner>`, `<repo>`, `<branch>` and `<n>`; do not use shell
variables. The protect-main hook blocks push commands that contain `$`.

Push the branch (if the push stalls on negotiation, retry as
`git -c push.negotiate=true push -u origin <branch>`):

```bash
git push -u origin <branch>
```

Write the PR body with the **Write tool** (not a heredoc or `echo` through
Bash: PR bodies mention main, and the hook may block such commands), into a
file outside the repo, e.g. `<scratchpad>/pr_body.md` in the session
scratchpad directory. Then find, create or update the PR with separate
commands:

1. **Find** an open PR for this branch; this prints its number, or nothing:

   ```bash
   gh api "repos/<owner>/<repo>/pulls?head=<owner>:<branch>&state=open" --jq '.[0].number // empty'
   ```

2. If it printed nothing, **create** the PR. This prints the PR number, then
   its URL; read the PR number `<n>` from this output:

   ```bash
   gh api "repos/<owner>/<repo>/pulls" -f title="<title>" -f head="<branch>" -f base=main \
     -f body="$(cat <scratchpad>/pr_body.md)" --jq '.number, .html_url'
   ```

3. If it printed a number `<n>`, **update** that PR instead of creating a new
   one:

   ```bash
   gh api -X PATCH "repos/<owner>/<repo>/pulls/<n>" -f title="<title>" \
     -f body="$(cat <scratchpad>/pr_body.md)" --jq .html_url
   ```

The `$(cat …)` above is allowed: it is in a `gh api` command, not a push.
Step 3 needs the PR number `<n>`.
Use `-f` (raw string), not `-F`, so the title and body are never parsed as
numbers, booleans or `@file` references.

The PR body should contain: a summary of the change, the verifier result,
the review rounds and what was fixed, and any `minor` findings left open.
It must not contain session IDs or session links. Keep the words
"git push" / "git commit" out of the PR title: the protect-main hook would
read the `gh api` call as a push and block it.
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
   gh api -X PUT "repos/<owner>/<repo>/pulls/<n>/merge" -f merge_method=squash \
     -f commit_title="<title> (#<n>)" \
     -f commit_message="<2-5 line summary of the change>" --jq .merged
   ```

   Always pass `commit_message`. Without it GitHub copies every branch
   commit message into the squash commit, including WIP messages and any
   attribution lines. It must not contain session IDs or session links.

   This must print `true`. If it fails (for example HTTP 405 "not mergeable"
   or 409 "head branch was modified"), or the merge is blocked by failing
   checks, conflicts or branch protection, stop and report why — never force
   it.

2. **Delete the remote branch** (best effort), while still on the feature
   branch:

   ```bash
   git push origin --delete <branch>
   ```

   If this fails, continue anyway and tell the user they can click
   "Delete branch" on the PR page (give the PR link). Do not use the REST
   `DELETE repos/<owner>/<repo>/git/refs/...` endpoint; the proxy returns 403 for it.

3. **Update local `main`**:

   ```bash
   git checkout main
   git pull --ff-only origin main
   git branch -D <branch>   # optional: squash merges leave the local branch behind
   ```

Confirm the merge succeeded, then tell the user: the PR link, that it is
merged, whether the remote branch was deleted, and that local `main` is up to
date.

## Never

- Never push directly to `main`, never force-push to `main`, and never merge
  with failing verifier results.
