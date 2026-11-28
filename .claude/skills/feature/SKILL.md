---
name: feature
description: Build a new feature or fix a bug in exam-forge using the planner → coder → verifier subagent flow, on its own branch created from the latest main. Use for /feature, and whenever the user asks for a code change in a plain prompt.
argument-hint: <what to build or which bug to fix>
---

# /feature — plan, build and verify a change on its own branch

Request: **$ARGUMENTS**

You (the main session) are the orchestrator. Follow these steps in order.

## 1. Create the branch from the latest main

- Decide whether this is a feature (`feat/`) or a bug fix (`fix/`), and pick a
  short slug (2–5 words, lowercase, hyphens).
- Check `git status`. If there are uncommitted changes, stop and ask the user
  what to do with them.
- If the current branch is already a branch for *this same task*, stay on it.
  Otherwise:

  ```bash
  git fetch origin main
  git checkout -B <type>/<slug> origin/main
  ```

- Tell the user the branch name.

## 2. Plan

- Launch the `planner` subagent with the full request and any relevant
  context from the conversation.
- Show the user the plan and **wait for their approval**. Do not continue
  until they approve. If they ask for changes, re-run the planner (or adjust
  the plan yourself if the change is small) and ask again.
- If the plan lists open questions, ask them now.

## 3. Build

- Launch the `coder` subagent with the approved plan (paste it in full).

## 4. Verify (up to 3 attempts)

- Launch the `verifier` subagent.
- If the verdict is FAIL, send the failures to the `coder` and verify again.
- After 3 failed attempts, stop and show the user the remaining failures.

## 5. Commit on the branch

- Review `git status` / `git diff --stat` yourself: no `target/`, secrets
  or unrelated files.
- Commit on the feature branch with a clear message. **Do not push.**

## 6. Report

Tell the user, briefly:
- the branch name
- what changed (a few bullets)
- the verifier result
- next step: `/ship a` (open a PR for them to merge) or `/ship b` (open a PR
  and merge it automatically)
