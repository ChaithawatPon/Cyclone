# 03: Check the folder result after conversion

**What to build:** After a multi-page PDF to JPEG conversion, Cyclone checks the result like any other conversion. For a folder result, every file inside must open as a JPEG. A bad page is flagged with the same "check the new file" notification, and the files are kept. A single-file result is checked as today.

**Blocked by:** 02 (Multi-page PDF to a folder of JPEGs).

**Status:** ready-for-agent

- [ ] `verify` on a folder of good JPEGs passes.
- [ ] `verify` on a folder with one damaged JPEG fails and names the bad file.
- [ ] `verify` on an empty folder fails.
- [ ] Existing single-file checks are unchanged.
- [ ] `cyclone check <folder>` still walks the folder and reports as before.
- [ ] `cargo test` passes.
