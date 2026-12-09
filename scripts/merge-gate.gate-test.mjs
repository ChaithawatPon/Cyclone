import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync, chmodSync, readFileSync } from "node:fs";
import { tmpdir, homedir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import {
  decide,
  prFacts,
  hookOutput,
  mergeSegments,
  combine,
  configure,
} from "./merge-gate.mjs";

// Fixture project: the real gate reads these from the project's .pon-kit.json.
configure({ repo: "acme/widgets", base: "development" });
const FIXTURE_CONFIG = fileURLToPath(new URL("./pon-kit.fixture.json", import.meta.url));
// The guard reads `guarded` lazily from this file, so the first project's paths keep the cases below meaningful.
process.env.AGENT_TOOLS_CONFIG = FIXTURE_CONFIG;

const bash = (command) => ({ tool_name: "Bash", tool_input: { command } });

test("a command that is not a PR merge gets no opinion", () => {
  assert.equal(decide(bash("git status"), null), null);
  assert.equal(decide(bash("gh pr view 305"), null), null);
});

test("a merge without a PR number cannot be checked, so it asks", () => {
  const r = decide(bash("gh pr merge --merge"), null);
  assert.equal(r.decision, "ask");
  assert.match(r.reason, /PR number/);
});

const green = {
  number: 305,
  baseRefName: "development",
  isDraft: false,
  mergeable: "MERGEABLE",
  ci: "SUCCESS",
  changes: "SUCCESS",
  files: ["docs/x.md"],
};

test("a PR whose ci is red or still running is denied", () => {
  for (const ci of ["FAILURE", "PENDING", "", null]) {
    const r = decide(bash("gh pr merge 305 --merge"), { ...green, ci });
    assert.equal(r.decision, "deny", `ci=${ci}`);
    assert.match(r.reason, /ci/);
  }
});

test("a PR whose ci was skipped on purpose (changes job SUCCESS) is allowed, whatever the author or files", () => {
  const skipped = { ...green, ci: "SKIPPED" };
  for (const files of [
    ["docs/a.md", "docs/research/b.png"],
    ["README.md"],
    ["scripts/x.mjs"],
    [".claude/skills/x.md"],
  ]) {
    assert.equal(
      decide(bash("gh pr merge 305 --merge"), { ...skipped, files }).decision,
      "allow",
      JSON.stringify(files),
    );
  }
});

test("a skipped ci without a successful changes job is still denied", () => {
  for (const changes of ["FAILURE", "PENDING", "SKIPPED", "", undefined]) {
    const r = decide(bash("gh pr merge 305 --merge"), {
      ...green,
      ci: "SKIPPED",
      changes,
    });
    assert.equal(r.decision, "deny", `changes=${changes}`);
  }
});

test("a PR with conflicts asks; one whose mergeability is not computed yet is denied with a retry", () => {
  const c = decide(bash("gh pr merge 305 --merge"), { ...green, mergeable: "CONFLICTING" });
  assert.equal(c.decision, "ask");
  assert.match(c.reason, /conflict|mergeable/);
  for (const mergeable of ["UNKNOWN", "", undefined]) {
    const r = decide(bash("gh pr merge 305 --merge"), { ...green, mergeable });
    assert.equal(r.decision, "deny", `mergeable=${mergeable}`);
    assert.match(r.reason, /retry/);
  }
});

test("pr-rules must have passed or been skipped; a missing entry has no opinion", () => {
  for (const rules of ["FAILURE", "PENDING", "CANCELLED"]) {
    const r = decide(bash("gh pr merge 305 --merge"), { ...green, rules });
    assert.equal(r.decision, "deny", rules);
    assert.match(r.reason, /pr-rules/);
  }
  for (const rules of ["SUCCESS", "SKIPPED", "", undefined])
    assert.equal(decide(bash("gh pr merge 305 --merge"), { ...green, rules }).decision, "allow", `rules=${rules}`);
});

test("prFacts reads the pr-rules check", () => {
  const f = prFacts({ number: 1, statusCheckRollup: [{ name: "pr-rules", conclusion: "FAILURE" }] });
  assert.equal(f.rules, "FAILURE");
});

test("a PR that changes the gate itself asks, so a PR cannot widen its own merge authority", () => {
  for (const file of ["scripts/merge-gate.mjs", ".claude/settings.local.json"]) {
    const r = decide(bash("gh pr merge 305 --merge"), {
      ...green,
      files: ["docs/x.md", file],
    });
    assert.equal(r.decision, "ask", file);
    assert.match(r.reason, /gate/);
  }
});

test("a PR that changes .claude/settings.json merges like any other when green (Pon, 2026-11-19)", () => {
  const r = decide(bash("gh pr merge 305 --merge"), { ...green, files: ["docs/x.md", ".claude/settings.json"] });
  assert.equal(r.decision, "allow");
});

test("a PR into main asks, because merging it deploys production", () => {
  const r = decide(bash("gh pr merge 310 --merge"), {
    ...green,
    number: 310,
    baseRefName: "main",
  });
  assert.equal(r.decision, "ask");
  assert.match(r.reason, /production/);
});

test("a draft PR is denied", () => {
  const r = decide(bash("gh pr merge 305 --merge"), {
    ...green,
    isDraft: true,
  });
  assert.equal(r.decision, "deny");
  assert.match(r.reason, /draft/);
});

test("migration, auth, payments, secrets and deploy changes ask", () => {
  for (const file of [
    "packages/db/prisma/migrations/20261019_x/migration.sql",
    "packages/db/prisma/schema.prisma",
    "apps/api/src/modules/auth/auth.service.ts",
    "apps/api/src/modules/payments/payments.service.ts",
    ".github/workflows/ci.yml",
    ".railway/railway.ts",
    "apps/partner-web/wrangler.toml",
    ".env.example",
  ]) {
    const r = decide(bash("gh pr merge 305 --merge"), {
      ...green,
      files: ["docs/x.md", file],
    });
    assert.equal(r.decision, "ask", file);
    assert.match(r.reason, /own PR|go-ahead/, file);
  }
});

test("a green, safe PR into development with a plain merge command is allowed", () => {
  for (const command of [
    "gh pr merge 305 --merge",
    "gh pr merge 305 --squash",
    "gh pr merge 305 --repo acme/widgets --merge",
    "gh pr merge 305 --merge --delete-branch",
    // Showing only the last line of the output changes nothing about what is merged.
    "gh pr merge 305 --merge 2>&1",
    "gh pr merge 305 --merge 2>&1 | tail -1",
    "gh pr merge 305 --repo acme/widgets --merge 2>&1 | tail -3",
  ]) {
    const r = decide(bash(command), green);
    assert.equal(r?.decision, "allow", command);
  }
});

test("--admin is denied, because it skips the checks", () => {
  const r = decide(bash("gh pr merge 305 --merge --admin"), green);
  assert.equal(r.decision, "deny");
  assert.match(r.reason, /admin/);
});

test("a merge piped anywhere but into tail, or followed by another command, still asks", () => {
  for (const command of [
    "gh pr merge 305 --merge | sh",
    "gh pr merge 305 --merge 2>&1 | tee x",
    "gh pr merge 305 --merge | tail -1; rm -rf x",
  ]) {
    assert.equal(decide(bash(command), green)?.decision, "ask", command);
  }
});

// Review of #350: a newline runs a second command, and a flag's value must not be read as the PR number.
test("a newline after the merge asks, and so does a PR number that is a flag's value", () => {
  for (const command of [
    "gh pr merge 305 --merge\nrm -rf ~/x",
    "gh pr merge 305 --merge\r\nid",
    "gh pr merge --subject 306 305 --merge",
    "gh pr merge --body 306 305",
  ]) {
    assert.equal(
      decide(bash(command), green)?.decision,
      "ask",
      JSON.stringify(command),
    );
  }
  assert.equal(
    decide(bash("gh pr merge 305 --merge"), green)?.decision,
    "allow",
  );
});

// Second review of #350: the command must START with `gh pr merge N`, stay in this repo, and carry no quoting tricks.
test("a prefix, another repo, or quoting around a flag asks", () => {
  for (const command of [
    "rm -rf ~/x gh pr merge 305",
    "sudo gh pr merge 305 --merge",
    "bash -c gh pr merge 305",
    "GH_REPO=evil/x gh pr merge 305 --merge",
    "gh pr merge 305 --repo evil/x --merge",
    "gh pr merge 305 -R evil/x --merge",
    "gh pr merge 305 --repo acme/widgets-evil --merge",
    "gh pr merge 305 '--admin'",
    'gh pr merge 305 --ad""min',
    "gh pr merge 305 --merge \\--admin",
    "gh pr merge 305 {--merge,--admin}",
  ]) {
    assert.equal(
      decide(bash(command), green)?.decision === "allow",
      false,
      command,
    );
  }
});

// Third review of #350: glued short flags, a foreign cd, and free-form flags.
test("a glued -R value, a cd elsewhere, or a flag outside the merge whitelist asks", () => {
  const here = process.env.CLAUDE_PROJECT_DIR || process.cwd();
  for (const command of [
    "gh pr merge 305 -Revil/x",
    "gh pr merge 305 -dRevil/x",
    "cd ~/other-clone && gh pr merge 305 --merge",
    "cd /tmp && gh pr merge 305",
    "gh pr merge 305 --body-file /etc/passwd",
    "gh pr merge 305 --body *",
    "gh pr merge 305 --subject x",
  ]) {
    assert.equal(decide(bash(command), green)?.decision, "ask", command);
  }
  assert.equal(
    decide(bash(`cd ${here} && gh pr merge 305 --merge`), green)?.decision,
    "allow",
    "cd into this project is fine",
  );
});

test("cd into this project via ~ or a trailing slash is still fine", () => {
  const here = process.env.CLAUDE_PROJECT_DIR || process.cwd();
  const home = homedir();
  assert.equal(
    decide(bash(`cd ${here}/ && gh pr merge 305 --merge`), green)?.decision,
    "allow",
    "a trailing slash on the right directory is fine",
  );
  if (here.startsWith(home)) {
    const tilde = `~${here.slice(home.length)}`;
    assert.equal(
      decide(bash(`cd ${tilde} && gh pr merge 305 --merge`), green)?.decision,
      "allow",
      "~ expands to the same project directory",
    );
  }
});

// Fourth review of #350: unicode spaces, and global gh flags before `pr merge`.
test("unicode spaces ask, and `gh -R x/y pr merge` is judged (asks) instead of ignored", () => {
  for (const command of [
    "gh pr merge 305\u3000--merge",
    "gh\u00a0pr merge 305",
    "gh -R x/y pr merge 305",
    "gh --repo x/y pr merge 305 --merge",
  ]) {
    assert.equal(
      decide(bash(command), green)?.decision,
      "ask",
      JSON.stringify(command),
    );
  }
  assert.equal(decide(bash("gh pr view 305 --comments"), green), null);
});

test("a merge chained with another command asks", () => {
  for (const command of [
    "gh pr merge 305 --merge && git push origin main",
    "gh pr merge 305 --merge; rm -rf x",
    "gh pr merge 305 --merge | cat",
    "gh pr merge 305 --merge $(echo hi)",
  ]) {
    const r = decide(bash(command), green);
    assert.equal(r.decision, "ask", command);
  }
});

test("non-ASCII text that only mentions gh pr merge has no opinion, a real non-ASCII merge still asks", () => {
  assert.equal(
    decide(bash('git commit -m "fix — gate for gh pr merge 305"'), green),
    null,
  );
  assert.equal(decide(bash("gh pr merge 305　--merge"), green).decision, "ask");
});

test("prFacts reads the ci check, base, draft flag and files from gh's JSON", () => {
  const facts = prFacts({
    number: 305,
    baseRefName: "development",
    isDraft: false,
    statusCheckRollup: [
      { name: "changes", conclusion: "SUCCESS", status: "COMPLETED" },
      { name: "ci", conclusion: "SUCCESS", status: "COMPLETED" },
    ],
    mergeable: "MERGEABLE",
    files: [{ path: "docs/a.md" }, { path: "scripts/b.mjs" }],
  });
  assert.deepEqual(facts, {
    number: 305,
    baseRefName: "development",
    isDraft: false,
    mergeable: "MERGEABLE",
    ci: "SUCCESS",
    changes: "SUCCESS",
    rules: "",
    files: ["docs/a.md", "scripts/b.mjs"],
    renamed: 0,
    labels: [],
    lines: undefined,
  });
});

test("prFacts reports a running ci as PENDING and a missing ci as empty", () => {
  const running = prFacts({
    number: 1,
    baseRefName: "development",
    isDraft: false,
    files: [],
    statusCheckRollup: [{ name: "ci", conclusion: "", status: "IN_PROGRESS" }],
  });
  assert.equal(running.ci, "PENDING");
  const none = prFacts({
    number: 1,
    baseRefName: "development",
    isDraft: false,
    files: [],
    statusCheckRollup: [
      { name: "changes", conclusion: "SUCCESS", status: "COMPLETED" },
    ],
  });
  assert.equal(none.ci, "");
});

test("prFacts uses the latest entry when a check reran (e.g. draft marked ready)", () => {
  const facts = prFacts({
    number: 704,
    baseRefName: "development",
    isDraft: false,
    files: [],
    statusCheckRollup: [
      { name: "ci", conclusion: "SKIPPED", status: "COMPLETED" },
      { name: "changes", conclusion: "SKIPPED", status: "COMPLETED" },
      { name: "changes", conclusion: "SUCCESS", status: "COMPLETED" },
      { name: "ci", conclusion: "SUCCESS", status: "COMPLETED" },
    ],
  });
  assert.equal(facts.ci, "SUCCESS");
  assert.equal(facts.changes, "SUCCESS");
});

test("hookOutput writes Claude Code's PreToolUse decision format, and nothing for no opinion", () => {
  assert.equal(hookOutput(null), "");
  const out = JSON.parse(hookOutput({ decision: "deny", reason: "ci is red" }));
  assert.deepEqual(out, {
    hookSpecificOutput: {
      hookEventName: "PreToolUse",
      permissionDecision: "deny",
      permissionDecisionReason: "ci is red",
    },
  });
});

// The wired-up command: stdin is Claude Code's hook JSON, stdout is its answer. A stand-in `gh`
// (GH_BIN) answers `pr view`, so these never reach GitHub.
const script = join(dirname(fileURLToPath(import.meta.url)), "merge-gate.mjs");
function runHook(command, ghBody) {
  const dir = mkdtempSync(join(tmpdir(), "merge-gate-"));
  const gh = join(dir, "gh");
  writeFileSync(gh, `#!/bin/sh\n${ghBody}\n`);
  chmodSync(gh, 0o755);
  const r = spawnSync("node", [script], {
    input: JSON.stringify(bash(command)),
    encoding: "utf8",
    env: { ...process.env, GH_BIN: gh, AGENT_TOOLS_CONFIG: FIXTURE_CONFIG },
  });
  return { code: r.status, out: r.stdout.trim() };
}
const greenJson = JSON.stringify({
  number: 305,
  baseRefName: "development",
  isDraft: false,
  mergeable: "MERGEABLE",
  files: [{ path: "docs/a.md" }],
  statusCheckRollup: [
    { name: "ci", conclusion: "SUCCESS", status: "COMPLETED" },
  ],
});

test("the hook says nothing for a command that is not a merge", () => {
  const r = runHook("git status", "exit 99");
  assert.equal(r.code, 0);
  assert.equal(r.out, "");
});

test("the hook allows a green merge, using what gh reports", () => {
  const r = runHook("gh pr merge 305 --merge", `echo '${greenJson}'`);
  assert.equal(r.code, 0);
  assert.equal(
    JSON.parse(r.out).hookSpecificOutput.permissionDecision,
    "allow",
  );
});

test("the hook asks, never allows, when gh fails", () => {
  const r = runHook("gh pr merge 305 --merge", "echo boom >&2; exit 1");
  assert.equal(r.code, 0);
  assert.equal(JSON.parse(r.out).hookSpecificOutput.permissionDecision, "ask");
});

test("mergeSegments ignores read-only gh status checks chained after or before a merge", () => {
  assert.deepEqual(
    mergeSegments("gh pr merge 1 --squash; gh pr view 1 --json state"),
    ["gh pr merge 1 --squash"],
  );
  assert.deepEqual(
    mergeSegments("gh pr view 1 && gh pr merge 1 --squash --delete-branch"),
    ["gh pr merge 1 --squash --delete-branch"],
  );
  assert.deepEqual(
    mergeSegments(
      "gh pr merge 1 --squash 2>&1 | tail -1; gh pr view 1 --json state",
    ),
    ["gh pr merge 1 --squash 2>&1 | tail -1"],
  );
  assert.deepEqual(
    mergeSegments("cd /p && gh pr merge 1 --squash; gh pr checks 1"),
    ["cd /p && gh pr merge 1 --squash"],
  );
});

test("mergeSegments still refuses a chain that has no merge, or a status check carrying shell syntax", () => {
  assert.equal(mergeSegments("gh pr view 1; gh pr list"), null);
  assert.equal(
    mergeSegments("gh pr merge 1 --squash; gh pr view 1 | sh"),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash; gh pr view $(rm -rf x)"),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash; gh pr view 1 > /tmp/x"),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash; gh pr edit 1 --title x"),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash; gh pr view 1 --repo evil/x"),
    null,
  );
});

test("mergeSegments splits a chain of plain merges, and gives null for anything else in the chain", () => {
  assert.deepEqual(
    mergeSegments(
      "gh pr merge 1 --squash && gh pr merge 2 --squash --delete-branch",
    ),
    ["gh pr merge 1 --squash", "gh pr merge 2 --squash --delete-branch"],
  );
  assert.deepEqual(
    mergeSegments("gh pr merge 1 --squash; gh pr merge 2 --squash"),
    ["gh pr merge 1 --squash", "gh pr merge 2 --squash"],
  );
  assert.deepEqual(
    mergeSegments("cd /p && gh pr merge 1 --squash && gh pr merge 2 --squash"),
    ["cd /p && gh pr merge 1 --squash", "cd /p && gh pr merge 2 --squash"],
  );
  assert.equal(mergeSegments("gh pr merge 1 --squash"), null); // one merge: decide() judges it as before
  assert.equal(
    mergeSegments("gh pr merge 1 --squash && git push origin main"),
    null,
  );
  assert.equal(
    mergeSegments(
      "gh pr merge 1 --squash && rm -rf x && gh pr merge 2 --squash",
    ),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash || gh pr merge 2 --squash"),
    null,
  );
  assert.equal(
    mergeSegments("gh pr merge 1 --squash\ngh pr merge 2 --squash"),
    null,
  );
  assert.equal(
    mergeSegments(
      Array.from(
        { length: 11 },
        (_, i) => `gh pr merge ${i + 1} --squash`,
      ).join(" && "),
    ),
    null,
  ); // more than 10
});

test("combine takes the strictest answer: deny over ask over allow", () => {
  const allow = { decision: "allow", reason: "a" };
  const ask = { decision: "ask", reason: "b" };
  const deny = { decision: "deny", reason: "c" };
  assert.equal(combine([allow, allow]).decision, "allow");
  assert.equal(combine([allow, ask]).decision, "ask");
  assert.equal(combine([ask, deny, allow]).decision, "deny");
  assert.equal(combine([ask, deny, allow]).reason, "c");
  assert.equal(combine([allow, null]).decision, "ask"); // a segment with no opinion is not a merge we judged
});

test("the hook allows a chain of green merges, judging each PR", () => {
  const r = runHook(
    "gh pr merge 305 --squash --delete-branch && gh pr merge 306 --squash --delete-branch",
    `echo '${greenJson}'`,
  );
  assert.equal(r.code, 0);
  assert.equal(
    JSON.parse(r.out).hookSpecificOutput.permissionDecision,
    "allow",
  );
});

test("the hook asks for a chain when one PR is not green, and for a chain with another command", () => {
  const red = JSON.stringify({
    number: 306,
    baseRefName: "development",
    isDraft: false,
    mergeable: "MERGEABLE",
    files: [{ path: "docs/a.md" }],
    statusCheckRollup: [
      { name: "ci", conclusion: "FAILURE", status: "COMPLETED" },
    ],
  });
  const two = runHook(
    "gh pr merge 305 --squash && gh pr merge 306 --squash",
    `case "$3" in 306) echo '${red}';; *) echo '${greenJson}';; esac`,
  );
  assert.equal(
    JSON.parse(two.out).hookSpecificOutput.permissionDecision,
    "deny",
  );
  const mixed = runHook(
    "gh pr merge 305 --squash && git push origin main",
    `echo '${greenJson}'`,
  );
  assert.equal(
    JSON.parse(mixed.out).hookSpecificOutput.permissionDecision,
    "ask",
  );
});

// Agent merges (the /factory pipeline): stricter than a human merge, and only ever stricter.
const agentCmd = "AGENT_MERGE=1 gh pr merge 305 --squash --delete-branch";
const ready = {
  ...green,
  files: ["scripts/x.mjs", "docs/y.md"],
  labels: ["factory-approved", "crew-pass"],
  lines: 120,
};

test("agent merge: approved, crew passed, small, into development is allowed", () => {
  assert.equal(decide(bash(agentCmd), ready)?.decision, "allow");
  assert.equal(
    decide(bash(agentCmd), {
      ...ready,
      labels: ["factory-approved", "crew-skipped"],
    })?.decision,
    "allow",
  );
});

test("agent merge via the environment applies the same rules without the marker", () => {
  assert.equal(
    decide(
      bash("gh pr merge 305 --squash"),
      { ...ready, labels: [] },
      { agent: true },
    )?.decision,
    "deny",
  );
  assert.equal(
    decide(bash("gh pr merge 305 --squash"), ready, { agent: true })?.decision,
    "allow",
  );
});

test("agent merge: a human merge of the same PR is unchanged (no labels needed)", () => {
  assert.equal(
    decide(bash("gh pr merge 305 --squash"), { ...ready, labels: [] })
      ?.decision,
    "allow",
  );
});

test("agent merge is denied without approval or without crew", () => {
  assert.match(
    decide(bash(agentCmd), { ...ready, labels: ["crew-pass"] }).reason,
    /factory-approved/,
  );
  const noCrew = decide(bash(agentCmd), {
    ...ready,
    labels: ["factory-approved"],
  });
  assert.equal(noCrew.decision, "deny");
  assert.match(noCrew.reason, /crew/);
});

test("agent merge is denied for main, a failing ci, a draft, and the size guard", () => {
  assert.equal(
    decide(bash(agentCmd), { ...ready, baseRefName: "main" }).decision,
    "deny",
  );
  assert.equal(
    decide(bash(agentCmd), { ...ready, ci: "FAILURE" }).decision,
    "deny",
  );
  assert.equal(
    decide(bash(agentCmd), { ...ready, isDraft: true }).decision,
    "deny",
  );
  assert.match(
    decide(bash(agentCmd), { ...ready, lines: 1201 }).reason,
    /1201 lines/,
  );
  assert.equal(
    decide(bash(agentCmd), { ...ready, lines: 1200 }).decision,
    "allow",
  );
  const many = Array.from({ length: 41 }, (_, i) => `docs/f${i}.md`);
  assert.match(
    decide(bash(agentCmd), { ...ready, files: many }).reason,
    /41 files/,
  );
  assert.match(
    decide(bash(agentCmd), { ...ready, lines: undefined }).reason,
    /size is unknown/,
  );
});

test("agent merge is denied (not asked) for guarded files and for the agent's own tooling", () => {
  for (const file of [
    "packages/db/prisma/schema.prisma",
    "apps/api/src/modules/auth/x.ts",
    ".github/workflows/ci.yml",
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".claude/hooks/x.sh",
    ".claude/.factory-auto-merge",
    ".claude/skills/factory/scripts/run.sh",
    ".claude/skills/agent-tools/plugin.json",
    ".claude/skills/agent-tools/hooks/hooks.json",
    ".claude/skills/agent-tools/.mcp.json",
    ".claude/skills/agent-tools/.claude-plugin/plugin.json",
    ".claude/skills/agent-tools/skills/ship/settings.json",
    ".claude/skills/factory/references/x.sh",
    ".claude/agents/x.json",
    "SCRIPTS/Agent-board.mjs",
    ".claude/agents/../settings.json",
    ".claude/skills/agent-tools/../../settings.json",
    "docs/agents/../../.claude/hooks/x.sh",
    ".CLAUDE/hooks/x.sh",
    ".Claude/Settings.json",
    "scripts/merge-gate.mjs",
    "scripts/factory-guard.mjs",
    "scripts/factory-guard.test.mjs",
    "scripts/agent-board.mjs",
    "scripts/factory-lane.mjs",
    "scripts/factory-agents.mjs",
  ]) {
    const r = decide(bash(agentCmd), { ...ready, files: [file] });
    assert.equal(r.decision, "deny", file);
    assert.match(r.reason, /needs-human/, file);
  }
});

// #1413: a PR whose every file is agent tooling docs, agent files or their tests may be merged by the agent.
test("agent merge allows PRs that touch only the pon-kit, agent and skill-doc paths (#1413)", () => {
  const allowed = [
    ".claude/skills/agent-tools/README.md",
    ".claude/skills/agent-tools/skills/ship/scripts/run.sh",
    ".claude/agents/test-crew/crew.md",
    ".Claude/Agents/x.md",
    ".claude/skills/factory/SKILL.md",
    ".claude/skills/factory/references/roles/builder.md",
    "docs/agents/workflow-rules.md",
    "scripts/factory-agents.test.mjs",
    "scripts/ship-skill.test.mjs",
    "scripts/close-session-skill.test.mjs",
    "scripts/timesheet-skill.test.mjs",
    "scripts/check-agent-models.mjs",
    "scripts/check-agent-models.test.mjs",
  ];
  for (const file of allowed)
    assert.equal(decide(bash(agentCmd), { ...ready, files: [file] }).decision, "allow", file);
  assert.equal(decide(bash(agentCmd), { ...ready, files: allowed }).decision, "allow");
  const mixed = decide(bash(agentCmd), { ...ready, files: [".claude/agents/a.md", ".claude/hooks/x.sh"] });
  assert.equal(mixed.decision, "deny");
  assert.match(mixed.reason, /\.claude\/hooks\/x\.sh/);
});

// #1413: GitHub's pr view lists only the new path of a rename, so the old path must be checked too.
test("agent merge checks the old path of a renamed file (#1413)", () => {
  const renamed = (from, to) => ({ ...ready, files: [to], renamed: 1, previousFiles: [from] });
  for (const from of ["scripts/merge-gate.mjs", ".claude/hooks/x.sh", ".claude/settings.json"]) {
    const r = decide(bash(agentCmd), renamed(from, ".claude/agents/x.md"));
    assert.equal(r.decision, "deny", from);
    assert.match(r.reason, new RegExp(from.replace(/[.\/]/g, "\\$&")), from);
  }
  assert.equal(decide(bash(agentCmd), renamed(".claude/skills/ship/SKILL.md", ".claude/skills/agent-tools/skills/ship/SKILL.md")).decision, "allow");
  assert.equal(decide(bash(agentCmd), { ...ready, renamed: 1 }).decision, "deny", "old paths unknown");
  const human = decide(bash("gh pr merge 305 --merge"), { ...green, files: ["docs/x.md"], renamed: 1, previousFiles: ["scripts/merge-gate.mjs"] });
  assert.equal(human.decision, "ask");
});

test("prFacts counts renames from changeType", () => {
  assert.equal(prFacts({ files: [{ path: "a", changeType: "RENAMED" }, { path: "b", changeType: "MODIFIED" }] }).renamed, 1);
});

test("agent merge keeps the other checks: --admin, another repo and chained commands still stop it", () => {
  assert.equal(
    decide(bash("AGENT_MERGE=1 gh pr merge 305 --squash --admin"), ready)
      .decision,
    "deny",
  );
  assert.notEqual(
    decide(bash("AGENT_MERGE=1 gh pr merge 305 --repo evil/x --squash"), ready)
      ?.decision,
    "allow",
  );
  assert.notEqual(
    decide(bash("AGENT_MERGE=1 gh pr merge 305 --squash && rm -rf x"), ready)
      ?.decision,
    "allow",
  );
});

test("prFacts carries the labels and the changed lines", () => {
  const f = prFacts({
    number: 1,
    baseRefName: "development",
    isDraft: false,
    statusCheckRollup: [{ name: "ci", conclusion: "SUCCESS" }],
    files: [{ path: "a" }],
    labels: [{ name: "crew-pass" }],
    additions: 10,
    deletions: 5,
  });
  assert.deepEqual(f.labels, ["crew-pass"]);
  assert.equal(f.lines, 15);
});

test("mergeSegments lets /factory's pre-merge steps share a call with the merge (#923)", () => {
  assert.deepEqual(
    mergeSegments(
      "node scripts/factory-checklist.mjs < /tmp/c.json && gh pr edit 874 --add-label factory-approved --add-label crew-skipped && node scripts/agent-board.mjs move 856 merging 2>&1 | tail -2; AGENT_MERGE=1 gh pr merge 874 --squash --delete-branch 2>&1 | tail -5",
    ),
    ["AGENT_MERGE=1 gh pr merge 874 --squash --delete-branch 2>&1 | tail -5"],
  );
});

test("a pre-merge step does not let anything else through (#923)", () => {
  assert.equal(
    mergeSegments("gh pr edit 1 --title x && gh pr merge 1 --squash"),
    null,
  );
  assert.equal(
    mergeSegments(
      "gh pr edit 1 --add-label a --repo evil/x && gh pr merge 1 --squash",
    ),
    null,
  );
  assert.equal(
    mergeSegments(
      "node scripts/agent-board.mjs move 1 merging; rm -rf x; gh pr merge 1 --squash",
    ),
    null,
  );
  assert.equal(
    mergeSegments(
      "node scripts/factory-checklist.mjs < $(evil) && gh pr merge 1 --squash",
    ),
    null,
  );
  assert.equal(
    mergeSegments(
      "echo x | node scripts/factory-checklist.mjs && gh pr merge 1 --squash",
    ),
    null,
  );
  assert.equal(
    mergeSegments("gh pr edit 1 --add-label a && git push origin main"),
    null,
  );
});

test("the AGENT_MERGE marker on a chained merge is judged by the agent rules, and denies still apply (#923)", () => {
  const segs = mergeSegments(
    "gh pr edit 1 --add-label crew-pass && AGENT_MERGE=1 gh pr merge 1 --squash",
  );
  assert.deepEqual(segs, ["AGENT_MERGE=1 gh pr merge 1 --squash"]);
  const r = decide(bash(segs[0]), {
    number: 1,
    baseRefName: "main",
    isDraft: false,
    ci: "SUCCESS",
    files: [],
    lines: 1,
    labels: [],
  });
  assert.equal(r.decision, "deny");
});

const mcpMerge = (tool_input) => ({
  tool_name: "mcp__github__merge_pull_request",
  tool_input,
});
const mcpBase = { owner: "acme", repo: "widgets", pullNumber: 305 };

test("the mcp merge tool gets the agent checks: green ci alone is not enough", () => {
  assert.equal(decide(mcpMerge(mcpBase), green).decision, "deny");
});

test("the mcp merge tool allows an approved, crew-cleared PR and denies the rest", () => {
  assert.equal(decide(mcpMerge(mcpBase), ready).decision, "allow");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, ci: "FAILURE" }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, isDraft: true }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, baseRefName: "main" }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, labels: ["crew-pass"] }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, lines: 99999 }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, files: ["scripts/merge-gate.mjs"] }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, files: ["apps/api/src/modules/auth/auth.service.ts"] }).decision, "deny");
});

test("mcp merge to another repo, with a custom title, or without a pullNumber asks", () => {
  assert.equal(decide(mcpMerge({ ...mcpBase, owner: "someone-else" }), ready).decision, "ask");
  assert.equal(decide(mcpMerge({ ...mcpBase, commit_title: "x" }), ready).decision, "ask");
  assert.equal(decide(mcpMerge({ owner: "acme", repo: "widgets" }), null).decision, "ask");
});

test("mcp merge: failing or unfinished pr-rules is denied like gh pr merge", () => {
  for (const rules of ["FAILURE", "PENDING"])
    assert.equal(decide(mcpMerge(mcpBase), { ...ready, rules }).decision, "deny");
  for (const rules of ["SUCCESS", "SKIPPED", ""])
    assert.equal(decide(mcpMerge(mcpBase), { ...ready, rules }).decision, "allow");
});

test("a differently prefixed merge_pull_request tool is gated the same", () => {
  const other = (pr) => decide({ tool_name: "mcp__plugin_github_github__merge_pull_request", tool_input: mcpBase }, pr);
  assert.equal(other(green).decision, "deny");
  assert.equal(other(ready).decision, "allow");
  assert.equal(decide({ tool_name: "mcp__x__merge_pull_requests", tool_input: mcpBase }, green), null);
});

test("mcp merge: commit_message alone asks", () => {
  assert.equal(decide(mcpMerge({ ...mcpBase, commit_message: "x" }), ready).decision, "ask");
});

test("mcp merge: pr unreadable (null) is denied", () => {
  assert.equal(decide(mcpMerge(mcpBase), null).decision, "deny");
});

test("mcp merge: ci SKIPPED with changes SUCCESS passes ci; over 40 files and undefined lines deny", () => {
  const skipped = { ...ready, ci: "SKIPPED", changes: "SUCCESS" };
  assert.equal(decide(mcpMerge(mcpBase), skipped).decision, "allow");
  assert.equal(decide(mcpMerge(mcpBase), { ...skipped, changes: "FAILURE" }).decision, "deny");
  const many = Array.from({ length: 41 }, (_, i) => `docs/f${i}.md`);
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, files: many }).decision, "deny");
  assert.equal(decide(mcpMerge(mcpBase), { ...ready, lines: undefined }).decision, "deny");
});

function runMcpHook(pullNumber, ghBody) {
  const dir = mkdtempSync(join(tmpdir(), "merge-gate-"));
  const gh = join(dir, "gh");
  writeFileSync(gh, `#!/bin/sh\n${ghBody}\n`);
  chmodSync(gh, 0o755);
  const r = spawnSync("node", [script], {
    input: JSON.stringify(mcpMerge({ ...mcpBase, pullNumber })),
    encoding: "utf8",
    env: { ...process.env, GH_BIN: gh, AGENT_TOOLS_CONFIG: FIXTURE_CONFIG },
  });
  return r.stdout.trim() ? JSON.parse(r.stdout).hookSpecificOutput.permissionDecision : "";
}

test("main(): mcp pullNumber 305 is read from gh; 305abc is not looked up and is denied", () => {
  const readsPr = `[ "$3" = 305 ] && echo '${greenJson}' || exit 9`;
  assert.equal(runMcpHook(305, readsPr), "deny"); // green ci, but no approval labels
  assert.equal(runMcpHook("305", readsPr), "deny");
  assert.equal(runMcpHook("305abc", "exit 99"), "deny");
});

// #1413: a hook that exits 1 does not block, so a broken factory-guard.mjs must deny and exit 2, never fail open.
test("a missing or broken factory-guard.mjs denies with exit code 2 (#1413)", () => {
  const src = join(dirname(fileURLToPath(import.meta.url)), "merge-gate.mjs");
  for (const guard of [null, "export const CLAUDE_REFUSE = ;", "export const OTHER = 1;"]) {
    const dir = mkdtempSync(join(tmpdir(), "mg-guard-"));
    writeFileSync(join(dir, "merge-gate.mjs"), readFileSync(src));
    if (guard !== null) writeFileSync(join(dir, "factory-guard.mjs"), guard);
    const r = spawnSync("node", [join(dir, "merge-gate.mjs")], {
      input: JSON.stringify({ tool_name: "Bash", tool_input: { command: "gh pr merge 1 --merge" } }),
      encoding: "utf8",
    });
    assert.equal(r.status, 2, String(guard));
    assert.equal(JSON.parse(r.stdout).hookSpecificOutput.permissionDecision, "deny", String(guard));
  }
});

test("human merge asks when a rename's old path could not be read, and factory-guard is a gate file (#1413)", () => {
  const r = decide(bash("gh pr merge 305 --merge"), { ...green, files: ["docs/x.md"], renamed: 1, previousFiles: undefined });
  assert.equal(r.decision, "ask");
  assert.match(r.reason, /old path of a rename could not be read/);
  for (const f of ["scripts/factory-guard.mjs", "scripts/factory-guard.test.mjs"])
    assert.match(decide(bash("gh pr merge 305 --merge"), { ...green, files: [f] }).reason, /merge gate itself/, f);
});

test("with no project config (empty repo and base) a green merge is never allowed", () => {
  configure({ repo: "", base: "" });
  try {
    const r = decide(bash("gh pr merge 305 --merge"), { ...green, files: ["docs/x.md"] });
    assert.notEqual(r?.decision, "allow");
    assert.notEqual(decide(bash("gh pr merge 305 --merge --repo  other/repo"), { ...green, files: ["docs/x.md"] })?.decision, "allow");
  } finally {
    configure({ repo: "acme/widgets", base: "development" });
  }
});

test("custom guarded paths from the config make a human merge ask and an agent merge deny", async () => {
  const guard = await import("./factory-guard.mjs");
  const fixture = JSON.parse(readFileSync(FIXTURE_CONFIG, "utf8")).guarded;
  try {
    guard.configure({ guarded: { migration: ["drizzle/"], authPay: ["src/lib/auth/"], infra: ["ops/"], secrets: [] } });
    for (const f of ["drizzle/0001.sql", "src/lib/auth/session.ts", "ops/deploy.sh"]) {
      assert.equal(decide(bash("gh pr merge 305 --merge"), { ...green, files: [f] }).decision, "ask", f);
      assert.equal(decide(bash("AGENT_MERGE=1 gh pr merge 305 --squash"), { ...green, files: [f] }, { agent: true }).decision, "deny", f);
    }
    assert.equal(decide(bash("gh pr merge 305 --merge"), { ...green, files: ["packages/db/prisma/schema.prisma"] }).decision, "allow");
  } finally {
    guard.configure({ guarded: fixture });
  }
});

test("no guarded key: a human merge asks, an agent merge is denied, both say how to fix it", async () => {
  const guard = await import("./factory-guard.mjs");
  const fixture = JSON.parse(readFileSync(FIXTURE_CONFIG, "utf8")).guarded;
  try {
    guard.configure({});
    const human = decide(bash("gh pr merge 305 --merge"), { ...green, files: ["docs/x.md"] });
    assert.equal(human.decision, "ask");
    assert.match(human.reason, /add guarded paths to \.pon-kit\.json/);
    const agent = decide(bash("AGENT_MERGE=1 gh pr merge 305 --squash"), { ...green, files: ["docs/x.md"] }, { agent: true });
    assert.equal(agent.decision, "deny");
    assert.match(agent.reason, /add guarded paths/);
  } finally {
    guard.configure({ guarded: fixture });
  }
});
