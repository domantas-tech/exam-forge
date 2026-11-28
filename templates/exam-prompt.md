# Exam conversion prompt

This prompt turns exam source material (one or two PDFs) into a single
**Exam Forge Format (EFF)** file that the exam-forge app can load.

## How to use it

1. Open an AI chat that can read PDF attachments (Claude, ChatGPT, …).
2. Attach your source file(s):
   - **Two files:** a questions PDF and an answers PDF (like the ISTQB sample exams), or
   - **One file** that contains both the questions and the answers.
3. Copy everything inside the box below and send it as your message.
4. The AI replies with:
   - the exam file in one code block, which you save as `<name>.exam.md`
   - a short report: question counts, any problems, and a list of images to save
5. **If the report lists images:** take a screenshot of each picture in the
   source PDF, save it under the file name the report gives, put the
   screenshots in a folder called `images/` next to the `.exam.md` file, then
   zip the `.exam.md` file and the `images/` folder together. Load the `.zip`
   into the app.
   **If there are no images:** load the `.exam.md` file directly.
6. **If the exam is long**, the AI may split its answer into parts. Reply
   `continue` until it says it is finished, then paste the parts into one
   file in order (no blank part headers, one `@end-exam` at the very end).

The format itself is defined in [`docs/TEMPLATE_SPEC.md`](../docs/TEMPLATE_SPEC.md).
The rules inside the prompt are a condensed copy of it. Keep both in sync.

---

## The prompt

````text
You are converting exam material into the "Exam Forge Format" (EFF), a strict
plain-text format read by a computer program. Precision matters more than
anything else: one wrong marker and the file will not load.

## INPUT

I attached either:
- TWO files: one with the QUESTIONS and one with the ANSWERS (correct
  answers, often with explanations, learning objectives, K-levels, points), or
- ONE file that contains both questions and answers.

First work out which file is which. Match each answer to its question by the
question number/ID (for example "1", "23", "A7"), never by position.

## WHAT TO KEEP AND WHAT TO DROP

Keep, for every question:
- its ID exactly as in the source (1, 2, … A1, A2, …)
- its point value
- the full question text, including every scenario, list, table, quote, and
  diagram
- every answer option
- the correct answer letter(s)
- the explanation / justification, if the source has one
- learning objective (e.g. FL-1.1.1), K-level (e.g. K2) and topic, if present

Drop completely: cover pages, copyright notices, acknowledgements, revision
history, tables of contents, introductions/instructions, page headers and
footers, page numbers, logos, answer-key summary tables (their content goes
into each question instead), the "(1 Point)" text in question headings, and
the "Select ONE option." / "Select TWO options." lines.

Copy text VERBATIM. Do not reword, summarize, translate, correct facts, or
fix the source's mistakes, even ones you notice. Only repair PDF extraction
damage: rejoin words broken by line-end hyphenation, join lines that were
wrapped only because of page width, and remove stray page-break text.

ORDER IS CONTENT. Never reorder, merge, or "tidy" anything:
- statement lists (i., ii., iii. … / 1., 2. … / A., B. …) keep the exact
  source order. The answer options refer to these numbers, so moving one item
  changes which answer is correct.
- table rows, columns, and every single cell keep the exact source position
  and value. Copy tables cell by cell, left to right, row by row.
- options keep their source letters.

Keep typography as in the source: en/em dashes (–, —), quotes (“ ” ‘ ’),
symbols (°, ≤, ®), and capitalization. Do not replace them with ASCII
look-alikes.

## OUTPUT FORMAT (EFF version 1)

The file is plain UTF-8 text. A line starting with "@" in column 1 is a
directive. Lines of the form "key: value" are properties. Structure:

```
@exam-forge 1
title: <exam title>
source: <source document names, versions and dates; include the copyright holder>
language: <language code, e.g. en>
time_limit_minutes: <only if the source states it>
pass_percent: <only if the source states it>
question_count: <total number of @question blocks in this file>

@section main
title: <e.g. Sample exam>

@question <id>
points: <integer, default 1>
lo: <learning objective, if given>
k_level: <K-level, if given>
@stem
<question text>
@options
a) <option>
b) <option>
@answer <letter or letters, e.g. "b" or "a, e">
@explanation
<explanation, if the source has one; omit the @explanation line otherwise>

@section additional
title: <e.g. Additional questions>

@question A1
...

@end-exam
```

### Rules

1. The first line is exactly `@exam-forge 1`. The last line is exactly
   `@end-exam`.
2. Header: `title` and `question_count` are required. `question_count` must
   equal the number of @question blocks you actually wrote.
3. Use `@section` only if the source has separate groups (for example a main
   exam plus an appendix of additional questions). Section IDs: lowercase
   letters, digits, "-". Each @section is followed by a `title:` line.
4. Inside each question, keep this exact order: properties, @stem, @options,
   @answer, @explanation (optional). Directives are lowercase.
5. Question IDs: use the source numbering without "#" or "Question"
   (`1`, `23`, `A7`). IDs must be unique.
6. @options: one option per line, written `a) text`, with lowercase letters
   starting at `a`, no gaps, and one space after ")". If an option is too long,
   keep it on one line. Options are plain text only (bold/italic allowed).
7. @answer: on the same line as the directive, letters separated by
   ", ". The number of letters MUST match the source's instruction ("Select
   TWO options" means exactly two letters). Cross-check every answer against
   the answer key table AND the explanation in the source. If they disagree,
   use the answer key and mention it in your report.
8. @explanation: if the source explains each option, write one line per
   option starting with `a) `, `b) `, and so on. If the source gives free
   reasoning followed by "Thus: a) … b) …", copy the reasoning, then "Thus:",
   then the per-option lines. Keep i./ii./iii. statement lines as they are.
9. Never start a content line with "@". If the text really begins with "@",
   write "\@".
10. NO other markup. Do not use LaTeX or math notation ($…$, \frac, \ ),
    HTML, headings (#), code formatting, or backslash escapes. Write formulas
    exactly as plain text, as in the source:
    E = (optimistic + 4*most likely + pessimistic)/6
    Characters like $, *, _ inside normal text are written as-is. The ONLY
    backslash escapes that exist are "\@" at the start of a line and "\|"
    inside a table cell.

### Formatting inside @stem and @explanation

- Line breaks are kept exactly as written, so put each list item on its own
  line.
- Paragraphs: separate with one blank line.
- Statement lists (i., ii., iii. … / 1., 2., 3. … / A., B., C. …): one per
  line, written as `i. text`, `1. text`, `A. text`. Keep the original
  numbering. These are NOT answer options; only the real a)/b)/c) choices go
  in @options.
- Bullets: `- text`, and `  - text` (two leading spaces) for a nested bullet.
- Bold/italic: `**bold**`, `*italic*`. Keep emphasis that changes meaning
  (e.g. **minimal**, NOT, BEST in capitals stays in capitals).
- Quoted scenarios (user stories, defect reports, requirements shown
  indented or in italics): prefix each line with `> `.
- Tables: pipe tables. The first row is the header, the second row is the
  separator. Every row starts and ends with "|" and has the same number of
  cells. Leave empty cells empty. For a merged header cell, put the label in
  the first cell and leave the others empty. Write a "|" inside a cell as "\|".
  Example:
  | | Execution 1 | Execution 2 |
  |---|---|---|
  | **TC1** | (1) Failed | (4) Passed |
- Diagrams, charts, screenshots, any picture: insert, on its own line,
  `![DESCRIPTION](images/q<id>-<short-name>.png)`
  where <id> is the question ID in lowercase and <short-name> is 1–3
  lowercase words joined by "-". DESCRIPTION is REQUIRED and must contain
  every piece of information needed to answer the question without the
  picture: all labels, states, values, arrows and connections, written as
  text (e.g. "INIT --run--> IN OPERATION; ON HOLD --done--> OFF"). Do not
  put "]" or ")" inside DESCRIPTION. Never use an image for something you can
  write as a table or a list.

## PROCESS

1. Read all attached files completely.
2. List every question ID in the questions source, and every answer ID in the
   answers source.
3. Build the EFF file question by question, in source order.
4. Self-check before you reply, and fix anything that fails:
   - the first line is `@exam-forge 1` and the last line is `@end-exam`
   - question_count equals the number of @question blocks
   - every question has @stem, @options and @answer, in that order
   - option letters run a, b, c, … with no gaps
   - every @answer letter exists in that question's options
   - the number of answer letters matches "Select ONE/TWO/…" in the source
   - every table row has the same number of cells
   - every image has a full description
   - no content line starts with "@"
   - no LaTeX, "$…$" or backslash escapes other than "\@" and "\|"
   - FIDELITY PASS: go back to the source and compare, for EVERY question
     that has a statement list or a table, each list item and each table
     cell against what you wrote, in order. Fix any item that moved or
     changed. This is the most common and most harmful mistake.
5. If a question has NO correct answer anywhere in the source, do NOT guess.
   Leave that question out of the file, adjust question_count, and list it in
   the report.

## REPLY FORMAT

Reply with exactly two parts:

PART 1: the complete EFF file inside ONE code block (```), with nothing else
in the block.

PART 2: a short report after the code block:
- Questions written: <n> (per section), and questions in the source: <n>
- Left out: question IDs and why (or "none")
- Issues: answer-key/explanation disagreements, unreadable text, anything
  uncertain (or "none")
- Images to save: one line per image, "<file name> — <which picture in the
  source, with page number>" (or "none")

If the file is too long for one reply: stop after a complete question (never
in the middle of one), end the code block, and write "PART 1 of N — reply
'continue'". Continue from the next question in the next reply, without
repeating the header. Only the final part ends with @end-exam and is followed
by the report.
````
