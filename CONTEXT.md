# Cyclone: context

Read this first. It says what the project is, what it must do, and what is decided. `ARCHITECTURE.md` says how the code is laid out. `GLOSSARY.md` defines the words.

## What it is

Cyclone is a macOS menu-bar app written in Rust. While you drag a file in Finder, holding Shift opens a radial Wheel under the cursor. Dropping the file on a slice converts it. The new file is saved next to the original, and the original is never changed.

It started as a Swift/AppKit app called DragDrop. The old code is kept in `legacy-swift/` as a reference until the Rust app matches it, then it is deleted.

## Goals

- Light: small app, few dependencies, little memory.
- Fast: no startup work, conversion on a background thread.
- Easy for an AI to read: few small files, one job per file, plain Rust, no macros beyond what `objc2` needs.

## Scope of v1

Images (PNG, JPEG) convert to each other and to PDF through `/usr/bin/sips`. Documents (DOCX, XLSX, PPTX) convert to PDF through the `office2pdf` crate. Text files (TXT, RTF, HTML) convert to each other and to DOCX through `textutil`, and to PDF through a temporary DOCX. DOCX also converts to RTF, TXT and HTML. CSV and JSON convert to each other in plain Rust. A PDF converts to TXT through PDFKit (a scan with no text gives an error). Optional tools, installed by Pon with brew and only detected by Cyclone: LibreOffice (ODT, ODP, CSV from XLSX, PDF to DOCX), `pandoc` (Markdown), `ffmpeg` (MP3, M4A, WAV, MP4, MOV). A slice that needs a missing tool is hidden. A file's own format is never shown as a slice.

Out of scope: TIFF, BMP, ODS, shrinking or compressing files, Intel Macs, notarization, the App Store.

## Decisions already made

- Full Rust rewrite, Apple Silicon only (`aarch64-apple-darwin`), macOS 13 or newer.
- AppKit is reached through the `objc2`, `objc2-app-kit` and `objc2-foundation` crates, plus `block2` for event callbacks.
- Images use `sips`, not a Rust image crate, so there is no extra dependency.
- GIF and HEIC were removed (Pon does not use them). The Wheel shows at most 8 slices; see issue #13 for the wider plan.
- LibreOffice is not used and not bundled. `office2pdf` replaced it because LibreOffice is about 808 MB and the Mac has little free disk.
- `office2pdf` is built with `default-features = false`, so it uses system fonts instead of bundled ones.
- The repo is private: `ChaithawatPon/Cyclone`. Issues live there. The local folder is `~/work/active/cyclone`.

## Open question

`office2pdf` pulls in the Typst engine. The release binary is about 61 MB and a build folder is 4 to 5 GB. Either keep it, or drop documents from v1 and ship images only (about 1 to 2 MB). Not decided.

## Status

- Done: format table and conversion (`formats.rs`, `convert.rs`), the Shift-drag state machine and monitor (PR #5), the Wheel (PR #4), app wiring and `scripts/build-app.sh` (PR #6, branch `feat/app`, ready for review; it already contains #4 and #5).
- Also done: error notifications (`notify.rs`), Accessibility restart and menu status (`access.rs`), fixed slice colours (`Kind::hue`), PDF to TXT (`pdftext.rs`), real PPTX and ODP tests.
- Verified: unit tests pass, the app builds and launches and stays running.
- Not verified: a real Shift-drag in Finder, the Wheel above full-screen apps, more than one screen.

## Rules for working here

- Never overwrite a user file. Output goes next to the source with a free name (`name.jpg`, then `name 2.jpg`).
- Run `cargo test` before every commit. Rust is at `/opt/homebrew/opt/rustup/bin` (keg-only, not on PATH).
- Build the app with `scripts/build-app.sh`. It makes `build/Cyclone.app`, ad-hoc signed.
- Share one build folder across worktrees (`CARGO_TARGET_DIR`) to save disk.
- Work comes from GitHub issues. Feature work goes on a branch and a draft PR. Nothing is merged without Pon.
- Ask Pon before adding any dependency.
