# Cyclone

[![Cyclone demo: hold Shift, drag a file, drop on a format](docs/media/cyclone-demo.gif)](docs/media/cyclone-launch.mp4)

*Click the demo for the 45 s video with voice-over.*

A macOS menu-bar app written in Rust. Hold **Shift** while dragging a file in Finder and a radial Wheel opens under the cursor. Drop the file on a slice to convert it. The new file is saved next to the original, and the original is never changed.

A PDF also converts to JPEG or PNG: one page gives `report.jpg` (or `report.png`), a PDF with several pages gives a folder `report/` with `page-01.jpg`, `page-02.jpg` and so on. A PNG or JPEG also gets a **Cutout** slice that removes the background with the Vision framework built into macOS 14 or newer. The result is `photo cutout.png` with a transparent background, next to the original. Which slices appear depends on the file. Images, text, data and PDF files convert with tools built into macOS and plain Rust. Document PDFs, ODT/ODP, Markdown, audio and video need optional tools that you install with `brew`: LibreOffice, `pandoc`, `ffmpeg`. Cyclone detects them at launch, hides slices that need a missing tool, and lists the missing tools in its menu. It never installs anything.

Start with `CONTEXT.md` (goals and decisions), then `ARCHITECTURE.md` (code layout) and `GLOSSARY.md` (words).

## Requirements

- macOS 13 or newer, Apple Silicon.
- Accessibility permission, needed to see Shift during a drag. The menu shows its status.

## Build and test

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
cargo test
scripts/build-app.sh
open build/Cyclone.app
```

The build is ad-hoc signed, not notarized. If Gatekeeper blocks it, run the binary at `build/Cyclone.app/Contents/MacOS/Cyclone`.

## Command line

The same binary converts without Finder, for testing. Several files at once work, and each gets its own line of output:

```bash
Cyclone=build/Cyclone.app/Contents/MacOS/Cyclone
$Cyclone targets report.pdf        # slices it offers: txt docx pptx
$Cyclone convert docx a.pdf b.pdf  # exit code 1 if any file failed
$Cyclone check a.docx b.docx       # opens each file with an independent reader; exit 1 if damaged
$Cyclone check ~/Documents/pdfs    # a folder is searched, with a summary line at the end
```

`scripts/test-3x.sh` runs the suite three times in a row and lists any check skipped for a missing tool.

Tests that need LibreOffice or `ffmpeg` skip when the tool is missing. The AppKit layer (Wheel, monitor, menu) is checked by hand in Finder.

License: MIT
