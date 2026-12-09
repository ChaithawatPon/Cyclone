#!/usr/bin/env node
// Mechanical check for /factory (security review finding, 2026-10-20): before a PR is opened, the changed file names
// must not include the project's guarded paths (migration, auth, payments, infra, secrets from .pon-kit.json),
// an env file, or the .claude agent, hook and settings files. The approver's judgement is not enough, so this runs on the names.
//   git diff --no-renames --name-only origin/<integrationBranch>...HEAD | node scripts/factory-guard.mjs
// Prints each refused path and exits 1; prints nothing and exits 0 when the list is clean.
//   ... | node scripts/factory-guard.mjs --classify
// Prints one JSON line {auth_pay, migration, infra, gate} and always exits 0.
// Use --no-renames so a rename shows as a delete plus an add. A line from --name-status (tab separated, a rename has
// both paths) is also understood: every path on the line is checked, so a file moved out of a guarded path is caught.
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// #1413: the .claude/ files an agent may ship and merge: agents/**/*.md, skills/<name>/SKILL.md, skills/<name>/references/**/*.md,
// agent-tools/**/*.md and agent-tools/skills/** whole. Never a hooks/ or .claude-plugin/ folder, .mcp.json or settings*.json.
// Every other .claude/ file is refused. scripts/merge-gate.mjs imports this, so both gates use one rule.
export const CLAUDE_REFUSE =
  /^\.claude\/(?!(?!.*(\/hooks\/|\/\.claude-plugin\/|\/\.mcp\.json$|\/settings[^/]*\.json$))(agents\/.+\.md|skills\/agent-tools\/(skills\/.+|.*\.md)|skills\/[^/]+\/(skill\.md|references\/.+\.md))$)/i;

// Project guarded paths come from .pon-kit.json `guarded` (AGENT_TOOLS_CONFIG overrides the path, for tests):
//   { "migration": [...], "authPay": [...], "infra": [...], "secrets": [...] }
// Each entry is a path prefix from the repo root ("drizzle/", "src/db/schema.ts"); a leading "**/" matches at any depth.
// The gate group (gate scripts, .claude/ rules, `..`) and the .env rule are built in and not configurable.
// No `guarded` key: the guard refuses to judge, so every file is refused (fail closed).
// Every pattern has the `i` flag: the macOS filesystem is case-insensitive, so `.Claude/` is still `.claude/`.
export const NO_GUARDED = "factory-guard: add guarded paths to .pon-kit.json (key `guarded`); until then every file is treated as guarded";

export const GATE_FILES = [
  /^\.(pon-kit|agent-tools)\.json$/i,
  /^scripts\/(merge-gate|factory-guard|pr-rules|test-baseline|factory-checklist)(\.test|\.gate-test)?\.mjs$/i,
  /^scripts\/test-baseline\.json$/i,
  /^\.claude\/settings\.local\.json$/i,
];

const BUILT_IN = [
  { group: "gate", refuse: false, re: /^scripts\/(merge-gate|agent-|factory-|merge-sweep|checklist|ci-|guarded-|([^/]*-)?lane)/i },
  // #1413: every .claude/ file is classified gate, but agent files, the agent-tools plugin folder and project-skill docs
  // (SKILL.md, references/) are not refused. A `..` segment is refused anywhere so it cannot step out of those paths.
  { group: "gate", refuse: false, re: /^\.claude\//i },
  { group: "gate", refuse: true, re: CLAUDE_REFUSE },
  ...GATE_FILES.map((re) => ({ group: "gate", refuse: true, re })),
  { group: "gate", refuse: true, re: /(^|\/)\.\.(\/|$)/i },
  { group: "infra", refuse: true, re: /(^|\/)\.env(\.(?!example$)[\w.-]+)?$/i },
];

const KEY_GROUP = { migration: "migration", authPay: "auth_pay", infra: "infra", secrets: "infra" };

// One guarded entry -> a case-insensitive prefix regex. Regex characters are escaped.
// An `.env.example` file never matches: it holds no secrets and is meant to be committed, so a `.env` entry in
// `secrets` must not override the built-in exception above.
export function prefixRegex(entry) {
  const clean = String(entry).trim().replace(/^\.\//, "");
  const any = clean.startsWith("**/");
  const body = (any ? clean.slice(3) : clean).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`^(?!(?:.*\\/)?\\.env\\.example$)${any ? "(?:.*\\/)?" : ""}${body}`, "i");
}

// The project's patterns by group, or null when the config has no `guarded` key.
export function projectPatterns(guarded) {
  if (!guarded || typeof guarded !== "object") return null;
  const out = [];
  for (const [key, group] of Object.entries(KEY_GROUP))
    for (const entry of guarded[key] ?? []) if (String(entry).trim()) out.push({ group, refuse: true, re: prefixRegex(entry) });
  return out;
}

function readConfig() {
  try {
    const file = process.env.AGENT_TOOLS_CONFIG || [".pon-kit.json", ".agent-tools.json"].map((n) => join(dirname(fileURLToPath(import.meta.url)), "..", n)).find((p) => existsSync(p)) || join(dirname(fileURLToPath(import.meta.url)), "..", ".pon-kit.json"); // shortcut: old-name fallback, remove after all repos migrate
    const { guarded, gateFiles } = JSON.parse(readFileSync(file, "utf8"));
    return { guarded, gateFiles };
  } catch {
    return {};
  }
}

// Live bindings: configure() rebuilds them. Read lazily on first use so tests can set AGENT_TOOLS_CONFIG first.
export let GUARDED_PATTERNS = BUILT_IN;
export let GATE_FILE_PATTERNS = GATE_FILES;
export let CONFIGURED = false;
let loaded = false;
export function configure({ guarded, gateFiles } = {}) {
  const project = projectPatterns(guarded);
  const extra = (Array.isArray(gateFiles) ? gateFiles : []).filter((e) => String(e).trim()).map(prefixRegex);
  CONFIGURED = project !== null;
  GATE_FILE_PATTERNS = [...GATE_FILES, ...extra];
  GUARDED_PATTERNS = [...BUILT_IN, ...extra.map((re) => ({ group: "gate", refuse: true, re })), ...(project ?? [])];
  loaded = true;
  return CONFIGURED;
}
export function load() {
  if (!loaded) configure(readConfig());
  return CONFIGURED;
}

const GROUPS = ["auth_pay", "migration", "infra", "gate"];
// Precedence when one path matches more than one group: the gate wins, then infra, then auth_pay, then migration.
const PRECEDENCE = ["gate", "infra", "auth_pay", "migration"];

// git quotes odd names ("a\303\251.md") unless core.quotepath=false: undo that so the patterns still match.
function unquote(name) {
  if (!/^".*"$/.test(name)) return name;
  const bytes = [];
  const body = name.slice(1, -1);
  for (let i = 0; i < body.length; i++) {
    if (body[i] === "\\" && /^[0-7]{3}$/.test(body.slice(i + 1, i + 4))) { bytes.push(parseInt(body.slice(i + 1, i + 4), 8)); i += 3; }
    else if (body[i] === "\\" && i + 1 < body.length) { bytes.push(...Buffer.from({ n: "\n", t: "\t" }[body[i + 1]] ?? body[i + 1])); i += 1; }
    else bytes.push(...Buffer.from(body[i]));
  }
  return Buffer.from(bytes).toString("utf8");
}

function cleanPath(f) {
  return unquote(f).replace(/^\.\//, "").toLowerCase();
}

// Every path on one input line: a plain name is one path; a --name-status line ("R100\told\tnew") gives the previous
// and the new path (the leading status letter is dropped).
function pathsOf(line) {
  const parts = line.split("\t");
  if (parts.length > 1 && /^[A-Z]\d*$/.test(parts[0])) parts.shift();
  return parts.map(cleanPath);
}

export function forbiddenPaths(files) {
  if (!load()) return [...files];
  return files.filter((f) => pathsOf(f).some((path) => GUARDED_PATTERNS.some((p) => p.refuse && p.re.test(path))));
}

// Groups the changed names: { auth_pay, migration, infra, gate }, each a list of the names given. Never throws.
export function classifyGuarded(files) {
  const out = Object.fromEntries(GROUPS.map((g) => [g, []]));
  // Not configured: every name is treated as the strictest group.
  if (!load()) return { ...out, gate: [...files] };
  for (const f of files) {
    const paths = pathsOf(f);
    // One path gets one group (PRECEDENCE: gate, infra, auth_pay, migration), so an infra file inside an auth or
    // prisma path is infra. The gate is exclusive; otherwise a line (a rename may span groups) is listed in every
    // group any of its paths lands in.
    const groupOf = (path) => PRECEDENCE.find((g) => GUARDED_PATTERNS.some((p) => p.group === g && p.re.test(path)));
    const groups = new Set(paths.map(groupOf));
    if (groups.has("gate")) { out.gate.push(f); continue; }
    for (const g of PRECEDENCE) if (groups.has(g)) out[g].push(f);
  }
  return out;
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let input = "";
  process.stdin.setEncoding("utf8");
  for await (const chunk of process.stdin) input += chunk;
  const files = input.split("\n").map((l) => l.trim()).filter(Boolean);
  if (process.argv.includes("--classify")) {
    if (!load()) console.error(NO_GUARDED);
    console.log(JSON.stringify(classifyGuarded(files)));
    process.exit(0);
  }
  if (!load()) console.error(NO_GUARDED);
  const bad = forbiddenPaths(files);
  if (bad.length) { console.log(bad.join("\n")); process.exit(1); }
}
