import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checklist, reviewResultReasons } from "./factory-checklist.mjs";

const good = {
  verdicts: { "review-lite": "PASS" },
  ci: "green",
  guard: [],
  lines: 120,
  tests: { failing: 6, baseline: 6 },
};

test("everything in order passes", () => {
  assert.deepEqual(checklist(good), { ok: true, reasons: [] });
});

test("a reviewer that asked for changes fails it, and names which", () => {
  const r = checklist({ ...good, verdicts: { "review-lite": "PASS", "review-code": "CHANGES" } });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /review-code/);
});

test("no verdicts at all fails (nobody reviewed)", () => {
  const r = checklist({ ...good, verdicts: {} });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /no reviewer/i);
});

test("ci must be green or skipped; red, pending or missing fail", () => {
  assert.equal(checklist({ ...good, ci: "skipped" }).ok, true);
  for (const ci of ["red", "pending", "", undefined]) assert.equal(checklist({ ...good, ci }).ok, false, String(ci));
});

test("a factory-guard hit fails and lists the path", () => {
  const r = checklist({ ...good, guard: ["apps/api/prisma/migrations/x.sql"] });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /prisma\/migrations/);
});

test("567 changed lines (#713, incl. 345 test lines) passes", () => {
  assert.equal(checklist({ ...good, lines: 567 }).ok, true);
});

test("more than 800 changed lines fails, and names the limit", () => {
  assert.equal(checklist({ ...good, lines: 800 }).ok, true);
  const r = checklist({ ...good, lines: 801 });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /801 changed lines, limit 800/);
});

test("more failing tests than the baseline fails; fewer or equal passes", () => {
  assert.equal(checklist({ ...good, tests: { failing: 7, baseline: 6 } }).ok, false);
  assert.equal(checklist({ ...good, tests: { failing: 5, baseline: 6 } }).ok, true);
  assert.equal(checklist({ ...good, tests: undefined }).ok, false);
});

test("all failing items are reported together", () => {
  const r = checklist({ verdicts: { a: "CHANGES" }, ci: "red", guard: ["x"], lines: 999, tests: { failing: 9, baseline: 1 } });
  assert.equal(r.reasons.length, 5);
});

test("the script never writes, merges or runs a shell", () => {
  const src = readFileSync(new URL("./factory-checklist.mjs", import.meta.url), "utf8");
  for (const word of ["writeFile", "execFile", "spawn", "child_process", "unlink", "rmSync", "merge"]) assert.ok(!src.includes(word), word);
});

test("a PASS with NIT lines is still a PASS (#980)", () => {
  const verdicts = { "review-code": "PASS\nNIT: rename tmp to draft in factory-checklist.mjs line 9" };
  assert.deepEqual(checklist({ ...good, verdicts }), { ok: true, reasons: [] });
});

test("a CHANGES verdict with NIT lines still fails (#980)", () => {
  const verdicts = { "review-code": "CHANGES:\n1. x.mjs:3 wrong\nNIT: spacing" };
  const r = checklist({ ...good, verdicts });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /review-code answered/);
});

test("PASS followed by a numbered finding is not PASS (#980)", () => {
  const r = checklist({ ...good, verdicts: { "review-lite": "PASS\n1. missing guard on route" } });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /review-lite answered PASS/);
});

test("PASS with only blank, NIT: or Not checked lines after it passes (#980)", () => {
  const verdicts = { "review-code": "PASS\n\nNIT: spacing\nNot checked: the e2e suite" };
  assert.equal(checklist({ ...good, verdicts }).ok, true);
});

test("a first line that is not exactly PASS does not pass (#980)", () => {
  for (const v of ["PASS - looks fine", "pass", "PASSED", " NIT: x\nPASS"]) {
    assert.equal(checklist({ ...good, verdicts: { "review-lite": v } }).ok, false, JSON.stringify(v));
  }
});

test("PASS with a closing Did not check line after it passes (#980)", () => {
  const verdicts = { "review-lite": "PASS\nDid not check: the e2e suite (no screens changed)" };
  assert.equal(checklist({ ...good, verdicts }).ok, true);
  const numbered = { "review-lite": "PASS\nDid not check\n2. missing null check" };
  assert.equal(checklist({ ...good, verdicts: numbered }).ok, false);
});

function scratch(issue, content) {
  const root = mkdtempSync(join(tmpdir(), "fc-"));
  if (content !== undefined) {
    mkdirSync(join(root, ".scratch/factory", String(issue)), { recursive: true });
    writeFileSync(join(root, ".scratch/factory", String(issue), "review-result.md"), content);
  }
  return root;
}

test("review result: no saved file means not PASS (#1137)", () => {
  const r = reviewResultReasons(scratch(7), 7);
  assert.equal(r.length, 1);
  assert.match(r[0], /no saved review result/);
});

test("review result: missing issue number means not PASS", () => {
  assert.match(reviewResultReasons(scratch(7, "Verdict: PASS\n"), undefined)[0], /issue number/);
});

test("review result: CHANGES means not PASS", () => {
  const r = reviewResultReasons(scratch(7, "# Review\nVerdict: CHANGES\n- fix x\n"), 7);
  assert.match(r.join("\n"), /CHANGES/);
});

test("review result: a file with no verdict line means not PASS", () => {
  assert.equal(reviewResultReasons(scratch(7, "looks fine\n"), 7).length, 1);
});

test("review result: PASS gives no reasons", () => {
  assert.deepEqual(reviewResultReasons(scratch(7, "# Review\nVerdict: PASS\n"), 7), []);
});

test("review result: a CHANGES line anywhere beats a PASS line", () => {
  assert.equal(reviewResultReasons(scratch(7, "Verdict: PASS\nVerdict: CHANGES\n"), 7).length, 1);
});

test("with failing test names, only a name missing from scripts/test-baseline.json fails", () => {
  const known = { file: "scripts/dev-local-turbo.test.mjs", name: "strict env mode strips DATABASE_URL (the bug)" };
  assert.equal(checklist({ ...good, tests: { total: 9, failingNames: [known] } }).ok, true);
  const r = checklist({ ...good, tests: { total: 9, failingNames: [known, { file: "scripts/x.test.mjs", name: "brand new failure" }] } });
  assert.equal(r.ok, false);
  assert.match(r.reasons.join("\n"), /brand new failure/);
});

test("a known test name failing in a different file is a new failure", () => {
  const r = checklist({ ...good, tests: { total: 9, failingNames: [{ file: "scripts/other.test.mjs", name: "strict env mode strips DATABASE_URL (the bug)" }] } });
  assert.equal(r.ok, false);
});
