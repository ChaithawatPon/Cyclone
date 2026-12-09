# 01: Single-page PDF to JPEG

**What to build:** A PDF offers a JPEG slice on the Wheel and a `jpg` target on the command line. Converting a one-page PDF makes one JPEG next to the source, for example `report.jpg`. The page is rendered with PDFKit and CoreGraphics at 150 DPI, JPEG quality 0.9, on a white background, keeping the page size. No new dependency. The source PDF is never changed. See `.scratch/pdf-to-jpeg/spec.md`.

**Blocked by:** None (can start immediately).

**Status:** ready-for-agent

- [ ] First, prove the PDFKit/CoreGraphics render path works in this build (a rendered page opens as a real JPEG).
- [ ] `targets` for a PDF lists JPEG with no optional tool installed, and never more than 8 slices.
- [ ] `cyclone convert jpg file.pdf` on a one-page PDF prints the new `.jpg` path and exits 0.
- [ ] An existing `report.jpg` is not overwritten; the new file is `report 2.jpg`.
- [ ] A transparent or empty page renders on white, not black.
- [ ] A damaged PDF gives an error and leaves no file behind.
- [ ] The source PDF bytes are unchanged.
- [ ] Tests go through `convert()`; `cargo test` passes.
