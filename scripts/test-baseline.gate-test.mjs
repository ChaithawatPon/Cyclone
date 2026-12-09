import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync, rmSync, copyFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { compare, knownFailing, keyOf } from "./test-baseline.mjs";
import { checklist } from "./factory-checklist.mjs";

const DEV = "scripts/dev-local-turbo.test.mjs";
const STRICT = "strict env mode strips DATABASE_URL (the bug)";
const SCRIPT = fileURLToPath(new URL("./test-baseline.mjs", import.meta.url));

test("the baseline file lists the 2 dev-local-turbo env-mode tests known to fail on development", () => {
  const known = knownFailing();
  assert.equal(known.length, 2);
  for (const t of known) {
    assert.equal(t.file, DEV);
    assert.match(t.since, /^\d{4}-\d{2}-\d{2}$/);
    assert.ok(t.reason.length > 0);
  }
});

test("a failure is keyed by file and name: a known name in another file is a new failure", () => {
  const r = compare([{ file: "scripts/other.test.mjs", name: STRICT }]);
  assert.deepEqual(r.newFailures, [`scripts/other.test.mjs::${STRICT}`]);
});

test("accepts the string form file::name as well as {file, name}", () => {
  assert.deepEqual(compare([`${DEV}::${STRICT}`]).newFailures, []);
  assert.deepEqual(compare([{ file: DEV, name: STRICT }]).newFailures, []);
  assert.equal(keyOf({ file: DEV, name: STRICT }), `${DEV}::${STRICT}`);
});

test("a failure that is not in the baseline is a new failure", () => {
  const r = compare([`${DEV}::${STRICT}`, { file: "scripts/x.test.mjs", name: "brand new" }]);
  assert.deepEqual(r.newFailures, ["scripts/x.test.mjs::brand new"]);
});

test("a failure reported by name only (no file) is a NEW failure, never silently dropped", () => {
  assert.deepEqual(compare(["brand new failure"]).newFailures, ["brand new failure"]);
  assert.equal(checklist({ verdicts: { "review-lite": "PASS" }, ci: "green", guard: [], lines: 1, tests: { total: 5, failingNames: ["brand new failure"] } }).ok, false);
});

test("a known failure that now passes is reported as fixed so the file can be trimmed", () => {
  const r = compare([]);
  assert.deepEqual(r.newFailures, []);
  assert.equal(r.fixed.length, 2);
});

test("a missing baseline file knows nothing: every failure is new and the CLI exits 1", () => {
  const dir = mkdtempSync(join(tmpdir(), "tb-missing-"));
  copyFileSync(SCRIPT, join(dir, "test-baseline.mjs"));
  const out = spawnSync(process.execPath, [join(dir, "test-baseline.mjs")], { input: `${DEV}::${STRICT}\n`, encoding: "utf8" });
  assert.equal(out.status, 1);
  assert.match(out.stdout, /new failure: scripts\/dev-local-turbo\.test\.mjs::strict/);
  rmSync(dir, { recursive: true, force: true });
});

test("an empty, malformed or wrongly shaped baseline knows nothing", () => {
  const dir = mkdtempSync(join(tmpdir(), "tb-"));
  const cases = ['{"known_failing": []}', "not json", '{"known_failing": "x"}', '{"other": 1}', '{"known_failing":[{"name":"no file"}]}'];
  cases.forEach((body, i) => {
    const d = join(dir, String(i));
    mkdirSync(d);
    copyFileSync(SCRIPT, join(d, "test-baseline.mjs"));
    writeFileSync(join(d, "test-baseline.json"), body);
    const out = spawnSync(process.execPath, [join(d, "test-baseline.mjs")], { input: `${DEV}::${STRICT}\n`, encoding: "utf8" });
    assert.equal(out.status, 1, body);
  });
  rmSync(dir, { recursive: true, force: true });
});

test("the CLI reads file::name lines on stdin, exits 1 on a new failure and 0 otherwise", () => {
  const ok = spawnSync(process.execPath, [SCRIPT], { input: `${DEV}::${STRICT}\n`, encoding: "utf8" });
  assert.equal(ok.status, 0);
  const bad = spawnSync(process.execPath, [SCRIPT], { input: "scripts/x.test.mjs::brand new failure\n", encoding: "utf8" });
  assert.equal(bad.status, 1);
  assert.match(bad.stdout, /brand new failure/);
});

test("a stdin line without file:: makes the CLI exit 1", () => {
  const r = spawnSync(process.execPath, [SCRIPT], { input: `${DEV}::${STRICT}\nbrand new failure\n`, encoding: "utf8" });
  assert.equal(r.status, 1);
  assert.match(r.stdout, /new failure: brand new failure/);
});

test("the baseline module never writes or runs a shell", () => {
  const src = readFileSync(SCRIPT, "utf8");
  for (const word of ["writeFile", "execFile", "spawn", "child_process", "unlink", "rmSync"]) assert.ok(!src.includes(word), word);
});

const ok = { verdicts: { "review-lite": "PASS" }, ci: "green", guard: [], lines: 1 };
const known = { file: DEV, name: STRICT };

test("failingNames [] without a positive test count is unknown, not 'no failures'", () => {
  assert.equal(checklist({ ...ok, tests: { failingNames: [] } }).ok, false);
  assert.equal(checklist({ ...ok, tests: { failingNames: [], total: 0 } }).ok, false);
  assert.equal(checklist({ ...ok, tests: { failingNames: [], total: 12 } }).ok, true);
  assert.equal(checklist({ ...ok, tests: { failingNames: [known], total: 12 } }).ok, true);
});

test("without a test count the old count check still decides", () => {
  assert.equal(checklist({ ...ok, tests: { failingNames: [], failing: 2, baseline: 2 } }).ok, true);
  assert.equal(checklist({ ...ok, tests: { failingNames: [], failing: 3, baseline: 2 } }).ok, false);
});

test("a known name failing for a new reason is a new failure; the same reason is known", () => {
  const base = knownFailing().find((t) => t.name === STRICT);
  assert.deepEqual(compare([{ ...known, reason: base.reason }]).newFailures, []);
  const r = compare([{ ...known, reason: "TypeError: boom" }]);
  assert.equal(r.newFailures.length, 1);
  assert.match(r.newFailures[0], /new reason: TypeError: boom/);
});
