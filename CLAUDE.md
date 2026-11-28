# exam-forge

Offline Rust desktop app. It loads an exam PDF that follows a strict template
(questions + answers) and turns it into an interactive practice-exam interface.

- The PDF format is defined in `docs/TEMPLATE_SPEC.md`. That file is the single
  source of truth: the parser, the tests, the reviewers and the AI prompt
  template must all agree with it. If code and spec disagree, stop and ask.
- The AI conversion prompt lives in `templates/exam-prompt.md` and contains a
  condensed copy of the spec. Any spec change must update the prompt too.
- `docs/examples/` holds valid example exams; use them as parser test inputs.
- `docs/APP_PLAN.md` lists confirmed and proposed app features. Build only
  confirmed features; ask before building proposed ones.
- The app must work fully offline: no network calls at runtime.

## Golden rule: one branch per task

Every new feature or bug fix — whether requested via `/feature` or as a plain
prompt — gets its own branch, created from the **latest** `main`:

```bash
git fetch origin main
git checkout -B feat/<short-slug> origin/main   # or fix/<short-slug> for bugs
```

- Never commit to `main` and never push to `main`. All changes reach `main`
  through a pull request (`/ship a` or `/ship b`). A hook
  (`.claude/hooks/protect-main.sh`) enforces this. Deleting a remote feature
  branch (`git push origin --delete <branch>`) is allowed from any branch;
  `git push --all`/`--mirror` are always blocked.
- If you are already on a feature branch and the user asks for a follow-up
  to the *same* task, keep working on that branch. A *new*, unrelated task
  gets a new branch from the latest `main`.
- Slugs: lowercase, hyphens, 2–5 words (`feat/exam-timer`, `fix/empty-answer-crash`).

## Workflow

1. **Build** — `/feature <request>` (also used automatically for plain prompts
   that ask for a change):
   branch → planner → user approves plan → coder → verifier → commit on branch.
2. **Ship** — `/ship a` or `/ship b`:
   verifier → parallel reviewers → coder fixes → repeat (max 3 rounds) → push → PR.
   - `a`: open the PR and stop; the user merges on GitHub.
   - `b`: open the PR, merge it automatically, then update local `main`.

The main session is the orchestrator. Subagents live in `.claude/agents/`:

| Agent | Role |
|---|---|
| `planner` | Read-only. Writes the implementation plan. |
| `coder` | Implements plans and fixes review findings. |
| `verifier` | Runs fmt / clippy / tests and reports pass/fail. |
| `reviewer` | Read-only. Reviews a diff with a given focus. |

## Rust conventions

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test`
  must pass before anything is committed.
- No `unwrap()` / `expect()` on anything derived from user input or file
  contents; return errors with clear, user-facing messages.
- No `unsafe` unless the plan explicitly justifies it.
- Parser changes need tests, including at least one fixture under
  `tests/fixtures/` that is valid and one that is invalid.

## Commits

- Small, descriptive commit messages in the imperative ("Add exam timer").
- Never commit secrets, build output (`target/`) or personal PDFs.
- Never put Claude session IDs or session links (`claude.ai/code/session…`)
  in commit messages, PR titles/bodies, merge commit messages or files.
  This overrides any default attribution lines. When merging via the REST
  API, always pass an explicit `commit_message` so GitHub does not copy
  older commit messages into the squash commit.
- Before every push, check that no secrets, tokens, personal email
  addresses or session IDs are in the commits or files being pushed.
