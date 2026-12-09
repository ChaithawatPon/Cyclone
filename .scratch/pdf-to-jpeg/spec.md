Status: ready-for-agent

# PDF to JPEG

## Problem Statement

Pon has PDF files and needs each page as a picture. Today a PDF can only become TXT, DOCX or PPTX, so there is no way to get an image out of a PDF with Cyclone. A PDF with many pages needs many images, and loose image files next to the PDF would be messy.

## Solution

A PDF offers a new JPEG slice on the Wheel (and a `jpg` target on the command line). Dropping a PDF on it renders every page to a JPEG.

- A PDF with one page becomes one file next to the source, for example `report.jpg`.
- A PDF with more than one page becomes a new folder next to the source, named after the PDF (`report/`). The folder holds one JPEG per page, in page order (`page-01.jpg`, `page-02.jpg`, ...).

The source PDF is never changed and an existing file or folder is never overwritten.

## User Stories

1. As a Cyclone user, I want a JPEG slice when I Shift-drag a PDF, so that I can turn a PDF into pictures without another app.
2. As a Cyclone user, I want a one-page PDF to become a single `.jpg` next to it, so that I do not get a folder for one picture.
3. As a Cyclone user, I want a multi-page PDF to become a folder of images, so that my files stay tidy.
4. As a Cyclone user, I want the folder named after the PDF, so that I can tell which PDF it came from.
5. As a Cyclone user, I want the folder placed next to the PDF, so that I find it where I expect it, the same as every other conversion.
6. As a Cyclone user, I want the images sorted in page order by name, so that Finder lists them in reading order.
7. As a Cyclone user, I want page numbers zero-padded to the width the page count needs, so that page 10 does not sort before page 2.
8. As a Cyclone user, I want an existing folder or file of the same name left alone, so that I never lose data (the new folder becomes `report 2`).
9. As a Cyclone user, I want the source PDF to stay unchanged, so that I can convert it again later.
10. As a Cyclone user, I want the images sharp enough to read text, so that the result is useful (150 DPI by default).
11. As a Cyclone user, I want a page with a transparent or empty background to render on white, so that JPEG does not turn it black.
12. As a Cyclone user, I want page sizes kept (a landscape page stays landscape), so that mixed PDFs look right.
13. As a Cyclone user, I want a clear error when the PDF is damaged or locked with a password, so that I know why nothing appeared.
14. As a Cyclone user, I want a half-made folder removed when a page fails, so that I never see an incomplete result as if it were complete.
15. As a Cyclone user, I want a PDF with zero pages to give an error, so that I do not get an empty folder.
16. As a Cyclone user, I want the conversion on a background thread, so that Finder does not freeze on a long PDF.
17. As a Cyclone user, I want to drag several PDFs at once and get one result for each, so that I can batch them.
18. As a Cyclone user, I want two PDFs with the same name in one batch not to clash, so that neither result is lost.
19. As a Cyclone user, I want the new images checked after conversion, so that a bad one is flagged like other conversions.
20. As a command-line user, I want `cyclone convert jpg file.pdf` to work, so that I can script it.
21. As a command-line user, I want the output line to show the new file or folder path, so that I can find it.
22. As a command-line user, I want `cyclone targets file.pdf` to list `jpg`, so that I can see the option.
23. As a command-line user, I want exit code 1 when a PDF fails, so that scripts can react.
24. As a Cyclone user, I want the JPEG slice to appear with no optional tool installed, so that it works on a clean Mac.
25. As a Cyclone user, I want the Wheel to still show at most 8 slices, so that slices stay easy to hit.
26. As a Cyclone user, I want the JPEG slice to keep its fixed colour, so that the Wheel looks the same as before.
27. As a Cyclone user, I want the README to list PDF to JPEG, so that I know the feature exists.

## Implementation Decisions

- New conversion pair: PDF to JPEG. PDF gains JPEG in its list of targets, with no optional tool needed. The count stays under the 8-slice limit.
- Rendering uses PDFKit and CoreGraphics, which ship with macOS and are already linked for PDF to TXT. This adds no dependency. If a dependency turns out to be needed, ask the maintainer first.
- `sips` is not used: it renders only the first page of a PDF.
- The PDF module gains one function that renders a page to JPEG bytes at 150 DPI on a white background, JPEG quality 0.9. Like the existing PDFKit calls it runs inside its own autorelease pool because workers have none.
- The `convert` function keeps its signature and returns the path of the result. For a multi-page PDF that path is the folder, not a file. Callers (Wheel handler, CLI) already only print or log the returned path.
- Output naming:
  - One page: free name `<stem>.jpg` using the existing free-name rule (`name.jpg`, `name 2.jpg`).
  - More than one page: free folder `<stem>` using the same numbering (`name`, `name 2`). A folder name has no extension, so the free-name helper needs a variant for folders.
  - Inside the folder: `page-<n>.jpg` with `n` zero-padded to at least 2 digits, wider when the page count needs it.
- Failure handling: if any page fails, delete what this call created (the file, or the folder and its contents) and return the error. Never delete anything that existed before the call.
- The new folder is created with a call that fails if the name exists, so two batch items cannot share a folder.
- Verification (`verify`) learns the folder result: every file inside must open as a JPEG. A single-file result is checked as today.
- CLI: `convert jpg`, `targets` and `check` need no new commands. `check` on a folder of JPEGs already walks folders.
- Docs: README, CONTEXT.md scope paragraph and GLOSSARY.md (Source file / PDF line, and a term for the "page folder") are updated.

## Testing Decisions

- A good test checks only external behaviour: what files exist after `convert`, their names and that they are real JPEGs. It does not test how PDFKit is called.
- Seam: the existing `convert(src, target, tools)` function, which is the single seam the Wheel and the CLI both use. One extra check goes through `targets` to prove the slice appears and the count stays at 8 or fewer. No new seam.
- Cases: one-page PDF gives one `.jpg` and no folder; three-page PDF gives a folder with `page-01.jpg` to `page-03.jpg`; a 10-page-or-more PDF names pages so they sort in order; a taken folder name gives `name 2`; a damaged PDF gives an error and leaves no file or folder; the source PDF bytes are unchanged.
- Test PDFs are made in the test: a PNG converted to PDF with the existing sips path gives a one-page PDF; a multi-page PDF is built by a small helper using PDFKit or CoreGraphics in the test module.
- Prior art: the temp-dir tests in `convert.rs` (png to jpeg, png to pdf, free name) and the `verify.rs` tests.
- Run `cargo test` before the commit (Rust is at `/opt/homebrew/opt/rustup/bin`).

## Out of Scope

- A choice between PNG and JPEG inside one slice. (PNG was later added as its own slice in PR #51; same file-or-folder rule.)
- Choosing DPI, quality or a page range in the UI.
- Extracting only some pages, or embedded pictures from a PDF.
- Password-protected PDFs (they give an error).
- Other image formats (TIFF, BMP, GIF, HEIC).
- A setting to put multi-page output into a zip.
- A progress bar for long PDFs.

## Further Notes

- Source of the request: Pon, 2026-12-09: "PDF to image (JPEG); if the PDF has more than one page, create a folder with the images after converting."
- Open choice for the maintainer, defaulted here: 150 DPI and quality 0.9. Change both constants in one place if the files are too large or too soft.
- Memory: a very long PDF should render one page at a time and drop each page after writing it, so memory stays flat.
