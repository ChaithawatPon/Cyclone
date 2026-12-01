# DragDrop

A native macOS menu-bar utility built with **Swift** and **AppKit**: hold **Shift (`⇧`)** while dragging a file in Finder to summon a borderless radial wheel under your cursor, then drop the file onto a format slice to convert it in place.

Two conversion families:

- **Images** — PNG, JPEG, HEIC, TIFF, GIF, BMP, via the macOS built-in `/usr/bin/sips`.
- **Office documents** — DOCX, XLSX, PPTX, PDF, ODT, ODS, ODP, via [LibreOffice](https://www.libreoffice.org/) headless (`soffice --headless --convert-to`). The wheel offers only the targets that make sense for the dragged file's type (e.g. a `.docx` offers DOCX/ODT/PDF; a `.pdf` offers DOCX as a best-effort fallback).

The converted file is saved next to the original, never overwriting it.

> Inspired by the shift-drag-to-convert interaction in [Tangerine](https://apps.apple.com/app/tangerine) by Leap Studio (Mac App Store, image-only). This project is an independent implementation written from scratch — no decompiled or copied code — extended with Office document conversion, which Tangerine does not have.

---

## Requirements

- macOS 13+, Apple Silicon or Intel.
- [LibreOffice](https://www.libreoffice.org/) installed (`brew install --cask libreoffice`) for Office document conversion. Image conversion works without it.
- Accessibility permission (prompted on first launch) — needed to detect the Shift key during a Finder drag.

## Building

```bash
./scripts/build-app.sh
open build/DragDrop.app
```

Or open `DragDrop.xcodeproj` in Xcode and run.

First launch may be blocked by Gatekeeper since the build is ad-hoc signed, not notarized. If `open` fails with `_LSOpenURLsWithCompletionHandler() failed`, either:

```bash
/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister -f build/DragDrop.app
```

or launch the binary directly: `build/DragDrop.app/Contents/MacOS/DragDrop`.

## Architecture

```text
DragDrop/
├── App/            AppDelegate, entry point, LSUIElement menu-bar lifecycle
├── Models/         ImageFormat, DocumentFormat, FormatItem (shared wheel-item protocol)
├── Services/       DragMonitor (global Shift+drag detection), AccessibilityManager,
│                   ImageConversionService (sips), DocumentConversionService (soffice)
└── UI/              StatusBarController, RadialWheelPanelController, RadialWheelView
```

- **`DragMonitor`** — global `NSEvent` monitor for `.leftMouseDown/.leftMouseDragged/.leftMouseUp/.flagsChanged`, detects an active Finder drag via `NSPasteboard(name: .drag)` and whether Shift is held.
- **`RadialWheelPanelController` / `RadialWheelView`** — a borderless, non-activating `NSPanel` rendering a custom radial hit-test wheel; routes to the image or document format set depending on the dragged file's type, sharing one view via the `FormatItem`/`WheelItem` abstraction.
- **`ImageConversionService`** / **`DocumentConversionService`** — background-queue `Process` wrappers around `sips` and `soffice --headless`, each writing to a scratch dir first so a same-format conversion never clobbers the source.

## Known limitations

- Ad-hoc signed only — not notarized, not App Store distributed.
- Requires LibreOffice installed separately; it isn't bundled into the app.
- PPTX and ODP sources are tested on real files built with LibreOffice (`cargo test`).
- Tests: `cargo test` (the AppKit layer is checked by hand).

## License

MIT — see [LICENSE](LICENSE).
