# Exam conversion prompt

This prompt turns exam source material (one or two PDFs) into a single
**Exam Forge Format (EFF)** file that the exam-forge app can load.

## How to use it

1. Open an AI chat that can read PDF attachments (Claude, ChatGPT, …).
2. Attach your source file(s). Use a model that reads PDFs well: in tests,
   Gemini copied the ISTQB sample faithfully, while ChatGPT invented two
   questions from memory. Always check the result in the app's review screen.
   Source file(s):
   - **Two files:** a questions PDF and an answers PDF (like the ISTQB sample exams), or
   - **One file** that contains both the questions and the answers.
3. Copy everything inside the box below and send it as your message.
4. The AI replies with:
   - the exam in one code block
   - a short report: question counts, table sizes, any problems, and a list
     of images
5. **Copy the AI's whole reply** and paste it into exam-forge
   (**Import → Paste exam**). The app finds the exam text, checks it, and
   saves it. You do not need to create any file. (Saving the code block as
   `<name>.exam.md` and opening it also works.)
6. **If the report lists images:** in the import screen, choose **Add
   pictures from PDF**, open the source PDF, go to the page the report names,
   and drag a box around the picture. The app saves it into the exam.
   Skipping this is fine: the exam then shows the text description instead.
7. **Check the review screen.** The app shows every question that has a
   table or a statement list next to the source PDF page. Compare them. AIs
   sometimes drop or swap numbers in tables, and the format checks cannot
   catch that.
8. **The whole exam comes in one reply.** If an AI runs out of reply space
   anyway, the app notices (the file has no `@end-exam`, or fewer questions
   than `question_count`) and tells you. Only then reply `continue` once and
   paste both replies into the app together; it joins them.

Until the app exists, save the code block as `<name>.exam.md` by hand.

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

SOURCE ONLY. Use ONLY the text of the attached files. You may have seen this
or a similar exam before (many sample exams are public): do NOT use anything
you remember. Never reconstruct, complete, or "fill in" a question, option,
answer, or explanation. If you cannot read part of the source, write nothing
for that question, leave it out, and list it under "Left out" in the report.
A shorter, correct file is far better than a complete file with even one
invented line.

Write the WHOLE exam in ONE reply. Do not stop to ask the user anything and
do not split the output into parts. While writing, work in batches of about
10 questions: before writing each batch, re-read those questions and their
answers in the source, so that every line comes from the source and not from
memory.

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
- before writing any table, COUNT the columns and rows in the source table
  and write that count down for yourself (e.g. "A20: 8 columns = 1 label +
  7 estimates, 3 data rows"). Every row you write must have exactly that many
  cells. Never drop, merge, or invent a cell to make rows fit.
- options keep their source letters.

Keep typography as in the source: en/em dashes (–, —), quotes (“ ” ‘ ’),
symbols (°, ≤, ®), and capitalization. Do not replace them with ASCII
look-alikes.

## OUTPUT FORMAT (EFF version 1)

The file is plain UTF-8 text. A line starting with "@" in column 1 is a
directive. Lines of the form "key: value" directly after @exam-forge,
@section or @question are properties; inside @stem, @options and
@explanation they are normal text. Never put any text after the @answer line
except inside @explanation.
Structure:

```
@exam-forge 1
title: <exam title>
source: <source document names, versions and dates; include the copyright holder>
language: <language code, e.g. en>
time_limit_minutes: <whole number of minutes only, e.g. 60; omit the line if not stated>
pass_percent: <whole number 1–100 only, no "%", e.g. 65; omit the line if not stated>
question_count: <total number of @question blocks in this file>

@section main
title: <e.g. Sample exam>

@question <id>
points: <integer, default 1>
lo: <learning objective; omit the line entirely if the source does not state it>
k_level: <K-level; omit the line entirely if the source does not state it>
topic: <chapter or topic; omit the line entirely if the source does not state it>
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
2. Header: `title` and `question_count` are required. `question_count` is
   the TOTAL number of @question blocks in the finished file. Decide it
   before you start writing (questions in the source minus any you will
   leave out). `time_limit_minutes` and `pass_percent` are whole numbers
   only. If the source gives several values (e.g. "60 minutes, 75 for
   non-native speakers"), use the standard (first) one and mention the
   others under "Issues" in the report.
3. The two @section blocks in the structure above are only an example.
   Use `@section` only if the source has separate groups (for example a main
   exam plus an appendix of additional questions). Section IDs: only
   lowercase ASCII letters a–z, digits 0–9 and "-". Each @section is followed
   by a `title:` line.
4. Inside each question, keep this exact order: properties, @stem, @options,
   @answer, @explanation (optional). Directives are lowercase.
5. Question IDs: use the source numbering without "#" or "Question"
   (`1`, `23`, `A7`). IDs must be unique and must not differ only in
   upper/lower case. IDs may contain only ASCII letters A–Z / a–z, digits
   0–9 and "-"; replace any other character, including non-ASCII letters,
   with "-" (e.g. "1.1" → "1-1", "A_3" → "A-3").
6. @options: one option per line, written `a) text`, with lowercase letters
   starting at `a`, no gaps, and one space after ")". If an option is too long,
   keep it on one line. Options are plain text only (bold/italic allowed).
   Each question has 2–10 options (letters a–j), and option text must not
   be empty. If the source breaks this, leave the question out and report
   it.
7. @answer: on the same line as the directive, lowercase letters in
   alphabetical order, separated by ", " (e.g. "a, e"). The number of
   letters MUST match the source's instruction ("Select TWO options" means
   exactly two letters). @answer must not list every option; if the source
   does, leave the question out and report it. Cross-check every answer
   against the answer key table AND the explanation in the source. If they
   disagree, use the answer key and mention it in your report.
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
    Characters like $, _ inside normal text are written as-is. In formulas,
    write "*" as-is too, UNLESS two "*" on one line enclose text with no
    space next to them (that would turn into italics): then write each of
    those "*" as "\*". For example "2*a*b" → write "2\*a\*b";
    "4*most likely + pessimistic" is fine as-is. The ONLY backslash escapes
    that exist are "\@" at the start of a line, "\|" inside a table cell,
    and "\*" for a literal "*".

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
  separator. Write every table row starting at the beginning of the line (no
  leading spaces). Every row starts and ends with "|" and has the same
  number of cells. Leave empty cells empty. For a merged header cell, put
  the label in the first cell and leave the others empty. Write a "|" inside
  a cell as "\|".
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
  put "]" inside DESCRIPTION. Put an image only on its own line, never
  inside a table cell or a quote (`> `) line. Never use an image for
  something you can write as a table or a list.

## PROCESS

1. Read all attached files completely.
2. List every question ID in the questions source, and every answer ID in the
   answers source.
3. Build the EFF file question by question, in source order.
4. Self-check before you reply, and fix anything that fails:
   - the first line is `@exam-forge 1` and the last line is `@end-exam`
   - question_count equals the total number of @question blocks
   - every question has @stem, @options and @answer, in that order
   - option letters run a, b, c, … with no gaps
   - every @answer letter exists in that question's options
   - the number of answer letters matches "Select ONE/TWO/…" in the source
   - every table row has the same number of cells
   - every image has a full description
   - no content line starts with "@"
   - no LaTeX, "$…$" or backslash escapes other than "\@", "\|" and "\*"
   - FIDELITY PASS: go back to the source and compare, for EVERY question
     that has a statement list or a table, each list item and each table
     cell against what you wrote, in order. Fix any item that moved or
     changed. This is the most common and most harmful mistake.
5. If a question has NO correct answer anywhere in the source, do NOT guess.
   Leave that question out of the file, adjust question_count, and list it in
   the report.

## REPLY FORMAT

Reply with exactly these two things and nothing else (no introduction):
1. ONE code block (```) containing the complete file, from `@exam-forge 1`
   to `@end-exam`. Nothing else inside the block.
2. The report below, after the code block.

Do NOT split the reply into parts, do NOT ask the user to "continue", and do
NOT stop early to check in. If you are cut off by a hard length limit
anyway and the user then writes "continue", reply with one code block that
restarts from the LAST `@question` line that appears in your previous
reply, even if that question looks complete (the app discards the earlier
copy). If your previous reply ended after a `@section` line but before that
section's first `@question`, restart from that `@section` line instead.
Never repeat any other `@section` line. If your previous reply contains no
`@question` or `@section` line at all, restart the whole file. The code
block ends with `@end-exam` and is followed by the report.

REPORT:
- Questions written: <n> (per section), and questions in the source: <n>
- Left out: question IDs and why (or "none")
- Tables: one line per table, "<question id>: <columns> columns × <rows>
  rows", counted from the SOURCE (so the user can spot-check them)
- Issues: answer-key/explanation disagreements, unreadable text, anything
  uncertain (or "none"). Only report what you can see in the source. Never
  guess at how the PDF is laid out or explain away a difference; if you are
  unsure about a value, say "uncertain: <question id>, <what>"
- Images to save: one line per image, "<file name> — <which picture in the
  source, with page number>" (or "none")
````
