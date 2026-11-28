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

```bash
git push -u origin <branch>
gh pr create --base main --head <branch> --title "<title>" --body "<body>"
```

The PR body should contain: a summary of the change, the verifier result,
the review rounds and what was fixed, and any `minor` findings left open.
If a PR already exists for this branch, update it instead of creating a new one.

## 3. Finish

### Mode `a`
Stop. Give the user the PR link and tell them to merge it on GitHub. After
they merge, the next `/feature` will start from the updated `main`
automatically.

### Mode `b`
```bash
gh pr merge <number> --squash --delete-branch
git checkout main
git pull --ff-only origin main
```

Confirm the merge succeeded, then tell the user: the PR link, that it is
merged, and that local `main` is up to date. If the merge is blocked (failing
checks, conflicts, branch protection), stop and report why — do not force it.

## Never

- Never push directly to `main`, never force-push to `main`, and never merge
  with failing verifier results.
