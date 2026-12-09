import { test } from "node:test";
import assert from "node:assert/strict";
import { escapeReason, checkSize, checkTicketIds, checkIsolation, checkBranchFlow, runChecks } from "./pr-rules.mjs";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { configure as configureGuard } from "./factory-guard.mjs";

// The guard reads `guarded` lazily from the fixture, so the first project's paths keep the cases below meaningful.
const FIXTURE = fileURLToPath(new URL("./pon-kit.fixture.json", import.meta.url));
process.env.AGENT_TOOLS_CONFIG = FIXTURE;
const fixtureGuarded = () => JSON.parse(readFileSync(FIXTURE, "utf8")).guarded;

const ns = (path, add = 1, del = 0) => ({ path, add, del });

test("size: under limits passes", () => {
  assert.deepEqual(checkSize([ns("a.ts", 100, 100)]), []);
});

test("size: over 1200 lines fails", () => {
  assert.equal(checkSize([ns("a.ts", 1000, 201)]).length, 1);
});

test("size: over 40 files fails", () => {
  const files = Array.from({ length: 41 }, (_, i) => ns(`f${i}.ts`));
  assert.equal(checkSize(files).length, 1);
});

test("size: migration PR is exempt", () => {
  const files = [ns("packages/db/prisma/migrations/2026_x/migration.sql", 5), ns("a.ts", 5000)];
  assert.deepEqual(checkSize(files), []);
});

test("size: lockfile and snapshots do not count", () => {
  assert.deepEqual(checkSize([ns("pnpm-lock.yaml", 5000), ns("docs/DATABASE.md", 3000), ns("x/__snapshots__/a.snap", 3000), ns("a.ts", 10)]), []);
});

test("tickets: #n and DEV-n accepted, missing fails, merges skipped", () => {
  assert.deepEqual(checkTicketIds([{ subject: "feat: x (#12)" }, { subject: "fix: y DEV-345" }, { subject: "Merge branch 'a'", parents: 2 }]), []);
  const errs = checkTicketIds([{ subject: "feat: no id" }]);
  assert.equal(errs.length, 1);
  assert.match(errs[0], /feat: no id/);
});

test("isolation: risky files alone pass, mixed fail", () => {
  assert.deepEqual(checkIsolation([ns(".github/workflows/ci.yml")]), []);
  assert.deepEqual(checkIsolation([ns("packages/db/prisma/migrations/a/migration.sql"), ns("packages/db/prisma/schema.prisma")]), []);
  // docs/DATABASE.md is generated from the schema and its sync test needs it in the same PR, so it never counts as mixed in.
  assert.deepEqual(checkIsolation([ns("packages/db/prisma/migrations/a/migration.sql"), ns("packages/db/prisma/schema.prisma"), ns("docs/DATABASE.md")]), []);
  assert.equal(checkIsolation([ns("packages/db/prisma/schema.prisma"), ns("docs/DATABASE.md"), ns("apps/web/x.ts")]).length, 1);
  assert.equal(checkIsolation([ns("apps/api/src/modules/auth/a.ts"), ns("apps/web/x.ts")]).length, 1);
  assert.equal(checkIsolation([ns(".github/workflows/ci.yml"), ns("scripts/x.mjs")]).length, 1);
  assert.deepEqual(checkIsolation([ns("apps/api/src/modules/payments/a.ts"), ns("apps/api/src/modules/payments/a.spec.ts")]), []);
});

test("branch flow: main from release/hotfix/sync or a type-prefixed branch", () => {
  assert.deepEqual(checkBranchFlow({ base: "main", head: "release/2026-11-20" }), []);
  assert.deepEqual(checkBranchFlow({ base: "main", head: "hotfix/x" }), []);
  assert.deepEqual(checkBranchFlow({ base: "main", head: "feat/x" }), []);
  assert.equal(checkBranchFlow({ base: "main", head: "wip-x" }).length, 1);
  assert.equal(checkBranchFlow({ base: "main", head: "development" }).length, 1);
  assert.deepEqual(checkBranchFlow({ base: "development", head: "feat/x" }), []);
  assert.equal(checkBranchFlow({ base: "development", head: "main" }).length, 1);
});

test("runChecks: pr-batch-ok escape does not exist in CI, all checks combine", () => {
  const out = runChecks({ files: [ns("a.ts")], commits: [{ subject: "x" }], base: "development", head: "feat/a" });
  assert.equal(out.length, 1);
});

test("escape: a placeholder reason like <reason> is not an escape", () => {
  assert.equal(escapeReason("add `pr-batch-ok: <reason>` to the body"), "");
  assert.equal(escapeReason("pr-batch-ok: <why>"), "");
  assert.equal(escapeReason("docs: `pr-batch-ok: <reason>`\npr-batch-ok: workflow plus its script"), "workflow plus its script");
  assert.equal(escapeReason("pr-batch-ok: real reason <with> brackets"), "real reason <with> brackets");
});

test("release and sync PRs into main run branch flow only (the weekly promotion carries reviewed work)", () => {
  const input = { files: [ns(".env.example"), ns("a.ts", 5000)], commits: [{ subject: "docs: handoff" }], base: "main" };
  assert.deepEqual(runChecks({ ...input, head: "release/2026-11-20" }), []);
  assert.deepEqual(runChecks({ ...input, head: "sync/main-to-dev" }), []);
  assert.equal(runChecks({ ...input, head: "hotfix/x" }).length, 3);
  assert.equal(runChecks({ ...input, base: "development", head: "release/2026-11-20" }).length, 3);
});

test("escape: pr-batch-ok in PR body skips size and isolation, never ticket ids or branch flow", () => {
  assert.equal(escapeReason("text\npr-batch-ok: workflow plus its script"), "workflow plus its script");
  assert.equal(escapeReason("no escape here"), "");
  assert.equal(escapeReason("pr-batch-ok:   "), "");
  const input = { files: [ns(".github/workflows/ci.yml"), ns("a.ts")], commits: [{ subject: "x" }], base: "main", head: "feat/a" };
  assert.equal(runChecks({ ...input, body: "pr-batch-ok: reason" }).length, 2);
  assert.equal(runChecks(input).length, 3);
});

const f = (path, add = 1) => ({ path, add, del: 0 });

test("custom guarded paths: a risky file mixed with others fails isolation; a migration skips the size rule", () => {
  try {
    configureGuard({ guarded: { migration: ["drizzle/"], authPay: ["src/lib/auth/"], infra: ["ops/"], secrets: [] } });
    assert.equal(checkIsolation([f("src/lib/auth/a.ts"), f("src/app/page.tsx")]).length, 1);
    assert.equal(checkIsolation([f("ops/deploy.sh"), f("README.md")]).length, 1);
    assert.deepEqual(checkIsolation([f("packages/db/prisma/schema.prisma"), f("README.md")]), []);
    assert.deepEqual(checkSize([f("drizzle/0001.sql", 5000)]), []);
    assert.equal(checkSize([f("src/big.ts", 5000)]).length, 1);
  } finally {
    configureGuard({ guarded: fixtureGuarded() });
  }
});

test("no guarded key fails closed with a message naming the fix", () => {
  try {
    configureGuard({});
    const errs = runChecks({ files: [f("docs/a.md")], commits: [{ subject: "docs: a (#1)" }], base: "development", head: "docs/a" });
    assert.ok(errs.some((e) => /add guarded paths to \.pon-kit\.json/.test(e)), errs.join("\n"));
  } finally {
    configureGuard({ guarded: fixtureGuarded() });
  }
});
