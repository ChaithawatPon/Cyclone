// CI version of the workflow rules (#1078): PR size, ticket id in commit subjects, risky-change
// isolation and the branch flow into main. Mirrors .claude/hooks/pr-batch-guard.sh so a PR
// opened without the local hook still fails ci. Usage in CI: node scripts/pr-rules.mjs
// (env BASE_SHA, HEAD_SHA, BASE_REF, HEAD_REF, PR_BODY). Exit 1 = a rule failed.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { GUARDED_PATTERNS, load as loadGuarded } from "./factory-guard.mjs";

export const MAX_LINES = 1200;
export const MAX_FILES = 40;
// Migration, auth, payments, infra and secrets paths come from the project's `guarded` key in .pon-kit.json, through
// factory-guard.mjs (one list for every gate). The root .env rule is built in.
const ENV_FILE = /^\.env/;
const groupRes = (groups) => (loadGuarded(), GUARDED_PATTERNS).filter((p) => p.refuse && groups.includes(p.group)).map((p) => p.re);
const isRisky = (path) => ENV_FILE.test(path) || groupRes(["migration", "auth_pay", "infra"]).some((re) => re.test(path));
// A migration PR is generated and may be large, so the size rule skips it.
const isMigration = (path) => groupRes(["migration"]).some((re) => re.test(path));
export const NO_GUARDED = "guarded: no guarded paths in .pon-kit.json, so the PR rules cannot judge risky files (add guarded paths to .pon-kit.json).";
// Generated from the schema; its sync test needs it in the same PR as a schema change, so it is not "mixed in".
const GENERATED_DB_DOC = /^docs\/DATABASE\.md$/;
const NOT_COUNTED = /(^|\/)pnpm-lock\.yaml$|^docs\/DATABASE\.md$|__snapshots__\/|\.snap$/;
const TICKET = /(#\d+|\bDEV-\d+)/;
// Cyclone is trunk-based: feature branches go straight into main, so the type prefixes count as allowed heads.
const MAIN_HEADS = /^(release|hotfix|sync|feat|fix|docs|chore|refactor)\//;

export function checkSize(files) {
  if (files.some((f) => isMigration(f.path))) return [];
  const counted = files.filter((f) => !NOT_COUNTED.test(f.path));
  const lines = counted.reduce((n, f) => n + f.add + f.del, 0);
  if (lines > MAX_LINES || counted.length > MAX_FILES) {
    return [`size: ${lines} changed lines in ${counted.length} files (limit ${MAX_LINES} lines or ${MAX_FILES} files). Split into two themed PRs.`];
  }
  return [];
}

export function checkTicketIds(commits) {
  return commits
    .filter((c) => (c.parents ?? 1) < 2 && !TICKET.test(c.subject))
    .map((c) => `ticket: commit subject has no #n or DEV-n: "${c.subject}"`);
}

export function checkIsolation(files) {
  const risky = files.filter((f) => isRisky(f.path));
  const other = files.filter((f) => !isRisky(f.path) && !GENERATED_DB_DOC.test(f.path));
  if (risky.length && other.length) {
    return [`isolation: migration, auth, payments, secrets or workflow files (${risky[0].path}) are always their own PR; ${other.length} other file(s) mixed in, first: ${other[0].path}.`];
  }
  return [];
}

// Starter copy from pon-kit templates/gates; this project owns it now. Branches that may never be a PR head:
// the protected and integration branches from .pon-kit.json (AGENT_TOOLS_CONFIG overrides the path, for tests).
const PROJECT = (() => {
  try {
    const file = process.env.AGENT_TOOLS_CONFIG || [".pon-kit.json", ".agent-tools.json"].map((n) => join(dirname(fileURLToPath(import.meta.url)), "..", n)).find((p) => existsSync(p)) || join(dirname(fileURLToPath(import.meta.url)), "..", ".pon-kit.json"); // shortcut: old-name fallback, remove after all repos migrate
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return {};
  }
})();
const NO_HEAD = [...(PROJECT.protectedBranches ?? []), PROJECT.integrationBranch ?? "development"];

export function checkBranchFlow({ base, head }) {
  const errs = [];
  if (head === "main" || NO_HEAD.includes(head)) errs.push(`branch: PR head must not be "${head}".`);
  else if (base === "main" && !MAIN_HEADS.test(head)) errs.push(`branch: PR into main must come from release/*, hotfix/*, sync/* or a feat|fix|docs|chore|refactor/* branch, not "${head}".`);
  return errs;
}

// Same escape as the local hook, read from the PR body. Skips size and isolation only.
// A placeholder such as `pr-batch-ok: <reason>` (docs text quoting the escape) is not a reason.
export function escapeReason(body = "") {
  for (const m of body.matchAll(/pr-batch-ok:[ \t]*(\S[^\n]*)/g)) {
    const reason = m[1].trim();
    if (!/^<[^>]*>/.test(reason)) return reason;
  }
  return "";
}

// The weekly release/* promotion (and a sync/* PR) into main carries already-reviewed work, including
// direct docs commits on the integration branch, so only the branch flow applies there.
const PROMOTION = /^(release|sync)\//;

export function runChecks({ files, commits, base, head, body = "" }) {
  if (base === "main" && PROMOTION.test(head)) return checkBranchFlow({ base, head });
  const escaped = escapeReason(body) !== "";
  if (!loadGuarded()) return [NO_GUARDED, ...checkTicketIds(commits), ...checkBranchFlow({ base, head })];
  return [...(escaped ? [] : [...checkSize(files), ...checkIsolation(files)]), ...checkTicketIds(commits), ...checkBranchFlow({ base, head })];
}

function git(args) {
  const r = spawnSync("git", args, { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr}`);
  return r.stdout;
}

export function gather(baseSha, headSha) {
  const files = git(["diff", "--numstat", `${baseSha}...${headSha}`])
    .split("\n").filter(Boolean).map((l) => {
      const [a, d, ...p] = l.split("\t");
      return { path: p.join("\t"), add: a === "-" ? 0 : +a, del: d === "-" ? 0 : +d };
    });
  const commits = git(["log", "--format=%P%x09%s", `${baseSha}..${headSha}`])
    .split("\n").filter(Boolean).map((l) => {
      const [parents, ...s] = l.split("\t");
      return { subject: s.join("\t"), parents: parents.split(" ").filter(Boolean).length };
    });
  return { files, commits };
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const { BASE_SHA, HEAD_SHA, BASE_REF = "", HEAD_REF = "", PR_BODY = "" } = process.env;
  if (!BASE_SHA || !HEAD_SHA) { console.error("pr-rules: BASE_SHA and HEAD_SHA required"); process.exit(2); }
  const errs = runChecks({ ...gather(BASE_SHA, HEAD_SHA), base: BASE_REF, head: HEAD_REF, body: PR_BODY });
  if (errs.length) { for (const e of errs) console.error(`pr-rules: ${e}`); process.exit(1); }
  console.log("pr-rules: all checks passed");
}
