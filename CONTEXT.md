# Cyclone: context

Read this first. It says what the project is, what it must do, and what is decided. `ARCHITECTURE.md` says how the code is laid out. `GLOSSARY.md` defines the words.

## What it is

Cyclone is a macOS menu-bar app written in Rust. While you drag a file in Finder, holding Shift opens a radial Wheel under the cursor. Dropping the file on a slice converts it. The new file is saved next to the original, and the original is never changed.

It started as a Swift/AppKit app called DragDrop. The Swift code was removed once the Rust app matched it; it stays in git history.

## Goals

- Light: small app, few dependencies, little memory.
- Fast: no startup work, conversion on a background thread.
- Easy for an AI to read: few small files, one job per file, plain Rust, no macros beyond what `objc2` needs.

## Scope of v1

Images (PNG, JPEG) convert to each other and to PDF through `/usr/bin/sips`. A Cutout slice on an image removes the background through the Vision framework (macOS 14 or newer, hidden on macOS 13) and writes `name cutout.png`. Text files (TXT, RTF, HTML) convert to each other and to DOCX through `textutil`. DOCX also converts to RTF, TXT and HTML. CSV and JSON convert to each other in plain Rust. Two or more dragged images (PNG, JPEG, HEIC, HEIF, WEBP, TIFF, GIF, BMP, all of them images) merge into one PDF through ImageIO and Core Graphics (`pdfmake.rs`): one page per image in file-name order (case-insensitive, numbers as numbers, whatever order Finder gave), `<first-stem>-merged.pdf` named after the first of that order, at the image's own pixel size. The new types are read only for merging. A PDF converts to JPEG or PNG through PDFKit (150 DPI; one page gives `name.jpg` or `name.png`, more pages give a folder `name/` of `page-01.jpg`, `page-02.jpg`...), and to TXT and DOCX through PDFKit text (DOCX built with `textutil`; flowing paragraphs, no layout or pictures; a scan with no text gives an error). Optional tools, installed by the user with brew and only detected by Cyclone: LibreOffice (every PDF output from DOCX, XLSX, PPTX, TXT, RTF, HTML; ODT, ODP, CSV from XLSX, PDF to PPTX, one slide per page), `pandoc` (Markdown), `ffmpeg` (MP3, M4A, WAV, MP4, MOV). A slice that needs a missing tool is hidden. A file's own format is never shown as a slice.

An AirDrop slice is always last on the Wheel and is offered for every drag, including files Cyclone cannot convert. It sends all dragged files by AirDrop at once instead of converting them.

Out of scope: ODS, shrinking or compressing files, Intel Macs, notarization, the App Store.

## Decisions already made

- Full Rust rewrite, Apple Silicon only (`aarch64-apple-darwin`), macOS 13 or newer.
- AppKit is reached through the `objc2`, `objc2-app-kit` and `objc2-foundation` crates, plus `block2` for event callbacks.
- Images use `sips`, not a Rust image crate, so there is no extra dependency.
- GIF and HEIC were removed as conversion types. They are read only by MERGE PDF. The Wheel shows at most 8 slices; see issue #13 for the wider plan.
- LibreOffice is not bundled. The user installs it with brew and Cyclone only detects it. The `office2pdf` crate (Typst, 61 MB binary) was dropped on the maintainer's decision of 2026-12-01, so document-to-PDF needs LibreOffice and the app stays small.
- Issues live at `ChaithawatPon/Cyclone`.

## Status

- Done: MERGE PDF (`pdfmake.rs`, page sizes Original, A4, A5, A6; the Wheel uses Original for now), format table and conversion (`formats.rs`, `convert.rs`), the Shift-drag state machine and monitor (PR #5), the Wheel (PR #4), app wiring and `scripts/build-app.sh` (PR #6, branch `feat/app`, ready for review; it already contains #4 and #5).
- Also done: error notifications (`notify.rs`), Accessibility restart and menu status (`access.rs`), fixed slice colours (`Kind::hue`), Cutout (`cutout.rs`), PDF to TXT, JPEG and PNG (`pdftext.rs`), real PPTX and ODP tests.
- Verified: unit tests pass, the app builds and launches and stays running.
- Not verified: a real Shift-drag in Finder, the Wheel above full-screen apps, more than one screen.

## Rules for working here

- Never overwrite a user file. Output goes next to the source with a free name (`name.jpg`, then `name 2.jpg`).
- Run `cargo test` before every commit. Rust is at `/opt/homebrew/opt/rustup/bin` (keg-only, not on PATH).
- Build the app with `scripts/build-app.sh`. It makes `build/Cyclone.app`, ad-hoc signed.
- Share one build folder across worktrees (`CARGO_TARGET_DIR`) to save disk.
- Work comes from GitHub issues. Feature work goes on a branch and a draft PR. Nothing is merged without the maintainer.
- Ask the maintainer before adding any dependency.
