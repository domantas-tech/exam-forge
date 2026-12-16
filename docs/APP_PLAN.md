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

- **Practice modes:** Exam mode (timed, no feedback until the end, uses
  `time_limit_minutes` / `pass_percent`), Practice mode (instant feedback
  and explanation after each question), Review mode (go through answers and
  explanations).
- **Section choice:** main exam, additional questions, or all; optional
  shuffling of question order (option order stays fixed, because options
  like "i and iv" depend on it).
- **Results:** score, pass/fail, per-question review, breakdown by
  learning objective and K-level when present.
- **History:** past attempts per exam, plus "retry only the questions I got
  wrong".
- **Library:** list, rename, delete and re-import exams.

## Open technical decisions

### Decided

- **GUI framework: egui/eframe 0.38 (glow renderer).** Pure Rust with no
  system webview, builds on Windows, macOS and Linux, and ships as a single
  offline binary. Immediate mode suits the crop tool (custom drawing via
  `Painter`); images are shown as textures and tables can use `egui_extras`
  later.

### Still open

- PDF rendering library for the crop tool and the compare screen (must work
  offline and be bundled with the app).
- Local storage format for the library and history.
