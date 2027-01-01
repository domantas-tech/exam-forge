# exam-forge — App Plan

Living plan for what the app does. Features marked **confirmed** were agreed
with the owner; **proposed** items are suggestions still to be confirmed
before they are built. The file format is defined in `TEMPLATE_SPEC.md`.

## Confirmed

### 1. Import → Paste exam
The user copies the AI's whole reply and pastes it into the app. No file
saving needed, works with any AI chat (Gemini, ChatGPT, Claude…).

- Extract the EFF text from the pasted reply as defined in TEMPLATE_SPEC
  §2.1, including recovery of replies that were cut off and continued.
- Validate and show all errors/warnings with line numbers (TEMPLATE_SPEC §5),
  with the offending text, before anything is saved.
- On success, store the exam in the app's library (offline, local disk).
- Opening `.md`, `.zip` and `.pdf` files remains supported.

Status: built, with a file dialog and drag and drop. A `.zip` brings its
pictures along. A `.pdf` must be an exam saved or printed as a PDF; the app
explains what to do when the original exam PDF is opened instead.

### 2. Add pictures from PDF (crop tool)
AI chats cannot hand back images, so the app gets them from the source PDF.

- The import screen lists every image reference in the exam: file name,
  question, and text description, with a status (missing / added).
- "Add from PDF": open the source PDF inside the app, jump to a page, drag a
  rectangle around the picture, confirm. The app saves the crop under the
  referenced file name inside the exam's package, encoded as PNG or JPEG
  according to the file extension.
- Re-crop or remove at any time. Images stay optional: a question with a
  missing image shows its text description instead.
- Fully offline: PDF pages are rendered locally.

Status: built. The list is on the exam's own page, which opens right after
an exam is added, so pictures can also be added later. Pictures are stored in
the library database.

### 3. Compare with source (review screen)
Real conversion runs showed that AIs can produce a file that passes every
format check yet has swapped or missing table cells and reordered statement
lists, and their reports can even explain the mistakes away. The app cannot
detect this by itself, so it helps the user check:

- After import, list every question that contains a table, a statement list
  (i./1./A.) or an image, since these are the risky ones.
- Show each question rendered from the exam next to the matching source PDF
  page (the user picks the page once; the app remembers it per question).
- Mark each as "checked". Allow quick inline fixes of a cell or a line,
  re-validated on save.

Status: built. "Compare with source" is on the exam's own page. It can also go
through all questions, not only the risky ones. A fix edits the text of one
question and is saved only if the whole exam is still valid. The built-in
exam can be compared but not changed.

### 4. Library
The app keeps the user's exams in a local library and opens on it.

- A side menu (Library, Import, Settings, About); the Library is the
  default screen.
- Stored in a local SQLite database in the platform data folder; works
  fully offline.
- List, open and delete exams. Each entry shows its title, number of
  questions, time limit, pass mark and source.
- The built-in ISTQB CTFL v4.0 Sample Exam A excerpt
  (`docs/examples/istqb-ctfl-sample-a-excerpt.md`) ships with the app, is
  always listed first and cannot be deleted. User exams follow,
  sorted by title.

### 5. Practice mode
Instant-feedback practice over all questions of an exam, in file order.

- One question at a time with progress ("Question 3 / 6"), the stem and its
  options; the hint "Select ONE option", "Select TWO options", and so on
  (TEMPLATE_SPEC §3.7) tells how many to pick.
- "Check" locks the answer, marks the correct options green and a wrong
  pick red, and shows the explanation with its per-option notes.
- Previous / Next, then a score screen: points, percent, pass/fail when the
  exam has a pass mark (judged on the first section only, TEMPLATE_SPEC
  §3.3; other sections are scored separately), and how each question
  went. Scoring follows TEMPLATE_SPEC §3.7 (exact set only, no partial
  credit; unchecked questions earn nothing). "Retry" starts again.

### 6. Results: per-question review
Look back at the answers from the results screen, after practice and after
exam mode alike.

- Every question in the results can be clicked and opens a read-only review:
  the question with its tables and pictures, what the user picked, the correct
  answer and the explanation, in the same colours as practice after "Check".
  Unanswered questions say "Not answered".
- "Previous", "Next" and "Back to results". Going back keeps the results as
  they were.
- "Only wrong and unanswered" limits both the list and Previous / Next. If
  everything was right, the app says so.

Status: built. The screens show a finished attempt and do not need a running
session, so saved attempts use them too.

### 7. Exam mode
"Start exam" on the exam's own page simulates the real exam.

- Only the first section, which is the real exam (TEMPLATE_SPEC §3.3). Other
  sections stay practice only.
- Free movement between questions, also through a list of question numbers
  that shows which ones are answered. Answers can be changed until the end,
  and nothing shows whether they are right.
- The remaining time (`time_limit_minutes`) is always visible and stands out
  in the last 5 minutes. At zero the exam ends by itself and is scored.
  Without a time limit, the elapsed time is shown instead.
- "Finish exam" asks first and says how many questions are unanswered.
  Leaving the exam or closing the app asks first too.
- The results show points, percent, passed or not passed, the time used and
  how each question went. Scoring follows TEMPLATE_SPEC §3.7. A question with
  too few options picked counts as unanswered and earns nothing.

Status: built. Leaving an exam pauses it (feature 9).

### 8. History: past attempts per exam
Every finished practice or exam is saved automatically, so the user can see
their progress.

- Saved: date, mode, points of the main exam, percent, passed or not, the time
  used (exam mode only) and, per question, its ID, what was picked and how it
  went. Leaving without finishing adds nothing to the history (see feature
  9), and neither does an attempt without a single answer.
- The exam's own page lists the attempts, newest first, with the best and the
  latest result. The library list shows the latest result of each exam.
  Practising mistakes (feature 10) is listed but is never the best or latest
  result.
- Clicking an attempt opens it in the results and review screens (feature 6).
- One attempt or all attempts of an exam can be deleted; both ask first.
  Deleting an exam deletes its attempts. The built-in exam keeps its attempts
  when an app update changes its text.
- An attempt keeps the exam text it was taken with, once per version of the
  text. Old attempts show their questions and score as they were, and the
  review says when a question was changed or removed since then.
- If saving fails, the app says so and still shows the results.

Status: built.

### 9. Continue later
The user can stop in the middle of a practice or exam and continue later.

- Progress is saved after every answer and every move to another question, so
  nothing is lost by leaving, closing the app or a crash. During an exam the
  used time is also saved every 10 seconds.
- One unfinished session per exam. The exam's page shows "Continue (question
  12 of 40)" and "Start again", and the library list marks the exam as "In
  progress".
- Continuing brings back the mode, the position, every picked option and which
  questions were checked. The clock of an exam stands still in between.
- "Start again", or starting another mode, asks first, because the old
  progress is lost. So does "Retry" when the finished attempt could not be
  saved to the history.
- If a question was changed in the meantime, only its answer is cleared.
  Removed questions are skipped. Damaged progress offers a fresh start.
  If the library only fails for the moment, the app offers to try again and
  asks before replacing anything.
- Finishing removes the unfinished session and adds one attempt to the history,
  both or neither.

Status: built for practice, exam mode and practising mistakes.

### 10. Practise my mistakes
Practise only the questions that went wrong.

- On the results screen, also for an old attempt: the wrong and unanswered
  questions of that attempt.
- On the exam's page: every question whose most recent answer, over all saved
  attempts, was wrong. Unanswered questions do not count here. A right answer
  removes a question from the list, and a wrong one brings it back. The list is
  worked out from the history, not stored.
- It works like practice and shows the questions' original numbers. Without
  mistakes, the button is not clickable and says why.
- The results show how many mistakes were fixed, without passed or not passed.
  The attempt is saved in the history as "Mistakes".
- Questions that are no longer in the exam are skipped.

Status: built.

## Proposed (to confirm)

- **Automatic source check (extends feature 3):** the user attaches the
  source PDF(s) at import. The app extracts their text offline and checks
  every question against it: stem, each option, each table cell, and every
  number must appear in the source, in the same order. Questions that don't
  match are flagged red, with the differing words highlighted, and shown
  first in the compare screen. This would have caught every error seen in
  testing: swapped and missing table cells (Gemini, A20), reordered
  statements (Gemini, A23), and invented questions and explanations
  (ChatGPT, Q5–Q10). Explanations are checked too, since AIs paraphrase them.
  Limits: scanned (image-only) PDFs have no text to compare against, and
  text inside diagrams can't be checked.

- **Review mode (extends feature 5):** go through answers and explanations.
- **Section choice:** main exam, additional questions, or all; optional
  shuffling of question order (option order stays fixed, because options
  like "i and iv" depend on it).
- **Results (extends feature 6):** breakdown by learning objective and
  K-level when present.
- **Library (extends feature 4):** rename and re-import exams.

## Open technical decisions

### Decided

- **GUI framework: egui/eframe 0.38 (glow renderer).** Pure Rust with no
  system webview, builds on Windows, macOS and Linux, and ships as a single
  offline binary. Immediate mode suits the crop tool (custom drawing via
  `Painter`); images are shown as textures and tables can use `egui_extras`
  later.
- **Local storage: SQLite via `rusqlite` (bundled) in the platform data
  folder.** The raw EFF text is stored and re-parsed when an exam is
  opened, so the parser stays the single source of truth. The schema is
  versioned with `PRAGMA user_version`; a library from a newer app version
  is refused rather than changed.

- **PDF rendering: `hayro`.** Pure Rust and permissively licensed, so it is
  compiled into the app with no extra files to ship. Used by the crop tool
  and later by the compare screen.

### Still open

Nothing at the moment.
