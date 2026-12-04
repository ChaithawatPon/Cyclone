# Cyclone: architecture

One Rust crate, one binary, twelve source files. See `CONTEXT.md` for goals and decisions.

## Flow

```text
Finder drag + Shift
        |
   monitor.rs   NSEvent monitors -> state machine -> DragEvent
        |
     main.rs    receives DragEvent, drives the Wheel
        |
    wheel.rs    shows slices, reports which slice is under the cursor
        |  (drop)
   convert.rs   sips, textutil, LibreOffice and others, writes the new file next to the source
```

## Files

- `src/main.rs`: starts the app and connects the pieces. Sets the Accessory activation policy (no Dock icon), checks Accessibility permission (an `NSTimer` re-checks every 2 s: on a grant it starts a new monitor, and the first menu line shows the status), detects optional tools, creates the menu-bar item (missing-tool lines, Quit), creates the Wheel, starts the monitor, runs `NSApplication`. The only place that knows all other modules.
- `src/formats.rs`: `Kind` enum (images, documents, text, data, audio, video). Maps file extension to `Kind`, `Kind` to extension, label and `sips` name, and `Kind::hue()` to its fixed slice colour (a table, no two alike), and `Kind::targets(tools)` to the slices the Wheel offers, and `common_targets(kinds, tools)` to the slices that fit every file of a multi-file drag (at most `MAX_SLICES`, 8).  Pure, no AppKit.
- `src/tools.rs`: `Tools::find(name)` gives the full path a backend runs. `Tools` says which optional tools (LibreOffice, ffmpeg, pandoc) are installed. `Tools::detect()` looks in the brew and app folders once at launch; `missing()` gives the names and brew commands the menu shows. It never installs anything.
- `src/data.rs`: CSV to JSON and JSON to CSV in plain Rust, no parser crate. CSV values become JSON strings. JSON must be an array of flat objects.
- `src/convert.rs`: `convert(src, target, tools) -> Result<PathBuf, String>`. Checks that the pair is allowed, picks a free output name, then picks a backend from the pair: `/usr/bin/sips` (images), `/usr/bin/textutil` (TXT, RTF, HTML, DOCX), `pdftext.rs` (PDF to TXT, and PDF to DOCX through a temporary TXT and `textutil`), `data.rs` (CSV, JSON), and the optional tools: LibreOffice (every document to PDF, ODT, ODP, XLSX to CSV, CSV to XLSX, PDF to PPTX (Impress import, one slide per page), DOCX to ODT, PPTX to ODP), `pandoc` (Markdown), `ffmpeg` (audio and video). Markdown to PDF goes through a temporary DOCX (pandoc) and LibreOffice. A backend that needs an optional tool is reachable only when `targets(tools)` offered the pair. Pure of AppKit, runs on any thread.
- `src/cli.rs`: command line mode of the same binary. `cyclone targets <file>...`, `cyclone convert <ext> <file>...` and `cyclone check <file>...` call `convert` for each file and print one line each (exit 0 all fine, 1 a conversion failed, 2 bad usage). `main.rs` runs it before any AppKit setup when the first argument is a command.
- `src/verify.rs`: `verify(path, kind)` opens a converted file with a reader independent of the tool that wrote it (PDFKit page count, textutil, `unzip -t` plus the main part, sips, ffmpeg decode, the Rust data parser) and rejects a DOCX whose text is in floating boxes. `readback(path, kind)` gives the text for content checks (spreadsheet strings and slide text too), `image_dims` and `duration_secs` read sizes, and `same_as_source` checks that an image keeps its pixel size and audio or video keeps its length. Used by `cyclone check <file-or-folder>...` (folders searched, summary line) and by the real-file matrix test, which also demands the sample sentence appears exactly once and the source is unchanged. It is not Word: a final look in the real app is still the last word.
- `src/access.rs`: `is_trusted()` (AXIsProcessTrusted), `open_settings()`, `status_line(trusted)` for the menu, and `change(was, now) -> Change` (`Granted`, `Revoked`, `None`), pure and unit tested.
- `src/pdftext.rs`: `text(path)` reads a PDF's text through PDFKit (a system framework) with plain `objc2` messages, so no PDF crate. A PDF with no text (a scan) is an error.
- `src/notify.rs`: `show(title, body)` posts a notification through `/usr/bin/osascript` (no crate). `failure_text(file, target, error)` builds the one-line body, cut at 200 characters. Used for conversion errors.
- `src/monitor.rs`: `Machine` is a plain state machine (`feed(Input) -> Option<DragEvent>`) with unit tests. A thin layer registers a global and a local NSEvent monitor, turns events into `Input`, reads file URLs from the drag pasteboard (only if its change count moved since mouse-down, so a stale earlier drag is ignored), and calls the handler. Dropping `Monitor` removes the monitors.
- `src/wheel.rs`: `Wheel` is a borderless, non-activating `NSPanel` with a custom `NSView`. `show(center, targets, title)`, `hover(point) -> Option<Kind>`, `hide()`. The look: dark glass disc, opaque slices with white outlines, a centre that shows the file name or count (`title_for`) and, on hover, `name to FORMAT`, a 120 ms pop-in and a ring pulse driven by a 60 Hz `NSTimer` that stops itself after 0.35 s (`pop`, `pulse` are pure). `slice_at` is pure geometry with unit tests. Slice 0 is at 12 o'clock and slices run clockwise. The panel ignores the mouse; the caller passes the cursor point in.
- `examples/wheel.rs`: manual check that shows the Wheel for four seconds.
- `scripts/test-3x.sh`: runs `cargo test` three times in a row, lists checks skipped for a missing tool, fails if any run fails.
- `scripts/build-app.sh`: release build, copies the binary into `build/Cyclone.app`, writes `Info.plist` with `LSUIElement`, ad-hoc `codesign`.

## Events

`DragEvent` has four cases: `Start` (Shift pressed during a drag of supported files), `Move`, `Cancel` (Shift released or drag ended without a drop), `Drop`. Points are screen coordinates from `NSEvent::mouseLocation`.

`main.rs` maps them:
- `Start`: show the Wheel with the slices common to all dragged files (`common_targets`).
- `Move`: update the hover highlight.
- `Cancel`: hide the Wheel.
- `Drop`: read the slice under the cursor, hide the Wheel, convert each file on its own thread. Each failure goes to stderr and to a notification. After each success `verify` checks the new file; if that fails the file is kept and a "may be damaged" notification is shown.

## Threads

AppKit objects (`Wheel`, `Monitor`, the status item) live on the main thread only. Conversions run on background threads and touch only file paths.

## External tools and permissions

- `/usr/bin/sips`: built into macOS, used for all image conversion.
- PDFKit: built into macOS, used for PDF to TXT and DOCX.
- Accessibility permission: needed to see Shift during a drag. If missing, the app opens System Settings.

## Dependencies

`objc2`, `objc2-app-kit`, `objc2-foundation`, `block2`. No others. Adding one needs the maintainer's approval.

## Known gaps

- Wheel above full-screen apps and multi-screen are untested.
- No automated test for the AppKit layer.
