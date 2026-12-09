import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { homedir } from "node:os";
// Starter copy from pon-kit templates/gates. This project owns it now: edit it here, never in the plugin.
// Repo and integration branch come from the project's .pon-kit.json (AGENT_TOOLS_CONFIG overrides the path, for tests).
// No config: repo and base stay empty, so every merge is asked about, never allowed.
const PROJECT = (() => {
  try {
    const file = process.env.AGENT_TOOLS_CONFIG || [".pon-kit.json", ".agent-tools.json"].map((n) => join(dirname(fileURLToPath(import.meta.url)), "..", n)).find((p) => existsSync(p)) || join(dirname(fileURLToPath(import.meta.url)), "..", ".pon-kit.json"); // shortcut: old-name fallback, remove after all repos migrate
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return {};
  }
})();
let REPO = PROJECT.repo ?? "";
let BASE = PROJECT.integrationBranch ?? "";
const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
// No repo configured: match nothing, so any --repo is treated as another repository.
const repoFlag = (r) => (r ? new RegExp(`\\s--repo\\s+${esc(r)}(?=\\s|$)`) : /(?!)/);
let THIS_REPO_FLAG = repoFlag(REPO);
// Tests set the repo and base without a config file.
export function configure({ repo = REPO, base = BASE } = {}) {
  REPO = repo;
  BASE = base;
  THIS_REPO_FLAG = repoFlag(REPO);
}
// Loaded dynamically: a static import of a broken factory-guard.mjs is a link error, Node exits 1, and a hook that
// exits 1 does not block. Any failure here denies and exits 2 instead (#1413).
let CLAUDE_REFUSE;
let GUARD;
try {
  GUARD = await import("./factory-guard.mjs");
  ({ CLAUDE_REFUSE } = GUARD);
  if (!(CLAUDE_REFUSE instanceof RegExp)) throw new Error("CLAUDE_REFUSE is not a RegExp");
  if (typeof GUARD.load !== "function") throw new Error("factory-guard.mjs has no load()");
} catch (e) {
  process.stdout.write(JSON.stringify({ hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: "deny",
    permissionDecisionReason: `merge-gate: scripts/factory-guard.mjs could not be loaded (${e.message}), so no merge is checked` } }) + "\n");
  process.exit(2);
}

// A leading `~` or `~/...` in a `cd` target is the user's home dir, same as the shell would expand it;
// `~other-user` is left alone (no portable way to resolve it here, and it is never this project anyway).
function expandTilde(path) {
  if (path === "~") return homedir();
  if (path.startsWith("~/")) return homedir() + path.slice(1);
  return path;
}

// PreToolUse gate for `gh pr merge` (wired in .claude/settings.json).
// decide(hookInput, pr) -> { decision: "allow" | "ask" | "deny", reason } or null (no opinion).

// Up to 3 tokens may sit between `gh` and `pr merge` (`gh -R x/y pr merge`), so global flags cannot hide a merge from the gate.
const MERGE = /\bgh\s+(?:\S+\s+){0,3}?pr\s+merge\b/;
// The PR number must come right after `merge`; a number after a flag could be that flag's value (--subject 306), not the PR.
// This repository by name is fine; any other --repo would merge somewhere gh pr view did not look.
const MERGE_FLAGS = new Set([
  "--merge",
  "--squash",
  "--rebase",
  "--delete-branch",
  "-d",
  "--auto",
]);
const PR_NUMBER = /\bgh\s+pr\s+merge\s+(\d+)\b/;

// A migration, auth, payments, secrets or production-deploy change is always its own PR and
// needs a human's word (CLAUDE.md, PR batching).
// The paths come from the project's `guarded` key in .pon-kit.json, through factory-guard.mjs (one list for both
// gates). The .env rule is built in. No `guarded` key: a human merge is asked about and an agent merge is denied.
const ENV_FILE = /(^|\/)\.env/;
const sensitive = () => [ENV_FILE, ...GUARD.GUARDED_PATTERNS.filter((p) => p.refuse && p.group !== "gate").map((p) => p.re)];
const NO_GUARDED = "no guarded paths in .pon-kit.json, so the gate cannot judge this PR (add guarded paths to .pon-kit.json)";

// The gate and its wiring: a PR that changes them must not widen its own merge authority, so a human merges it.
// The list is factory-guard.mjs GATE_FILE_PATTERNS (built-ins plus the project's `gateFiles`). .claude/settings.json is a gate
// file only when the project lists it (Pon, 2026-11-19); the agent path also denies .claude/ files outside CLAUDE_REFUSE (#1413).
const GATE_FILES = () => (GUARD.load(), GUARD.GATE_FILE_PATTERNS);

// Agent merges (the /factory pipeline) get stricter rules. The agent rules apply when the goal agent's environment says so
// (GOAL_AGENT=1 is set on the `claude -p` process, so a Bash command cannot unset it for this hook) or when the command
// carries the `AGENT_MERGE=1` marker. They only ever add requirements, so a human merge is unchanged.
const AGENT_SENSITIVE = () => [
  ...sensitive(),
  ...GATE_FILES(),
  // #1413: agent files and skill docs may be merged by an agent; every other .claude/ file stays human-only.
  CLAUDE_REFUSE,
  /(^|\/)\.\.(\/|$)/,
  /^scripts\/(merge-gate|agent-|factory-(?!agents\.test\.mjs$))/i,
];
const AGENT_MAX_LINES = 1200;
const AGENT_MAX_FILES = 40;
const AGENT_MARKER = /^\s*(?:cd\s+\S+\s*&&\s*)?AGENT_MERGE=1\s+gh\b/;

// The GitHub MCP merge tool has no shell string to parse, so it is judged on its own fields. It always gets the
// agent checks (factory-approved, crew, size, guarded files), so it is never a looser way round `gh pr merge`.
// Any server prefix counts (mcp__github__..., mcp__plugin_github_github__...).
const MCP_MERGE_TOOL = /^mcp__.*merge_pull_request$/;
function decideMcpMerge(input, pr) {
  const t = input.tool_input ?? {};
  const ask = (reason) => ({ decision: "ask", reason: `merge-gate: ${reason}` });
  if (!REPO || `${t.owner}/${t.repo}` !== REPO)
    return ask(`mcp merge names a repository other than ${REPO || "the one in .pon-kit.json"}, which the PR check did not look at`);
  const number = t.pullNumber;
  if (!number) return ask("mcp merge has no pullNumber, so the PR cannot be checked");
  // commit_title/commit_message are the MCP equivalent of --subject/--body: text the gate cannot judge.
  if (t.commit_title || t.commit_message)
    return ask(`mcp merge of PR #${number} sets a custom commit title/message, which the gate cannot judge`);
  if (!(pr?.ci === "SUCCESS" || (pr?.ci === "SKIPPED" && pr?.changes === "SUCCESS")))
    return { decision: "deny", reason: `merge-gate: ci is ${pr?.ci || "not finished"} on PR #${number}; wait for green` };
  if (pr.rules && !["SUCCESS", "SKIPPED"].includes(pr.rules))
    return { decision: "deny", reason: `merge-gate: pr-rules is ${pr.rules} on PR #${number}; wait for green` };
  if (pr.isDraft) return { decision: "deny", reason: `merge-gate: PR #${number} is a draft` };
  return decideAgent(number, pr);
}

export function decide(input, pr, opts = {}) {
  if (MCP_MERGE_TOOL.test(input?.tool_name ?? "")) return decideMcpMerge(input, pr);
  if (input?.tool_name !== "Bash") return null;
  let command = input.tool_input?.command ?? "";
  let agent = opts.agent === true;
  if (AGENT_MARKER.test(command)) {
    agent = true;
    command = command.replace(/\bAGENT_MERGE=1\s+/, "");
  }
  if (!MERGE.test(command)) return null;
  // Non-ASCII text that merely mentions `gh pr merge` (a commit message, a PR body) is not a merge: only a merge in command position is judged.
  if (
    /[^\x00-\x7f]/.test(command) &&
    !/(^|[;&|`(\n]|&&|\|\|)\s*(cd\s+\S+\s*&&\s*)?gh\s+(?:\S+\s+){0,3}?pr\s+merge\b/.test(
      command,
    )
  )
    return null;
  if (/(^|\s)--admin\b/.test(command))
    return {
      decision: "deny",
      reason: "merge-gate: --admin skips the checks and is never allowed",
    };
  // Only the merge itself (optionally after `cd <dir> &&`) is judged; any other shell syntax asks.
  // Merging output can be shortened (`2>&1`, `| tail -N`): that does not change what is merged.
  const cd = command.trim().match(/^cd\s+(\S+)\s*&&\s*/);
  // gh finds the repository from the working directory, so `cd` is only fine into this project.
  const here = (process.env.CLAUDE_PROJECT_DIR || process.cwd()).replace(
    /\/+$/,
    "",
  );
  if (cd && expandTilde(cd[1]).replace(/\/+$/, "") !== here)
    return {
      decision: "ask",
      reason:
        "merge-gate: the command changes into another directory, so gh may merge in another repository",
    };
  const merge = command
    .trim()
    .replace(/^cd\s+\S+\s*&&\s*/, "")
    .replace(/\s+2>&1(\s*\|\s*tail\s+-\d+)?$/, "")
    .replace(/\s*\|\s*tail\s+-\d+$/, "");
  // JS \s matches unicode spaces that a shell treats as part of a word; refuse anything outside plain ASCII.
  if (/[^\x20\t\x21-\x7e]/.test(merge.replace(/\t/g, " ")))
    return {
      decision: "ask",
      reason:
        "merge-gate: non-ASCII or control characters in the command, so it cannot be judged",
    };
  if (/[;&|`<>$()\n\r]/.test(merge))
    return {
      decision: "ask",
      reason:
        "merge-gate: the merge is chained with other shell syntax, so it cannot be judged on its own",
    };
  // The command must START with `gh pr merge N` (a prefix such as `rm -rf x gh pr merge 305` or `sudo` is not that merge),
  // must stay in this repo (--repo / -R / GH_REPO would merge somewhere gh pr view did not look), and must carry no quoting
  // or brace tricks that hide a flag from the checks above.
  if (!/^gh\s+pr\s+merge\s+\d+(\s|$)/.test(merge))
    return {
      decision: "ask",
      reason:
        "merge-gate: no PR number right after `gh pr merge` (or something comes before it), so the PR cannot be checked",
    };
  if (/(^|\s)(--repo\b|-R\b)|GH_REPO/.test(merge.replace(THIS_REPO_FLAG, "")))
    return {
      decision: "ask",
      reason:
        "merge-gate: the merge names another repository, which the PR check did not look at",
    };
  // Only plain merge flags: --body, --body-file, --subject and friends put arbitrary text or files into the merge commit.
  const flags = merge
    .replace(/^gh\s+pr\s+merge\s+\d+/, "")
    .replace(THIS_REPO_FLAG, "")
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (flags.some((f) => !MERGE_FLAGS.has(f)))
    return {
      decision: "ask",
      reason:
        "merge-gate: a flag outside --merge, --squash, --rebase, --delete-branch, -d and --auto, so it cannot be judged",
    };
  if (/['"\\{}]/.test(merge))
    return {
      decision: "ask",
      reason:
        "merge-gate: quotes, backslashes or braces can hide a flag, so it cannot be judged",
    };
  const number = command.match(PR_NUMBER)?.[1];
  if (!number)
    return {
      decision: "ask",
      reason:
        "merge-gate: no PR number in the command, so the PR cannot be checked",
    };
  // ci is SKIPPED on purpose for a docs/tooling-only diff (scripts/ci-changes.sh); then the `changes` job that decided it must have passed.
  if (
    !(
      pr?.ci === "SUCCESS" ||
      (pr?.ci === "SKIPPED" && pr?.changes === "SUCCESS")
    )
  )
    return {
      decision: "deny",
      reason: `merge-gate: ci is ${pr?.ci || "not finished"} on PR #${number}; wait for green`,
    };
  // pr-rules (size, ticket ids, isolation, branch flow): a failing or unfinished one is a wait, not a popup.
  // No pr-rules entry at all (a PR from before the check existed) has no opinion.
  if (pr.rules && !["SUCCESS", "SKIPPED"].includes(pr.rules))
    return {
      decision: "deny",
      reason: `merge-gate: pr-rules is ${pr.rules} on PR #${number}; wait for green`,
    };
  if (pr.isDraft)
    return { decision: "deny", reason: `merge-gate: PR #${number} is a draft` };
  if (agent) return decideAgent(number, pr);
  if (!BASE || pr.baseRefName !== BASE)
    return {
      decision: "ask",
      reason: `merge-gate: PR #${number} targets ${pr.baseRefName}; merging it can deploy production, so it needs a human go-ahead`,
    };
  // GitHub computes mergeability a few seconds after a push: that is a retry, not a question.
  if (!pr.mergeable || pr.mergeable === "UNKNOWN")
    return {
      decision: "deny",
      reason: `merge-gate: GitHub has not computed whether PR #${number} is mergeable yet; retry in a few seconds`,
    };
  if (pr.mergeable !== "MERGEABLE")
    return {
      decision: "ask",
      reason: `merge-gate: PR #${number} is not mergeable (${pr.mergeable || "unknown"}: conflicts or GitHub has not computed it yet)`,
    };
  if (pr.renamed && !pr.previousFiles)
    return { decision: "ask", reason: `merge-gate: PR #${number} renames a file and the old path of a rename could not be read` };
  const gate = [...(pr.files ?? []), ...(pr.previousFiles ?? [])].find((f) =>
    GATE_FILES().some((re) => re.test(f)),
  );
  if (gate)
    return {
      decision: "ask",
      reason: `merge-gate: PR #${number} changes ${gate}, the merge gate itself; a PR must not widen its own merge authority, so it needs a human go-ahead`,
    };
  if (!GUARD.load()) return { decision: "ask", reason: `merge-gate: PR #${number}: ${NO_GUARDED}` };
  const touched = (pr.files ?? []).find((f) =>
    sensitive().some((re) => re.test(f)),
  );
  if (touched)
    return {
      decision: "ask",
      reason: `merge-gate: PR #${number} touches ${touched} (migration, auth, payments, secrets or deploy); it is its own PR and needs a human go-ahead`,
    };
  return {
    decision: "allow",
    reason: `merge-gate: PR #${number} is into ${BASE}, ci is green, no migration, auth, payments, secrets or deploy files`,
  };
}

// The extra rules for an agent merge: only into the integration branch, only after the factory's approval and the crew step, never a
// guarded or agent-tooling file, and not past the size guard. Anything else is denied, so the item becomes needs-human.
function decideAgent(number, pr) {
  const deny = (why) => ({
    decision: "deny",
    reason: `merge-gate (agent): PR #${number} ${why}; it becomes needs-human`,
  });
  if (!BASE || pr.baseRefName !== BASE)
    return deny(
      `targets ${pr.baseRefName}, and agents merge only into ${BASE}`,
    );
  // gh pr view lists only the new path of a rename: the old paths come from the pulls files API (main()).
  if (pr.renamed && !pr.previousFiles)
    return deny("renames a file and the old path could not be read");
  if (!GUARD.load()) return deny(NO_GUARDED);
  const guarded = [...(pr.files ?? []), ...(pr.previousFiles ?? [])].find((f) =>
    AGENT_SENSITIVE().some((re) => re.test(f)),
  );
  if (guarded)
    return deny(
      `touches ${guarded} (migration, auth, payments, secrets, deploy or agent tooling)`,
    );
  const labels = pr.labels ?? [];
  if (!labels.includes("factory-approved"))
    return deny(
      "has no factory-approved label (the approver has not said APPROVE)",
    );
  if (!labels.includes("crew-pass") && !labels.includes("crew-skipped"))
    return deny(
      "has neither crew-pass nor crew-skipped (crew testing is not done)",
    );
  if ((pr.files ?? []).length > AGENT_MAX_FILES)
    return deny(`changes ${pr.files.length} files (limit ${AGENT_MAX_FILES})`);
  if (typeof pr.lines === "number" && pr.lines > AGENT_MAX_LINES)
    return deny(`changes ${pr.lines} lines (limit ${AGENT_MAX_LINES})`);
  if (typeof pr.lines !== "number")
    return deny("size is unknown, so the size guard cannot be checked");
  return {
    decision: "allow",
    reason: `merge-gate (agent): PR #${number} is into ${BASE}, ci is green, approved, crew ${labels.includes("crew-pass") ? "passed" : "skipped (no screens changed)"}, within the size guard`,
  };
}

// A chain of plain merges (`gh pr merge 1 --squash && gh pr merge 2 --squash`) is judged one merge at a time.
// Returns the single-merge commands (an optional leading `cd <dir> &&` repeated on each), or null when the
// command is not such a chain: one merge, any other command in the chain, `||`, a pipe, a newline, or more than 10.
// Each segment still goes through decide(), which refuses any other shell syntax inside it.
const MAX_CHAIN = 10;
export function mergeSegments(command) {
  if (/[\n\r]/.test(command)) return null;
  const parts = command.trim().split(/\s*(?:&&|;)\s*/);
  const cd = /^cd\s+\S+$/.test(parts[0]) ? parts.shift() : null;
  if (parts.length < 2 || parts.length > MAX_CHAIN) return null;
  const isMerge = (p) =>
    /^(?:AGENT_MERGE=1\s+)?gh\s+pr\s+merge\s+\d+(\s|$)/.test(p);
  // A read-only status check (`gh pr view|list|checks|status`) may sit beside the merges: it changes nothing, so it is not
  // judged. It must be plain words only (no pipe, redirect, quote, substitution) and must not pick another repository.
  const isReadOnly = (p) =>
    /^gh\s+pr\s+(view|list|checks|status)(\s|$)/.test(p) &&
    /^[A-Za-z0-9_\s./=:,#@-]+$/.test(p) &&
    !/(^|\s)(--repo\b|-R\b)/.test(p);
  // /factory's own pre-merge steps (#923) may sit beside the merges: they never merge, push or pick another repository.
  // Plain words only; `2>&1` and `| tail -N` may end one. Anything else (a title edit, other flags, a quote) is not one.
  const isCompanion = (p) => {
    const q = p.replace(/\s*\|\s*tail\s+-\d+$/, "").replace(/\s+2>&1$/, "");
    return (
      /^gh\s+pr\s+edit\s+\d+(\s+--(add|remove)-label\s+[a-z0-9][a-z0-9-]*)+$/.test(
        q,
      ) ||
      /^node\s+scripts\/agent-board\.mjs\s+move\s+\d+\s+[a-z-]+$/.test(q) ||
      /^node\s+scripts\/factory-checklist\.mjs(\s+<\s+[A-Za-z0-9_./-]+)?$/.test(
        q,
      )
    );
  };
  if (!parts.every((p) => isMerge(p) || isReadOnly(p) || isCompanion(p)))
    return null;
  const merges = parts.filter(isMerge);
  if (merges.length === 0) return null;
  // One merge plus a status check is a chain too, since decide() alone would ask for the extra command.
  return merges.map((p) => (cd ? `${cd} && ${p}` : p));
}

// The strictest answer wins: deny over ask over allow. A segment with no opinion was not judged, so the chain asks.
export function combine(results) {
  if (results.some((r) => !r))
    return {
      decision: "ask",
      reason: "merge-gate: part of the chain could not be judged",
    };
  const deny = results.find((r) => r.decision === "deny");
  if (deny) return deny;
  const ask = results.find((r) => r.decision === "ask");
  if (ask) return ask;
  return { decision: "allow", reason: results.map((r) => r.reason).join("; ") };
}

// gh's `pr view --json baseRefName,isDraft,files,statusCheckRollup` -> the facts decide() uses.
export function prFacts(gh) {
  // A re-run (e.g. marking a draft PR ready) appends a new entry for the same check name rather than
  // replacing the old one, so the rollup can hold a stale SKIPPED/FAILURE next to the current result.
  // The last entry for a name is the most recent one.
  const stateOf = (name) => {
    const matches = (gh.statusCheckRollup ?? []).filter(
      (x) => (x.name ?? x.context) === name,
    );
    const c = matches.at(-1);
    return c ? c.conclusion || (c.status === "COMPLETED" ? "" : "PENDING") : "";
  };
  return {
    number: gh.number,
    baseRefName: gh.baseRefName,
    isDraft: Boolean(gh.isDraft),
    mergeable: gh.mergeable ?? "",
    ci: stateOf("ci"),
    changes: stateOf("changes"),
    rules: stateOf("pr-rules"),
    files: (gh.files ?? []).map((f) => f.path),
    renamed: (gh.files ?? []).filter((f) => f.changeType === "RENAMED").length,
    labels: (gh.labels ?? []).map((l) => l.name),
    lines:
      typeof gh.additions === "number" && typeof gh.deletions === "number"
        ? gh.additions + gh.deletions
        : undefined,
  };
}

// The old path of every renamed file (pulls files API `previous_filename`); undefined when it cannot be read.
function previousPaths(number) {
  const r = spawnSync(process.env.GH_BIN || "gh",
    ["api", "--paginate", `repos/${REPO}/pulls/${number}/files`, "--jq", ".[].previous_filename // empty"],
    { encoding: "utf8" });
  return r.status === 0 ? r.stdout.split("\n").filter(Boolean) : undefined;
}

// Claude Code's PreToolUse answer; an empty string means "no opinion".
export function hookOutput(result) {
  if (!result) return "";
  return JSON.stringify({
    hookSpecificOutput: {
      hookEventName: "PreToolUse",
      permissionDecision: result.decision,
      permissionDecisionReason: result.reason,
    },
  });
}

// Run as the hook: stdin is Claude Code's hook JSON, stdout its decision. GH_BIN overrides `gh` (tests).
function main() {
  let input;
  let raw = "";
  try {
    raw = readStdin();
    input = JSON.parse(raw);
  } catch {
    return;
  }
  const command = input?.tool_input?.command ?? "";
  const judge = (cmd) => {
    const sub = { ...input, tool_input: { ...input.tool_input, command: cmd } };
    const number =
      MCP_MERGE_TOOL.test(input?.tool_name ?? "")
        ? String(input.tool_input?.pullNumber ?? "").match(/^\d+$/)?.[0]
        : input?.tool_name === "Bash" && MERGE.test(cmd)
          ? cmd.match(PR_NUMBER)?.[1]
          : null;
    let pr = null;
    if (number) {
      const gh = spawnSync(
        process.env.GH_BIN || "gh",
        [
          "pr",
          "view",
          number,
          "--json",
          "number,baseRefName,isDraft,mergeable,files,statusCheckRollup,labels,additions,deletions",
        ],
        { encoding: "utf8" },
      );
      try {
        if (gh.status !== 0) throw new Error(gh.stderr);
        pr = prFacts(JSON.parse(gh.stdout));
        if (pr.renamed) pr.previousFiles = previousPaths(number);
      } catch {
        return {
          decision: "ask",
          reason: `merge-gate: could not read PR #${number} from GitHub, so it cannot be checked`,
        };
      }
    }
    return decide(sub, pr, { agent: process.env.GOAL_AGENT === "1" });
  };
  const segments =
    input?.tool_name === "Bash" && MERGE.test(command)
      ? mergeSegments(command)
      : null;
  const result = segments ? combine(segments.map(judge)) : judge(command);
  const out = hookOutput(result);
  if (out) process.stdout.write(out + "\n");
  if (result?.decision === "deny") recordBlocked(raw);
}

// A denied merge feeds the statusline's Blocked row (blocked-log.sh). A failure here never changes the answer.
function recordBlocked(raw) {
  const recorder = join(
    dirname(fileURLToPath(import.meta.url)),
    "..",
    ".claude",
    "hooks",
    "blocked-log.sh",
  );
  spawnSync("bash", [recorder, "add"], { input: raw, encoding: "utf8" });
}

function readStdin() {
  const chunks = [];
  const buf = Buffer.alloc(65536);
  let n;
  while ((n = readSync(0, buf, 0, buf.length, null)) > 0)
    chunks.push(Buffer.from(buf.subarray(0, n)));
  return Buffer.concat(chunks).toString("utf8");
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main();
