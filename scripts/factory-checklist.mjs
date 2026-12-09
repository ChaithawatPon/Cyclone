#!/usr/bin/env node
// The lite lane's final check in /factory (issue #368): the script that stands in for the Opus approver.
//   echo '{"issue":1137,"verdicts":{"review-lite":"PASS"},"ci":"green","guard":[],"lines":120,"tests":{"failing":6,"baseline":6}}' | node scripts/factory-checklist.mjs
// Prints PASS and exits 0, or one line per failing item and exits 1. All failing items are reported together.
// Read-only and pure: it judges the numbers it is given. The caller measures them (reviewer answers, ci state,
// factory-guard output, changed lines, failing tests against the integration-branch baseline).
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { compare } from "./test-baseline.mjs";

// Lite-lane size cap. 800 (Pon, 2026-11-11): #713 was 567 lines incl. 345 test lines, and the PR guard allows 1200.
const MAX_LINES = 800;
const CI_OK = new Set(["green", "success", "skipped"]);

// PASS only when line 1 is exactly PASS and every later line is blank, starts with NIT:, or is a
// "Not checked" or "Did not check" line (#980). Anything else after PASS (a numbered finding) means the reviewer did not pass.
export function isPass(verdict) {
  const lines = String(verdict ?? "").split("\n");
  if (lines[0].trimEnd() !== "PASS") return false;
  return lines.slice(1).every((l) => {
    const t = l.trim();
    return t === "" || t.startsWith("NIT:") || /^(Not checked|Did not check)\b/i.test(t);
  });
}

export function checklist({ verdicts = {}, ci, guard = [], lines, tests } = {}) {
  const reasons = [];
  const names = Object.keys(verdicts);
  if (!names.length) reasons.push("no reviewer answered");
  for (const n of names) {
    if (!isPass(verdicts[n])) {
      const first = String(verdicts[n] ?? "").split("\n")[0].trim();
      reasons.push(`${n} answered ${first || verdicts[n]}`);
    }
  }
  if (!CI_OK.has(String(ci ?? "").toLowerCase())) reasons.push(`ci is ${ci || "missing"}, not green or skipped`);
  if (guard.length) reasons.push(`factory-guard refused: ${guard.join(", ")}`);
  if (!(lines <= MAX_LINES)) reasons.push(`${lines} changed lines, limit ${MAX_LINES}`);
  // failingNames counts only with a positive test count (tests.total): a crashed runner reports no names and no total,
  // and that must never read as "no failures". Without it, fall back to the count check.
  if (Array.isArray(tests?.failingNames) && Number.isInteger(tests.total) && tests.total > 0) {
    const { newFailures } = compare(tests.failingNames);
    if (newFailures.length) reasons.push(`tests: new failure: ${newFailures.join("; ")}`);
  } else if (!tests || !(tests.failing <= tests.baseline)) reasons.push(`tests: ${tests ? `${tests.failing} failing vs baseline ${tests.baseline}` : "no result"}`);
  return { ok: reasons.length === 0, reasons };
}

// A reviewer answer in the input is not enough (#1137): the saved result must exist on disk, so a blocked
// or skipped review agent cannot end in factory-approved. File: <root>/.scratch/factory/<n>/review-result.md,
// with a line "Verdict: PASS" or "Verdict: CHANGES". Any CHANGES line fails; no verdict line fails.
export function reviewResultReasons(root, issue) {
  if (!/^\d+$/.test(String(issue ?? ""))) return ["no issue number in the input, cannot find the saved review result"];
  const file = join(root, ".scratch/factory", String(issue), "review-result.md");
  if (!existsSync(file)) return [`no saved review result at .scratch/factory/${issue}/review-result.md`];
  const verdicts = [...readFileSync(file, "utf8").matchAll(/^\s*Verdict:\s*(\w+)/gim)].map((m) => m[1].toUpperCase());
  if (!verdicts.length) return [`.scratch/factory/${issue}/review-result.md has no "Verdict:" line`];
  const bad = verdicts.find((v) => v !== "PASS");
  return bad ? [`saved review result says ${bad}, not PASS`] : [];
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let input = "";
  process.stdin.setEncoding("utf8");
  for await (const chunk of process.stdin) input += chunk;
  const parsed = JSON.parse(input);
  const r = checklist(parsed);
  r.reasons.push(...reviewResultReasons(process.cwd(), parsed.issue));
  r.ok = r.reasons.length === 0;
  console.log(r.ok ? "PASS" : r.reasons.join("\n"));
  process.exit(r.ok ? 0 : 1);
}
