# 02: Multi-page PDF to a folder of JPEGs

**What to build:** Converting a PDF with more than one page to JPEG makes a new folder next to the source, named after the PDF (`report/`). The folder holds one JPEG per page in page order: `page-01.jpg`, `page-02.jpg`, and so on, zero-padded to at least 2 digits and wider when the page count needs it. `convert()` returns the folder path. A taken folder name gives `report 2`. Pages render one at a time so memory stays flat.

**Blocked by:** 01 (Single-page PDF to JPEG).

**Status:** ready-for-agent

- [ ] A 3-page PDF gives a folder with `page-01.jpg` to `page-03.jpg`, and no loose JPEG next to the PDF.
- [ ] A PDF with 10 or more pages sorts correctly by name (page 10 after page 9).
- [ ] An existing folder or file with the same name is left alone; the new folder is `name 2`.
- [ ] The folder is created with a call that fails if the name exists, so two PDFs of the same name in one batch do not clash.
- [ ] If any page fails, the folder this call created is removed with its contents. Nothing that existed before is deleted.
- [ ] A PDF with zero pages gives an error and no empty folder.
- [ ] Wheel handler and CLI both work with a folder result (CLI prints the folder path).
- [ ] Tests go through `convert()`; a multi-page test PDF is built in the test; `cargo test` passes.
