# Exam Forge Format — Specification v1

This document defines the **only** file format exam-forge accepts. It is the
single source of truth for the parser, the tests, the reviewers, and the AI
conversion prompt (`templates/exam-prompt.md`). If any of those disagree with
this document, this document wins.

- Format version: **1**
- Short name: **EFF** (Exam Forge Format)
- Full worked example: [`docs/examples/istqb-ctfl-sample-a-excerpt.md`](examples/istqb-ctfl-sample-a-excerpt.md)

---

## 1. Why this format looks the way it does

The format was derived from real source material: the ISTQB CTFL v4.0
Sample Exam A (a *Questions* PDF and a separate *Answers* PDF). That material
contains everything the format has to cover:

| Found in the source | How EFF handles it |
|---|---|
| Numbered questions, including an appendix with IDs like `A1`…`A26` | `@question <id>` with free-form IDs; `@section` groups main vs. additional questions |
| Point value per question | `points:` property |
| Options `a)`–`d)`, sometimes `a)`–`e)` | `@options` block, letters `a`, `b`, `c`, … |
| "Select ONE option" / "Select TWO options" | Derived from the number of letters in `@answer` |
| Roman-numeral statement lists (i–v) and matching lists (1–4 / A–D) | Kept as plain lines inside `@stem`; line breaks are preserved |
| Tables (test runs, decision tables, test-case lists) | Pipe tables inside `@stem` |
| Quoted text (user stories, defect reports) | `> ` quote lines |
| Diagrams (state-transition diagram) | Image reference + mandatory text description |
| Correct answer(s) in a separate file / answer-key table | `@answer` line, merged into the same question |
| Per-option justifications, or free reasoning followed by "Thus: a) … d) …" | `@explanation` block |
| Learning objective (`FL-1.1.1`) and K-level (`K1`–`K3`) | `lo:` and `k_level:` properties |
| Cover page, copyright, revision history, table of contents, page headers/footers | **Not** part of the file. The converter drops them. |

The format is plain UTF-8 text with line-based markers. That makes it easy
for an AI to write, easy for a person to read and fix, and 100% reliable to
parse.

---

## 2. Packaging — what the user loads into the app

| Package | Contents | When to use |
|---|---|---|
| **Pasted text** | The AI's whole reply, pasted into the app | The normal way to import. The app extracts the EFF text from the reply (see §2.1), validates it, and stores it as a package itself. |
| **Single file** | One `.md` file | The exam has no images. |
| **Zip package** | One `.zip` containing exactly one `.md` file at its root, plus an `images/` folder | The exam references images. |
| **PDF (optional)** | The `.md` content saved or printed as a PDF | Supported for convenience. The app extracts the text and parses it the same way. Images are **not** loaded from PDFs; the app shows the image's text description instead and warns the user. **Limitations:** PDF text extraction can lose leading indentation (option continuation lines, nested bullets) and adds page headers and footers. The app strips repeated header/footer lines, but the user should prefer `.md` or pasted text. |

The recommended file name is `<something>.exam.md`, but any `.md` name works.
The app detects the format by its first line (see §3.1), not by the file name.

### 2.1 Extracting EFF from pasted text

AI replies wrap the exam in chat text and code fences, and a reply that hits
a length limit is cut off and continued in the next reply. When text is
pasted, the app:

1. **Splits the text into segments.** A line that starts with ```` ``` ````
   is a *fence line*.
   - A fence line with an info string (text after the backticks, for
     example ```` ```text ````) **always** opens a new segment. If a segment
     is open, it is closed first.
   - A bare ```` ``` ```` closes the current segment if one is open, and
     opens a new one if none is open. Exception: if the next non-blank line
     after it starts with `@` (a directive), it closes the current segment
     (if one is open) and opens a new one.
   - The end of the input closes any open segment.

   Rationale: a reply that is cut off by a length limit never sends its
   closing fence, so the opening fence of the continuation must not be
   mistaken for a close.
2. **Unfenced input.** If the pasted text contains no fence lines at all,
   the whole text is one segment. It is split further just before every
   line that is exactly `@question <id>` or `@section <id>` whose ID already
   appeared earlier, and before every `@exam-forge <n>` line after the
   first, so such a repeated block is still eligible for cut-off recovery
   (step 5).
3. **Drops text outside segments.** Only lines inside segments are kept;
   everything outside them (chat text, reports, "continue") and the fence
   lines themselves are dropped. Each kept line remembers the index of its
   segment.
4. **Trims to the exam.** Keeps everything from the first line that matches
   `@exam-forge <n>` (any `<n>`, so that E02 can be reported) to the last
   line that is exactly `@end-exam`. If either line is missing, nothing is
   trimmed on that side and parsing reports E01 or E03.
5. **Cut-off recovery.** A segment that does not contain `@end-exam` is
   *truncated*. If a `@question` or `@section` block with ID X appears in a
   truncated segment and a block with the same ID X appears again in a
   later segment, the earlier block and everything after it up to the end
   of that truncated segment are discarded, and the app shows notice W06
   naming the ID. The same applies to the file header: if a truncated
   segment contains an `@exam-forge <n>` line and a later segment contains
   another one, the earlier segment is discarded from its `@exam-forge`
   line to its end (W06, "file header"). Any other duplicate ID is still
   error E07.
6. Parses the result as a normal EFF file. All validation rules apply.

Limitation: leftover chat text inside a segment cannot always be told apart
from real content. Text that lands outside a content block is reported as
E19 (§3.1); text that lands inside a `@stem` or `@explanation` becomes part
of that question. This is why the prompt forbids any text inside the code
block other than the file.

Images are added afterwards in the app by cropping them from the source PDF;
they are stored under the file names the image references use.

---

## 3. File structure

```
@exam-forge 1                ← signature line (required, first non-blank line)
title: …                     ← header properties
…

@section <id>                ← optional; groups questions
title: …

@question <id>               ← one block per question
points: 1
lo: …
k_level: …
@stem
…question text…
@options
a) …
b) …
@answer b
@explanation
…optional explanation…

@question <id>
…

@end-exam                    ← required last line
```

### 3.1 General rules

- Encoding: **UTF-8**. A leading byte-order mark is ignored. Line endings may
  be LF or CRLF.
- A **directive** is a line that starts with `@` in the very first column.
  Directives are lowercase. Nothing else may start with `@` in column 1. If a
  content line must begin with a literal `@`, write `\@`; the app shows `@`.
- A **property** is a line matching `^[a-z][a-z0-9_]*:[ \t]`, or a key
  followed by `:` and the end of the line (`^[a-z][a-z0-9_]*:$`). Properties
  are recognised **only** in three places: (a) the header, (b) right after
  `@section`, and (c) right after `@question`, before `@stem`. Inside
  `@stem`, `@options` and `@explanation` such lines are ordinary content, so
  lines like `Thus:`, `TC1: test, done` or `note: x` are fine there.
- **Stray text** is error E19. Any non-blank line that is neither a
  directive nor a property is E19 when it appears in: the header (after the
  signature line, before the first `@section` or `@question`); after a
  `@section`'s properties, before the next directive; between a
  `@question`'s properties and `@stem`; or after the `@answer` line when no
  `@explanation` follows, up to the next directive (properties are not
  recognised there, so a `key: value` line there is E19 as well).
- Blank lines between blocks are ignored. Blank lines *inside* `@stem` and
  `@explanation` are paragraph breaks. Blank lines inside `@options` are
  ignored.
- Leading and trailing whitespace on a property value is trimmed.
- The first non-blank line must be exactly `@exam-forge 1`. A different
  version number is rejected with a "made for a newer version" error.
- The file must contain a line that is exactly `@end-exam`; if it does not,
  the file is rejected with E03. This catches files that were cut off, for
  example when an AI ran out of output space. Non-blank text after
  `@end-exam` is ignored with warning W07.

### 3.2 Header properties

These come straight after the signature line.

| Key | Required | Value | Example |
|---|---|---|---|
| `title` | **yes** | Free text, max 200 characters | `ISTQB CTFL v4.0 — Sample Exam A` |
| `source` | no | Where the content came from, including version or date | `ISTQB CTFL v4.0 Sample Exam A, Questions + Answers v1.7 (2025-04-01)` |
| `language` | no | Language code (BCP-47) | `en` |
| `time_limit_minutes` | no | Positive integer | `60` |
| `pass_percent` | no | Integer 1–100 | `65` |
| `question_count` | **yes** | Total number of `@question` blocks in the file | `66` |
| `description` | no | One line of free text | `Official sample exam with 26 additional questions` |

Unknown header keys produce a **warning** (not an error) and are ignored, so
newer files still open in older app versions.

### 3.3 `@section <id>`

Optional. Groups the questions that follow it, up to the next `@section`.
Questions before the first `@section` belong to an implicit section `main`.
An explicit `@section main` later in the file is a duplicate (E07), unless
no questions came before it; in that case it simply names the implicit
section.

- `<id>`: lowercase letters, digits and `-`, unique in the file (for example
  `main`, `additional`).
- Properties:

| Key | Required | Value |
|---|---|---|
| `title` | **yes** (E04 if missing) | Shown in the app, for example `Additional questions` |

The app lets the user practise one section or all of them. The time limit and
pass mark apply to the first section, which is treated as the "real" exam.

### 3.4 `@question <id>`

- `<id>`: letters, digits and `-`, unique in the whole file. Use the source's
  numbering (`1`, `2`, … `A1`, `A2`, …).
- IDs are case-sensitive for uniqueness (they are kept and shown exactly as
  written), but two IDs that differ only in case (for example `a1` and `A1`)
  are an error (E07), because image file names use the lowercased ID.
- Properties (all optional):

| Key | Value | Default |
|---|---|---|
| `points` | Positive integer | `1` |
| `lo` | Learning objective, free text | — |
| `k_level` | Knowledge level, free text (for example `K2`) | — |
| `topic` | Chapter or topic name, free text | — |

- Then, in this order:
  1. `@stem` — **required**
  2. `@options` — **required**
  3. `@answer` — **required**
  4. `@explanation` — optional

### 3.5 `@stem`

The question text, including any scenario, lists, tables, quotes and images.
Do **not** include the question number, the point value, or the
"Select ONE option" instruction; the app adds those itself.

Content uses the formatting rules in §4.

### 3.6 `@options`

One option per line:

```
a) First option text
b) Second option text
```

- Letters are lowercase, start at `a`, and run in order with no gaps.
- 2 to 10 options.
- Format: letter, `)`, one space, text. Text must not be empty.
- An option that is too long for one line may continue on following lines
  that are indented by at least two spaces. Continuation lines are joined to
  the option with a single space.
- Blank lines inside `@options` are ignored. Any other non-blank line that
  is neither an `x) text` option line nor a continuation line (indented by at
  least two spaces) is E10.
- Options are plain text with `**bold**` and `*italic*` only (no tables,
  images or lists). The emphasis and `\*` rules of §4 apply.

### 3.7 `@answer <letters>`

A single line, on the same line as the directive:

```
@answer c
@answer a, e
```

- One or more lowercase letters `a`–`j`, separated by commas with optional
  spaces around them: `[a-j](\s*,\s*[a-j])*`. Order does not matter.
  Uppercase letters, a trailing comma, or letters separated only by spaces
  (`a e`) are E11.
- Every letter must exist in `@options`. No duplicates.
- Fewer letters than there are options.
- The number of letters is how many options the user must pick. One letter
  shows "Select ONE option", two letters shows "Select TWO options", and so on.
- Scoring: a question earns its `points` only if the user picks **exactly**
  the correct set. There is no partial credit, which matches the ISTQB rules.

### 3.8 `@explanation`

Optional. Shown after the user answers, or in review mode. Content follows the
formatting rules in §4.

If you want per-option explanations, start lines with the option letter in the
same `a) ` form. The app then shows each one next to its option:

- A line that starts with `x) `, where `x` is one of this question's option
  letters, begins that option's explanation.
- The following lines continue it as long as they are not blank and do not
  start with another `y) `. A blank line ends it.
- A line of the same form whose letter (`a`–`j`) is not one of the
  question's options is shown as ordinary text, with warning W05.
- Free reasoning lines that happen to start with `a) ` (or another option
  letter) are treated as per-option lines too. This is an accepted
  limitation.

```
@explanation
a) Is not correct. Estimating the test effort is part of test planning
b) Is correct. This is an example of defining test conditions
```

Free reasoning can come first, followed by per-option lines:

```
@explanation
E = (optimistic + 4*most likely + pessimistic)/6
E = (2+(4*11)+14)/6 = 10

Thus:
a) Is not correct
b) Is not correct
c) Is not correct
d) Is correct
```

### 3.9 `@end-exam`

Must be the last non-blank line. Nothing after it is read; if non-blank
text follows it, the app ignores that text and shows warning W07. A file
without any `@end-exam` line is rejected with E03.

---

## 4. Content formatting (in `@stem` and `@explanation`)

A small, fixed subset of Markdown. Anything not listed here is shown as plain
text, exactly as written. In particular there is **no** LaTeX/math markup
(`$…$` is shown literally), no HTML, no headings, and no backslash escapes
other than `\@` (line start), `\|` (inside a table cell) and `\*` (literal
`*`, see below). A `\` anywhere else is shown as a literal backslash.

**Emphasis** is recognised strictly. `**x**` (bold) and `*x*` (italic) are
emphasis only when the opening delimiter is followed by a non-space
character, the closing delimiter is preceded by a non-space character, and
both are on the same line. Every other `*` is shown literally, so
`4*most likely + pessimistic` needs no escaping. Where a `*` would otherwise
form emphasis, write `\*`: `2\*a\*b` shows `2*a*b`. `\*` is always shown as
`*` and never opens or closes emphasis.

| Element | Syntax | Notes |
|---|---|---|
| Paragraph | Text lines separated by a blank line | — |
| Line break | A new line | **Line breaks are kept as written.** The app never re-flows text, so statement lists like `i.`, `ii.`, `1.`, `A.` look exactly as written. |
| Bullet | `- ` at the start of the line; `  - ` (two spaces) for one nested level | — |
| Bold / italic | `**bold**`, `*italic*` | Strict rules, see above |
| Literal `*` | `\*` | Only needed where the `*` would otherwise form emphasis |
| Quote | `> ` at the start of each line | For quoted scenarios: user stories, defect reports, requirements |
| Table | Pipe table, see §4.1 | — |
| Image | `![description](images/file.png)` on its own line, see §4.2 | — |
| Literal `@` at line start | `\@` | See §3.1 |

### 4.1 Tables

```
|     | Execution 1 | Execution 2 | Execution 3 |
|-----|-------------|-------------|-------------|
| TC1 | (1) Failed  | (4) Passed  | (7) Passed  |
| TC2 | (2) Passed  | (5) Failed  | (8) Passed  |
```

- Every row starts and ends with `|`.
- Row 1 is the header row. Row 2 is the separator: cells made of `-`
  (optionally with `:` for alignment).
- Every row has the same number of cells. Cells may be empty.
- Merged cells are not supported. Write a merged header as one cell followed
  by empty cells, or put the merged label in the sentence above the table.
- `|` inside a cell is written as `\|`.

### 4.2 Images

```
![State transition diagram. States: INIT, DEBUG MODE, IN OPERATION, ON HOLD, OFF. Transitions: INIT --test--> DEBUG MODE; INIT --run--> IN OPERATION; IN OPERATION --error--> DEBUG MODE; DEBUG MODE --done--> OFF; IN OPERATION --pause--> ON HOLD; ON HOLD --resume--> IN OPERATION; ON HOLD --done--> OFF.](images/q23-state-diagram.png)
```

- Must be alone on its own line. An image reference that is not alone on its
  line, or that is inside a table cell or a quote, is shown as plain text
  (warning W08).
- Syntax: the description ends at the first `]`, so it must not contain
  `]`. The path is everything between `](` and the final `)` at the end of
  the line; it must not contain spaces or `)`.
- **The description is required** and must contain all the information needed
  to answer the question without seeing the picture: every label, value,
  arrow and connection. The app shows the description when the image file is
  missing, when the exam was loaded from a PDF, and to screen readers.
- Path: relative, inside `images/`, no `..`, no absolute paths, no URLs.
- File types: `.png`, `.jpg`, `.jpeg` (matched case-insensitively, so
  `.PNG` works too). Max 5 MB per image.
- Recommended name: `q<question-id>-<short-name>.png`, lowercase.
- Images are allowed in `@stem` and `@explanation`, not in `@options`.
- If a single-file `.md` exam (no zip) contains image references, the app
  loads it, shows the descriptions in place of the images, and warns once.

---

## 5. Validation

The app validates the whole file before starting an exam. **Errors** stop
loading and are all listed together, each with its line number. **Warnings**
are shown but loading continues.

### 5.1 Errors

| Code | Rule |
|---|---|
| E01 | First non-blank line is not `@exam-forge <n>` |
| E02 | Format version is not supported (higher than this app knows) |
| E03 | No line is exactly `@end-exam` (file probably truncated) |
| E04 | Required header or section property missing (header: `title`, `question_count`; section: `title`) |
| E05 | `question_count` does not match the number of `@question` blocks |
| E06 | Unknown directive (a line starting with `@` that is not listed in §3) |
| E07 | Duplicate section ID or question ID (including question IDs that differ only in case, and a duplicate that cut-off recovery in §2.1 does not resolve), or ID with invalid characters |
| E08 | Question is missing `@stem`, `@options` or `@answer`, or they are out of order |
| E09 | Empty `@stem` |
| E10 | Fewer than 2 or more than 10 options, letters not in order, empty option text, or a non-blank line in `@options` that is neither an option line nor a continuation line |
| E11 | `@answer` is empty or does not match the grammar in §3.7 (for example uppercase letters, a trailing comma, letters separated only by spaces), uses a letter not in `@options`, repeats a letter, or selects every option |
| E12 | Invalid property value (for example `points: zero`, `pass_percent: 150`) |
| E13 | (reserved — formerly "property in wrong place"; such lines are now content or E19) |
| E14 | Malformed table (inconsistent cell count or missing separator row) |
| E15 | Image path is not relative, leaves `images/`, contains a space or `)`, or has an unsupported file type |
| E16 | Image reference has an empty description |
| E17 | File is not valid UTF-8, is empty, or is larger than 20 MB |
| E18 | Zip package does not contain exactly one `.md` file at its root |
| E19 | Unexpected text outside a content block (see "Stray text" in §3.1) |

### 5.2 Warnings

| Code | Rule |
|---|---|
| W01 | Unknown property key (ignored) |
| W02 | Image file not found in the package; the description is shown instead |
| W03 | Exam loaded from a PDF or a single `.md` file with image references; descriptions are shown instead |
| W04 | Section has no questions |
| W05 | Explanation has per-option lines for letters that do not exist |
| W06 | Pasted text was cut off and continued; the incomplete copy of the named `@question` / `@section` block was discarded (§2.1, step 5) |
| W07 | Non-blank text after `@end-exam` was ignored |
| W08 | Image reference not alone on its line, or inside a table cell or quote; shown as plain text |

---

## 6. Versioning

- The number on the signature line is the format version. This document
  describes version **1**.
- Additions that older apps can safely ignore (new optional properties) do
  not change the version.
- Anything that changes the meaning of existing files raises the version.
  The app keeps reading all older versions.

---

## 7. Converting source material

Exams usually arrive as one or two PDFs (questions, and answers with
justifications). They are converted to EFF with the AI prompt in
[`templates/exam-prompt.md`](../templates/exam-prompt.md). The prompt
contains a condensed copy of this spec, so **any change to this document must
be reflected in the prompt as well.**
