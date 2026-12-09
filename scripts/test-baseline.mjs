#!/usr/bin/env node
// Known failing tests on the integration branch (scripts/test-baseline.json). Builders do not re-check these.
// A failure is keyed by file and name. Only a listed file+name is known; an empty, missing or malformed
// baseline knows nothing, so every failure is new.
//   printf '%s\n' "scripts/x.test.mjs::test name" | node scripts/test-baseline.mjs
// Prints each new failure and exits 1; prints the baseline entries that now pass ("fixed") so the file can be trimmed.
// Read-only: it judges the names it is given.
import { readFileSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

export function knownFailing() {
  try {
    const list = JSON.parse(readFileSync(new URL("./test-baseline.json", import.meta.url), "utf8")).known_failing;
    if (!Array.isArray(list)) return [];
    return list.filter((t) => t && typeof t.file === "string" && t.file && typeof t.name === "string" && t.name);
  } catch {
    return [];
  }
}

// Accepts {file, name} or the string form "file::name".
export function keyOf(t) {
  if (typeof t === "string") return t.trim();
  return `${t.file}::${t.name}`;
}

export function compare(failing, known = knownFailing()) {
  // Every failing entry is a key; one without a file can never match the baseline, so it is new.
  const byKey = new Map(known.map((k) => [keyOf(k), k]));
  const now = new Set(failing.map(keyOf));
  const newFailures = [];
  for (const t of failing) {
    const k = keyOf(t);
    const base = byKey.get(k);
    if (!base) newFailures.push(k);
    // shortcut: reason is compared only when the caller supplies one (string form carries none).
    else if (typeof t === "object" && t.reason !== undefined && base.reason !== undefined && t.reason !== base.reason)
      newFailures.push(`${k} (new reason: ${t.reason})`);
  }
  return { newFailures: [...new Set(newFailures)], fixed: [...byKey.keys()].filter((k) => !now.has(k)) };
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let input = "";
  process.stdin.setEncoding("utf8");
  for await (const chunk of process.stdin) input += chunk;
  const names = input.split("\n").map((s) => s.trim()).filter(Boolean);
  const r = compare(names);
  for (const n of r.newFailures) console.log(`new failure: ${n}`);
  for (const n of r.fixed) console.log(`fixed (trim from test-baseline.json): ${n}`);
  process.exit(r.newFailures.length ? 1 : 0);
}
