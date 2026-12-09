import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { forbiddenPaths, classifyGuarded, GUARDED_PATTERNS } from "./factory-guard.mjs";
import { fileURLToPath as fixturePath } from "node:url";

// The fixture config carries a `guarded` block with the first project's paths, so the cases below keep their meaning.
process.env.AGENT_TOOLS_CONFIG = fixturePath(new URL("./pon-kit.fixture.json", import.meta.url));

const CLI = fileURLToPath(new URL("./factory-guard.mjs", import.meta.url));

// /factory must not open a PR that touches a DB migration, auth, payments, secrets, a workflow or the agent and hook
// config itself. The approver's judgement is not enough: this is a mechanical check on the changed file names.
test("ordinary app and doc files pass", () => {
  assert.deepEqual(forbiddenPaths(["apps/partner-web/src/app/dashboard/appointments/page.tsx", "docs/demo-31-oct.md", "scripts/health-check.mjs"]), []);
});

test("migrations, auth, payments, workflows, env files and .claude are refused", () => {
  const files = [
    "packages/db/prisma/migrations/20261020200000_x/migration.sql",
    "packages/db/prisma/schema.prisma",
    "apps/api/src/modules/auth/auth.service.ts",
    "apps/api/src/modules/payments/payments.service.ts",
    ".github/workflows/ci.yml",
    ".env",
    "apps/api/.env.production",
    ".claude/settings.json",
    ".claude/hooks/push-to-development.sh",
  ];
  assert.deepEqual(forbiddenPaths(files), files);
});

// #1413: agent files and project-skill docs may ship through /factory; hooks, settings and flag files still may not.
test("agent and skill-doc paths under .claude are allowed; hooks, settings and flags are still refused", () => {
  const allowed = [
    ".claude/agents/shared/builder.md",
    ".claude/agents/test-crew/crew.md",
    ".claude/skills/agent-tools/README.md",
    ".claude/skills/agent-tools/skills/ship/SKILL.md",
    ".claude/skills/agent-tools/skills/ship/scripts/run.sh",
    ".claude/skills/factory/SKILL.md",
    ".claude/skills/factory/references/roles/builder.md",
    ".Claude/Agents/x.md",
    "docs/agents/workflow-rules.md",
  ];
  assert.deepEqual(forbiddenPaths(allowed), []);
  const refused = [
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".claude/hooks/x.sh",
    ".claude/.factory-auto-merge",
    ".claude/skills/factory/scripts/run.sh",
    ".claude/skills/SKILL.md",
    ".claude/statusline.sh",
    ".claude/skills/agent-tools/plugin.json",
    ".claude/skills/agent-tools/x/y.mjs",
    ".claude/skills/agent-tools/hooks/hooks.json",
    ".claude/skills/agent-tools/hooks/readme.md",
    ".claude/skills/agent-tools/.mcp.json",
    ".claude/skills/agent-tools/.claude-plugin/plugin.json",
    ".claude/skills/agent-tools/settings.json",
    ".claude/skills/agent-tools/skills/ship/settings.local.json",
    ".claude/skills/agent-tools/skills/ship/hooks/x.sh",
    ".claude/skills/factory/references/x.sh",
    ".claude/agents/x.json",
    ".claude/agents/../settings.json",
    ".claude/skills/agent-tools/../../settings.json",
    ".claude/skills/factory/references/../../../hooks/x.sh",
    "docs/agents/../../.claude/hooks/x.sh",
    ".CLAUDE/Hooks/x.sh",
    ".Claude/Settings.json",
  ];
  assert.deepEqual(forbiddenPaths(refused), refused);
  assert.deepEqual(forbiddenPaths([".claude/agents/a.md", ".claude/hooks/x.sh"]), [".claude/hooks/x.sh"]);
});

test("deploy config is refused too", () => {
  const files = [".railway/railway.ts", "apps/customer-web/wrangler.jsonc", "apps/admin-web/open-next.config.ts"];
  assert.deepEqual(forbiddenPaths(files), files);
});

test("a name git has quoted (non-ASCII) is unquoted before it is checked", () => {
  assert.deepEqual(forbiddenPaths(['".claude/h\\303\\251.md"', '"docs/caf\\303\\251.md"']), ['".claude/h\\303\\251.md"']);
});

test("a similar name is not a false alarm", () => {
  assert.deepEqual(forbiddenPaths(["apps/customer-web/src/lib/author-card.ts", "docs/payments-faq.md", "apps/api/src/modules/audit/audit.service.ts", ".env.example"]), []);
});

test("only the first lines of a path matter: forward slashes, and a leading ./ is ignored", () => {
  assert.deepEqual(forbiddenPaths(["./apps/api/src/modules/auth/x.ts"]), ["./apps/api/src/modules/auth/x.ts"]);
});

// --classify: group the changed names so /factory knows which extra review each group needs.
const emptyGroups = { auth_pay: [], migration: [], infra: [], gate: [] };

test("classify: no guarded file gives four empty arrays", () => {
  assert.deepEqual(classifyGuarded([]), emptyGroups);
  assert.deepEqual(classifyGuarded(["docs/a.md", "scripts/health-check.mjs"]), emptyGroups);
});

test("classify: auth and payments modules go to auth_pay", () => {
  assert.deepEqual(classifyGuarded(["apps/api/src/modules/auth/a.ts", "apps/api/src/modules/payments/p.ts"]), { ...emptyGroups, auth_pay: ["apps/api/src/modules/auth/a.ts", "apps/api/src/modules/payments/p.ts"] });
});

test("classify: prisma migrations and schema.prisma go to migration", () => {
  assert.deepEqual(classifyGuarded(["packages/db/prisma/migrations/1_x/migration.sql", "packages/db/prisma/schema.prisma"]), { ...emptyGroups, migration: ["packages/db/prisma/migrations/1_x/migration.sql", "packages/db/prisma/schema.prisma"] });
});

test("classify: workflows, deploy config and env files go to infra", () => {
  const files = [
    ".github/workflows/ci.yml",
    ".railway/railway.ts",
    "apps/customer-web/wrangler.jsonc",
    "apps/customer-web/wrangler.toml",
    "apps/admin-web/open-next.config.ts",
    "apps/api/.env.production",
  ];
  assert.deepEqual(classifyGuarded(files), { ...emptyGroups, infra: files });
});

test("classify: the gate and guard files go to gate, not infra", () => {
  const files = [
    "scripts/merge-gate.mjs",
    "scripts/merge-gate.test.mjs",
    "scripts/factory-guard.mjs",
    "scripts/factory-guard.test.mjs",
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".claude/.guarded-agent-merge",
    ".claude/.ai-loop-paused",
    ".claude/.factory-autodecide",
    ".claude/agents/builder.md",
    ".claude/hooks/block-main-push.sh",
    "scripts/agent-notify.mjs",
    "scripts/factory-review.mjs",
    "scripts/factory-rounds.mjs",
    "scripts/merge-sweep.mjs",
    "scripts/checklist.mjs",
    "scripts/guarded-lane.mjs",
  ];
  assert.deepEqual(classifyGuarded(files), { ...emptyGroups, gate: files });
});

test("classify: matching ignores case, and a mixed-case name is still grouped", () => {
  assert.deepEqual(classifyGuarded([".Claude/Settings.json", "Apps/API/src/Modules/Auth/a.ts", ".GitHub/Workflows/ci.yml"]), {
    ...emptyGroups, gate: [".Claude/Settings.json"], auth_pay: ["Apps/API/src/Modules/Auth/a.ts"], infra: [".GitHub/Workflows/ci.yml"],
  });
  assert.deepEqual(forbiddenPaths([".CLAUDE/hooks/x.sh"]), [".CLAUDE/hooks/x.sh"]);
});

test("classify: a rename is grouped by its previous path and its new path", () => {
  const toGuarded = "R100\tdocs/a.md\tapps/api/src/modules/auth/a.ts";
  const fromGuarded = "R090\tpackages/db/prisma/schema.prisma\tdocs/schema.md";
  assert.deepEqual(classifyGuarded([toGuarded, fromGuarded, "M\tdocs/b.md"]), { ...emptyGroups, auth_pay: [toGuarded], migration: [fromGuarded] });
  assert.deepEqual(forbiddenPaths([toGuarded, fromGuarded, "M\tdocs/b.md"]), [toGuarded, fromGuarded]);
});

test("classify: a quoted non-ASCII name is unquoted before it is grouped", () => {
  assert.deepEqual(classifyGuarded(['".claude/h\\303\\251.md"']), { ...emptyGroups, gate: ['".claude/h\\303\\251.md"'] });
});

test("classify: one file lands in one group and the rest stay out of it", () => {
  assert.deepEqual(classifyGuarded(["apps/api/src/modules/auth/a.ts", "docs/payments-faq.md", ".env.example"]), { ...emptyGroups, auth_pay: ["apps/api/src/modules/auth/a.ts"] });
});

test("forbiddenPaths: gate-file scripts are refused, other agent-script files still pass",() => {
  assert.deepEqual(forbiddenPaths(["scripts/merge-gate.mjs"]), ["scripts/merge-gate.mjs"]);
});

test("forbiddenPaths is unchanged: gate and agent-script files that were never refused still pass", () => {
  assert.deepEqual(forbiddenPaths(["scripts/agent-notify.mjs", "scripts/factory-review.mjs"]), []);
  assert.deepEqual(forbiddenPaths(["scripts/merge-sweep.mjs", "scripts/checklist.mjs"]), []);
});

test("CLI --classify prints one JSON line and exits 0", () => {
  const out = execFileSync(process.execPath, [CLI, "--classify"], { input: "apps/api/src/modules/auth/a.ts\n.claude/settings.json\n" }).toString();
  assert.equal(out, '{"auth_pay":["apps/api/src/modules/auth/a.ts"],"migration":[],"infra":[],"gate":[".claude/settings.json"]}\n');
});

test("CLI --classify with no guarded file prints four empty arrays and exits 0", () => {
  const out = execFileSync(process.execPath, [CLI, "--classify"], { input: "docs/a.md\n" }).toString();
  assert.equal(out, '{"auth_pay":[],"migration":[],"infra":[],"gate":[]}\n');
});

test("CLI default still prints each refused path and exits 1", () => {
  const r = spawnSync(process.execPath, [CLI], { input: "docs/a.md\n.claude/settings.json\n" });
  assert.equal(r.status, 1);
  assert.equal(r.stdout.toString(), ".claude/settings.json\n");
});

test("parity fixture: path -> class, same table as merge-gate", () => {
  const table = [
    [".env.example", "none"],
    [".env.production", "infra"],
    ["packages/db/prisma/seed.ts", "migration"],
    ["scripts/guarded-lane.mjs", "gate"],
    ["scripts/guarded-pause-check.mjs", "gate"],
    ["scripts/guarded-pause-check.test.mjs", "gate"],
    ["scripts/guarded.mjs", "none"],
    ["scripts/plane.mjs", "none"],
    ["scripts/airplane-x.mjs", "none"],
    ["scripts/ci-changes.sh", "gate"],
    ["apps/admin-web/open-next.config.ts", "infra"],
    [".claude/settings.json", "gate"],
    ["apps/api/src/modules/auth/x.ts", "auth_pay"],
    ["packages/db/prisma/.env.production", "infra"],
    ["apps/api/src/modules/auth/.env", "infra"],
  ];
  for (const [path, want] of table) {
    const got = classifyGuarded([path]);
    const groups = Object.keys(got).filter((g) => got[g].length);
    assert.deepEqual(groups, want === "none" ? [] : [want], path);
  }
});

test("classify: a rename across groups lands in every non-gate group it touches", () => {
  const line = "R100\tapps/api/src/modules/auth/a.ts\tpackages/db/prisma/schema.prisma";
  assert.deepEqual(classifyGuarded([line]), { ...emptyGroups, auth_pay: [line], migration: [line] });
  const withGate = "R100\t.claude/a.md\tpackages/db/prisma/schema.prisma";
  assert.deepEqual(classifyGuarded([withGate]), { ...emptyGroups, gate: [withGate] });
});

test("case: every pattern carries the i flag (patterns alone, no cleanPath)", () => {
  for (const p of GUARDED_PATTERNS) assert.ok(p.re.flags.includes("i"), String(p.re));
  const upper = GUARDED_PATTERNS.find((p) => p.group === "gate" && p.refuse);
  assert.ok(upper.re.test(".CLAUDE/x"));
  assert.ok(GUARDED_PATTERNS.find((p) => p.group === "migration").re.test("packages/db/PRISMA/seed.ts"));
  assert.ok(GUARDED_PATTERNS.some((p) => p.group === "infra" && p.re.test("apps/a/OPEN-NEXT.CONFIG.ts")));
});

test("case: cleanPath lowercases even if a pattern lacked the i flag", () => {
  assert.deepEqual(classifyGuarded(["SCRIPTS/CI-changes.sh"]), { ...emptyGroups, gate: ["SCRIPTS/CI-changes.sh"] });
});

// wrangler.toml was classify-only in the first project guard; now one `guarded` list feeds both gates, so it is refused.
test("custom guarded paths from the config are refused and grouped", async () => {
  const { configure } = await import("./factory-guard.mjs");
  try {
    configure({ guarded: { migration: ["drizzle/", "src/db/schema.ts"], authPay: ["src/lib/auth/"], infra: ["ops/"], secrets: ["config/keys.json"] } });
    const files = ["drizzle/0001_x.sql", "src/db/schema.ts", "SRC/LIB/AUTH/session.ts", "ops/deploy.sh", "config/keys.json", "src/app/page.tsx", "packages/db/prisma/schema.prisma"];
    assert.deepEqual(forbiddenPaths(files), files.slice(0, 5));
    const c = classifyGuarded(files);
    assert.deepEqual(c.migration, ["drizzle/0001_x.sql", "src/db/schema.ts"]);
    assert.deepEqual(c.auth_pay, ["SRC/LIB/AUTH/session.ts"]);
    assert.deepEqual(c.infra, ["ops/deploy.sh", "config/keys.json"]);
    // Regex characters in an entry are literal.
    configure({ guarded: { infra: ["a+b/"] } });
    assert.deepEqual(forbiddenPaths(["a+b/x", "aab/x"]), ["a+b/x"]);
    // The built-in rules stay on: .env refused, .env.example allowed, gate files still refused.
    assert.deepEqual(forbiddenPaths([".env", ".env.example", ".claude/settings.json"]), [".env", ".claude/settings.json"]);
  } finally {
    configure({ guarded: JSON.parse(readFileSync(new URL("./pon-kit.fixture.json", import.meta.url), "utf8")).guarded });
  }
});

test("no guarded key fails closed: every file is refused, and the CLI says how to fix it", async () => {
  const { configure } = await import("./factory-guard.mjs");
  try {
    configure({});
    assert.deepEqual(forbiddenPaths(["docs/a.md", "src/x.ts"]), ["docs/a.md", "src/x.ts"]);
    assert.deepEqual(classifyGuarded(["docs/a.md"]).gate, ["docs/a.md"]);
  } finally {
    configure({ guarded: JSON.parse(readFileSync(new URL("./pon-kit.fixture.json", import.meta.url), "utf8")).guarded });
  }
  const dir = mkdtempSync(join(tmpdir(), "fg-noguard-"));
  const cfg = join(dir, "cfg.json");
  writeFileSync(cfg, JSON.stringify({ repo: "acme/widgets" }));
  const r = spawnSync(process.execPath, [fixturePath(new URL("./factory-guard.mjs", import.meta.url))], {
    input: "docs/a.md\n",
    encoding: "utf8",
    env: { ...process.env, AGENT_TOOLS_CONFIG: cfg },
  });
  assert.equal(r.status, 1);
  assert.equal(r.stdout.trim(), "docs/a.md");
  assert.match(r.stderr, /add guarded paths to \.pon-kit\.json/);
});

test("a .env entry in guarded.secrets still lets .env.example through, at any depth", async () => {
  const { prefixRegex } = await import("./factory-guard.mjs");
  const re = prefixRegex(".env");
  assert.equal(re.test(".env"), true);
  assert.equal(re.test(".env.local"), true);
  assert.equal(re.test(".env.example"), false);
  const deep = prefixRegex("**/.env");
  assert.equal(deep.test("apps/api/.env.production"), true);
  assert.equal(deep.test("apps/api/.env.example"), false);
  assert.equal(prefixRegex("src/lib/auth/").test("src/lib/auth/session.ts"), true);
  assert.equal(prefixRegex("**/modules/auth/").test("apps/api/src/modules/auth/x.ts"), true);
});
