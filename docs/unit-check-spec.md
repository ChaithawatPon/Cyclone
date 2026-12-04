# Spec: checking that converted files are not damaged

Status: updated 2026-12-01 after tickets #35 to #41 (issue #34). Every gap this spec once listed is closed; see the section at the end. Read `CONTEXT.md` first for the product and `ARCHITECTURE.md` for the code layout.

## Problem

A conversion can finish without an error and still produce a bad file. This happened: PDF to DOCX through LibreOffice gave a valid DOCX in which every line was a floating text box, so Word showed a broken page. The real-file test passed because it only checked that the output file existed and was not empty. We need a clear definition of "not damaged" and tests that fail when a file is damaged.

## Goal

For every pair of formats the Wheel can offer, a conversion of a real sample file must produce a file that:

1. opens in a reader that is independent of the tool that wrote it,
2. keeps the words of the source, exactly once, and
3. leaves the source file unchanged.

A damaged file must make a test fail, and must make the app warn the user.

## Definitions

- **Pair**: a source kind and a target kind such as PDF to DOCX. The pairs come from `Kind::targets(tools)` with every optional tool installed.
- **Sample**: a small real file made at test time, never a hand-written fake. Samples are made with the tools on the Mac (`textutil`, `sips`, `ffmpeg`, LibreOffice).
- **Sentinel**: the ASCII sentence `cyclone-check-42`, written into every text sample. ASCII on purpose: Thai through a LibreOffice-made PDF is a known PDFKit limit, so a Thai sentinel would fail forever on that path.
- **Damaged**: the file fails its reader, is empty, loses the sentinel, repeats the sentinel, or has the known broken shape described below.

## Layers of checking

1. **Pure unit tests** (no files): `Kind::targets` rules, the 8-slice cap, `common_targets` for multi-file drops, `slice_at` geometry, `pop`, `pulse`, `title_for`, notification text, the CSV and JSON parser, the drag state machine. They run everywhere.
2. **Reader check, `verify(path, kind)`** in `src/verify.rs`: one rule per kind, listed in the next section.
3. **Real-file matrix**, `every_offered_pair_converts_real_files` in `src/convert.rs`: converts every pair from real samples and applies the reader check, the sentinel rule, the unchanged-source rule, and `same_as_source` (image pixel size, audio and video duration).
4. **Named regression tests** for failures that really happened: `pdf_to_docx_is_flowing_text_not_text_boxes`, `pdf_without_text_is_an_error_and_leaves_no_file`, `pptx_and_odp_sources_convert`, `good_files_pass_and_half_files_fail`.
5. **Command line**: `cyclone check <file-or-folder>...` runs layer 2 on any file the user has, folders searched, a summary line at the end, exit code 1 if any is damaged.
6. **Runtime warning**: after each Finder conversion the app runs layer 2 and shows a "may be damaged" notification on failure. The file is kept, never deleted (maintainer's decision).
7. **Manual, by the maintainer**: open one PDF to DOCX output in Word. Our readers are not Word.

## Reader rule for each kind

- PDF: PDFKit opens it and reports at least one page.
- DOCX: a sound zip with `word/document.xml`, no `<w:txbxContent>` (floating text boxes), and `textutil` reads it. The zip check is needed because `textutil` reads a broken zip as plain text.
- ODT: a sound zip with `content.xml`, and `textutil` reads it.
- RTF, HTML, TXT: `textutil` reads it.
- XLSX: sound zip with `xl/workbook.xml`. PPTX: sound zip with `ppt/slides/slide1.xml`. ODP: sound zip with `content.xml`.
- PNG, JPEG: `sips` reports a positive width and height.
- CSV: the Rust parser accepts it. JSON: the Rust parser accepts it as an array of flat objects (a nested JSON would fail this check, which is a known false alarm).
- MD: valid UTF-8 text.
- MP3, M4A, WAV, MP4, MOV: `ffmpeg -v error -i file -f null -` decodes the whole file and prints nothing.
- Every kind: the file exists and is not empty.
- Image to image: the output has the same pixel width and height as the source.
- Audio and video to audio and video: the output lasts as long as the source, within 0.15 s or 2 percent, whichever is larger (encoders add a little padding).
- XLSX, PPTX, ODP: the content read back from the zip (cell strings, slide text, OpenDocument body) holds the sample value exactly once.

## Pair coverage

Pairs offered with every tool installed, and how each is covered today. "Matrix" means layer 3.

- PNG to JPEG, PDF. JPEG to PNG, PDF. Matrix.
- TXT to RTF, HTML, DOCX, PDF. RTF to TXT, HTML, DOCX, PDF. HTML to TXT, RTF, DOCX, PDF. Matrix (HTML to MD needs pandoc, see gaps).
- DOCX to PDF, RTF, TXT, HTML, ODT, MD. Matrix.
- XLSX to PDF, CSV. Matrix (the XLSX sample is made from a CSV).
- PPTX to PDF, ODP. ODP to PDF, PPTX. `pptx_and_odp_sources_convert` with samples built by LibreOffice.
- ODT to PDF, DOCX. Matrix.
- PDF to TXT, DOCX, PPTX. Matrix, plus the named PDF tests.
- CSV to JSON, XLSX. JSON to CSV. Matrix.
- MP3, M4A, WAV to each other. MP4 to MP3, MOV. MOV to MP4, MP3. Matrix, with ffmpeg decode.
- MD to DOCX, HTML, TXT, PDF. HTML to MD, DOCX to MD. Matrix (a Markdown sample is added when pandoc is installed; the run prints a notice when it is not).

## Rules for every test

- Tests that need LibreOffice, ffmpeg or pandoc print "skipped" and return when the tool is missing. A skipped run is not evidence of anything, so say so when reporting.
- Temp files and folders have unique names (a counter plus the process id), because tests run in parallel and shared names caused two real races.
- No test touches the network or a file outside a temp folder.
- A test never edits the sample it converts. The matrix compares the source bytes before and after.
- A new damage check needs a negative test: a deliberately damaged file must make it fail. A check that has never failed proves nothing.

## Acceptance

- `scripts/test-3x.sh` passes: `cargo test` three runs in a row with all optional tools installed, and it lists every check skipped for a missing tool.
- Cutting a good PDF, DOCX or PNG in half makes `verify` return an error.
- The old LibreOffice PDF import DOCX makes `cyclone check` print `BAD`.
- The matrix fails if any output is unreadable, loses the sentinel, repeats it, or changes the source.

## Known limits

- The readers are not Word, Pages or PowerPoint. They accept some files those apps reject. Layer 7 is the only real answer.
- The sentinel test only covers text. It does not prove layout, fonts or pictures survived. PDF to DOCX is text only by design.
- The check cannot tell a correct conversion from a wrong one that is still well formed, for example a CSV with shifted columns.
- Thai: PDFKit extracts Thai correctly from a macOS-made PDF and wrongly from a LibreOffice-made one that uses a fallback font. `thai_survives_the_paths_that_support_it` covers textutil, the data parser, pandoc and a PDF made by `cupsfilter`.

## Gaps closed

Closed by tickets #35 to #41: Markdown in the matrix, image size, media duration, spreadsheet and slide content, the Thai round trip (which found and fixed a pandoc HTML output with no charset), `cyclone check` on folders, and the three-runs script.

## Still open

- A set of real PDFs and documents is run by hand with `cyclone check <folder>`; it is not part of `cargo test` because it may be private data.
- Checks that a well-formed but wrong conversion is wrong (shifted CSV columns) remain out of scope.

## Adding a new format

1. Add the `Kind` and its tables in `src/formats.rs`, including a hue (the colour test checks all hues are apart).
2. Add a rule for it in `verify()` and a case in `good_files_pass_and_half_files_fail` if the rule is new.
3. Add a sample for it to the matrix and make sure the sentinel survives, or say why it cannot.
4. Update this file and `ARCHITECTURE.md`.
