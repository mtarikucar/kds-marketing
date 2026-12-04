# Jeeta v2 Mail Service (06, part 3 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `mail` service — mailbox connect/verify/pause/recover, the inbound line (one held IMAP connection per business mailbox, watcher state machine, NOOP proof, 60 s sweep, `SyncFolder`, `ExamineMessage`, dedup, identity and probe-marker rules, bounce handling, quarantine) and the outbound line (`SendMail` gates, ledger before dispatch, deterministic Message-ID, thread headers, two-step SMTP transport behind the send-permit fence, typed results, `cancel-send`, `send-status`) — with its heartbeat, health endpoints, retention, erasure consumer, and the channel-gateway contract suite passing against the real service.

**Architecture:** Hexagonal: `domain/` (pure rules, partly lifted from v1 as copies), `application/` (use cases over ports, tested with in-memory fakes), `adapters/` (Prisma 7 on PostgreSQL 16, nodemailer `SMTPConnection`, imapflow, mailparser, NATS through `@jeeta/bus`), and one composition root (`configureMailApp`). Every write goes through the transactional outbox; every command is idempotent through `processed_commands`; the conversation service decides, mail only carries (spec §7.2, §7.3).

**Tech Stack:** Node 24.21.0, TypeScript 6.0.3, pnpm 12.8.1 (catalog), NestJS 11.2.7 (HTTP edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, PostgreSQL 16.15, zod 4.6.5, Jest 30.5.2 + `@swc/jest`, ESLint 10.11.0 + typescript-eslint 8.71.0, nodemailer 8.0.11 + `@types/nodemailer` 7.0.11 and imapflow 2.0.0 (catalog pins of plan 01c), mailparser 3.9.23 + `@types/mailparser` 3.4.6 (new pins of this plan), GreenMail (the image digest pinned by plan 01b in `TEST_IMAGES.greenmail`).

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §6.1–§6.4, §7.2, §7.3 "Kanal sözleşmesi" and "Gönderim çiti", §8.1, §8.4 (mail's part), §9.1 (mail rows), §9.2, §9.5, §10.2, §10.4, §11.2, §11.3, §12.1, §13.1, §13.2, Ek A rows "mail (giden)" and "mail (gelen)") and
`docs/v2/contracts.md`

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (all three finished: the workspace and every `@jeeta/*` library, `v2/deploy/compose/compose.yaml` with `postgres`, `nats`, `nats-provision`, the database and role `v2_mail`, the `jeeta-migrate-down` / `jeeta-migration-roundtrip` CLIs, the test kit with its GreenMail rig and `describeChannelGatewayContract`, the CI lanes). Plan 02 (`2026-10-02-jeeta-v2-02-auth-service.md`) is not needed; this plan copies its package, Dockerfile and compose shapes.

> **Part 3 of 3.** Tasks 12–23. The Global Constraints, Review Focus, Contract additions and File map are in `2026-10-02-jeeta-v2-06-mail-service.md` (part 1); Tasks 1–11 (parts 1 and 2) must be finished first.


---

### Task 12: The Postgres adapters and the Postgres lane of the repository contract suites

Spec §6.2, §13.1 (the same suite against the fake and against Postgres), §13.2 rule 5 (only `persistence/` imports the generated client) and rule 6 (every query on a tenant table carries `tenantId`), §10.2 (secrets sealed with AES-256-GCM, AAD per row); contracts §3.4 (`txOf`, `PrismaUnitOfWork`), §6.2(b), A7, A11.

**Files:**
- Create: `v2/services/mail/src/adapters/outbound/persistence/tx.ts` and `{mailbox,mailbox-secret,cursor,mailbox-health,outbound-ledger,inbound-ledger,suppression,probe-runs-seen,erasure-tombstones,probe-marker-keys}.pg.ts`
- Create: `v2/services/mail/test/support/pg-lane.ts`
- Test: the ten `v2/services/mail/test/contracts/*.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `txOf<TTx>(handle: TxHandle): TTx`, `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands` (plan 01b `@jeeta/persistence-pg`); `startPostgres(): Promise<PgContainer>`, `createTestSchema(pg, { service, serviceDir }): Promise<TestSchema>` (plan 01c `@jeeta/test-kit`); `createSecretBox`, `parseKeyRing`, `type SecretBox` (plan 01a `@jeeta/crypto`); `createPrismaClient` (Task 1); the case functions and fakes of Task 6.
- Produces: `dbOf(prisma, tx: TxHandle | null): Db`, `lockRow(db, table, keyColumn, tenantId, key)`, `isUniqueViolation(e)`; `class PgMailboxRepository(prisma)`, `PgMailboxSecretStore(prisma, box)`, `PgCursorRepository(prisma)`, `PgMailboxHealthRepository(prisma)`, `PgOutboundLedger(prisma, tenantId)` (implements `OutboundLedger` and `SentMailProof`), `PgInboundLedger(prisma, tenantId)`, `PgSuppressionStore(prisma)`, `PgProbeRunsSeen(prisma, tenantId)`, `PgErasureTombstones(prisma)`, `PgProbeMarkerKeys(prisma, box, onChange?)` with `loadRing(tenantId)`; `pgLaneOnce()`, `stopPgLane()`, `pgFactory(make)`, `testSecretBox()`, `SERVICE_DIR`.

Two Postgres facts the fakes cannot show, both proven against PostgreSQL 16 while writing this plan: Prisma's `NOT: { reason: 'duplicate' }` (and `{ not: 'duplicate' }`) leaves out rows whose `reason` is NULL, so the dedup lookups spell out `reason IS NULL OR reason <> 'duplicate'` (the predicate of the `inbound_items_dedup` index); and the probe triple `(probeRunId, probeTurn, probeDepth)` is all-or-nothing (`inbound_items_probe_shape_check`).

Rule 6 (spec §13.2; contracts §3.8, §3.9 row 6) is checked on the argument text: plan 01c's `findUnscopedCalls` flags a delegate call whose arguments (without `select` / `orderBy` / … blocks) do not contain the literal `tenantId`, so every `where` and `data` below names `tenantId` itself and spreads only the tenant-free rest (`{ tenantId, ...counted }`, `{ tenantId, ...fields }`), never a `scope` / `where` / `row` variable that carries it.

Two cases of the v1 inbound e2e suite (`backend/test/e2e/email-inbound.realdb.e2e-spec.ts:592` the concurrent delivery the unique index exists to catch, `:622` the same Message-ID at a second tenant; spec §13.1) need the real `inbound_items_dedup` index and live in `inbound-ledger.pg.contract.spec.ts` as Postgres-only cases (Task 23's scenario map).

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/test/support/pg-lane.ts`:

```ts
import path from 'node:path';
import { createSecretBox, parseKeyRing, type SecretBox } from '@jeeta/crypto';
import { SystemClock } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import { PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import type { MailboxRecord } from '../../src/application/ports/mailbox-repository.port';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgMailboxRepository } from '../../src/adapters/outbound/persistence/mailbox.pg';
import type { RepoHarness } from '../contracts/harness';

export const SERVICE_DIR = path.resolve(__dirname, '../..');

interface Lane { pg: PgContainer; schema: TestSchema; prisma: PrismaClient; uow: PrismaUnitOfWork }
let lane: Promise<Lane> | null = null;

/** One Postgres container and one migrated schema per test file (TEST_IMAGES.postgres, contracts §11 a). */
export function pgLaneOnce(): Promise<Lane> {
  lane ??= (async () => {
    const pg = await startPostgres();
    const schema = await createTestSchema(pg, { service: 'mail', serviceDir: SERVICE_DIR });
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
    const uow = new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock: new SystemClock() });
    return { pg, schema, prisma, uow };
  })();
  return lane;
}

export async function stopPgLane(): Promise<void> {
  if (lane === null) return;
  const l = await lane;
  lane = null;
  await l.prisma.$disconnect();
  await l.schema.drop();
  await l.pg.stop();
}

/** The `postgres` factory of describeRepositoryContract for a port built from the Prisma client. */
export function pgFactory<P>(make: (prisma: PrismaClient) => P): () => Promise<{ subject: RepoHarness<P>; dispose(): Promise<void> }> {
  return async () => {
    const l = await pgLaneOnce();
    const mailboxes = new PgMailboxRepository(l.prisma);
    const tx = async <T>(fn: (t: TxHandle) => Promise<T>): Promise<T> => {
      const r = await l.uow.run(fn);
      if (r.kind !== 'ran') throw new Error(`unit of work did not run: ${r.kind}`);
      return r.value;
    };
    const seedMailbox = (m: MailboxRecord): Promise<void> => tx((t) => mailboxes.insert(t, m));
    return { subject: { subject: make(l.prisma), tx, seedMailbox }, dispose: () => Promise.resolve() };
  };
}

/** A SecretBox over a fixed test key (never a production key; contracts §10.2 AAD rules still apply). */
export function testSecretBox(): SecretBox {
  return createSecretBox(parseKeyRing(`test-1:${Buffer.alloc(32, 7).toString('base64')}`));
}
```

`v2/services/mail/test/contracts/cursor-repository.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgCursorRepository } from '../../src/adapters/outbound/persistence/cursor.pg';
import { InMemoryCursorRepository } from '../fakes/cursor-repository.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { cursorRepositoryCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('cursor-repository', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryCursorRepository())),
  postgres: pgFactory((prisma) => new PgCursorRepository(prisma)),
}, cursorRepositoryCases);
```

`v2/services/mail/test/contracts/erasure-tombstones.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgErasureTombstones } from '../../src/adapters/outbound/persistence/erasure-tombstones.pg';
import { InMemoryErasureTombstones } from '../fakes/erasure-tombstones.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { erasureTombstonesCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('erasure-tombstones', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryErasureTombstones())),
  postgres: pgFactory((prisma) => new PgErasureTombstones(prisma)),
}, erasureTombstonesCases);
```

`v2/services/mail/test/contracts/inbound-ledger.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgInboundLedger } from '../../src/adapters/outbound/persistence/inbound-ledger.pg';
import { InMemoryInboundLedger } from '../fakes/inbound-ledger.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { inboundLedgerCases, newInbound } from './inbound-ledger.contract';
import { freshMailbox, memoryHarness, OTHER_TENANT, TENANT, uid } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('inbound-ledger', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryInboundLedger())),
  postgres: pgFactory((prisma) => new PgInboundLedger(prisma, TENANT)),
}, inboundLedgerCases);

// v1 backend/test/e2e/email-inbound.realdb.e2e-spec.ts:592 and :622 (spec §13.1): what only the real unique index
// "inbound_items_dedup" ("tenantId", "mailboxId", "dedupKey") can show.
describe('inbound-ledger [postgres] the dedup index under a race and across mailboxes and tenants', () => {
  it('two drains racing on one Message-ID under different uids: one row is created and the loser is recorded as its duplicate', async () => {
    const { subject: h } = await pgFactory((prisma) => new PgInboundLedger(prisma, TENANT))();
    const m = await freshMailbox(h);
    const dedupKey = `race-${uid()}@example.net`;
    let release: () => void = () => undefined;
    const held = new Promise<void>((r) => { release = r; });
    let opened: () => void = () => undefined;
    const firstOpened = new Promise<void>((r) => { opened = r; });
    // the winner inserts and keeps its transaction open; the loser's lookup sees nothing committed and its insert waits on
    // the winner's uncommitted row — the moment the v1 test forced with a blinded read
    const winner = h.tx(async (tx) => { const r = await h.subject.open(tx, newInbound(m.id, { uid: 20, dedupKey })); opened(); await held; return r; });
    await firstOpened;
    const loser = h.tx((tx) => h.subject.open(tx, newInbound(m.id, { uid: 21, dedupKey })));
    await new Promise((r) => setTimeout(r, 300));
    release();
    const [a, b] = await Promise.all([winner, loser]);
    expect(a).toMatchObject({ outcome: 'created', row: { state: 'NEW', uid: 20 } });
    expect(b).toMatchObject({ outcome: 'duplicate', row: { state: 'SKIPPED', reason: 'duplicate', uid: 21, duplicateOfItemId: a.row.id } });
    expect(await h.subject.findByDedupKey(TENANT, m.id, dedupKey)).toMatchObject({ id: a.row.id });
  });

  it('gives another mailbox and another tenant their own row for the same Message-ID (dedup is per tenant and mailbox, spec §7.2)', async () => {
    const { subject: h } = await pgFactory((prisma) => new PgInboundLedger(prisma, TENANT))();
    const first = await freshMailbox(h);
    const second = await freshMailbox(h);
    const foreign = await freshMailbox(h, { tenantId: OTHER_TENANT });
    const dedupKey = `shared-${uid()}@example.net`;
    const a = await h.tx((tx) => h.subject.open(tx, newInbound(first.id, { uid: 30, dedupKey })));
    const b = await h.tx((tx) => h.subject.open(tx, newInbound(second.id, { uid: 30, dedupKey })));
    const c = await h.tx((tx) => h.subject.open(tx, newInbound(foreign.id, { tenantId: OTHER_TENANT, uid: 30, dedupKey })));
    expect([a.outcome, b.outcome, c.outcome]).toEqual(['created', 'created', 'created']);
    expect(new Set([a.row.id, b.row.id, c.row.id]).size).toBe(3);
    expect(await h.subject.findByDedupKey(TENANT, second.id, dedupKey)).toMatchObject({ id: b.row.id, mailboxId: second.id });
    expect(await h.subject.findByDedupKey(OTHER_TENANT, foreign.id, dedupKey)).toMatchObject({ id: c.row.id, tenantId: OTHER_TENANT });
    expect(await h.subject.findByDedupKey(TENANT, foreign.id, dedupKey)).toBeNull();
  });
});
```

`v2/services/mail/test/contracts/mailbox-health-repository.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgMailboxHealthRepository } from '../../src/adapters/outbound/persistence/mailbox-health.pg';
import { InMemoryMailboxHealthRepository } from '../fakes/mailbox-health-repository.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { mailboxHealthCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('mailbox-health-repository', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxHealthRepository())),
  postgres: pgFactory((prisma) => new PgMailboxHealthRepository(prisma)),
}, mailboxHealthCases);
```

`v2/services/mail/test/contracts/mailbox-repository.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgMailboxRepository } from '../../src/adapters/outbound/persistence/mailbox.pg';
import { InMemoryMailboxRepository } from '../fakes/mailbox-repository.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { mailboxRepositoryCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('mailbox-repository', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxRepository())),
  postgres: pgFactory((prisma) => new PgMailboxRepository(prisma)),
}, mailboxRepositoryCases);
```

`v2/services/mail/test/contracts/mailbox-secret-store.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgMailboxSecretStore } from '../../src/adapters/outbound/persistence/mailbox-secret.pg';
import { InMemoryMailboxSecretStore } from '../fakes/mailbox-secret-store.fake';
import { pgFactory, pgLaneOnce, stopPgLane, testSecretBox } from '../support/pg-lane';
import { mailboxSecretStoreCases } from './mailbox-stores.contract';
import { freshMailbox, memoryHarness, TENANT } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('mailbox-secret-store', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxSecretStore())),
  postgres: pgFactory((prisma) => new PgMailboxSecretStore(prisma, testSecretBox())),
}, mailboxSecretStoreCases);

describe('mailbox-secret-store [postgres] sealing (spec §10.2)', () => {
  it('stores only the sealed form under the current key id, never the password text', async () => {
    const { subject: h } = await pgFactory((prisma) => new PgMailboxSecretStore(prisma, testSecretBox()))();
    const m = await freshMailbox(h);
    await h.tx((tx) => h.subject.put(tx, TENANT, m.id, { smtpPassword: 'plain-smtp-marker', imapPassword: 'plain-imap-marker' }));
    const { prisma } = await pgLaneOnce();
    const row = await prisma.mailboxSecret.findFirst({ where: { tenantId: TENANT, mailboxId: m.id } });
    expect(row?.keyId).toBe('test-1');
    expect(row?.sealed).toMatch(/^s1\.test-1\./);
    expect(JSON.stringify(row)).not.toContain('plain-');
  });
});
```

`v2/services/mail/test/contracts/outbound-ledger.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgOutboundLedger } from '../../src/adapters/outbound/persistence/outbound-ledger.pg';
import { InMemoryOutboundLedger } from '../fakes/outbound-ledger.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { outboundLedgerCases } from './outbound-ledger.contract';
import { memoryHarness, TENANT } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('outbound-ledger', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryOutboundLedger())),
  postgres: pgFactory((prisma) => new PgOutboundLedger(prisma, TENANT)),
}, outboundLedgerCases);
```

`v2/services/mail/test/contracts/probe-marker-key-store.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgProbeMarkerKeys } from '../../src/adapters/outbound/persistence/probe-marker-keys.pg';
import { InMemoryProbeMarkerKeyStore } from '../fakes/probe-marker-key-store.fake';
import { pgFactory, stopPgLane, testSecretBox } from '../support/pg-lane';
import { probeMarkerKeyStoreCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('probe-marker-key-store', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryProbeMarkerKeyStore())),
  postgres: pgFactory((prisma) => new PgProbeMarkerKeys(prisma, testSecretBox())),
}, probeMarkerKeyStoreCases);
```

`v2/services/mail/test/contracts/probe-runs-seen.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgProbeRunsSeen } from '../../src/adapters/outbound/persistence/probe-runs-seen.pg';
import { InMemoryProbeRunsSeen } from '../fakes/probe-runs-seen.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { probeRunsSeenCases } from './mailbox-stores.contract';
import { memoryHarness, TENANT } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('probe-runs-seen', {
  memory: () => Promise.resolve(memoryHarness(new InMemoryProbeRunsSeen())),
  postgres: pgFactory((prisma) => new PgProbeRunsSeen(prisma, TENANT)),
}, probeRunsSeenCases);
```

`v2/services/mail/test/contracts/suppression-store.pg.contract.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { PgSuppressionStore } from '../../src/adapters/outbound/persistence/suppression.pg';
import { InMemorySuppressionStore } from '../fakes/suppression-store.fake';
import { pgFactory, stopPgLane } from '../support/pg-lane';
import { suppressionStoreCases } from './mailbox-stores.contract';
import { memoryHarness } from './harness';

afterAll(stopPgLane);
describeRepositoryContract('suppression-store', {
  memory: () => Promise.resolve(memoryHarness(new InMemorySuppressionStore())),
  postgres: pgFactory((prisma) => new PgSuppressionStore(prisma)),
}, suppressionStoreCases);
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/outbound-ledger.pg.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/adapters/outbound/persistence/outbound-ledger.pg' from 'test/contracts/outbound-ledger.pg.contract.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/outbound/persistence/tx.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { Prisma, PrismaClient } from './generated/client';

export type Db = PrismaClient | Prisma.TransactionClient;

/** The client to use: the caller's transaction when given, else the root client. */
export function dbOf(prisma: PrismaClient, tx: TxHandle | null): Db {
  return tx === null ? prisma : txOf<Prisma.TransactionClient>(tx);
}

/** SELECT FOR UPDATE of one row inside the caller's transaction (Prisma delegates cannot lock). Table and key column are
 *  fixed identifiers from this adapter, never input. */
export async function lockRow(db: Db, table: 'mailboxes' | 'outbound_mail', keyColumn: 'id' | 'turnId', tenantId: string, key: string): Promise<void> {
  await db.$queryRawUnsafe(`SELECT 1 FROM "${table}" WHERE "tenantId" = $1 AND "${keyColumn}" = $2 FOR UPDATE`, tenantId, key);
}

export function isUniqueViolation(e: unknown): boolean {
  return typeof e === 'object' && e !== null && 'code' in e && (e as { code?: unknown }).code === 'P2002';
}
```

`v2/services/mail/src/adapters/outbound/persistence/cursor.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { CursorRecord, CursorRepository } from '../../../application/ports/cursor-repository.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** mailbox_cursors: the ONLY place an IMAP cursor lives (spec §7.2). */
export class PgCursorRepository implements CursorRepository {
  constructor(private readonly prisma: PrismaClient) {}

  async get(tenantId: string, mailboxId: string, folder: string): Promise<CursorRecord | null> {
    const r = await this.prisma.mailboxCursor.findUnique({ where: { tenantId_mailboxId_folder: { tenantId, mailboxId, folder } } });
    return r === null ? null : { uidValidity: Number(r.uidValidity), lastUid: Number(r.lastUid), lastDrainAt: r.lastDrainAt,
      firstConnectAt: r.firstConnectAt, lastResetAt: r.lastResetAt };
  }

  async save(tx: TxHandle | null, c: CursorRecord & { tenantId: string; mailboxId: string; folder: string }): Promise<void> {
    const data = { uidValidity: BigInt(c.uidValidity), lastUid: BigInt(c.lastUid), lastDrainAt: c.lastDrainAt, firstConnectAt: c.firstConnectAt, lastResetAt: c.lastResetAt };
    await dbOf(this.prisma, tx).mailboxCursor.upsert({
      where: { tenantId_mailboxId_folder: { tenantId: c.tenantId, mailboxId: c.mailboxId, folder: c.folder } },
      create: { tenantId: c.tenantId, mailboxId: c.mailboxId, folder: c.folder, ...data },
      update: data,
    });
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/erasure-tombstones.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { ErasureTombstones } from '../../../application/ports/erasure-tombstones.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** erasure_tombstones: content-free HMACs of erased dedup keys, kept forever (spec §10.4, §11.3). */
export class PgErasureTombstones implements ErasureTombstones {
  constructor(private readonly prisma: PrismaClient) {}

  async has(tenantId: string, mailboxId: string, dedupKeyHashes: readonly string[]): Promise<boolean> {
    if (dedupKeyHashes.length === 0) return false;
    return (await this.prisma.erasureTombstone.count({ where: { tenantId, mailboxId, dedupKeyHash: { in: [...dedupKeyHashes] } } })) > 0;
  }

  async write(tx: TxHandle, rows: ReadonlyArray<{ tenantId: string; mailboxId: string; dedupKeyHash: string; erasureId: string; at: Date }>): Promise<number> {
    if (rows.length === 0) return 0;
    const r = await dbOf(this.prisma, tx).erasureTombstone.createMany({
      data: rows.map((x) => ({ tenantId: x.tenantId, mailboxId: x.mailboxId, dedupKeyHash: x.dedupKeyHash, erasureId: x.erasureId, createdAt: x.at })),
      skipDuplicates: true });
    return r.count;
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/inbound-ledger.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type {
  AuthVerdict, ChannelSuppressionCode, InboundItemState, InboundSkipReason, MailInboundSource, MailKind, ProbeDepth, ProbeMarkerRejection, SyncFolderMode,
} from '@jeeta/contracts';
import type { InboundItemRecord, InboundLedger, NewInboundItem } from '../../../application/ports/inbound-ledger.port';
import { MAIL_LIMITS } from '../../../domain/mail-limits';
import type { InboundItem, Prisma, PrismaClient } from './generated/client';
import { dbOf } from './tx';

export function toInboundRecord(r: InboundItem): InboundItemRecord {
  return {
    ...r, uidValidity: Number(r.uidValidity), uid: Number(r.uid), syncMode: r.syncMode as SyncFolderMode, source: r.source as MailInboundSource,
    state: r.state as InboundItemState, reason: r.reason as InboundSkipReason | null, reasonDetail: r.reasonDetail as ProbeMarkerRejection | null,
    kind: r.kind as MailKind | null, authVerdict: r.authVerdict as AuthVerdict | null, automationCode: r.automationCode as ChannelSuppressionCode | null,
    probeDepth: r.probeDepth as ProbeDepth | null,
  };
}

function columns(p: Partial<Omit<InboundItemRecord, 'id' | 'tenantId' | 'createdAt'>>): Prisma.InboundItemUncheckedUpdateInput {
  const { uidValidity, uid, ...rest } = p;
  return { ...rest, ...(uidValidity !== undefined ? { uidValidity: BigInt(uidValidity) } : {}), ...(uid !== undefined ? { uid: BigInt(uid) } : {}) };
}

/** The inbound examination ledger (contracts §6.2(b) inbound_items) + the forwarding state of the source-ledger reconciler. */
/** "reason IS DISTINCT FROM 'duplicate'" (the predicate of the inbound_items_dedup index). Prisma's NOT / not excludes NULL
 *  rows, so the NULL case is spelled out; proven by the inbound-ledger contract suite against Postgres. */
const NOT_A_DUPLICATE = { OR: [{ reason: null }, { reason: { not: 'duplicate' as const } }] };

export class PgInboundLedger implements InboundLedger {
  constructor(private readonly prisma: PrismaClient, private readonly tenantId: string) {}

  async open(tx: TxHandle, row: NewInboundItem): Promise<{ row: InboundItemRecord; outcome: 'resumed' | 'created' | 'duplicate' }> {
    const db = dbOf(this.prisma, tx);
    const replay = await db.inboundItem.findFirst({ where: { tenantId: row.tenantId, mailboxId: row.mailboxId, folder: row.folder,
      uidValidity: BigInt(row.uidValidity), uid: BigInt(row.uid) } });
    if (replay !== null) return { row: toInboundRecord(replay), outcome: 'resumed' };
    const original = await db.inboundItem.findFirst({ where: { tenantId: row.tenantId, mailboxId: row.mailboxId, dedupKey: row.dedupKey,
      ...NOT_A_DUPLICATE } });
    // tenantId is written out in every data object (fitness rule 6 reads the literal; contracts §3.8, §3.9 row 6)
    const { tenantId, ...fields } = row;
    const base = { ...fields, uidValidity: BigInt(row.uidValidity), uid: BigInt(row.uid) };
    if (original !== null) {
      const dup = await db.inboundItem.create({ data: { tenantId, ...base, state: 'SKIPPED', reason: 'duplicate', duplicateOfItemId: original.id,
        duplicateOfTurnId: original.turnId } });
      return { row: toInboundRecord(dup), outcome: 'duplicate' };
    }
    // ON CONFLICT DO NOTHING (createMany + skipDuplicates) keeps the transaction alive when another drain won the
    // "inbound_items_dedup" race; the loser then records the duplicate (spec §7.2: "sessiz kayıp olmaz").
    const inserted = await db.inboundItem.createMany({ data: [{ tenantId, ...base, state: 'NEW' }], skipDuplicates: true });
    if (inserted.count === 1) {
      const created = await db.inboundItem.findFirst({ where: { tenantId: row.tenantId, id: row.id } });
      if (created !== null) return { row: toInboundRecord(created), outcome: 'created' };
    }
    const again = await db.inboundItem.findFirst({ where: { tenantId: row.tenantId, mailboxId: row.mailboxId, folder: row.folder,
      uidValidity: base.uidValidity, uid: base.uid } });
    if (again !== null) return { row: toInboundRecord(again), outcome: 'resumed' };
    const winner = await db.inboundItem.findFirst({ where: { tenantId: row.tenantId, mailboxId: row.mailboxId, dedupKey: row.dedupKey, ...NOT_A_DUPLICATE } });
    const dup = await db.inboundItem.create({ data: { tenantId, ...base, state: 'SKIPPED', reason: 'duplicate', duplicateOfItemId: winner?.id ?? null,
      duplicateOfTurnId: winner?.turnId ?? null } });
    return { row: toInboundRecord(dup), outcome: 'duplicate' };
  }

  async findById(tenantId: string, id: string): Promise<InboundItemRecord | null> {
    const r = await this.prisma.inboundItem.findFirst({ where: { tenantId, id } });
    return r === null ? null : toInboundRecord(r);
  }

  async findByReplayKey(tenantId: string, mailboxId: string, folder: string, uidValidity: number, uid: number): Promise<InboundItemRecord | null> {
    const r = await this.prisma.inboundItem.findFirst({ where: { tenantId, mailboxId, folder, uidValidity: BigInt(uidValidity), uid: BigInt(uid) } });
    return r === null ? null : toInboundRecord(r);
  }

  async findByDedupKey(tenantId: string, mailboxId: string, dedupKey: string): Promise<InboundItemRecord | null> {
    const r = await this.prisma.inboundItem.findFirst({ where: { tenantId, mailboxId, dedupKey, ...NOT_A_DUPLICATE } });
    return r === null ? null : toInboundRecord(r);
  }

  async latestReceivedFrom(tenantId: string, mailboxId: string, addressNorm: string): Promise<Date | null> {
    const r = await this.prisma.inboundItem.findFirst({ where: { tenantId, mailboxId, fromAddressNorm: addressNorm }, orderBy: { receivedAt: 'desc' }, select: { receivedAt: true } });
    return r?.receivedAt ?? null;
  }

  async update(tx: TxHandle, tenantId: string, id: string, patch: Partial<Omit<InboundItemRecord, 'id' | 'tenantId' | 'createdAt'>>): Promise<void> {
    await dbOf(this.prisma, tx).inboundItem.updateMany({ where: { tenantId, id }, data: columns(patch) });
  }

  async recordItemError(tx: TxHandle, tenantId: string, id: string, error: string): Promise<{ errorCount: number }> {
    const db = dbOf(this.prisma, tx);
    await db.inboundItem.updateMany({ where: { tenantId, id }, data: { errorCount: { increment: 1 }, lastError: error, state: 'FAILED' } });
    const r = await db.inboundItem.findFirst({ where: { tenantId, id }, select: { errorCount: true } });
    return { errorCount: r?.errorCount ?? 0 };
  }

  async dueForRepublish(tenantId: string, now: Date, limit: number): Promise<InboundItemRecord[]> {
    const earliest = new Date(now.getTime() - (MAIL_LIMITS.forwardRepublishDelaysMs[0] ?? 120_000));
    const rows = await this.prisma.inboundItem.findMany({ where: { tenantId, state: 'FORWARDED', lastPublishedAt: { lte: earliest } },
      orderBy: { lastPublishedAt: 'asc' }, take: limit });
    return rows.map(toInboundRecord);
  }

  async counts(tenantId: string, mailboxId: string | null) {
    const box = mailboxId ? { mailboxId } : {};
    const [awaitingAck, oldest, forwardFailed, quarantined] = await Promise.all([
      this.prisma.inboundItem.count({ where: { tenantId, ...box, state: 'FORWARDED' } }),
      this.prisma.inboundItem.findFirst({ where: { tenantId, ...box, state: 'FORWARDED' }, orderBy: { forwardedAt: 'asc' }, select: { forwardedAt: true } }),
      this.prisma.inboundItem.count({ where: { tenantId, ...box, state: 'FORWARD_FAILED' } }),
      this.prisma.inboundItem.count({ where: { tenantId, ...box, state: 'QUARANTINED' } }),
    ]);
    return { awaitingAck, oldestAwaitingAckAgeMs: oldest?.forwardedAt ? Math.max(0, Date.now() - oldest.forwardedAt.getTime()) : null, forwardFailed, quarantined };
  }

  async list(q: { tenantId: string; mailboxId: string | null; conversationId: string | null; probeRunId: string | null; state: InboundItemState | null; cursor: string | null; limit: number }) {
    const rows = await this.prisma.inboundItem.findMany({
      where: { tenantId: q.tenantId, ...(q.mailboxId ? { mailboxId: q.mailboxId } : {}), ...(q.conversationId ? { conversationId: q.conversationId } : {}),
        ...(q.probeRunId ? { probeRunId: q.probeRunId } : {}), ...(q.state ? { state: q.state } : {}), ...(q.cursor ? { id: { lt: q.cursor } } : {}) },
      orderBy: [{ createdAt: 'desc' }, { id: 'desc' }], take: q.limit + 1,
    });
    const page = rows.slice(0, q.limit).map(toInboundRecord);
    return { rows: page, nextCursor: rows.length > q.limit ? page[page.length - 1]?.id ?? null : null };
  }

  async findForErasure(tx: TxHandle, tenantId: string, m: { ids: readonly string[]; conversationIds: readonly string[]; addressNorms: readonly string[] }): Promise<InboundItemRecord[]> {
    const or: Prisma.InboundItemWhereInput[] = [];
    if (m.ids.length) or.push({ id: { in: [...m.ids] } });
    if (m.conversationIds.length) or.push({ conversationId: { in: [...m.conversationIds] } });
    if (m.addressNorms.length) or.push({ fromAddressNorm: { in: [...m.addressNorms] } });
    if (or.length === 0) return [];
    return (await dbOf(this.prisma, tx).inboundItem.findMany({ where: { tenantId, OR: or } })).map(toInboundRecord);
  }

  async deleteByIds(tx: TxHandle, tenantId: string, ids: readonly string[]): Promise<number> {
    if (ids.length === 0) return 0;
    return (await dbOf(this.prisma, tx).inboundItem.deleteMany({ where: { tenantId, id: { in: [...ids] } } })).count;
  }

  async prune(createdBefore: Date): Promise<number> {
    return (await this.prisma.inboundItem.deleteMany({ where: { tenantId: this.tenantId, createdAt: { lt: createdBefore } } })).count;
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/mailbox-health.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { CheckState, MailboxLaneReason } from '@jeeta/contracts';
import type { MailboxHealthRecord, MailboxHealthRepository } from '../../../application/ports/mailbox-health-repository.port';
import type { MailboxHealth, PrismaClient } from './generated/client';
import { dbOf } from './tx';

const HOUR_MS = 3_600_000;

function toRecord(r: MailboxHealth): MailboxHealthRecord {
  return {
    sendOk: r.sendOk, sendSince: r.sendSince, sendLastOkAt: r.sendLastOkAt, sendLastErrorAt: r.sendLastErrorAt, sendLastError: r.sendLastError,
    sendReason: r.sendReason as MailboxLaneReason | null, receiveOk: r.receiveOk, receiveSince: r.receiveSince, receiveLastOkAt: r.receiveLastOkAt,
    receiveLastErrorAt: r.receiveLastErrorAt, receiveLastError: r.receiveLastError, receiveReason: r.receiveReason as MailboxLaneReason | null,
    imapLoginFailures: r.imapLoginFailures, imapBackoffUntil: r.imapBackoffUntil, imapLoginsAt: r.imapLoginsAt, smtpLoginsAt: r.smtpLoginsAt,
    smtpAuthCheckedAt: r.smtpAuthCheckedAt, smtpAuthState: r.smtpAuthState as CheckState | null, lastInboundAt: r.lastInboundAt,
  };
}

/** mailbox_health: typed lane health + login accounting (v1 MailboxHealth flattened; D138: the login history survives restarts). */
export class PgMailboxHealthRepository implements MailboxHealthRepository {
  constructor(private readonly prisma: PrismaClient) {}

  private async ensure(tenantId: string, mailboxId: string): Promise<void> {
    await this.prisma.mailboxHealth.upsert({ where: { mailboxId }, create: { mailboxId, tenantId, imapLoginsAt: [], smtpLoginsAt: [] }, update: {} });
  }

  async get(tenantId: string, mailboxId: string): Promise<MailboxHealthRecord | null> {
    const r = await this.prisma.mailboxHealth.findFirst({ where: { tenantId, mailboxId } });
    return r === null ? null : toRecord(r);
  }

  async recordLane(tenantId: string, mailboxId: string, lane: 'send' | 'receive', r: { ok: boolean; at: Date; error: string | null; reason: MailboxLaneReason | null }): Promise<void> {
    await this.ensure(tenantId, mailboxId);
    const current = await this.prisma.mailboxHealth.findFirst({ where: { tenantId, mailboxId } });
    const prevOk = lane === 'send' ? current?.sendOk : current?.receiveOk;
    const since = prevOk === r.ok ? undefined : r.at;
    const error = r.error === null ? null : r.error.slice(0, 300);
    const data = lane === 'send'
      ? { sendOk: r.ok, ...(since ? { sendSince: since } : {}), ...(r.ok ? { sendLastOkAt: r.at, sendReason: null } : { sendLastErrorAt: r.at, sendLastError: error, sendReason: r.reason }) }
      : { receiveOk: r.ok, ...(since ? { receiveSince: since } : {}), ...(r.ok ? { receiveLastOkAt: r.at, receiveReason: null } : { receiveLastErrorAt: r.at, receiveLastError: error, receiveReason: r.reason }) };
    await this.prisma.mailboxHealth.updateMany({ where: { tenantId, mailboxId }, data });
  }

  async recordLogin(tenantId: string, mailboxId: string, protocol: 'imap' | 'smtp', at: Date): Promise<Date[]> {
    await this.ensure(tenantId, mailboxId);
    return this.prisma.$transaction(async (tx) => {
      await tx.$queryRawUnsafe('SELECT 1 FROM "mailbox_health" WHERE "tenantId" = $1 AND "mailboxId" = $2 FOR UPDATE', tenantId, mailboxId);
      const r = await tx.mailboxHealth.findFirst({ where: { tenantId, mailboxId } });
      const prior = protocol === 'imap' ? r?.imapLoginsAt ?? [] : r?.smtpLoginsAt ?? [];
      const kept = [...prior.filter((d) => d.getTime() > at.getTime() - HOUR_MS), at].sort((a, b) => a.getTime() - b.getTime());
      await tx.mailboxHealth.updateMany({ where: { tenantId, mailboxId }, data: protocol === 'imap' ? { imapLoginsAt: kept } : { smtpLoginsAt: kept } });
      return kept;
    });
  }

  async recordImapBackoff(tenantId: string, mailboxId: string, failures: number, until: Date | null): Promise<void> {
    await this.ensure(tenantId, mailboxId);
    await this.prisma.mailboxHealth.updateMany({ where: { tenantId, mailboxId }, data: { imapLoginFailures: failures, imapBackoffUntil: until } });
  }

  async recordSmtpAuth(tenantId: string, mailboxId: string, state: CheckState, at: Date): Promise<void> {
    await this.ensure(tenantId, mailboxId);
    await this.prisma.mailboxHealth.updateMany({ where: { tenantId, mailboxId }, data: { smtpAuthState: state, smtpAuthCheckedAt: at } });
  }

  async touchInbound(tx: TxHandle, tenantId: string, mailboxId: string, at: Date): Promise<void> {
    await dbOf(this.prisma, tx).mailboxHealth.upsert({ where: { mailboxId }, create: { mailboxId, tenantId, imapLoginsAt: [], smtpLoginsAt: [], lastInboundAt: at },
      update: { lastInboundAt: at } });
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/mailbox-secret.pg.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import type { SecretBox } from '@jeeta/crypto';
import type { MailboxSecrets, MailboxSecretStore } from '../../../application/ports/mailbox-secret-store.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** mailbox_secrets: JSON { smtpPassword, imapPassword } sealed with AAD "<tenantId>|mail|mailbox_secrets|sealed|<mailboxId>|<kid>" (D40). */
export class PgMailboxSecretStore implements MailboxSecretStore {
  constructor(private readonly prisma: PrismaClient, private readonly box: SecretBox) {}

  private aad(tenantId: string, mailboxId: string) {
    return { tenantId, service: 'mail' as const, table: 'mailbox_secrets', column: 'sealed', rowId: mailboxId };
  }

  async put(tx: TxHandle, tenantId: string, mailboxId: string, secrets: MailboxSecrets): Promise<void> {
    const sealed = this.box.seal(JSON.stringify({ smtpPassword: secrets.smtpPassword, imapPassword: secrets.imapPassword }), this.aad(tenantId, mailboxId));
    await dbOf(this.prisma, tx).mailboxSecret.upsert({
      where: { mailboxId },
      create: { mailboxId, tenantId, sealed, keyId: this.box.currentKeyId },
      update: { sealed, keyId: this.box.currentKeyId },
    });
  }

  async get(tenantId: string, mailboxId: string): Promise<Result<MailboxSecrets, { code: 'MAIL_SECRET_UNREADABLE' }>> {
    const row = await this.prisma.mailboxSecret.findFirst({ where: { tenantId, mailboxId } });
    if (row === null) return err({ code: 'MAIL_SECRET_UNREADABLE' });
    try {
      const v = JSON.parse(this.box.open(row.sealed, this.aad(tenantId, mailboxId))) as Partial<MailboxSecrets>;
      if (typeof v.smtpPassword !== 'string' || typeof v.imapPassword !== 'string') return err({ code: 'MAIL_SECRET_UNREADABLE' });
      return ok({ smtpPassword: v.smtpPassword, imapPassword: v.imapPassword });
    } catch {
      return err({ code: 'MAIL_SECRET_UNREADABLE' });
    }
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/mailbox.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import { ActorSchema, type AccountRole, type InboundPolicy, type MailboxPauseReason, type MailboxStatus } from '@jeeta/contracts';
import type { MailboxRecord, MailboxRepository, ServerConfig } from '../../../application/ports/mailbox-repository.port';
import { Prisma as PrismaNs, type Mailbox, type Prisma, type PrismaClient } from './generated/client';
import { dbOf, lockRow } from './tx';

function server(host: string | null, port: number | null, secure: boolean | null, user: string | null): ServerConfig | null {
  return host === null || port === null || secure === null || user === null ? null : { host, port, secure, user };
}

export function toMailboxRecord(r: Mailbox): MailboxRecord {
  const by = r.pausedBy === null ? null : ActorSchema.safeParse(r.pausedBy);
  return {
    id: r.id, tenantId: r.tenantId, role: r.role as AccountRole, address: r.address, displayName: r.displayName,
    status: r.status as MailboxStatus, probesMailboxId: r.probesMailboxId,
    smtp: server(r.smtpHost, r.smtpPort, r.smtpSecure, r.smtpUser), imap: server(r.imapHost, r.imapPort, r.imapSecure, r.imapUser),
    inboundPolicy: r.inboundPolicy as InboundPolicy, pausedAt: r.pausedAt, pausedBy: by?.success ? by.data : null,
    pauseReason: r.pauseReason as MailboxPauseReason | null, pauseNote: r.pauseNote, verifiedAt: r.verifiedAt,
    authResultsPresent: r.authResultsPresent, authResultsCheckedAt: r.authResultsCheckedAt,
    v1ExclusivityConfirmedAt: r.v1ExclusivityConfirmedAt, removedAt: r.removedAt, createdAt: r.createdAt, updatedAt: r.updatedAt,
  };
}

function columns(p: Partial<Omit<MailboxRecord, 'id' | 'tenantId' | 'createdAt'>>): Prisma.MailboxUncheckedUpdateInput {
  const out: Prisma.MailboxUncheckedUpdateInput = {};
  const { smtp, imap, pausedBy, ...rest } = p;
  Object.assign(out, rest);
  if (smtp !== undefined) Object.assign(out, { smtpHost: smtp?.host ?? null, smtpPort: smtp?.port ?? null, smtpSecure: smtp?.secure ?? null, smtpUser: smtp?.user ?? null });
  if (imap !== undefined) Object.assign(out, { imapHost: imap?.host ?? null, imapPort: imap?.port ?? null, imapSecure: imap?.secure ?? null, imapUser: imap?.user ?? null });
  if (pausedBy !== undefined) out.pausedBy = pausedBy === null ? PrismaNs.DbNull : pausedBy;
  return out;
}

/** MailboxRepository over the `mailboxes` table (contracts §6.2(b)). */
export class PgMailboxRepository implements MailboxRepository {
  constructor(private readonly prisma: PrismaClient) {}

  async list(tenantId: string, q: { role: AccountRole | null; includeRemoved: boolean }): Promise<MailboxRecord[]> {
    const rows = await this.prisma.mailbox.findMany({
      where: { tenantId, ...(q.role ? { role: q.role } : {}), ...(q.includeRemoved ? {} : { status: 'ACTIVE' }) },
      orderBy: { createdAt: 'asc' },
    });
    return rows.map(toMailboxRecord);
  }

  async findById(tx: TxHandle | null, tenantId: string, id: string): Promise<MailboxRecord | null> {
    const db = dbOf(this.prisma, tx);
    if (tx !== null) await lockRow(db, 'mailboxes', 'id', tenantId, id);
    const r = await db.mailbox.findFirst({ where: { tenantId, id } });
    return r === null ? null : toMailboxRecord(r);
  }

  async findActiveByAddress(tenantId: string, address: string): Promise<MailboxRecord | null> {
    const r = await this.prisma.mailbox.findFirst({ where: { tenantId, address, status: 'ACTIVE' } });
    return r === null ? null : toMailboxRecord(r);
  }

  async findActiveProbeFor(tenantId: string, businessMailboxId: string): Promise<MailboxRecord | null> {
    const r = await this.prisma.mailbox.findFirst({ where: { tenantId, probesMailboxId: businessMailboxId, role: 'PROBE', status: 'ACTIVE' } });
    return r === null ? null : toMailboxRecord(r);
  }

  async insert(tx: TxHandle, m: MailboxRecord): Promise<void> {
    const { id, tenantId, createdAt, ...rest } = m;
    await dbOf(this.prisma, tx).mailbox.create({ data: { id, tenantId, createdAt, ...(columns(rest) as Omit<Prisma.MailboxUncheckedCreateInput, 'id' | 'tenantId'>) } });
  }

  async update(tx: TxHandle, tenantId: string, id: string, patch: Partial<Omit<MailboxRecord, 'id' | 'tenantId' | 'createdAt'>>): Promise<void> {
    await dbOf(this.prisma, tx).mailbox.updateMany({ where: { tenantId, id }, data: columns(patch) });
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/outbound-ledger.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { MailClass, MailOutcomeCode, OutboundMailStatus, OutboundPhase, ProbeDepth, SmtpPhase, TransportResultKind } from '@jeeta/contracts';
import type { OutboundLedger, OutboundMailRecord, Settlement } from '../../../application/ports/outbound-ledger.port';
import type { SentMailProof } from '../../../application/ports/sent-mail-proof.port';
import type { OutboundMail, Prisma, PrismaClient } from './generated/client';
import { dbOf, lockRow } from './tx';

export function toOutboundRecord(r: OutboundMail): OutboundMailRecord {
  return {
    ...r,
    mailClass: r.mailClass as MailClass | null, author: r.author as OutboundMailRecord['author'], probeDepth: r.probeDepth as ProbeDepth | null,
    phase: r.phase as OutboundPhase, status: r.status as OutboundMailStatus | null, code: r.code as MailOutcomeCode | null,
    transportResult: r.transportResult as TransportResultKind | null, smtpPhase: r.smtpPhase as SmtpPhase | null,
  };
}

const PAGE_ORDER = [{ createdAt: 'desc' }, { id: 'desc' }] satisfies Prisma.OutboundMailOrderByWithRelationInput[];

/** The single conversational send ledger (contracts §6.2(b) outbound_mail) and the bounce corroboration of SentMailProof. */
export class PgOutboundLedger implements OutboundLedger, SentMailProof {
  /** `tenantId` scopes the retention prune (fitness rule 6: every query on a tenant table names the tenant). */
  constructor(private readonly prisma: PrismaClient, private readonly tenantId: string) {}

  async findByTurn(tx: TxHandle | null, tenantId: string, turnId: string): Promise<OutboundMailRecord | null> {
    const db = dbOf(this.prisma, tx);
    if (tx !== null) await lockRow(db, 'outbound_mail', 'turnId', tenantId, turnId);
    const r = await db.outboundMail.findFirst({ where: { tenantId, turnId } });
    return r === null ? null : toOutboundRecord(r);
  }

  async findById(tenantId: string, id: string): Promise<OutboundMailRecord | null> {
    const r = await this.prisma.outboundMail.findFirst({ where: { tenantId, id } });
    return r === null ? null : toOutboundRecord(r);
  }

  async findByMessageId(tenantId: string, messageId: string): Promise<OutboundMailRecord | null> {
    const r = await this.prisma.outboundMail.findFirst({ where: { tenantId, messageId } });
    return r === null ? null : toOutboundRecord(r);
  }

  async insert(tx: TxHandle, row: OutboundMailRecord): Promise<void> {
    const { tenantId, ...fields } = row;
    await dbOf(this.prisma, tx).outboundMail.create({ data: { tenantId, ...fields } });
  }

  async insertTombstone(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<void> {
    await dbOf(this.prisma, tx).outboundMail.create({ data: { id, tenantId, turnId, attemptNo: 0, phase: 'SETTLED', status: 'CANCELLED',
      code: 'CANCELLED', retriable: false, settledAt: at, tombstonedAt: at, createdAt: at, updatedAt: at } });
  }

  async requeue(tx: TxHandle, tenantId: string, id: string, a: { attemptNo: number; notAfter: Date; queuedAt: Date }): Promise<boolean> {
    const r = await dbOf(this.prisma, tx).outboundMail.updateMany({
      where: { tenantId, id, status: 'FAILED', retriable: true, attemptNo: { lt: a.attemptNo } },
      data: { attemptNo: a.attemptNo, notAfter: a.notAfter, queuedAt: a.queuedAt, phase: 'QUEUED', status: null, code: null, retriable: null,
        retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null, smtpCode: null, smtpEnhanced: null, permitAt: null,
        dispatchingAt: null, settledAt: null },
    });
    return r.count === 1;
  }

  async markDispatching(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean> {
    const r = await dbOf(this.prisma, tx).outboundMail.updateMany({ where: { tenantId, id, phase: 'QUEUED' },
      data: { phase: 'DISPATCHING', permitAt: at, dispatchingAt: at } });
    return r.count === 1;
  }

  async settle(tx: TxHandle, tenantId: string, id: string, fromPhase: 'QUEUED' | 'DISPATCHING', s: Settlement): Promise<boolean> {
    const r = await dbOf(this.prisma, tx).outboundMail.updateMany({ where: { tenantId, id, phase: fromPhase }, data: { ...s, phase: 'SETTLED' } });
    return r.count === 1;
  }

  async promote(tx: TxHandle, tenantId: string, id: string, byInboundItemId: string, at: Date): Promise<boolean> {
    const r = await dbOf(this.prisma, tx).outboundMail.updateMany({ where: { tenantId, id, status: 'UNCONFIRMED' },
      data: { status: 'SENT', code: null, promotedAt: at, promotedByInboundItemId: byInboundItemId } });
    if (r.count === 1) await dbOf(this.prisma, tx).outboundMail.updateMany({ where: { tenantId, id, sentAt: null }, data: { sentAt: at } });
    return r.count === 1;
  }

  async markBounce(tx: TxHandle, tenantId: string, id: string, kind: 'HARD' | 'COMPLAINT', at: Date): Promise<void> {
    await dbOf(this.prisma, tx).outboundMail.updateMany({ where: { tenantId, id }, data: kind === 'HARD' ? { bouncedAt: at } : { complainedAt: at } });
  }

  async listDispatching(tenantId: string): Promise<OutboundMailRecord[]> {
    return (await this.prisma.outboundMail.findMany({ where: { tenantId, phase: 'DISPATCHING' } })).map(toOutboundRecord);
  }

  async listQueuedBefore(tenantId: string, before: Date): Promise<OutboundMailRecord[]> {
    return (await this.prisma.outboundMail.findMany({ where: { tenantId, phase: 'QUEUED', tombstonedAt: null, queuedAt: { lt: before } }, take: 200 })).map(toOutboundRecord);
  }

  async rateWindow(tx: TxHandle, tenantId: string, mailboxId: string, since: Date, exceptId: string): Promise<{ count: number; oldestQueuedAt: Date | null }> {
    // A1: REFUSED, CANCELLED and the gate's own RATE_LIMITED delays (nothing was spent) are not counted
    // the filter without the tenant, which each call names literally (fitness rule 6)
    const counted: Prisma.OutboundMailWhereInput = { mailboxId, queuedAt: { gte: since }, id: { not: exceptId },
      AND: [{ OR: [{ status: null }, { status: { notIn: ['REFUSED', 'CANCELLED'] } }] }, { OR: [{ code: null }, { code: { not: 'RATE_LIMITED' } }] }] };
    const db = dbOf(this.prisma, tx);
    const [count, oldest] = await Promise.all([
      db.outboundMail.count({ where: { tenantId, ...counted } }),
      db.outboundMail.findFirst({ where: { tenantId, ...counted }, orderBy: { queuedAt: 'asc' }, select: { queuedAt: true } }),
    ]);
    return { count, oldestQueuedAt: oldest?.queuedAt ?? null };
  }

  async hasSentTo(tenantId: string, mailboxId: string, addressNorm: string): Promise<boolean> {
    return (await this.prisma.outboundMail.count({ where: { tenantId, mailboxId, toAddressNorm: addressNorm, status: 'SENT' } })) > 0;
  }

  async findUnconfirmedByMessageIds(tx: TxHandle, tenantId: string, mailboxId: string, messageIds: readonly string[]): Promise<OutboundMailRecord[]> {
    if (messageIds.length === 0) return [];
    const rows = await dbOf(this.prisma, tx).outboundMail.findMany({ where: { tenantId, mailboxId, status: 'UNCONFIRMED', messageId: { in: [...messageIds] } } });
    return rows.map(toOutboundRecord);
  }

  async stats(tenantId: string, mailboxId: string, now: Date) {
    // the filters without the tenant, which each call names literally (fitness rule 6)
    const pendingFilter: Prisma.OutboundMailWhereInput = { mailboxId, phase: { in: ['QUEUED', 'DISPATCHING'] } };
    const counted: Prisma.OutboundMailWhereInput = { mailboxId,
      AND: [{ OR: [{ status: null }, { status: { notIn: ['REFUSED', 'CANCELLED'] } }] }, { OR: [{ code: null }, { code: { not: 'RATE_LIMITED' } }] }] };
    const [pending, oldest, unconfirmed, lastSent, recent, minute, hour] = await Promise.all([
      this.prisma.outboundMail.count({ where: { tenantId, ...pendingFilter } }),
      this.prisma.outboundMail.findFirst({ where: { tenantId, ...pendingFilter }, orderBy: { queuedAt: 'asc' }, select: { queuedAt: true } }),
      this.prisma.outboundMail.count({ where: { tenantId, mailboxId, status: 'UNCONFIRMED' } }),
      this.prisma.outboundMail.findFirst({ where: { tenantId, mailboxId, status: 'SENT' }, orderBy: { sentAt: 'desc' }, select: { sentAt: true } }),
      this.prisma.outboundMail.findMany({ where: { tenantId, mailboxId, phase: 'SETTLED', tombstonedAt: null }, orderBy: { settledAt: 'desc' }, take: 20, select: { status: true, code: true } }),
      this.prisma.outboundMail.count({ where: { tenantId, ...counted, queuedAt: { gte: new Date(now.getTime() - 60_000) } } }),
      this.prisma.outboundMail.count({ where: { tenantId, ...counted, queuedAt: { gte: new Date(now.getTime() - 3_600_000) } } }),
    ]);
    let failureStreak = 0;
    for (const r of recent) { if (r.code === 'RATE_LIMITED') continue; if (r.status === 'SENT') break; failureStreak++; }   // a gate delay is no failure
    return { pending, oldestPendingAgeMs: oldest?.queuedAt ? Math.max(0, now.getTime() - oldest.queuedAt.getTime()) : null, unconfirmed,
      lastSentAt: lastSent?.sentAt ?? null, failureStreak, queuedLastMinute: minute, queuedLastHour: hour };
  }

  async list(q: { tenantId: string; mailboxId: string | null; turnId: string | null; conversationId: string | null; probeRunId: string | null;
    state: OutboundPhase | OutboundMailStatus | null; cursor: string | null; limit: number }) {
    const isPhase = q.state === 'QUEUED' || q.state === 'DISPATCHING' || q.state === 'SETTLED';
    const rows = await this.prisma.outboundMail.findMany({
      where: { tenantId: q.tenantId, ...(q.mailboxId ? { mailboxId: q.mailboxId } : {}), ...(q.turnId ? { turnId: q.turnId } : {}),
        ...(q.conversationId ? { conversationId: q.conversationId } : {}), ...(q.probeRunId ? { probeRunId: q.probeRunId } : {}),
        ...(q.state ? (isPhase ? { phase: q.state } : { status: q.state }) : {}), ...(q.cursor ? { id: { lt: q.cursor } } : {}) },
      orderBy: PAGE_ORDER, take: q.limit + 1,
    });
    const page = rows.slice(0, q.limit).map(toOutboundRecord);
    return { rows: page, nextCursor: rows.length > q.limit ? page[page.length - 1]?.id ?? null : null };
  }

  async findForErasure(tx: TxHandle, tenantId: string, m: { conversationIds: readonly string[]; addressNorms: readonly string[] }): Promise<OutboundMailRecord[]> {
    const or: Prisma.OutboundMailWhereInput[] = [];
    if (m.conversationIds.length) or.push({ conversationId: { in: [...m.conversationIds] } });
    if (m.addressNorms.length) or.push({ toAddressNorm: { in: [...m.addressNorms] } });
    if (or.length === 0) return [];
    return (await dbOf(this.prisma, tx).outboundMail.findMany({ where: { tenantId, OR: or } })).map(toOutboundRecord);
  }

  async deleteByIds(tx: TxHandle, tenantId: string, ids: readonly string[]): Promise<number> {
    if (ids.length === 0) return 0;
    return (await dbOf(this.prisma, tx).outboundMail.deleteMany({ where: { tenantId, id: { in: [...ids] } } })).count;
  }

  async prune(createdBefore: Date): Promise<number> {
    return (await this.prisma.outboundMail.deleteMany({ where: { tenantId: this.tenantId, createdAt: { lt: createdBefore } } })).count;
  }

  // ── SentMailProof (lifted dsn-provenance.ts MailLogLookup, renamed) ──
  async sentToWithin(tenantId: string, addressNorm: string, since: Date): Promise<boolean> {
    return (await this.prisma.outboundMail.count({ where: { tenantId, toAddressNorm: addressNorm, status: 'SENT', sentAt: { gte: since } } })) > 0;
  }

  async findSentByMessageId(tenantId: string, messageId: string): Promise<OutboundMailRecord | null> {
    const r = await this.prisma.outboundMail.findFirst({ where: { tenantId, messageId, status: { in: ['SENT', 'UNCONFIRMED'] } } });
    return r === null ? null : toOutboundRecord(r);
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/probe-marker-keys.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { SecretBox } from '@jeeta/crypto';
import type { ProbeMarkerKeyStore } from '../../../application/ports/probe-marker-key-store.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** probe_marker_keys: the ring the monitor delivers (D154, D207), sealed with AAD service 'mail', table 'probe_marker_keys',
 *  column 'sealed', row = kid. `loadRing` feeds the ProbeMarkerVerifier adapter's in-memory copy. */
export class PgProbeMarkerKeys implements ProbeMarkerKeyStore {
  constructor(private readonly prisma: PrismaClient, private readonly box: SecretBox, private readonly onChange: () => void = () => undefined) {}

  private aad(tenantId: string, kid: string) {
    return { tenantId, service: 'mail' as const, table: 'probe_marker_keys', column: 'sealed', rowId: kid };
  }

  async replaceRing(tx: TxHandle, tenantId: string, ring: { activeKid: string; keys: ReadonlyArray<{ kid: string; keyBase64: string }> }, at: Date) {
    const db = dbOf(this.prisma, tx);
    const kids = ring.keys.map((k) => k.kid);
    await db.probeMarkerKey.deleteMany({ where: { tenantId, kid: { notIn: kids } } });
    await db.probeMarkerKey.updateMany({ where: { tenantId }, data: { active: false } });
    for (const k of ring.keys) {
      const sealed = this.box.seal(k.keyBase64, this.aad(tenantId, k.kid));
      await db.probeMarkerKey.upsert({ where: { tenantId_kid: { tenantId, kid: k.kid } },
        create: { tenantId, kid: k.kid, sealed, active: k.kid === ring.activeKid, receivedAt: at },
        update: { sealed, active: k.kid === ring.activeKid, receivedAt: at } });
    }
    this.onChange();
    return { activeKid: ring.activeKid, storedKids: kids };
  }

  /** The stored ring, opened (base64 keys); a row that does not open is left out. */
  async loadRing(tenantId: string): Promise<Array<{ kid: string; keyBase64: string; active: boolean }>> {
    const rows = await this.prisma.probeMarkerKey.findMany({ where: { tenantId } });
    const out: Array<{ kid: string; keyBase64: string; active: boolean }> = [];
    for (const r of rows) {
      try { out.push({ kid: r.kid, keyBase64: this.box.open(r.sealed, this.aad(tenantId, r.kid)), active: r.active }); } catch { /* unreadable: skipped */ }
    }
    return out;
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/probe-runs-seen.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { ProbeRunsSeen } from '../../../application/ports/probe-runs-seen.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** probe_runs_seen: a probe (run, turn) is honoured once (spec §7.2 "Prob işareti", acceptance condition 3). */
export class PgProbeRunsSeen implements ProbeRunsSeen {
  constructor(private readonly prisma: PrismaClient, private readonly tenantId: string) {}

  async claim(tx: TxHandle, s: { tenantId: string; runId: string; turn: number; mailboxId: string; inboundItemId: string; at: Date }): Promise<'new' | 'seen'> {
    const r = await dbOf(this.prisma, tx).probeRunSeen.createMany({
      data: [{ tenantId: s.tenantId, runId: s.runId, turn: s.turn, mailboxId: s.mailboxId, inboundItemId: s.inboundItemId, seenAt: s.at }], skipDuplicates: true });
    return r.count === 1 ? 'new' : 'seen';
  }

  async prune(seenBefore: Date): Promise<number> {
    return (await this.prisma.probeRunSeen.deleteMany({ where: { tenantId: this.tenantId, seenAt: { lt: seenBefore } } })).count;
  }
}
```

`v2/services/mail/src/adapters/outbound/persistence/suppression.pg.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { SuppressionReason } from '@jeeta/contracts';
import type { SuppressionStore } from '../../../application/ports/suppression-store.port';
import type { PrismaClient } from './generated/client';
import { dbOf } from './tx';

/** suppressions: an HMAC of the address with the reason inside the unique key (v1 M-26); survives erasure. */
export class PgSuppressionStore implements SuppressionStore {
  constructor(private readonly prisma: PrismaClient) {}

  async active(tenantId: string, addressHashes: readonly string[]): Promise<Array<{ reason: SuppressionReason; createdAt: Date }>> {
    if (addressHashes.length === 0) return [];
    const rows = await this.prisma.suppression.findMany({ where: { tenantId, addressHash: { in: [...addressHashes] } }, orderBy: { createdAt: 'asc' } });
    return rows.map((r) => ({ reason: r.reason as SuppressionReason, createdAt: r.createdAt }));
  }

  async suppress(tx: TxHandle, s: { id: string; tenantId: string; addressHash: string; reason: SuppressionReason; source: string; at: Date }): Promise<'inserted' | 'exists'> {
    const r = await dbOf(this.prisma, tx).suppression.createMany({
      data: [{ id: s.id, tenantId: s.tenantId, addressHash: s.addressHash, reason: s.reason, source: s.source, createdAt: s.at }], skipDuplicates: true });
    return r.count === 1 ? 'inserted' : 'exists';
  }
}
```

Apply A11 to `docs/v2/contracts.md` (the `(prisma, tenantId)` constructors; the other A11 rows follow in Tasks 14 and 18).

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand pg.contract`   Expected: PASS, 10 suites, 53 tests (each suite's memory lane again, its Postgres lane, the sealing check, and the two Postgres-only dedup cases "two drains racing on one Message-ID under different uids …" and "gives another mailbox and another tenant their own row …") — among them Review Focus 3's "creates a NEW row, resumes it by replay key, and records a second copy and a third copy as duplicates" on Postgres. The lane fails (never skips) when Docker is not reachable.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/outbound/persistence services/mail/test ../docs/v2/contracts.md
git commit -m "feat(v2-mail): Postgres adapters proven by the shared repository contract suites"
```

---

### Task 13: Small outbound adapters — HMAC ring, probe-marker verifier, send fence, hop marks, DNS

Spec §7.3 "Gönderim çiti" and "Genel durdurma", §10.2 (HMAC under the service key ring, D40), §4.6 / D154 (probe marker), §2.7 (hop marks: metadata only, may be lost); contracts §4.4, §5.5 (`v2-control/sendsHalted`), §6.2(e).

**Files:**
- Create: `v2/services/mail/src/adapters/outbound/crypto/mail-hasher.adapter.ts`, `probe-marker-verifier.adapter.ts`
- Create: `v2/services/mail/src/adapters/outbound/bus/send-fence.adapter.ts`, `hop-marks.adapter.ts`
- Create: `v2/services/mail/src/adapters/outbound/dns/dns-resolver.adapter.ts`
- Test: the five matching `*.adapter.spec.ts`

**Interfaces:**
- Consumes: `hmacSha256Hex(key: Uint8Array, data: string): string`, `decodeBase64Key(value, bytes)`, `type KeyRing` (plan 01a `@jeeta/crypto`); `checkMailProbe`, `encodeMailProbeHeader`, `type ProbeKey` (`@jeeta/contracts/probe-marker`, adapters only); `CommandBus.send(subject, data, ctx: CallContext)`, `MessageBus.kvGet(bucket, key): Promise<KvEntry | null>`, `MessageBus.publishHop(mark)` (plan 01b `@jeeta/bus`); `SEND_PERMIT_TIMEOUT_MS`, `SendsHaltedValueSchema` (`@jeeta/contracts`).
- Produces: `class RingMailHasher(ring: KeyRing) implements MailHasher`; `class RingProbeMarkerVerifier(load: () => Promise<Array<{ kid; keyBase64 }>>) implements ProbeMarkerVerifier` with `reload(): Promise<number>`; `class BusSendPermit(commands: CommandBus) implements SendPermitPort`; `class KvSendsHalted(bus: Pick<MessageBus, 'kvGet'>) implements SendsHaltedPort`; `class BusHopMarks(bus: Pick<MessageBus, 'publishHop'>) implements HopMarks`; `class NodeDnsResolver implements DnsResolver`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/adapters/outbound/crypto/mail-hasher.adapter.spec.ts`:

```ts
import { hmacSha256Hex, parseKeyRing } from '@jeeta/crypto';
import { RingMailHasher } from './mail-hasher.adapter';

const k = (n: number) => Buffer.alloc(32, n).toString('base64');

describe('RingMailHasher (D40: written under the current key, looked up under every key)', () => {
  it('hashes "EMAIL:" + address and "DEDUP:" + key with the current key first, then every older key', () => {
    const ring = parseKeyRing(`k2:${k(2)},k1:${k(1)}`);
    const h = new RingMailHasher(ring);
    const a = h.addressHashes('customer@example.net');
    expect(a.current).toBe(hmacSha256Hex(ring.current.key, 'EMAIL:customer@example.net'));
    expect(a.all).toEqual([a.current, hmacSha256Hex(ring.all[1]?.key ?? new Uint8Array(), 'EMAIL:customer@example.net')]);
    expect(h.dedupKeyHashes('m@example.net').current).toBe(hmacSha256Hex(ring.current.key, 'DEDUP:m@example.net'));
    expect(h.addressHashes('customer@example.net').current).not.toBe(h.dedupKeyHashes('customer@example.net').current);
  });

  it('after a rotation a hash written under the old key is still among the lookups', () => {
    const before = new RingMailHasher(parseKeyRing(`k1:${k(1)}`)).addressHashes('x@example.net').current;
    const after = new RingMailHasher(parseKeyRing(`k2:${k(2)},k1:${k(1)}`)).addressHashes('x@example.net');
    expect(after.current).not.toBe(before);
    expect(after.all).toContain(before);
  });
});
```

`v2/services/mail/src/adapters/outbound/crypto/probe-marker-verifier.adapter.spec.ts`:

```ts
import { encodeMailProbeHeader } from '@jeeta/contracts/probe-marker';
import { RingProbeMarkerVerifier } from './probe-marker-verifier.adapter';

const RUN = '0190a000-0000-7000-8000-0000000000e1';
const KEY = Buffer.alloc(32, 9).toString('base64');
const parties = { from: 'probe@example.org', to: 'sales@example.com' };
const now = new Date('2026-10-02T00:00:00.000Z');
const facts = (header: string | null) => ({ header, ...parties, receivedAt: now, probeAddress: 'probe@example.org', dkimOrDmarcPass: true });
const header = (kid = 'p1', key = KEY) => encodeMailProbeHeader({ kid, key: new Uint8Array(Buffer.from(key, 'base64')) },
  { runId: RUN, turn: 2, depth: 'full' }, Math.floor(now.getTime() / 1000) - 5, parties);

describe('RingProbeMarkerVerifier (contracts §4.6 checkMailProbe over the stored ring, D154)', () => {
  it('is UNKNOWN_KID before a ring is loaded, then accepts a marker signed with a stored key', async () => {
    const v = new RingProbeMarkerVerifier(() => Promise.resolve([{ kid: 'p1', keyBase64: KEY }]));
    expect(v.check(facts(header()))).toMatchObject({ ok: false, reason: 'UNKNOWN_KID', runId: RUN, turn: 2 });
    expect(await v.reload()).toBe(1);
    expect(v.check(facts(header()))).toEqual({ ok: true, marker: { runId: RUN, turn: 2, depth: 'full' } });
  });

  it('refuses a marker signed with another key, a missing marker, and a marker without DKIM/DMARC pass', async () => {
    const v = new RingProbeMarkerVerifier(() => Promise.resolve([{ kid: 'p1', keyBase64: KEY }]));
    await v.reload();
    expect(v.check(facts(header('p1', Buffer.alloc(32, 1).toString('base64'))))).toMatchObject({ ok: false, reason: 'BAD_SIGNATURE' });
    expect(v.check(facts(null))).toMatchObject({ ok: false, reason: 'ABSENT', runId: null, turn: null });
    expect(v.check({ ...facts(header()), dkimOrDmarcPass: false })).toMatchObject({ ok: false, reason: 'AUTH_NOT_PASS' });
    expect(v.check({ ...facts(header()), from: 'other@example.org' })).toMatchObject({ ok: false, reason: 'NOT_PROBE_SENDER' });
  });
});
```

`v2/services/mail/src/adapters/outbound/bus/hop-marks.adapter.spec.ts`:

```ts
import type { HopMark } from '@jeeta/contracts';
import { BusHopMarks } from './hop-marks.adapter';

describe('BusHopMarks (contracts §2.7: metadata only, fire-and-forget)', () => {
  it('publishes the mark with ISO times as the mail service', () => {
    const sent: HopMark[] = [];
    new BusHopMarks({ publishHop: (m) => { sent.push(m); } }).mark({ hop: 'mail.smtp-accepted', correlationId: 'c1', at: new Date('2026-10-02T00:00:01.000Z'),
      turnId: 't1', probeRunId: null, probeTurn: null, sourceAt: null });
    expect(sent).toEqual([{ correlationId: 'c1', hop: 'mail.smtp-accepted', service: 'mail', at: '2026-10-02T00:00:01.000Z', turnId: 't1',
      probeRunId: null, probeTurn: null, sourceAt: null }]);
  });

  it('never throws when the bus refuses the publish', () => {
    const marks = new BusHopMarks({ publishHop: () => { throw new Error('disconnected'); } });
    expect(() => marks.mark({ hop: 'mail.permit-granted', correlationId: 'c', at: new Date(), turnId: null, probeRunId: null, probeTurn: null, sourceAt: null })).not.toThrow();
  });
});
```

`v2/services/mail/src/adapters/outbound/bus/send-fence.adapter.spec.ts`:

```ts
import { err, ok } from '@jeeta/kernel';
import type { CommandBus } from '@jeeta/bus';
import { BusSendPermit, KvSendsHalted } from './send-fence.adapter';

const ctx = { correlationId: 'c1', causationId: null };

describe('BusSendPermit (contracts §4.4: no answer within 2 s → timeout, nothing is sent)', () => {
  const bus = (reply: Awaited<ReturnType<CommandBus['send']>>) => {
    const calls: unknown[] = [];
    const b: CommandBus = { send: (subject, data, c) => { calls.push({ subject, data, c }); return Promise.resolve(reply as never); } };
    return { b, calls };
  };

  it('passes allow and deny through and asks v2.conversation.q.send-permit with the 2 s budget as the mail service', async () => {
    const allow = bus(ok({ decision: 'allow' }));
    expect(await new BusSendPermit(allow.b).check('t1', ctx)).toEqual({ decision: 'allow' });
    expect(allow.calls[0]).toMatchObject({ subject: 'v2.conversation.q.send-permit', data: { turnId: 't1' },
      c: { timeoutMs: 2000, actor: { kind: 'service', id: 'mail' }, idempotencyKey: null } });
    expect(await new BusSendPermit(bus(ok({ decision: 'deny', code: 'OPTED_OUT' })).b).check('t1', ctx)).toEqual({ decision: 'deny', code: 'OPTED_OUT' });
  });

  it('maps every error reply (timeout, no responder, bus down) to timeout', async () => {
    for (const code of ['COMMON_TIMEOUT', 'BUS_UNAVAILABLE', 'COMMON_INTERNAL'] as const) {
      expect(await new BusSendPermit(bus(err({ code, message: code, retriable: true })).b).check('t1', ctx)).toEqual({ decision: 'timeout' });
    }
  });
});

describe('KvSendsHalted (contracts §5.5: absent, invalid or unreadable → unreadable)', () => {
  const at = '2026-10-02T00:00:00.000Z';
  const entry = (value: string) => ({ key: 'sendsHalted', value, revision: 3, createdAt: at });
  const kv = (get: () => Promise<ReturnType<typeof entry> | null>) => new KvSendsHalted({ kvGet: get });

  it('reads halted / running from the v2-control bucket', async () => {
    const by = { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: 1 };
    expect(await kv(() => Promise.resolve(entry(JSON.stringify({ halted: true, at, by, reason: 'drill' })))).read()).toBe('halted');
    expect(await kv(() => Promise.resolve(entry(JSON.stringify({ halted: false, at, by, reason: null })))).read()).toBe('running');
  });

  it('is unreadable when the key is absent, not JSON, of the wrong shape, or the bus is down', async () => {
    expect(await kv(() => Promise.resolve(null)).read()).toBe('unreadable');
    expect(await kv(() => Promise.resolve(entry('not json'))).read()).toBe('unreadable');
    expect(await kv(() => Promise.resolve(entry('{"halted":"yes"}'))).read()).toBe('unreadable');
    expect(await kv(() => Promise.reject(new Error('no connection'))).read()).toBe('unreadable');
  });
});
```

`v2/services/mail/src/adapters/outbound/dns/dns-resolver.adapter.spec.ts`:

```ts
import { NodeDnsResolver } from './dns-resolver.adapter';

describe('NodeDnsResolver (the SSRF guard input)', () => {
  it('resolves every address of a host name (loopback for localhost)', async () => {
    const all = await new NodeDnsResolver().resolveHost('localhost');
    expect(all.length).toBeGreaterThan(0);
    expect(all.every((a) => a === '127.0.0.1' || a === '::1')).toBe(true);
  });

  it('rejects for a name that does not exist (the guard then refuses the host)', async () => {
    await expect(new NodeDnsResolver().resolveHost('no-such-host.invalid')).rejects.toThrow();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/outbound/crypto src/adapters/outbound/bus src/adapters/outbound/dns`   Expected: FAIL, 5 suites, `Cannot find module './<name>.adapter'` in each.

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/outbound/crypto/mail-hasher.adapter.ts`:

```ts
import { hmacSha256Hex, type KeyRing } from '@jeeta/crypto';
import type { MailHasher, RingHashes } from '../../../application/ports/mail-hasher.port';

/** HMACs under the MAIL_SECRET_KEYS ring (D40, D135): written with the current key, looked up under every key. */
export class RingMailHasher implements MailHasher {
  constructor(private readonly ring: KeyRing) {}

  private hashes(input: string): RingHashes {
    const current = hmacSha256Hex(this.ring.current.key, input);
    return { current, all: [current, ...this.ring.all.filter((k) => k.id !== this.ring.current.id).map((k) => hmacSha256Hex(k.key, input))] };
  }

  addressHashes(addressNorm: string): RingHashes {
    return this.hashes(`EMAIL:${addressNorm}`);
  }

  dedupKeyHashes(dedupKey: string): RingHashes {
    return this.hashes(`DEDUP:${dedupKey}`);
  }
}
```

`v2/services/mail/src/adapters/outbound/crypto/probe-marker-verifier.adapter.ts`:

```ts
import { checkMailProbe, type ProbeKey } from '@jeeta/contracts/probe-marker';
import { decodeBase64Key } from '@jeeta/crypto';
import type { ProbeMarkerVerifier } from '../../../application/ports/probe-marker-verifier.port';

/** Wraps checkMailProbe (contracts §4.6) with the ring stored in probe_marker_keys (D154); the ring is held in memory and
 *  reloaded after every set-probe-marker-keys and at start-up. No ring → every marker is UNKNOWN_KID. */
export class RingProbeMarkerVerifier implements ProbeMarkerVerifier {
  private keys: ProbeKey[] = [];

  constructor(private readonly load: () => Promise<Array<{ kid: string; keyBase64: string }>>) {}

  async reload(): Promise<number> {
    const ring = await this.load();
    this.keys = ring.map((k) => ({ kid: k.kid, key: decodeBase64Key(k.keyBase64, 32) }));
    return this.keys.length;
  }

  check(f: { header: string | null; from: string; to: string; receivedAt: Date; probeAddress: string | null; dkimOrDmarcPass: boolean }) {
    const v = checkMailProbe(this.keys, { header: f.header, parties: { from: f.from, to: f.to }, receivedAtMs: f.receivedAt.getTime(),
      probeAddress: f.probeAddress, dkimOrDmarcPass: f.dkimOrDmarcPass });
    if (v.ok) return { ok: true as const, marker: v.marker };
    const run = f.header === null ? null : /(?:^|;)\s*run=([0-9a-f-]{36})/.exec(f.header)?.[1] ?? null;
    const turnText = f.header === null ? null : /(?:^|;)\s*turn=(\d)/.exec(f.header)?.[1] ?? null;
    return { ok: false as const, reason: v.reason, runId: run, turn: turnText === null ? null : Number(turnText) };
  }
}
```

`v2/services/mail/src/adapters/outbound/bus/send-fence.adapter.ts`:

```ts
import { SEND_PERMIT_TIMEOUT_MS, SendsHaltedValueSchema, type SendPermitAnswer, type SendPermitPort, type SendsHaltedPort } from '@jeeta/contracts';
import type { CommandBus, MessageBus } from '@jeeta/bus';

/** v2.conversation.q.send-permit with the 2 s budget (contracts §4.3/§4.4): an error reply, no responder or a down bus is
 *  'timeout' — nothing is sent (L9). The query is never retried by the bus layer. */
export class BusSendPermit implements SendPermitPort {
  constructor(private readonly commands: CommandBus) {}

  async check(turnId: string, ctx: { correlationId: string; causationId: string | null }): Promise<SendPermitAnswer> {
    const r = await this.commands.send('v2.conversation.q.send-permit', { turnId }, {
      correlationId: ctx.correlationId, causationId: ctx.causationId, actor: { kind: 'service', id: 'mail' },
      idempotencyKey: null, timeoutMs: SEND_PERMIT_TIMEOUT_MS,
    });
    return r.ok ? r.value : { decision: 'timeout' };
  }
}

/** v2-control/sendsHalted by direct get at the fence (contracts §5.5, D100): absent, invalid or unreadable → 'unreadable'. */
export class KvSendsHalted implements SendsHaltedPort {
  constructor(private readonly bus: Pick<MessageBus, 'kvGet'>) {}

  async read(): Promise<'halted' | 'running' | 'unreadable'> {
    try {
      const entry = await this.bus.kvGet('v2-control', 'sendsHalted');
      if (entry === null) return 'unreadable';
      const parsed = SendsHaltedValueSchema.safeParse(JSON.parse(entry.value));
      if (!parsed.success) return 'unreadable';
      return parsed.data.halted ? 'halted' : 'running';
    } catch {
      return 'unreadable';
    }
  }
}
```

`v2/services/mail/src/adapters/outbound/bus/hop-marks.adapter.ts`:

```ts
import type { MessageBus } from '@jeeta/bus';
import type { HopMarks } from '../../../application/ports/hop-marks.port';

/** Hop marks on core NATS v2.sys.hop.mail (contracts §2.7): metadata only, fire-and-forget, may be lost. */
export class BusHopMarks implements HopMarks {
  constructor(private readonly bus: Pick<MessageBus, 'publishHop'>) {}

  mark(m: Parameters<HopMarks['mark']>[0]): void {
    try {
      this.bus.publishHop({ correlationId: m.correlationId, hop: m.hop, service: 'mail', at: m.at.toISOString(), turnId: m.turnId,
        probeRunId: m.probeRunId, probeTurn: m.probeTurn, sourceAt: m.sourceAt?.toISOString() ?? null });
    } catch {
      // a lost mark is a gap in the timeline, never a failure (contracts §2.7)
    }
  }
}
```

`v2/services/mail/src/adapters/outbound/dns/dns-resolver.adapter.ts`:

```ts
import { lookup, resolveMx } from 'node:dns/promises';
import type { DnsResolver } from '../../../application/ports/dns-resolver.port';

/** node:dns behind the DnsResolver port (the SSRF guard's input, lifted email-config.util.ts). */
export class NodeDnsResolver implements DnsResolver {
  async resolveHost(host: string): Promise<string[]> {
    const records = await lookup(host, { all: true });
    return records.map((r) => r.address);
  }

  async resolveMx(domain: string): Promise<string[]> {
    return (await resolveMx(domain)).map((r) => r.exchange);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/outbound/crypto src/adapters/outbound/bus src/adapters/outbound/dns`   Expected: PASS, 5 suites, 12 tests.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/outbound/crypto services/mail/src/adapters/outbound/bus services/mail/src/adapters/outbound/dns
git commit -m "feat(v2-mail): HMAC ring, probe-marker verifier, send fence over the bus, hop marks and DNS"
```

---

### Task 14: SMTP — the RFC 822 builder, the two-step transport, the K2 prober

Spec §7.2 steps 5–9 (text/plain, threading headers, the CR/LF/NUL second check, one reused session per mailbox up to 10 min idle, the typed phase table), §9.1 (`smtpReachable` = EHLO + STARTTLS + QUIT, never AUTH; `smtpAuth` = one AUTH on a fresh connection); contracts §6.2(e) `MailTransport`, `MailServerProber`, A10, A11. The builder restates v1 `email-oauth.sender.ts:95-296` (base64 lines ≤ 76, RFC 2047 words split on code points, folded `References`) without HTML, ics or Reply-To.

Behaviour of nodemailer 8.0.11 that this adapter relies on, observed with the scripted server of this task while writing the plan: a timeout after the body is sent arrives only as an `'error'` event (the `send` callback is never called), so every step races the callback with `'error'` and `'end'`; whether `DATA` was accepted is known from the body stream being read; after a `550`/`451` at `RCPT TO` nodemailer still reads the body stream to discard it, so a reply to `MAIL FROM` / `RCPT TO` is classified first (nothing was transmitted).

GreenMail offers no STARTTLS (found while writing this plan: implicit TLS on SMTPS 3465 / IMAPS 3993 only), so the contract tests use implicit TLS with `tlsRejectUnauthorized: false`. The STARTTLS path (`requireTLS: true` on a non-TLS port) is covered only by the option mapping and by the manual check in Task 23.

**Files:**
- Create: `v2/services/mail/src/adapters/outbound/smtp/rfc822.ts`, `smtp-transport.adapter.ts`, `smtp-prober.adapter.ts`
- Create: `v2/services/mail/test/support/scripted-smtp-server.ts`
- Test: `v2/services/mail/src/adapters/outbound/smtp/rfc822.spec.ts`, `v2/services/mail/test/contracts/smtp-transport.contract.spec.ts`

**Interfaces:**
- Consumes: `SMTPConnection` from `nodemailer/lib/smtp-connection` (nodemailer 8.0.11); `classifySmtpError` (Task 2); `hasHeaderInjection` (`@jeeta/kernel`); `startGreenMail(): Promise<GreenMail>`, `readMailbox(gm, { user, password })`, `headerOf(mail, name)` (plan 01c `@jeeta/test-kit`); the `openssl` CLI (test only, to mint a throw-away certificate).
- Produces: `buildRfc822(mail: OutgoingMail, date: Date): string | null`, `encodeWords(text)`, `rfc5322Date(d)`; `class SmtpConnectionTransport(clock: Clock) implements MailTransport` with `closeIdle(): Promise<number>`, `closeAll(): Promise<void>`; `tlsOptions(e)`, `connectionOptions(e, timeoutMs)`; `class SmtpServerProber(clock: Clock) implements MailServerProber`; `startScriptedSmtp(mode: ScriptMode): Promise<{ port; commands; bodies; stop() }>`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/adapters/outbound/smtp/rfc822.spec.ts`:

```ts
import { simpleParser } from 'mailparser';
import type { OutgoingMail } from '../../../application/ports/mail-transport.port';
import { buildRfc822, encodeWords, rfc5322Date } from './rfc822';

const mail = (over: Partial<OutgoingMail> = {}): OutgoingMail => ({
  envelopeFrom: 'sales@example.com', to: 'customer@example.net', fromName: 'Örnek Satış', subject: 'Re: Teklif — 20 adet',
  text: 'Merhaba,\nfiyat ektedir.\n', messageIdHeader: '<0190a000-0000-7000-8000-000000000001@example.com>', inReplyTo: '<in-1@example.net>',
  references: ['<root@example.net>', '<in-1@example.net>'], extraHeaders: { 'Auto-Submitted': 'auto-replied' }, ...over,
});

describe('buildRfc822 (spec §7.2 step 5: plain text, threading headers, deterministic Message-ID)', () => {
  it('builds a text/plain message that a parser reads back exactly', async () => {
    const raw = buildRfc822(mail(), new Date('2026-10-02T08:09:10.000Z'));
    expect(raw).not.toBeNull();
    const parsed = await simpleParser(raw ?? '');
    expect(parsed.subject).toBe('Re: Teklif — 20 adet');
    expect(parsed.from?.value[0]).toEqual({ address: 'sales@example.com', name: 'Örnek Satış' });
    expect(parsed.messageId).toBe('<0190a000-0000-7000-8000-000000000001@example.com>');
    expect(parsed.inReplyTo).toBe('<in-1@example.net>');
    expect(parsed.references).toEqual(['<root@example.net>', '<in-1@example.net>']);
    expect(parsed.headers.get('auto-submitted')).toBe('auto-replied');
    expect(parsed.text).toBe('Merhaba,\nfiyat ektedir.\n');
    expect(parsed.html).toBe(false);
    expect(raw).toContain('Date: Fri, 02 Oct 2026 08:09:10 +0000');
  });

  it.each<[string, Partial<OutgoingMail>]>([
    ['a CR/LF in the subject', { subject: 'Hi\r\nBcc: other@example.org' }],
    ['a LF in the recipient', { to: 'customer@example.net\nBcc: other@example.org' }],
    ['a NUL in the display name', { fromName: 'Sales\0' }],
    ['a CR in a reference', { references: ['<a@example.net>\r'] }],
    ['a LF in an extra header value', { extraHeaders: { 'X-Jeeta-Probe-Echo': 'run=1\nBcc: x' } }],
  ])('writes nothing when a header value carries %s', (_l, over) => {
    expect(buildRfc822(mail(over), new Date())).toBeNull();
  });

  it('folds a long References list and keeps every line within 998 octets', () => {
    const refs = Array.from({ length: 20 }, (_, i) => `<ref-${i}-${'x'.repeat(40)}@example.net>`);
    const raw = buildRfc822(mail({ references: refs }), new Date()) ?? '';
    expect(raw.split('\r\n').every((l) => Buffer.byteLength(l) <= 998)).toBe(true);
    expect(raw).toMatch(/References: <ref-0-x+@example\.net>\r\n /);
  });

  it('encodes a header as RFC 2047 words of at most 75 characters, split on code points; dates are RFC 5322 in UTC', () => {
    const words = encodeWords('Çağrı ' + 'ü'.repeat(60)).split(/\s+/).filter((w) => w.length > 0);
    expect(words.length).toBeGreaterThan(1);
    expect(words.every((w) => /^=\?UTF-8\?B\?[A-Za-z0-9+/=]+\?=$/.test(w) && w.length <= 75)).toBe(true);
    expect(rfc5322Date(new Date('2026-01-05T00:00:09.000Z'))).toBe('Mon, 05 Jan 2026 00:00:09 +0000');
  });
});
```

`v2/services/mail/test/support/scripted-smtp-server.ts`:

```ts
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import tls from 'node:tls';

/** How the scripted server answers (each is one row of the SMTP phase table, spec §7.2 step 8). */
export type ScriptMode = 'ok' | 'hang-after-data' | 'hang-before-data' | 'rcpt-unknown' | 'auth-fail' | 'reject-after-data' | 'tempfail-rcpt';

/** A throw-away self-signed certificate made at test time with the openssl CLI (nothing is committed). */
function selfSigned(): { key: string; cert: string } {
  const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-smtp-'));
  try {
    execFileSync('openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-days', '1',
      '-subj', '/CN=localhost', '-keyout', path.join(dir, 'k.pem'), '-out', path.join(dir, 'c.pem')], { stdio: 'pipe' });
    return { key: readFileSync(path.join(dir, 'k.pem'), 'utf8'), cert: readFileSync(path.join(dir, 'c.pem'), 'utf8') };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** An implicit-TLS SMTP server that follows a script: the cases GreenMail cannot produce (no answer after the body, a
 *  550 5.1.1 at RCPT TO, 535 at AUTH). `commands` records what the client sent, in order. */
export async function startScriptedSmtp(mode: ScriptMode): Promise<{ port: number; commands: string[]; bodies: string[]; stop(): Promise<void> }> {
  const commands: string[] = [];
  const bodies: string[] = [];
  const sockets = new Set<tls.TLSSocket>();
  const server = tls.createServer(selfSigned(), (s) => {
    sockets.add(s);
    s.on('close', () => sockets.delete(s));
    s.on('error', () => undefined);
    s.write('220 scripted ESMTP\r\n');
    let inData = false;
    let body = '';
    s.on('data', (buf: Buffer) => {
      for (const line of buf.toString('utf8').split('\r\n')) {
        if (inData) {
          if (line === '.') {
            inData = false;
            bodies.push(body);
            body = '';
            if (mode === 'hang-after-data') continue;
            s.write(mode === 'reject-after-data' ? '554 5.7.1 rejected after data\r\n' : '250 2.0.0 queued as T1\r\n');
          } else {
            body += `${line}\r\n`;
          }
          continue;
        }
        if (line === '') continue;
        const u = line.toUpperCase();
        commands.push(u.split(' ')[0] === 'AUTH' ? 'AUTH' : u.startsWith('MAIL FROM') ? 'MAIL FROM' : u.startsWith('RCPT TO') ? 'RCPT TO' : u.split(' ')[0] ?? u);
        if (u.startsWith('EHLO')) s.write('250-scripted\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n');
        else if (u.startsWith('AUTH')) s.write(mode === 'auth-fail' ? '535 5.7.8 authentication failed\r\n' : '235 2.7.0 ok\r\n');
        else if (u.startsWith('MAIL FROM')) s.write('250 2.1.0 ok\r\n');
        else if (u.startsWith('RCPT TO')) s.write(mode === 'rcpt-unknown' ? '550 5.1.1 user unknown\r\n' : mode === 'tempfail-rcpt' ? '451 4.3.0 try later\r\n' : '250 2.1.5 ok\r\n');
        else if (u === 'DATA') { if (mode === 'hang-before-data') continue; inData = true; s.write('354 go ahead\r\n'); }
        else if (u === 'RSET') s.write('250 2.0.0 reset\r\n');
        else if (u === 'QUIT') { s.write('221 2.0.0 bye\r\n'); s.end(); }
        else s.write('250 ok\r\n');
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    port: (server.address() as AddressInfo).port, commands, bodies,
    stop: () => new Promise<void>((resolve) => { for (const s of sockets) s.destroy(); server.close(() => resolve()); }),
  };
}
```

`v2/services/mail/test/contracts/smtp-transport.contract.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { headerOf, readMailbox, startGreenMail, type GreenMail } from '@jeeta/test-kit';
import type { OutgoingMail, SmtpEndpoint } from '../../src/application/ports/mail-transport.port';
import { SmtpServerProber } from '../../src/adapters/outbound/smtp/smtp-prober.adapter';
import { SmtpConnectionTransport } from '../../src/adapters/outbound/smtp/smtp-transport.adapter';
import { startScriptedSmtp, type ScriptMode } from '../support/scripted-smtp-server';

// Contract lane (contracts §11 a): GreenMail for the real protocol, the scripted TLS server for the replies GreenMail never
// gives. GreenMail speaks implicit TLS only on SMTPS/IMAPS (plan 06 experiment E3), so every endpoint here is `secure`.
const BOX = 'contract-sales@example.com';
const mail = (over: Partial<OutgoingMail> = {}): OutgoingMail => ({
  envelopeFrom: BOX, to: 'contract-customer@example.net', fromName: 'Contract Sales', subject: 'Re: Quote', text: 'Price list below.\n',
  messageIdHeader: `<${Date.now()}-${Math.random().toString(16).slice(2)}@example.com>`, inReplyTo: '<in-1@example.net>',
  references: ['<in-1@example.net>'], extraHeaders: { 'Auto-Submitted': 'auto-replied' }, ...over,
});
const signal = () => new AbortController().signal;

describe('SmtpConnectionTransport against GreenMail (SMTPS)', () => {
  let gm: GreenMail;
  const clock = new FakeClock();
  beforeAll(async () => { gm = await startGreenMail(); }, 120_000);
  afterAll(async () => { await gm.stop(); });
  const endpoint = (): SmtpEndpoint => ({ host: gm.host, port: gm.smtpsPort, secure: true, user: BOX, password: 'contract-password',
    tlsRejectUnauthorized: false, extraCaPem: null });

  it('logs in once, sends, reuses the session for the next send, and the mail arrives with our headers', async () => {
    const t = new SmtpConnectionTransport(clock);
    const first = await t.prepare('mbox-1', endpoint(), { signal: signal() });
    expect(first).toMatchObject({ ok: true, loggedIn: true, session: { reused: false } });
    if (!first.ok) return;
    const m = mail();
    expect(await t.dispatch(first.session, m, { signal: signal() })).toMatchObject({ kind: 'sent', phase: 'data-end', smtpCode: 250 });
    await t.release(first.session, { keep: true });
    expect(t.sessionOpen('mbox-1')).toBe(true);
    const second = await t.prepare('mbox-1', endpoint(), { signal: signal() });
    expect(second).toMatchObject({ ok: true, loggedIn: false, session: { reused: true } });
    if (second.ok) await t.release(second.session, { keep: true });
    const got = (await readMailbox(gm, { user: 'contract-customer@example.net', password: 'x' })).find((x) => x.messageId === m.messageIdHeader.replace(/^<|>$/g, ''));   // FetchedMail.messageId has no brackets (D35)
    expect(got).toBeDefined();
    if (!got) return;
    expect(headerOf(got, 'in-reply-to')).toBe('<in-1@example.net>');
    expect(headerOf(got, 'auto-submitted')).toBe('auto-replied');
    expect(got.text.trim()).toBe('Price list below.');
    await t.closeAll();
    expect(t.sessionOpen('mbox-1')).toBe(false);
  });

  it('refuses a header with CR/LF before writing anything (rejected, HEADER_INJECTION)', async () => {
    const t = new SmtpConnectionTransport(clock);
    const p = await t.prepare('mbox-2', endpoint(), { signal: signal() });
    if (!p.ok) throw new Error('prepare failed');
    const m = mail({ subject: 'Hi\r\nBcc: contract-other@example.org' });
    expect(await t.dispatch(p.session, m, { signal: signal() })).toMatchObject({ kind: 'rejected', permanent: true, response: 'HEADER_INJECTION' });
    await t.closeAll();
    expect(await readMailbox(gm, { user: 'contract-other@example.org', password: 'x' })).toEqual([]);
  });

  it('the prober checks reachability without AUTH, and AUTH on its own connection', async () => {
    const prober = new SmtpServerProber(clock);
    const { host, port, secure, tlsRejectUnauthorized, extraCaPem } = endpoint();
    const noAuth = { host, port, secure, tlsRejectUnauthorized, extraCaPem };
    expect(await prober.smtpReachable(noAuth, 5000)).toMatchObject({ state: 'up' });
    expect(await prober.smtpAuth(endpoint(), 5000)).toMatchObject({ state: 'up' });
  });
});

describe('SmtpConnectionTransport against the scripted server (the phase table of spec §7.2 step 8)', () => {
  const clock = new FakeClock();
  const run = async (mode: ScriptMode, abortAfterMs: number | null = null) => {
    const srv = await startScriptedSmtp(mode);
    const t = new SmtpConnectionTransport(clock);
    const ep: SmtpEndpoint = { host: '127.0.0.1', port: srv.port, secure: true, user: 'u', password: 'p', tlsRejectUnauthorized: false, extraCaPem: null };
    try {
      const p = await t.prepare('mbox', ep, { signal: signal() });
      if (!p.ok) return { prepare: p.result, commands: srv.commands, bodies: srv.bodies };
      const ac = new AbortController();
      const timer = abortAfterMs === null ? null : setTimeout(() => ac.abort(), abortAfterMs);
      const r = await t.dispatch(p.session, mail(), { signal: ac.signal });
      if (timer) clearTimeout(timer);
      return { dispatch: r, commands: srv.commands, bodies: srv.bodies };
    } finally {
      await t.closeAll();
      await srv.stop();
    }
  };

  it('no answer after the body → outcome-unknown (the mail may have gone out; never retried)', async () => {
    const r = await run('hang-after-data', 1500);
    expect(r.dispatch).toMatchObject({ kind: 'outcome-unknown', phase: 'data-end' });
    expect(r.bodies).toHaveLength(1);
  });

  it('no answer to DATA → not-sent (nothing was transmitted)', async () => {
    const r = await run('hang-before-data', 1500);
    expect(r.dispatch).toMatchObject({ kind: 'not-sent' });
    expect(r.bodies).toHaveLength(0);
  });

  it('550 5.1.1 at RCPT TO → rejected, permanent, recipientUnknown', async () => {
    expect((await run('rcpt-unknown')).dispatch).toMatchObject({ kind: 'rejected', phase: 'rcpt-to', permanent: true, recipientUnknown: true, smtpCode: 550, enhanced: '5.1.1' });
  });

  it('451 at RCPT TO → rejected, not permanent', async () => {
    expect((await run('tempfail-rcpt')).dispatch).toMatchObject({ kind: 'rejected', permanent: false, smtpCode: 451 });
  });

  it('554 after the body → rejected at data-end', async () => {
    expect((await run('reject-after-data')).dispatch).toMatchObject({ kind: 'rejected', phase: 'data-end', permanent: true, smtpCode: 554 });
  });

  it('535 at AUTH → systemic at prepare (the send lane halts; no MAIL FROM is ever sent)', async () => {
    const r = await run('auth-fail');
    expect(r.prepare).toMatchObject({ kind: 'systemic', phase: 'auth', smtpCode: 535 });
    expect(r.commands).not.toContain('MAIL FROM');
  });

  it('a refused connection → not-sent at connect', async () => {
    const t = new SmtpConnectionTransport(clock);
    const p = await t.prepare('mbox', { host: '127.0.0.1', port: 1, secure: true, user: 'u', password: 'p', tlsRejectUnauthorized: false, extraCaPem: null }, { signal: signal() });
    expect(p).toMatchObject({ ok: false, result: { kind: 'not-sent', phase: 'connect' } });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/outbound/smtp`   Expected: FAIL with `Cannot find module './rfc822' from 'src/adapters/outbound/smtp/rfc822.spec.ts'`.

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/smtp-transport.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/adapters/outbound/smtp/smtp-prober.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/outbound/smtp/rfc822.ts`:

```ts
import { hasHeaderInjection } from '@jeeta/kernel';
import type { OutgoingMail } from '../../../application/ports/mail-transport.port';

/**
 * The text/plain RFC 5322 message for one OutgoingMail. Lifted from v1
 * `backend/src/modules/marketing/channels/email-oauth.sender.ts:95-296` (base64 lines ≤ 76, RFC 2047 encoded-words chunked
 * on code points, `foldList` for References, `fromHeader` always encoded): HTML, ics and Reply-To removed (spec §7.2 step 5:
 * "Yanıt düz metindir"), `Date`, `Message-ID` and the extra headers added. It lives in the adapter, not in domain/, because
 * base64 needs Buffer, which domain code may not use (contracts §3.9). Every header value is checked for CR/LF/NUL here —
 * the second check of spec §7.2 step 1; a hit returns null and the transport answers `rejected` / HEADER_INJECTION.
 */
const BASE64_LINE_RE = /.{1,76}/g;
const SUBJECT_CHUNK_BYTES = 45;
const FOLD_AT = 78;

function base64Lines(value: string): string {
  return (Buffer.from(value, 'utf8').toString('base64').match(BASE64_LINE_RE) ?? []).join('\r\n');
}

export function encodeWords(text: string): string {
  const chunks: string[] = [];
  let chunk = '';
  let bytes = 0;
  for (const ch of text) {
    const size = Buffer.byteLength(ch, 'utf8');
    if (chunk && bytes + size > SUBJECT_CHUNK_BYTES) {
      chunks.push(chunk);
      chunk = '';
      bytes = 0;
    }
    chunk += ch;
    bytes += size;
  }
  if (chunk || !chunks.length) chunks.push(chunk);
  return chunks.map((c) => `=?UTF-8?B?${Buffer.from(c, 'utf8').toString('base64')}?=`).join('\r\n ');
}

function foldList(name: string, values: readonly string[]): string {
  const lines: string[] = [];
  let line = `${name}:`;
  for (const v of values) {
    if (line !== `${name}:` && line.length + 1 + v.length > FOLD_AT) {
      lines.push(line);
      line = '';
    }
    line += ` ${v}`;
  }
  lines.push(line);
  return lines.join('\r\n');
}

const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
/** RFC 5322 §3.3 date-time in UTC: "Fri, 02 Oct 2026 10:00:00 +0000". */
export function rfc5322Date(d: Date): string {
  const p = (n: number): string => String(n).padStart(2, '0');
  return `${DAYS[d.getUTCDay()] ?? 'Mon'}, ${p(d.getUTCDate())} ${MONTHS[d.getUTCMonth()] ?? 'Jan'} ${d.getUTCFullYear()} ` +
    `${p(d.getUTCHours())}:${p(d.getUTCMinutes())}:${p(d.getUTCSeconds())} +0000`;
}

/** null = a header value carries CR, LF or NUL (nothing is written). */
export function buildRfc822(mail: OutgoingMail, date: Date): string | null {
  const values = [mail.envelopeFrom, mail.to, mail.fromName, mail.subject, mail.messageIdHeader, mail.inReplyTo ?? '', ...mail.references,
    ...Object.keys(mail.extraHeaders), ...Object.values(mail.extraHeaders)];
  if (values.some((v) => hasHeaderInjection(v))) return null;
  const name = mail.fromName.trim();
  const headers = [
    `From: ${name ? `${encodeWords(name)} <${mail.envelopeFrom}>` : mail.envelopeFrom}`,
    `To: ${mail.to}`,
    `Subject: ${encodeWords(mail.subject)}`,
    `Date: ${rfc5322Date(date)}`,
    `Message-ID: ${mail.messageIdHeader}`,
    ...(mail.inReplyTo ? [`In-Reply-To: ${mail.inReplyTo}`] : []),
    ...(mail.references.length ? [foldList('References', mail.references)] : []),
    ...Object.entries(mail.extraHeaders).map(([k, v]) => `${k}: ${v}`),
    'MIME-Version: 1.0',
    'Content-Type: text/plain; charset="UTF-8"',
    'Content-Transfer-Encoding: base64',
  ];
  return [...headers, '', base64Lines(mail.text), ''].join('\r\n');
}
```

`v2/services/mail/src/adapters/outbound/smtp/smtp-transport.adapter.ts`:

```ts
import { Readable } from 'node:stream';
import SMTPConnection from 'nodemailer/lib/smtp-connection';
import type { Clock } from '@jeeta/kernel';
import type { SmtpPhase } from '@jeeta/contracts';
import { classifySmtpError } from '../../../domain/outbound/smtp-error';
import { MAIL_LIMITS } from '../../../domain/mail-limits';
import type {
  MailTransport, OutgoingMail, PrepareResult, SmtpEndpoint, SmtpSession, TransportResult,
} from '../../../application/ports/mail-transport.port';
import { buildRfc822 } from './rfc822';

interface Slot { conn: SMTPConnection; session: SmtpSession; lastUsedMono: number; busy: boolean; broken: boolean }

const PHASE_OF: Readonly<Record<string, SmtpPhase>> = { CONN: 'connect', EHLO: 'ehlo', HELO: 'ehlo', LHLO: 'ehlo', 'MAIL FROM': 'mail-from',
  'RCPT TO': 'rcpt-to', DATA: 'data', RSET: 'mail-from', API: 'connect' };

export function tlsOptions(e: Pick<SmtpEndpoint, 'host' | 'tlsRejectUnauthorized' | 'extraCaPem'>) {
  return { rejectUnauthorized: e.tlsRejectUnauthorized, servername: e.host, ...(e.extraCaPem ? { ca: [e.extraCaPem] } : {}) };
}

export function connectionOptions(e: Omit<SmtpEndpoint, 'user' | 'password'>, timeoutMs: number): SMTPConnection.Options {
  return {
    host: e.host, port: e.port, secure: e.secure, requireTLS: !e.secure, tls: tlsOptions(e), name: 'jeeta-v2-mail',
    connectionTimeout: timeoutMs, greetingTimeout: timeoutMs, socketTimeout: timeoutMs, dnsTimeout: timeoutMs, logger: false,
  };
}

/** connect() reports some failures (STARTTLS refused, socket closed) only through the 'error' event, never the callback
 *  (proven against nodemailer 8.0.11, plan 06 experiment E1): every step races the callback with that event. */
function step<T>(conn: SMTPConnection, run: (done: (err: SMTPConnection.SMTPError | null | undefined, value?: T) => void) => void): Promise<{ ok: true; value: T | undefined } | { ok: false; err: SMTPConnection.SMTPError }> {
  return new Promise((resolve) => {
    let settled = false;
    const onError = (e: SMTPConnection.SMTPError): void => finish(e);
    const onEnd = (): void => finish({ name: 'Error', message: 'connection closed', code: 'ECONNECTION', command: 'CONN' });
    const finish = (e: SMTPConnection.SMTPError | null | undefined, value?: T): void => {
      if (settled) return;
      settled = true;
      conn.off('error', onError);
      conn.off('end', onEnd);
      resolve(e ? { ok: false, err: e } : { ok: true, value });
    };
    conn.once('error', onError);
    conn.once('end', onEnd);
    run(finish);
  });
}

/**
 * The two-step SMTP transport (spec §7.2 step 6; contracts §6.2(e) MailTransport) over nodemailer's SMTPConnection: one
 * reusable authenticated session per mailbox (kept up to smtpIdleCloseMs idle), RSET as the liveness check of a reused
 * session (SMTPConnection has no NOOP), and dispatch() as one send() — MAIL FROM, RCPT TO, DATA — with the outcome typed by
 * the phase reached. Whether DATA was accepted is known from the message stream being read (nodemailer pipes the body
 * only after 354): an error after that is outcome-unknown, never a retry (spec §7.2 step 8).
 */
export class SmtpConnectionTransport implements MailTransport {
  private readonly slots = new Map<string, Slot>();

  constructor(private readonly clock: Clock) {}

  sessionOpen(mailboxId: string): boolean {
    const s = this.slots.get(mailboxId);
    return s !== undefined && !s.broken;
  }

  async prepare(mailboxId: string, endpoint: SmtpEndpoint, opts: { signal: AbortSignal }): Promise<PrepareResult> {
    const existing = this.slots.get(mailboxId);
    if (existing && !existing.broken && !existing.busy && this.clock.monotonicMs() - existing.lastUsedMono < MAIL_LIMITS.smtpIdleCloseMs) {
      const alive = await step<void>(existing.conn, (done) => existing.conn.reset((e) => done(e)));
      if (alive.ok) {
        existing.busy = true;
        return { ok: true, session: { ...existing.session, reused: true }, loggedIn: false };
      }
      await this.close(mailboxId);
    } else if (existing) {
      await this.close(mailboxId);
    }
    const conn = new SMTPConnection(connectionOptions(endpoint, MAIL_LIMITS.attemptDeadlineMs));
    conn.on('error', () => undefined);   // never an unhandled 'error' event; each step reads it through step()
    const abort = (): void => conn.close();
    opts.signal.addEventListener('abort', abort, { once: true });
    try {
      const connected = await step<void>(conn, (done) => conn.connect((e) => done(e)));
      if (!connected.ok) return { ok: false, result: this.failure(connected.err, opts.signal.aborted) };
      const login = await step<void>(conn, (done) => conn.login({ user: endpoint.user, pass: endpoint.password }, (e) => done(e)));
      if (!login.ok) { conn.close(); return { ok: false, result: this.failure(login.err, opts.signal.aborted, 'auth') }; }
      const session: SmtpSession = { mailboxId, reused: false, openedAtMs: this.clock.monotonicMs() };
      this.slots.set(mailboxId, { conn, session, lastUsedMono: this.clock.monotonicMs(), busy: true, broken: false });
      return { ok: true, session, loggedIn: true };
    } finally {
      opts.signal.removeEventListener('abort', abort);
    }
  }

  private failure(e: SMTPConnection.SMTPError, aborted: boolean, phase?: SmtpPhase): Extract<TransportResult, { kind: 'not-sent' | 'systemic' }> {
    const c = classifySmtpError(e);
    const at: SmtpPhase = phase ?? PHASE_OF[e.command ?? 'CONN'] ?? 'connect';
    if (c.kind === 'systemic') return { kind: 'systemic', phase: at, smtpCode: c.code ?? null, enhanced: c.enhanced ?? null, response: e.response ?? null };
    return { kind: 'not-sent', phase: at, error: aborted ? 'DEADLINE' : e.code ?? 'NOT_SENT', retryAfterMs: null };
  }

  async dispatch(session: SmtpSession, mail: OutgoingMail, opts: { signal: AbortSignal }): Promise<TransportResult> {
    const slot = this.slots.get(session.mailboxId);
    if (!slot || slot.broken) return { kind: 'not-sent', phase: 'connect', error: 'NO_SESSION', retryAfterMs: null };
    const raw = buildRfc822(mail, this.clock.wallNow());
    if (raw === null) return { kind: 'rejected', phase: 'mail-from', permanent: true, recipientUnknown: false, smtpCode: null, enhanced: null, response: 'HEADER_INJECTION', retryAfterMs: null };
    let dataStarted = false;
    let pushed = false;
    const body = new Readable({ read() { dataStarted = true; if (!pushed) { pushed = true; this.push(Buffer.from(raw, 'utf8')); this.push(null); } } });
    const abort = (): void => slot.conn.close();
    opts.signal.addEventListener('abort', abort, { once: true });
    try {
      const sent = await step<SMTPConnection.SentMessageInfo>(slot.conn, (done) =>
        slot.conn.send({ from: mail.envelopeFrom, to: [mail.to] }, body, (e, info) => done(e, info)));
      slot.lastUsedMono = this.clock.monotonicMs();
      if (sent.ok) {
        const code = /^(\d{3})/.exec(sent.value?.response ?? '')?.[1];
        return { kind: 'sent', phase: 'data-end', smtpCode: code ? Number(code) : null, response: (sent.value?.response ?? '').slice(0, 300) || null };
      }
      return this.sendFailure(sent.err, dataStarted, opts.signal.aborted);
    } finally {
      opts.signal.removeEventListener('abort', abort);
    }
  }

  private sendFailure(e: SMTPConnection.SMTPError, dataStarted: boolean, aborted: boolean): TransportResult {
    const command = e.command ?? 'CONN';
    const replied = typeof e.responseCode === 'number';
    // A reply to MAIL FROM / RCPT TO came before DATA: nothing was transmitted, even though nodemailer then reads the
    // body stream to discard it (seen against the scripted server: dataStarted is true after a 550 at RCPT TO).
    const envelopeReply = replied && (command === 'MAIL FROM' || command === 'RCPT TO');
    if (dataStarted && !envelopeReply && !(command === 'DATA' && replied)) {
      // the body went out (354 was answered) and no final reply came: never retried (spec §7.2 step 8)
      return { kind: 'outcome-unknown', phase: 'data-end', error: aborted ? 'DEADLINE' : e.code ?? 'NO_REPLY' };
    }
    const c = classifySmtpError(e);
    const phase: SmtpPhase = envelopeReply ? PHASE_OF[command] ?? 'mail-from' : dataStarted ? 'data-end' : PHASE_OF[command] ?? 'connect';
    if (c.kind === 'systemic') return { kind: 'systemic', phase, smtpCode: c.code ?? null, enhanced: c.enhanced ?? null, response: e.response ?? null };
    if (!replied) return { kind: 'not-sent', phase, error: aborted ? 'DEADLINE' : e.code ?? 'NOT_SENT', retryAfterMs: null };
    return { kind: 'rejected', phase, permanent: c.kind !== 'transient', recipientUnknown: c.kind === 'permanent-recipient',
      smtpCode: c.code ?? null, enhanced: c.enhanced ?? null, response: (e.response ?? '').slice(0, 300) || null, retryAfterMs: null };
  }

  async release(session: SmtpSession, opts: { keep: boolean }): Promise<void> {
    const slot = this.slots.get(session.mailboxId);
    if (!slot) return;
    slot.busy = false;
    if (!opts.keep) await this.close(session.mailboxId);
  }

  async close(mailboxId: string): Promise<void> {
    const slot = this.slots.get(mailboxId);
    if (!slot) return;
    this.slots.delete(mailboxId);
    slot.broken = true;
    try { slot.conn.quit(); } catch { /* already closed */ }
    slot.conn.close();
    await Promise.resolve();
  }

  /** Shutdown and the 10-minute idle close (ticker `mail.smtp-idle`). */
  async closeIdle(): Promise<number> {
    let n = 0;
    for (const [id, slot] of this.slots) {
      if (!slot.busy && this.clock.monotonicMs() - slot.lastUsedMono >= MAIL_LIMITS.smtpIdleCloseMs) { await this.close(id); n++; }
    }
    return n;
  }

  async closeAll(): Promise<void> {
    for (const id of [...this.slots.keys()]) await this.close(id);
  }
}
```

`v2/services/mail/src/adapters/outbound/smtp/smtp-prober.adapter.ts`:

```ts
import SMTPConnection from 'nodemailer/lib/smtp-connection';
import type { Clock } from '@jeeta/kernel';
import { classifySmtpError } from '../../../domain/outbound/smtp-error';
import type { MailServerProber, ServerCheck } from '../../../application/ports/mail-server-prober.port';
import type { SmtpEndpoint } from '../../../application/ports/mail-transport.port';
import { connectionOptions } from './smtp-transport.adapter';

function run(conn: SMTPConnection, fn: (done: (e?: SMTPConnection.SMTPError | null) => void) => void): Promise<SMTPConnection.SMTPError | null> {
  return new Promise((resolve) => {
    let settled = false;
    const finish = (e?: SMTPConnection.SMTPError | null): void => { if (!settled) { settled = true; resolve(e ?? null); } };
    conn.once('error', (e) => finish(e));
    fn(finish);
  });
}

function failed(e: SMTPConnection.SMTPError, latencyMs: number): ServerCheck {
  const c = classifySmtpError(e);
  const tls = e.code === 'ETLS';
  const code = c.kind === 'systemic' ? 'AUTH_FAILED' : tls ? 'TLS_FAILED' : e.code === 'ETIMEDOUT' ? 'TIMEOUT' : 'CONNECT_FAILED';
  return { state: 'down', latencyMs, code, detail: [c.code, c.enhanced].filter(Boolean).join(' ') || (e.code ?? null) };
}

/** K2 SMTP checks (spec §9.1): reachability = connect (TLS) + EHLO (+ STARTTLS) + QUIT and NEVER AUTH; auth = one AUTH. */
export class SmtpServerProber implements MailServerProber {
  constructor(private readonly clock: Clock) {}

  async smtpReachable(endpoint: Omit<SmtpEndpoint, 'user' | 'password'>, timeoutMs: number): Promise<ServerCheck> {
    const started = this.clock.monotonicMs();
    const conn = new SMTPConnection(connectionOptions(endpoint, timeoutMs));
    conn.on('error', () => undefined);
    const e = await run(conn, (done) => conn.connect((x) => done(x)));
    const latencyMs = Math.round(this.clock.monotonicMs() - started);
    try { conn.quit(); } catch { /* closed */ }
    conn.close();
    return e ? failed(e, latencyMs) : { state: 'up', latencyMs, code: null, detail: null };
  }

  async smtpAuth(endpoint: SmtpEndpoint, timeoutMs: number): Promise<ServerCheck> {
    const started = this.clock.monotonicMs();
    const conn = new SMTPConnection(connectionOptions(endpoint, timeoutMs));
    conn.on('error', () => undefined);
    try {
      const c = await run(conn, (done) => conn.connect((x) => done(x)));
      if (c) return failed(c, Math.round(this.clock.monotonicMs() - started));
      const a = await run(conn, (done) => conn.login({ user: endpoint.user, pass: endpoint.password }, (x) => done(x)));
      const latencyMs = Math.round(this.clock.monotonicMs() - started);
      if (a) return failed({ ...a, code: a.code === 'EAUTH' ? 'EAUTH' : a.code }, latencyMs);
      return { state: 'up', latencyMs, code: null, detail: null };
    } finally {
      try { conn.quit(); } catch { /* closed */ }
      conn.close();
    }
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/outbound/smtp`   Expected: PASS, 1 suite, 8 tests (the header-injection cases among them).

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/smtp-transport.contract.spec.ts`   Expected: PASS, 10 tests — among them Review Focus 1's "no answer after the body → outcome-unknown (the mail may have gone out; never retried)" and "550 5.1.1 at RCPT TO → rejected, permanent, recipientUnknown".

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/outbound/smtp services/mail/test
git commit -m "feat(v2-mail): two-step SMTP transport with typed phase outcomes and the K2 prober"
```

---

### Task 15: IMAP — the imapflow adapter

Spec §7.2 ("IMAP salt okunur açılır", EXAMINE, `BODY.PEEK`, IDLE, NOOP, a session is never reconnected by the library), §13.2 rule 12 (the only `new ImapFlow(`); contracts §6.2(e) `MailboxReader` / `ImapSession`; v1 M-15 (`\Seen` never changes), M-20 (bounded body fetch), M-31.

**Files:**
- Create: `v2/services/mail/src/adapters/outbound/imap/imap-session.adapter.ts`
- Test: `v2/services/mail/test/contracts/imap-session.contract.spec.ts`

**Interfaces:**
- Consumes: `ImapFlow`, `type ImapFlowOptions` (imapflow 2.0.0); `imapConnectOptions`, `isImplicitTlsImapPort`, `classifyImapError` (Task 5); `tlsOptions` (Task 14); `startGreenMail`, `deliver(gm, { from, to, subject, text, messageId? })` (plan 01c `@jeeta/test-kit`).
- Produces: `class ImapFlowMailboxReader implements MailboxReader` (`open(endpoint, { connectTimeoutMs; greetingTimeoutMs; socketTimeoutMs; events }): Promise<Result<ImapSession, ImapError>>`).

- [ ] **Step 1: Write the failing test**

`v2/services/mail/test/contracts/imap-session.contract.spec.ts`:

```ts
import { ImapFlow } from 'imapflow';
import type { ImapWatcherState } from '@jeeta/contracts';
import { deliver, startGreenMail, type GreenMail } from '@jeeta/test-kit';
import type { ImapEndpoint, ImapSession, ImapSessionEvents } from '../../src/application/ports/mailbox-reader.port';
import { ImapFlowMailboxReader } from '../../src/adapters/outbound/imap/imap-session.adapter';

// Contract lane: the imapflow adapter against GreenMail IMAPS (plan 06 experiment E2: IDLE, EXAMINE read-only and
// BODY.PEEK without \Seen are supported). A second, plain imapflow client reads the flags; test code is outside the
// single-import-site rule of src/ (fitness rule 12 scans src only).
const USER = `imap-contract-${Date.now()}@example.com`;

function recorder(): ImapSessionEvents & { states: ImapWatcherState[]; exists: number[]; closed: string[] } {
  const r = { states: [] as ImapWatcherState[], exists: [] as number[], closed: [] as string[],
    onStateChange: (s: ImapWatcherState) => { r.states.push(s); }, onExists: (n: number) => { r.exists.push(n); },
    onServerActivity: () => undefined, onClose: (why: string) => { r.closed.push(why); } };
  return r;
}

describe('ImapFlowMailboxReader against GreenMail (IMAPS)', () => {
  let gm: GreenMail;
  const endpoint = (): ImapEndpoint => ({ host: gm.host, port: gm.imapsPort, secure: true, user: USER, password: 'x', tlsRejectUnauthorized: false, extraCaPem: null });
  const open = async (events = recorder()): Promise<ImapSession> => {
    const r = await new ImapFlowMailboxReader().open(endpoint(), { connectTimeoutMs: 5000, greetingTimeoutMs: 5000, socketTimeoutMs: 30_000, events });
    if (!r.ok) throw new Error(`open failed: ${r.error.kind} ${r.error.message}`);
    return r.value;
  };
  beforeAll(async () => {
    gm = await startGreenMail();
    await deliver(gm, { from: 'customer@example.net', to: USER, subject: 'First', text: 'one', messageId: '<imap-1@example.net>' });
    await deliver(gm, { from: 'customer@example.net', to: USER, subject: 'Second', text: 'two '.repeat(500), messageId: '<imap-2@example.net>' });
  }, 120_000);
  afterAll(async () => { await gm.stop(); });

  it('examines read-only, searches, fetches head and body by PEEK, and leaves the messages unseen', async () => {
    const events = recorder();
    const s = await open(events);
    const box = await s.examine('INBOX');
    expect(box).toMatchObject({ ok: true, value: { exists: 2 } });
    if (!box.ok) return;
    const uids = await s.searchUids({ fromUid: 1 });
    expect(uids.ok && uids.value.length).toBe(2);
    const first = uids.ok ? uids.value[0] ?? 0 : 0;
    const head = await s.fetchHead(first);
    expect(head.ok && head.value && new TextDecoder().decode(head.value.headerSource)).toContain('imap-1@example.net');
    const body = await s.fetchSource(first, 1_000_000);
    expect(body.ok && body.value && new TextDecoder().decode(body.value.source)).toContain('one');
    const since = await s.searchUids({ sinceDate: new Date(Date.now() - 86_400_000) });
    expect(since.ok && since.value.length).toBe(2);
    expect(events.states).toEqual(expect.arrayContaining(['connecting', 'authenticated', 'selected']));
    await s.close();
    const probe = new ImapFlow({ host: gm.host, port: gm.imapsPort, secure: true, tls: { rejectUnauthorized: false }, auth: { user: USER, pass: 'x' }, logger: false });
    probe.on('error', () => undefined);
    await probe.connect();
    await probe.mailboxOpen('INBOX', { readOnly: true });
    const flags: string[][] = [];
    for await (const m of probe.fetch('1:*', { flags: true })) flags.push([...(m.flags ?? [])]);
    await probe.logout();
    expect(flags.every((f) => !f.includes('\\Seen'))).toBe(true);
  });

  it('reports a truncated body when the message is bigger than maxBytes, and null for a uid that does not exist', async () => {
    const s = await open();
    await s.examine('INBOX');
    const uids = await s.searchUids({ fromUid: 1 });
    const second = uids.ok ? uids.value[1] ?? 0 : 0;
    const part = await s.fetchSource(second, 200);
    expect(part.ok && part.value).toMatchObject({ truncated: true });
    expect(part.ok && part.value?.source.length).toBeLessThanOrEqual(200);
    expect(await s.fetchHead(999_999)).toEqual({ ok: true, value: null });
    await s.close();
  });

  it('IDLE ends with "exists" when a new message arrives, and with "aborted" when the signal fires; NOOP answers', async () => {
    const events = recorder();
    const s = await open(events);
    await s.examine('INBOX');
    const ac = new AbortController();
    const idle = s.idle(ac.signal);
    await new Promise((r) => setTimeout(r, 300));
    await deliver(gm, { from: 'customer@example.net', to: USER, subject: 'Third', text: 'three', messageId: '<imap-3@example.net>' });
    expect(await idle).toEqual({ ok: true, value: 'exists' });
    expect(events.exists.at(-1)).toBe(3);
    const ac2 = new AbortController();
    const idle2 = s.idle(ac2.signal);
    setTimeout(() => ac2.abort(), 200);
    expect(await idle2).toEqual({ ok: true, value: 'aborted' });
    expect(await s.noop(5000)).toEqual({ ok: true, value: undefined });
    await s.close();
  });

  it('a refused connection is a connect error reached while connecting (the network ladder)', async () => {
    const r = await new ImapFlowMailboxReader().open({ ...endpoint(), port: 1 }, { connectTimeoutMs: 2000, greetingTimeoutMs: 2000, socketTimeoutMs: 2000, events: recorder() });
    expect(r).toMatchObject({ ok: false, error: { reached: 'connecting' } });
    expect(r.ok ? null : r.error.kind).not.toBe('auth');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/imap-session.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/adapters/outbound/imap/imap-session.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/outbound/imap/imap-session.adapter.ts`:

```ts
import { ImapFlow, type ImapFlowOptions } from 'imapflow';
import { err, ok, type Result } from '@jeeta/kernel';
import type { ImapWatcherState } from '@jeeta/contracts';
import { classifyImapError, imapConnectOptions, isImplicitTlsImapPort } from '../../../domain/mailbox/imap-target';
import type {
  FetchedHead, ImapEndpoint, ImapError, ImapSession, ImapSessionEvents, MailboxReader,
} from '../../../application/ports/mailbox-reader.port';
import { tlsOptions } from '../smtp/smtp-transport.adapter';

function toError(e: unknown, reached: ImapWatcherState): ImapError {
  const c = classifyImapError(e);
  const code = typeof e === 'object' && e !== null && 'code' in e && typeof (e as { code?: unknown }).code === 'string' ? (e as { code: string }).code : null;
  const text = c.error;
  const kind: ImapError['kind'] = c.authFailure ? 'auth'
    : code === 'ETIMEDOUT' || code === 'CONNECT_TIMEOUT' || /timeout|timed out/i.test(text) ? 'timeout'
      : /tls|certificate|ssl/i.test(text) ? 'tls'
        : code === 'NoConnection' || /closed/i.test(text) ? 'closed'
          : reached === 'connecting' || reached === 'disconnected' ? 'connect' : 'protocol';
  return { kind, reached, message: text, code };
}

/**
 * The imapflow adapter (contracts §6.2(e) MailboxReader / ImapSession). The ONLY `new ImapFlow(` in v2 (fitness rule 12:
 * reached only from the watcher supervisor and the BUSINESS branches of connect/update/verify). Options are explicit —
 * read-only EXAMINE, BODY.PEEK fetches, no auto-IDLE (the watcher drives IDLE and the 30 s NOOP itself), mandatory STARTTLS
 * on a non-TLS port (v1 imap-target.ts imapConnectOptions) — and a session is never reconnected: imapflow does not
 * reconnect by itself, so a dropped session is closed and the watcher opens a NEW instance (spec §7.2).
 */
class ImapFlowSession implements ImapSession {
  constructor(private readonly client: ImapFlow, private readonly events: ImapSessionEvents, private reached: ImapWatcherState) {}

  private set(state: ImapWatcherState): void {
    this.reached = state;
    this.events.onStateChange(state);
  }

  async examine(folder: string): Promise<Result<{ uidValidity: number; uidNext: number; exists: number }, ImapError>> {
    try {
      const mb = await this.client.mailboxOpen(folder, { readOnly: true });
      this.set('selected');
      this.events.onServerActivity();
      return ok({ uidValidity: Number(mb.uidValidity), uidNext: mb.uidNext, exists: mb.exists });
    } catch (e) { return err(toError(e, this.reached)); }
  }

  async searchUids(query: { fromUid: number } | { sinceDate: Date }): Promise<Result<number[], ImapError>> {
    try {
      const q = 'fromUid' in query ? { uid: `${query.fromUid}:*` } : { since: query.sinceDate };
      const r = await this.client.search(q, { uid: true });
      this.events.onServerActivity();
      return ok(Array.isArray(r) ? r : []);
    } catch (e) { return err(toError(e, this.reached)); }
  }

  async fetchHead(uid: number): Promise<Result<FetchedHead | null, ImapError>> {
    try {
      const m = await this.client.fetchOne(String(uid), { uid: true, size: true, internalDate: true, headers: true }, { uid: true });
      this.events.onServerActivity();
      if (!m || !m.headers) return ok(null);
      const internal = m.internalDate instanceof Date ? m.internalDate : new Date(String(m.internalDate ?? 0));
      return ok({ uid: m.uid, sizeBytes: m.size ?? 0, internalDate: internal, headerSource: new Uint8Array(m.headers) });
    } catch (e) { return err(toError(e, this.reached)); }
  }

  async fetchSource(uid: number, maxBytes: number): Promise<Result<{ source: Uint8Array; truncated: boolean } | null, ImapError>> {
    try {
      const m = await this.client.fetchOne(String(uid), { uid: true, size: true, source: { start: 0, maxLength: maxBytes } }, { uid: true });
      this.events.onServerActivity();
      if (!m || !m.source) return ok(null);
      return ok({ source: new Uint8Array(m.source), truncated: m.source.length >= maxBytes && (m.size ?? 0) > maxBytes });
    } catch (e) { return err(toError(e, this.reached)); }
  }

  idle(signal: AbortSignal): Promise<Result<'exists' | 'aborted', ImapError>> {
    return new Promise((resolve) => {
      let done = false;
      const finish = (r: Result<'exists' | 'aborted', ImapError>): void => {
        if (done) return;
        done = true;
        this.client.off('exists', onExists);
        signal.removeEventListener('abort', onAbort);
        if (this.reached === 'idling') this.set('selected');
        resolve(r);
      };
      const onExists = (): void => finish(ok('exists'));
      const onAbort = (): void => finish(ok('aborted'));
      if (signal.aborted) return finish(ok('aborted'));
      this.client.on('exists', onExists);
      signal.addEventListener('abort', onAbort, { once: true });
      this.set('idling');
      // the next command (NOOP, SEARCH) breaks IDLE; imapflow sends DONE itself
      this.client.idle().catch((e: unknown) => finish(err(toError(e, 'idling'))));
    });
  }

  async noop(timeoutMs: number): Promise<Result<void, ImapError>> {
    let timer: NodeJS.Timeout | undefined;
    const timeout = new Promise<'timeout'>((resolve) => { timer = setTimeout(() => resolve('timeout'), timeoutMs); });
    try {
      const r = await Promise.race([this.client.noop().then(() => 'ok' as const), timeout]);
      if (r === 'timeout') return err({ kind: 'timeout', reached: this.reached, message: 'NOOP not answered', code: 'NOOP_TIMEOUT' });
      this.events.onServerActivity();
      return ok(undefined);
    } catch (e) {
      return err(toError(e, this.reached));
    } finally {
      clearTimeout(timer);
    }
  }

  async close(): Promise<void> {
    this.client.close();
    await Promise.resolve();
  }
}

export class ImapFlowMailboxReader implements MailboxReader {
  async open(endpoint: ImapEndpoint, opts: { connectTimeoutMs: number; greetingTimeoutMs: number; socketTimeoutMs: number; events: ImapSessionEvents }):
    Promise<Result<ImapSession, ImapError>> {
    const secure = endpoint.secure || isImplicitTlsImapPort(endpoint.port);
    const base = imapConnectOptions({ host: endpoint.host, port: endpoint.port, secure, user: endpoint.user, pass: endpoint.password },
      { timeoutMs: opts.connectTimeoutMs, socketTimeoutMs: opts.socketTimeoutMs });
    const options: ImapFlowOptions = { ...(base as ImapFlowOptions), greetingTimeout: opts.greetingTimeoutMs, disableAutoIdle: true,
      tls: tlsOptions(endpoint), logger: false, emitLogs: false };
    const client = new ImapFlow(options);
    client.on('error', () => undefined);
    client.on('close', () => opts.events.onClose('closed'));
    client.on('exists', (d: { count: number }) => { opts.events.onServerActivity(); opts.events.onExists(d.count); });
    opts.events.onStateChange('connecting');
    try {
      await client.connect();
      opts.events.onStateChange('authenticated');
      return ok(new ImapFlowSession(client, opts.events, 'authenticated'));
    } catch (e) {
      client.close();
      return err(toError(e, 'connecting'));
    }
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/imap-session.contract.spec.ts`   Expected: PASS, 4 tests ("… leaves the messages unseen", "… truncated body …", "IDLE ends with \"exists\" …", "a refused connection is a connect error …").

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/outbound/imap services/mail/test/contracts/imap-session.contract.spec.ts
git commit -m "feat(v2-mail): read-only imapflow adapter with IDLE and bounded fetches"
```

---

### Task 16: The watcher state machine and its supervisor

Spec §7.2 "İzleyici durum makinesi" (`disconnected → connecting → authenticated → selected → idling`; one connection does IDLE and fetching; NOOP every 30 s with a 10 s timeout, a missed NOOP closes the session at once; every (re)connect drains; ladders; 12 logins/h persisted), §9.5 (restart on request), §13.2 rule 12; contracts §6.2(c) "IMAP watcher", the `mail.watchers` ticker. A connection the server closes is a drop (network ladder), never an immediate reconnect: the watcher's own `close()` is told apart from the server's.

**Files:**
- Create: `v2/services/mail/src/application/ports/mailbox-state-sink.port.ts` (A13), `v2/services/mail/src/application/support/mailbox-state-writer.ts`
- Create: `v2/services/mail/src/adapters/inbound/imap/watcher.ts`
- Modify: `docs/v2/contracts.md` (A13)
- Test: `v2/services/mail/src/adapters/inbound/imap/watcher.spec.ts`

**Interfaces:**
- Consumes: `ladderFor`, `loginBudgetWaitMs`, `networkBackoffMs`, `nextBackoffMs` (Task 5); `SyncFolderUseCase` (Task 9); `MailboxReader`, `MailboxHealthRepository`, `MailboxRepository`, `MailboxSecretStore`, `WatcherRegistry`, `MailDeps` (Task 6); `eventFor` (Task 6 `application/support/events.ts`), `accountOf` (Task 6 `application/support/ledger-wire.ts`); `UnitOfWork`, `EventSink` (plan 01b `@jeeta/persistence`); `MailboxStateChangedSchema`, `MailboxHealthStatus`, `MailboxLaneReason` (`@jeeta/contracts`, contracts §6.2(d)); `Sleeper` (plan 01a `@jeeta/kernel`).
- Produces: `interface MailboxStateTransition { tenantId; mailboxId; change: 'LANE_DOWN' | 'LANE_UP' | 'VERIFY_FAILED'; reason: MailboxLaneReason | null; paused: boolean; verified: boolean; at: Date }`, `interface MailboxStateSink { record(t): void; flush(): Promise<void>; pending(): number }` (`application/ports/mailbox-state-sink.port.ts`, A13); `MAX_PENDING_STATE_CHANGES` (50), `statusOf(t, sendLaneDown: boolean): MailboxHealthStatus`, `class MailboxStateWriter implements MailboxStateSink` with `constructor(d: Pick<MailDeps, 'uow' | 'events' | 'ids' | 'clock' | 'mailboxes' | 'health'>, log: (msg: string, fields: Record<string, unknown>) => void)` (`application/support/mailbox-state-writer.ts`); `interface WatcherDeps { clock; scheduler; sleeper; reader; secrets; health; mailboxes; states: MailboxStateSink; sync; tlsRejectUnauthorized; extraCaPem; log }`, `interface WatcherProbe extends WatcherTelemetry`, `class MailboxWatcher` (with `abandon(): void`), `WATCHER_LOOP_CADENCE_MS` (60 000), `class WatcherSupervisor implements WatcherRegistry` with `reconcile(active: readonly MailboxRecord[]): Promise<void>`, `sweepAll(): void`, `probe(mailboxId): WatcherProbe | null`, `watched(): string[]`, `stopAll(): Promise<void>`, and the ProcessWatchdog inputs `hasPendingWork(): boolean`, `lastProgressMs(): number`, `rebuild(): Promise<void>` (spec §6.4: the IMAP watcher is a watched worker loop).

The watcher reports its receive-lane transitions (spec §7.2 bus surface `mailbox-state-changed`; contracts `MAILBOX_STATE_CHANGES`): `LANE_DOWN` when the lane is recorded down after being up or never recorded (any reason, `LOGIN_CAP` included; a lane that stays down through the ladder is reported once), `LANE_UP` when it is recorded up after being down, `VERIFY_FAILED` when a credential rejection clears `verifiedAt`. They go to `MailboxStateSink` (A13), which writes each one as `mail.mailbox-state-changed` in one unit of work — the `verifiedAt` clear of `VERIFY_FAILED` in the same one — memory first, as plan 05's device monitor does for `phone.device-state-changed`: `record` never awaits IO, so a database outage never stops the watcher; unwritten transitions wait in memory (at most 50) and the 1 s `mail.watchers` reconciliation flushes them.

- [ ] **Step 1: Write the failing test**

`v2/services/mail/src/adapters/inbound/imap/watcher.spec.ts`:

```ts
import { MailboxStateChangedSchema } from '@jeeta/contracts';
import type { UnitOfWork } from '@jeeta/persistence';
import { mailWorld, type MailWorld } from '../../../../test/support/mail-world';
import { BUSINESS_ID, mailboxRecord, probeMailboxRecord, rawMessage, TENANT } from '../../../../test/support/fixtures';
import { MailboxStateWriter } from '../../../application/support/mailbox-state-writer';
import { WatcherSupervisor, type WatcherDeps } from './watcher';

function supervisor(w: MailWorld, uow: UnitOfWork = w.uow): { sup: WatcherSupervisor; states: MailboxStateWriter; logs: Array<{ msg: string; fields: Record<string, unknown> }> } {
  const logs: Array<{ msg: string; fields: Record<string, unknown> }> = [];
  const log = (msg: string, fields: Record<string, unknown>) => { logs.push({ msg, fields }); };
  const states = new MailboxStateWriter({ ...w, uow }, log);
  const d: WatcherDeps = { clock: w.clock, scheduler: w.clock, sleeper: w.clock, reader: w.reader, secrets: w.secrets, health: w.health,
    mailboxes: w.mailboxes, states, sync: w.sync, tlsRejectUnauthorized: true, extraCaPem: null, log };
  return { sup: new WatcherSupervisor(d), states, logs };
}
/** The data of every mail.mailbox-state-changed written so far. */
const stateChanges = (w: MailWorld) => w.events.ofType('mail.mailbox-state-changed').map((e) => MailboxStateChangedSchema.parse(e.data));
/** Advances the fake clock, then lets real I/O callbacks run (mailparser parses on streams, which need macrotasks). */
const settle = async (w: MailWorld, ms = 0) => {
  await w.clock.advance(ms);
  for (let i = 0; i < 8; i++) { await new Promise((r) => setTimeout(r, 5)); await w.clock.advance(0); }
};
const HOUR = 3_600_000;

describe('MailboxWatcher and WatcherSupervisor (spec §7.2 watcher state machine)', () => {
  it('watches exactly the ACTIVE BUSINESS mailboxes: a PROBE row never gets an IMAP connection (fitness rule 12)', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord(), probeMailboxRecord()]);
    await settle(w);
    expect(sup.watched()).toEqual([BUSINESS_ID]);
    expect(w.reader.opened.map((e) => e.user)).toEqual(['sales@example.com']);
    expect(sup.telemetry(BUSINESS_ID)?.state).toBe('idling');
    await sup.stopAll();
  });

  it('drains on connect and again on EXISTS, forwarding each new message once', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    w.reader.inbox().add(rawMessage({ messageId: 'w-1@example.net' }), w.clock.wallNow());
    w.reader.sessions.at(-1)?.notifyExists();
    await settle(w);
    expect(w.events.ofType('mail.inbound-received')).toHaveLength(1);
    expect(sup.telemetry(BUSINESS_ID)).toMatchObject({ lastSyncMode: 'CONTINUE', state: 'idling' });
    await sup.stopAll();
  });

  it('a credential rejection climbs the login ladder from 1 min to the 6 h ceiling, clears verifiedAt, and waits it out', async () => {
    const w = mailWorld();
    w.reader.openFails.push({ kind: 'auth', reached: 'connecting', message: 'AUTHENTICATIONFAILED', code: 'AUTHENTICATIONFAILED' });
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    const first = await w.health.get(TENANT, BUSINESS_ID);
    expect(first).toMatchObject({ receiveOk: false, receiveReason: 'AUTH_FAILED', imapLoginFailures: 1 });
    expect((first?.imapBackoffUntil?.getTime() ?? 0) - w.clock.wallNow().getTime()).toBe(60_000);
    expect(w.mailboxes.rows.get(BUSINESS_ID)?.verifiedAt).toBeNull();
    await sup.stopAll();
    // the tenth consecutive rejection hits the ceiling
    await w.health.recordImapBackoff(TENANT, BUSINESS_ID, 9, null);
    w.reader.openFails.push({ kind: 'auth', reached: 'connecting', message: 'AUTHENTICATIONFAILED', code: 'AUTHENTICATIONFAILED' });
    const again = supervisor(w).sup;
    await again.reconcile([mailboxRecord()]);
    await settle(w);
    const tenth = await w.health.get(TENANT, BUSINESS_ID);
    expect(tenth?.imapLoginFailures).toBe(10);
    expect((tenth?.imapBackoffUntil?.getTime() ?? 0) - w.clock.wallNow().getTime()).toBe(6 * HOUR);
    await settle(w, 5 * HOUR);
    expect(w.reader.opened).toHaveLength(2);
    await settle(w, HOUR + 1000);
    expect(w.reader.opened).toHaveLength(3);
    await again.stopAll();
  });

  it('never logs in more than 12 times an hour, and reports LOGIN_CAP on the receive lane', async () => {
    const w = mailWorld();
    for (let i = 0; i < 12; i++) await w.health.recordLogin(TENANT, BUSINESS_ID, 'imap', new Date(w.clock.wallNow().getTime() - 60_000 * (12 - i)));
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    expect(w.reader.opened).toHaveLength(0);
    expect(await w.health.get(TENANT, BUSINESS_ID)).toMatchObject({ receiveOk: false, receiveReason: 'LOGIN_CAP' });
    await settle(w, 60_000);                                   // still capped: the lane stays down and is reported once
    expect(stateChanges(w)).toEqual([expect.objectContaining({ change: 'LANE_DOWN', lane: 'receive', reason: 'LOGIN_CAP', status: 'DEGRADED' })]);
    await sup.stopAll();
  });

  it('writes mail.mailbox-state-changed for LANE_DOWN and VERIFY_FAILED on a credential rejection, and LANE_UP when a later login succeeds', async () => {
    const w = mailWorld();
    w.reader.openFails.push({ kind: 'auth', reached: 'connecting', message: 'AUTHENTICATIONFAILED', code: 'AUTHENTICATIONFAILED' });
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    expect(stateChanges(w)).toEqual([
      expect.objectContaining({ account: expect.objectContaining({ id: BUSINESS_ID, kind: 'EMAIL' }) as unknown, change: 'LANE_DOWN', lane: 'receive',
        reason: 'AUTH_FAILED', status: 'DISCONNECTED' }),
      expect.objectContaining({ change: 'VERIFY_FAILED', lane: 'receive', reason: 'AUTH_FAILED', status: 'DISCONNECTED' }),
    ]);
    expect(w.mailboxes.rows.get(BUSINESS_ID)?.verifiedAt).toBeNull();
    await settle(w, 60_000);                                   // the first rung of the login ladder; this LOGIN succeeds
    expect(sup.telemetry(BUSINESS_ID)?.state).toBe('idling');
    // verifiedAt stays null until a verify proves the credentials again (spec §7.2), so the mailbox still reads DISCONNECTED
    expect(stateChanges(w).map((c) => c.change)).toEqual(['LANE_DOWN', 'VERIFY_FAILED', 'LANE_UP']);
    expect(stateChanges(w).at(-1)).toMatchObject({ lane: 'receive', reason: null, status: 'DISCONNECTED' });
    // the good login clears the ladder (v1 email-inbound e2e "a good poll clears it")
    expect(await w.health.get(TENANT, BUSINESS_ID)).toMatchObject({ receiveOk: true, imapLoginFailures: 0, imapBackoffUntil: null });
    await sup.stopAll();
  });

  it('a session that comes up for a mailbox never seen down is no state change; a NOOP drop and its reconnect are none either', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    w.reader.sessions.at(-1)?.failNext.set('noop', { kind: 'timeout', reached: 'idling', message: 'NOOP not answered', code: 'NOOP_TIMEOUT' });
    await settle(w, 30_000);
    await settle(w, 1000);
    expect(w.reader.opened).toHaveLength(2);
    expect(stateChanges(w)).toEqual([]);
    await sup.stopAll();
  });

  it('keeps the state changes in memory while the database is down and writes them, in order, once it answers (memory first)', async () => {
    const w = mailWorld();
    const db = { down: true };
    const flaky: UnitOfWork = { run: (fn, opts) => (db.down ? Promise.reject(new Error('connect ECONNREFUSED')) : w.uow.run(fn, opts)) };
    w.reader.openFails.push({ kind: 'auth', reached: 'connecting', message: 'AUTHENTICATIONFAILED', code: 'AUTHENTICATIONFAILED' });
    const { sup, states, logs } = supervisor(w, flaky);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    expect(states.pending()).toBe(2);                          // LANE_DOWN and VERIFY_FAILED, held
    expect(stateChanges(w)).toEqual([]);
    expect(w.mailboxes.rows.get(BUSINESS_ID)?.verifiedAt).not.toBeNull();
    expect(logs.some((l) => l.msg === 'mailbox state change not written yet; kept in memory')).toBe(true);
    expect(sup.telemetry(BUSINESS_ID)).not.toBeNull();         // the watcher keeps running on its ladder
    db.down = false;
    await sup.reconcile([mailboxRecord()]);                    // the 1 s mail.watchers reconciliation flushes
    await settle(w);
    expect(states.pending()).toBe(0);
    expect(stateChanges(w).map((c) => c.change)).toEqual(['LANE_DOWN', 'VERIFY_FAILED']);
    expect(w.mailboxes.rows.get(BUSINESS_ID)?.verifiedAt).toBeNull();
    await sup.stopAll();
  });

  it('a NOOP that fails closes the session at once and reconnects on the network ladder (1 s), not the login ladder', async () => {
    const w = mailWorld();
    const { sup, logs } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    w.reader.sessions.at(-1)?.failNext.set('noop', { kind: 'timeout', reached: 'idling', message: 'NOOP not answered', code: 'NOOP_TIMEOUT' });
    await settle(w, 30_000);
    expect(w.reader.sessions.at(-1)?.closed).toBe(true);
    expect(sup.telemetry(BUSINESS_ID)?.lastNoopFailedAt).not.toBeNull();
    expect(logs.at(-1)).toMatchObject({ msg: 'imap session dropped', fields: { waitMs: 1000 } });
    await settle(w, 1000);
    expect(w.reader.opened).toHaveLength(2);
    expect(sup.telemetry(BUSINESS_ID)?.state).toBe('idling');
    await sup.stopAll();
  });

  it('a connection the server closes during IDLE is reopened after the network ladder, never at once', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    await w.reader.sessions.at(-1)?.close();          // the server side goes away
    await settle(w);
    expect(w.reader.opened).toHaveLength(1);
    await settle(w, 1000);
    expect(w.reader.opened).toHaveLength(2);
    await sup.stopAll();
  });

  it('a successful NOOP every 30 s keeps the session and records lastNoopOkAt', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    await settle(w, 30_000);
    await settle(w, 30_000);
    expect(w.reader.sessions.at(-1)?.calls.filter((c) => c === 'NOOP')).toHaveLength(2);
    expect(w.reader.opened).toHaveLength(1);
    expect(sup.telemetry(BUSINESS_ID)?.lastNoopOkAt).not.toBeNull();
    await sup.stopAll();
  });

  it('keeps the NOOP every 30 s while EXISTS wakes the IDLE more often than that (a busy mailbox stays provably alive)', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    for (let i = 0; i < 4; i++) {
      await settle(w, 10_000);
      w.reader.inbox().add(rawMessage({ messageId: `busy-${i}@example.net` }), w.clock.wallNow());
      w.reader.sessions.at(-1)?.notifyExists();
      await settle(w);
    }
    expect(w.reader.sessions.at(-1)?.calls.filter((c) => c === 'NOOP')).toHaveLength(1);
    expect(sup.telemetry(BUSINESS_ID)?.lastNoopOkAt).not.toBeNull();
    await sup.stopAll();
  });

  it('feeds the process watchdog: progress at every NOOP, and rebuild() replaces a watcher stuck in a call that never returns', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    expect(sup.hasPendingWork()).toBe(true);
    await settle(w, 30_000);
    expect(w.clock.monotonicMs() - sup.lastProgressMs()).toBeLessThan(1_000);
    const stuck = w.reader.sessions.at(-1);
    if (stuck === undefined) throw new Error('no session');
    stuck.noop = () => new Promise<never>(() => undefined);   // the NOOP due at 60 s never answers (last progress: its IDLE wake-up)
    await settle(w, 210_000);                                   // t = 240 s: 180 s without progress = 3 × WATCHER_LOOP_CADENCE_MS
    expect(w.clock.monotonicMs() - sup.lastProgressMs()).toBeGreaterThan(179_000);
    await sup.rebuild();
    expect(stuck.closed).toBe(true);
    expect(sup.watched()).toEqual([]);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    expect(w.reader.opened).toHaveLength(2);
    expect(sup.telemetry(BUSINESS_ID)?.state).toBe('idling');
    await sup.stopAll();
  });

  it('stops the watcher of a mailbox that is no longer ACTIVE', async () => {
    const w = mailWorld();
    const { sup } = supervisor(w);
    await sup.reconcile([mailboxRecord()]);
    await settle(w);
    await sup.reconcile([]);
    expect(sup.watched()).toEqual([]);
    expect(w.reader.sessions.at(-1)?.closed).toBe(true);
    expect(sup.restart(BUSINESS_ID)).toBe('NOT_WATCHED');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound/imap`   Expected: FAIL with `Cannot find module '../../../application/support/mailbox-state-writer' from 'src/adapters/inbound/imap/watcher.spec.ts'`.

- [ ] **Step 3: Implement**

Apply A13 to `docs/v2/contracts.md` exactly as written in "Contract additions" (part 1).

`v2/services/mail/src/application/ports/mailbox-state-sink.port.ts`:

```ts
// Contract addition A13 (contracts §6.2(e)): the IMAP watcher's receive-lane transitions, written as
// mail.mailbox-state-changed (spec §7.2 bus surface; contracts MAILBOX_STATE_CHANGES LANE_DOWN, LANE_UP, VERIFY_FAILED).
import type { MailboxLaneReason } from '@jeeta/contracts';

/** One transition the watcher saw. `paused` / `verified` are the mailbox row's state when it happened (they derive the
 *  event's `status`, contracts §6.2(d) MailboxStateChangedSchema). */
export interface MailboxStateTransition {
  tenantId: string;
  mailboxId: string;
  change: 'LANE_DOWN' | 'LANE_UP' | 'VERIFY_FAILED';
  reason: MailboxLaneReason | null;
  paused: boolean;
  verified: boolean;
  at: Date;
}

/** Memory first (spec §6.4, §9.2): `record` returns at once and never throws. The transitions are written in order, each
 *  in one unit of work with its mail.mailbox-state-changed outbox event (VERIFY_FAILED also clears mailboxes.verifiedAt
 *  in it); while the database does not answer they wait in memory (at most MAX_PENDING_STATE_CHANGES, oldest dropped)
 *  and `flush` — called by the 1 s `mail.watchers` reconciliation — writes them once it does. */
export interface MailboxStateSink {
  record(t: MailboxStateTransition): void;
  flush(): Promise<void>;
  pending(): number;
}
```

`v2/services/mail/src/application/support/mailbox-state-writer.ts`:

```ts
import type { MailboxHealthStatus } from '@jeeta/contracts';
import type { MailDeps } from '../mail-deps';
import type { MailboxStateSink, MailboxStateTransition } from '../ports/mailbox-state-sink.port';
import { eventFor } from './events';
import { accountOf } from './ledger-wire';

/** How many unwritten transitions are kept while the database is down (oldest dropped first, each drop logged). */
export const MAX_PENDING_STATE_CHANGES = 50;
const WATCHER_ACTOR = { kind: 'system', id: 'mail:inbound' } as const;

/** The status rule of MailboxStateChangedSchema (contracts §6.2(d), D153): PAUSED when paused; DISCONNECTED when
 *  verifiedAt is null or the receive lane is down with AUTH_FAILED; DEGRADED when a lane is down otherwise; else ACTIVE. */
export function statusOf(t: MailboxStateTransition, sendLaneDown: boolean): MailboxHealthStatus {
  if (t.paused) return 'PAUSED';
  if (!t.verified || t.change === 'VERIFY_FAILED' || (t.change === 'LANE_DOWN' && t.reason === 'AUTH_FAILED')) return 'DISCONNECTED';
  if (t.change === 'LANE_DOWN' || sendLaneDown) return 'DEGRADED';
  return 'ACTIVE';
}

/** MailboxStateSink over the unit of work and the outbox (contract addition A13). */
export class MailboxStateWriter implements MailboxStateSink {
  private readonly queue: MailboxStateTransition[] = [];
  private running: Promise<void> | null = null;

  constructor(
    private readonly d: Pick<MailDeps, 'uow' | 'events' | 'ids' | 'clock' | 'mailboxes' | 'health'>,
    private readonly log: (msg: string, fields: Record<string, unknown>) => void,
  ) {}

  record(t: MailboxStateTransition): void {
    this.queue.push(t);
    if (this.queue.length > MAX_PENDING_STATE_CHANGES) {
      const dropped = this.queue.shift();
      this.log('mailbox state change dropped: the database has not answered', { mailboxId: dropped?.mailboxId, change: dropped?.change });
    }
    void this.flush();
  }

  pending(): number { return this.queue.length; }

  /** Single flight: a second call while a flush runs joins it. Never rejects. */
  flush(): Promise<void> {
    this.running ??= this.drain().finally(() => { this.running = null; });
    return this.running;
  }

  private async drain(): Promise<void> {
    while (this.queue.length > 0) {
      const t = this.queue[0];
      if (t === undefined) return;
      try {
        const health = await this.d.health.get(t.tenantId, t.mailboxId);
        const r = await this.d.uow.run(async (tx) => {
          if (t.change === 'VERIFY_FAILED') await this.d.mailboxes.update(tx, t.tenantId, t.mailboxId, { verifiedAt: null });
          await this.d.events.emit(tx, [eventFor(this.d, { tenantId: t.tenantId, actor: WATCHER_ACTOR, correlationId: this.d.ids.next(), causationId: null },
            'mail.mailbox-state-changed', { account: accountOf(t.mailboxId), status: statusOf(t, health?.sendOk === false), change: t.change,
              lane: 'receive', reason: t.reason, at: t.at.toISOString() })]);
        });
        if (r.kind !== 'ran') throw new Error(`unit of work did not run: ${r.kind}`);
      } catch (e) {
        this.log('mailbox state change not written yet; kept in memory', { mailboxId: t.mailboxId, change: t.change,
          err: e instanceof Error ? e.message : String(e), pending: this.queue.length });
        return;
      }
      this.queue.shift();
    }
  }
}
```

`v2/services/mail/src/adapters/inbound/imap/watcher.ts`:

```ts
import type { Clock, Scheduler, Sleeper } from '@jeeta/kernel';
import type { ImapWatcherState, MailboxLaneReason, MailInboundSource, SyncFolderMode } from '@jeeta/contracts';
import { ladderFor, loginBudgetWaitMs, networkBackoffMs, nextBackoffMs } from '../../../domain/mailbox/ladders';
import { MAIL_LIMITS } from '../../../domain/mail-limits';
import type { ImapError, ImapSession, MailboxReader } from '../../../application/ports/mailbox-reader.port';
import type { MailboxHealthRepository } from '../../../application/ports/mailbox-health-repository.port';
import type { MailboxRecord, MailboxRepository } from '../../../application/ports/mailbox-repository.port';
import type { MailboxSecretStore } from '../../../application/ports/mailbox-secret-store.port';
import type { MailboxStateSink } from '../../../application/ports/mailbox-state-sink.port';
import type { WatcherRegistry, WatcherTelemetry } from '../../../application/ports/watcher-registry.port';
import type { SyncFolderUseCase } from '../../../application/use-cases/sync-folder.use-case';

/** `states` receives the receive-lane transitions (LANE_DOWN, LANE_UP, VERIFY_FAILED → mail.mailbox-state-changed,
 *  contract addition A13); it writes them memory first, so a database outage never stops the watcher. */
export interface WatcherDeps {
  clock: Clock; scheduler: Scheduler; sleeper: Sleeper; reader: MailboxReader; secrets: MailboxSecretStore; health: MailboxHealthRepository;
  mailboxes: MailboxRepository; states: MailboxStateSink; sync: SyncFolderUseCase; tlsRejectUnauthorized: boolean; extraCaPem: string | null;
  log: (msg: string, fields: Record<string, unknown>) => void;
}

/** Memory telemetry of one watcher, plus the monotonic stamps the heartbeat needs (spec §7.2: state, last activity,
 *  last NOOP, last drain, every second). */
export interface WatcherProbe extends WatcherTelemetry {
  attempted: boolean; lastNoopFailed: boolean; stateSinceMono: number; proofMono: number | null; activityMono: number | null;
  drainMono: number | null; inboundMono: number | null; lastResetMono: number | null; lastProgressMono: number;
}

/** 'closed' = the connection went away under us (server close, socket error): the network ladder, never an immediate
 *  reconnect; 'restart' = an operator or the supervisor asked for a fresh session now. */
type Wake = 'noop' | 'sweep' | 'restart' | 'stop' | 'closed';

/**
 * One watcher per ACTIVE BUSINESS mailbox (spec §7.2 "izleyici durum makinesi"; contracts §6.2(c) "IMAP watcher"). It holds
 * ONE connection that does IDLE and fetching; NOOP every 30 s with a 10 s timeout — a missed NOOP closes the session at once;
 * every (re)connect drains; ladders: login (1 min → 60 min, 6 h after a credential rejection) before SELECTED, network
 * (1 s → 5 min) after; at most 12 IMAP logins per mailbox per hour, persisted.
 */
export class MailboxWatcher {
  readonly probe: WatcherProbe;
  private session: ImapSession | null = null;
  private wake: ((w: Wake) => void) | null = null;
  private pending: Wake | null = null;
  private stopped = false;
  /** set while this watcher closes its own session, so that close is not mistaken for a drop */
  private closingSelf = false;
  private drops = 0;
  /** The receive lane as last written: undefined until the first health read seeds it, null when never recorded. */
  private receiveUp: boolean | null | undefined = undefined;
  private readonly done: Promise<void>;

  constructor(private readonly d: WatcherDeps, private mailbox: MailboxRecord) {
    const now = d.clock.wallNow();
    this.probe = { state: 'disconnected', since: now, lastServerActivityAt: null, lastNoopOkAt: null, lastNoopFailedAt: null, lastDrainAt: null,
      lastInboundAt: null, lastSyncMode: null, attempted: false, lastNoopFailed: false, stateSinceMono: d.clock.monotonicMs(), proofMono: null,
      activityMono: null, drainMono: null, inboundMono: null, lastResetMono: null, lastProgressMono: d.clock.monotonicMs() };
    this.done = this.loop();
  }

  heldSession(): ImapSession | null {
    return this.probe.state === 'selected' || this.probe.state === 'idling' ? this.session : null;
  }

  update(m: MailboxRecord): void { this.mailbox = m; }

  signal(w: Wake): void {
    if (this.wake) { const f = this.wake; this.wake = null; f(w); } else this.pending = w;
  }

  async stop(): Promise<void> {
    this.stopped = true;
    this.signal('stop');
    await this.session?.close();
    await this.done;
  }

  /** The process watchdog's rebuild (spec §6.4): the loop is told to stop and its session is closed, WITHOUT awaiting a
   *  call that may never return; the supervisor forgets this instance and the next reconcile starts a new one. */
  abandon(): void {
    this.stopped = true;
    this.signal('stop');
    const s = this.session;
    if (s !== null) { this.closingSelf = true; void s.close().catch(() => undefined); }
  }

  /** Progress for the watchdog: every IDLE wake-up, NOOP and IMAP call of a drain stamps it. */
  private stamp(): void { this.probe.lastProgressMono = this.d.clock.monotonicMs(); }

  /** The held session as the drain sees it: the same calls, each stamping progress when it returns. */
  private stamped(s: ImapSession): ImapSession {
    const done = <T>(p: Promise<T>): Promise<T> => p.then((v) => { this.stamp(); return v; });
    return {
      examine: (f) => done(s.examine(f)), searchUids: (q) => done(s.searchUids(q)), fetchHead: (u) => done(s.fetchHead(u)),
      fetchSource: (u, m) => done(s.fetchSource(u, m)), idle: (sig) => s.idle(sig), noop: (t) => done(s.noop(t)), close: () => s.close(),
    };
  }

  private setState(s: ImapWatcherState): void {
    if (this.probe.state === s) return;
    this.probe.state = s;
    this.probe.since = this.d.clock.wallNow();
    this.probe.stateSinceMono = this.d.clock.monotonicMs();
    if (s === 'selected' && this.probe.lastNoopFailed) this.probe.lastNoopFailed = false;
    if (s === 'selected' && this.probe.proofMono === null) this.probe.proofMono = this.d.clock.monotonicMs();
  }

  private async waitFor(ms: number): Promise<Wake | 'elapsed'> {
    if (this.pending) { const p = this.pending; this.pending = null; return p; }
    const ac = new AbortController();
    const woken = new Promise<Wake>((resolve) => { this.wake = resolve; });
    const slept = this.d.sleeper.sleep(ms, ac.signal).then(() => 'elapsed' as const, () => 'elapsed' as const);
    const r = await Promise.race([woken, slept]);
    ac.abort();
    this.wake = null;
    return r;
  }

  private async loop(): Promise<void> {
    let waitMs = 0;
    while (!this.stopped) {
      if (waitMs > 0) {
        const w = await this.waitFor(waitMs);
        if (w === 'stop') break;
        if (w !== 'restart' && w !== 'elapsed') continue;
      }
      waitMs = await this.connectAndHold();
      this.probe.lastProgressMono = this.d.clock.monotonicMs();
    }
    this.setState('disconnected');
  }

  /** One session from connect to close; returns how long to wait before the next connect. */
  private async connectAndHold(): Promise<number> {
    const tenantId = this.mailbox.tenantId;
    const now = this.d.clock.wallNow();
    const health = await this.d.health.get(tenantId, this.mailbox.id);
    if (this.receiveUp === undefined) this.receiveUp = health?.receiveOk ?? null;
    if (health?.imapBackoffUntil && health.imapBackoffUntil.getTime() > now.getTime()) return health.imapBackoffUntil.getTime() - now.getTime();
    const budget = loginBudgetWaitMs(health?.imapLoginsAt ?? [], now);
    if (budget > 0) {
      await this.d.health.recordLane(tenantId, this.mailbox.id, 'receive', { ok: false, at: now, error: null, reason: 'LOGIN_CAP' });
      this.laneChanged(false, 'LOGIN_CAP', now);
      return budget;
    }
    const secrets = await this.d.secrets.get(tenantId, this.mailbox.id);
    if (!secrets.ok || this.mailbox.imap === null) return MAIL_LIMITS.loginLadder.baseMs;
    await this.d.health.recordLogin(tenantId, this.mailbox.id, 'imap', now);
    this.setState('connecting');
    const opened = await this.d.reader.open({ ...this.mailbox.imap, password: secrets.value.imapPassword,
      tlsRejectUnauthorized: this.d.tlsRejectUnauthorized, extraCaPem: this.d.extraCaPem }, {
      connectTimeoutMs: MAIL_LIMITS.imapConnectTimeoutMs, greetingTimeoutMs: MAIL_LIMITS.imapGreetingTimeoutMs,
      socketTimeoutMs: MAIL_LIMITS.imapSocketTimeoutMs,
      events: {
        onStateChange: (s) => this.setState(s),
        onExists: () => undefined,
        onServerActivity: () => { this.probe.lastServerActivityAt = this.d.clock.wallNow(); this.probe.activityMono = this.d.clock.monotonicMs(); },
        onClose: () => { if (!this.closingSelf) this.signal('closed'); },
      },
    });
    this.probe.attempted = true;
    if (!opened.ok) return this.failed(opened.error);
    this.session = opened.value;
    try {
      const drained = await this.drain('imap-reconnect');
      if (drained !== null) return this.failed(drained);
      await this.d.health.recordImapBackoff(tenantId, this.mailbox.id, 0, null);
      const upAt = this.d.clock.wallNow();
      await this.d.health.recordLane(tenantId, this.mailbox.id, 'receive', { ok: true, at: upAt, error: null, reason: null });
      this.laneChanged(true, null, upAt);
      this.drops = 0;
      return await this.hold();
    } finally {
      this.closingSelf = true;
      await this.session.close();
      this.closingSelf = false;
      this.session = null;
      if (this.pending === 'closed') this.pending = null;
      this.setState('disconnected');
    }
  }

  private async hold(): Promise<number> {
    const session = this.session;
    if (session === null) return networkBackoffMs(1);
    // The NOOP is due 30 s after the previous one, whatever woke the IDLE in between: a timer restarted on every EXISTS
    // would never fire on a busy mailbox, and imapProofAgeMs would turn the session red while it is healthy.
    let noopDueMono = this.d.clock.monotonicMs() + MAIL_LIMITS.noopIntervalMs;
    while (!this.stopped) {
      const ac = new AbortController();
      const dueIn = Math.max(0, noopDueMono - this.d.clock.monotonicMs());
      const timer = this.d.scheduler.setTimeout(() => { this.pending ??= 'noop'; ac.abort(); }, dueIn);
      const prior = this.pending;
      if (prior) ac.abort();
      this.wake = (w) => { this.pending = w; ac.abort(); };
      const r = await session.idle(ac.signal);
      timer.cancel();
      this.wake = null;
      this.stamp();
      if (!r.ok) return this.dropped(r.error);
      const reason: Wake | 'exists' = r.value === 'exists' ? 'exists' : this.pending ?? 'noop';
      this.pending = null;
      if (reason === 'stop') return 0;
      if (reason === 'restart') return 0;
      if (reason === 'closed') return this.dropped({ kind: 'closed', reached: this.probe.state, message: 'connection closed', code: null });
      if (reason === 'noop' || this.d.clock.monotonicMs() >= noopDueMono) {
        noopDueMono = this.d.clock.monotonicMs() + MAIL_LIMITS.noopIntervalMs;
        const n = await session.noop(MAIL_LIMITS.noopTimeoutMs);
        this.stamp();
        if (!n.ok) {
          this.probe.lastNoopFailed = true;
          this.probe.lastNoopFailedAt = this.d.clock.wallNow();
          return this.dropped(n.error);
        }
        this.probe.lastNoopOkAt = this.d.clock.wallNow();
        this.probe.proofMono = this.d.clock.monotonicMs();
        if (reason === 'noop') continue;
      }
      const e = await this.drain(reason === 'exists' ? 'imap-idle' : 'imap-sweep');
      if (e !== null) return this.dropped(e);
    }
    return 0;
  }

  private async drain(source: MailInboundSource): Promise<ImapError | null> {
    if (this.session === null) return null;
    const discoveredAt = this.d.clock.wallNow();
    const probe = await this.d.mailboxes.findActiveProbeFor(this.mailbox.tenantId, this.mailbox.id);
    const r = await this.d.sync.execute({ mailbox: this.mailbox, probeAddress: probe?.address ?? null, folder: 'INBOX', source,
      session: this.stamped(this.session), discoveredAt });
    this.probe.lastProgressMono = this.d.clock.monotonicMs();
    if (r.kind === 'failed') return { kind: 'protocol', reached: this.probe.state, message: r.reason, code: null };
    if (r.kind === 'drained') {
      const mode: SyncFolderMode = r.mode;
      this.probe.lastSyncMode = mode;
      if (mode === 'UIDVALIDITY_RESET' && r.reachedEnd) this.probe.lastResetMono = this.d.clock.monotonicMs();
      if (r.reachedEnd) { this.probe.lastDrainAt = this.d.clock.wallNow(); this.probe.drainMono = this.d.clock.monotonicMs(); }
      if (r.examined > 0) { this.probe.lastInboundAt = this.d.clock.wallNow(); this.probe.inboundMono = this.d.clock.monotonicMs(); }
    }
    return null;
  }

  private async failed(e: ImapError): Promise<number> {
    const tenantId = this.mailbox.tenantId;
    const now = this.d.clock.wallNow();
    const reason = e.kind === 'auth' ? 'AUTH_FAILED' : e.kind === 'tls' ? 'TLS_FAILED' : e.kind === 'timeout' ? 'TIMEOUT' : e.kind === 'protocol' ? 'PROTOCOL' : 'CONNECT_FAILED';
    await this.d.health.recordLane(tenantId, this.mailbox.id, 'receive', { ok: false, at: now, error: e.message, reason });
    this.laneChanged(false, reason, now);
    if (ladderFor(e.reached, e.kind) === 'network') return this.dropped(e);
    const failures = ((await this.d.health.get(tenantId, this.mailbox.id))?.imapLoginFailures ?? 0) + 1;
    const wait = nextBackoffMs(failures, e.kind === 'auth');
    await this.d.health.recordImapBackoff(tenantId, this.mailbox.id, failures, new Date(now.getTime() + wait));
    if (e.kind === 'auth' && this.mailbox.verifiedAt !== null) {
      // a credential rejection clears verifiedAt; unreachability does not (v1 rule, spec §7.2). The sink clears the column
      // and writes VERIFY_FAILED in one unit of work, memory first (A13); the local copy stops a second write until the
      // 1 s reconciliation hands the row back.
      this.d.states.record({ tenantId, mailboxId: this.mailbox.id, change: 'VERIFY_FAILED', reason: 'AUTH_FAILED',
        paused: this.mailbox.pausedAt !== null, verified: false, at: now });
      this.mailbox = { ...this.mailbox, verifiedAt: null };
    }
    this.d.log('imap login failed', { mailboxId: this.mailbox.id, kind: e.kind, waitMs: wait });
    return wait;
  }

  /** LANE_DOWN / LANE_UP on a change of the receive lane only (contracts MAILBOX_STATE_CHANGES): a lane that stays down
   *  through the ladder is reported once; the first healthy session of a mailbox never seen down is not a change. */
  private laneChanged(ok: boolean, reason: MailboxLaneReason | null, at: Date): void {
    const prev = this.receiveUp ?? null;
    this.receiveUp = ok;
    if (prev === ok || (ok && prev === null)) return;
    this.d.states.record({ tenantId: this.mailbox.tenantId, mailboxId: this.mailbox.id, change: ok ? 'LANE_UP' : 'LANE_DOWN', reason,
      paused: this.mailbox.pausedAt !== null, verified: this.mailbox.verifiedAt !== null, at });
  }

  private dropped(e: ImapError): number {
    this.drops += 1;
    const wait = networkBackoffMs(this.drops);
    this.d.log('imap session dropped', { mailboxId: this.mailbox.id, kind: e.kind, waitMs: wait });
    return wait;
  }
}

/** The cadence the watchdog judges a held session by: one sweep period (the NOOP every 30 s and every drain call stamp
 *  progress well inside it; 3 × 60 s exceeds the 90 s socket timeout plus the 10 s NOOP timeout). */
export const WATCHER_LOOP_CADENCE_MS = MAIL_LIMITS.sweepIntervalMs;

/** The `mail.watchers` reconciliation (1 s ticker) and the WatcherRegistry the heartbeat, queries and RecoverMailbox read. */
export class WatcherSupervisor implements WatcherRegistry {
  private readonly watchers = new Map<string, MailboxWatcher>();

  constructor(private readonly d: WatcherDeps) {}

  /** Exactly one watcher per ACTIVE BUSINESS mailbox; never a PROBE row (fitness rule 12). */
  reconcile(active: readonly MailboxRecord[]): Promise<void> {
    const wanted = new Map(active.filter((m) => m.role === 'BUSINESS' && m.status === 'ACTIVE' && m.imap !== null).map((m) => [m.id, m]));
    // the state changes kept in memory while the database was down are written as soon as it answers (A13)
    void this.d.states.flush();
    // not awaited: the 1 s `mail.watchers` ticker must never wait for a session's logout or a running drain (its own
    // watchdog stall limit is 3 s); stop() closes the session synchronously and the loop ends on its own
    for (const [id, w] of this.watchers) if (!wanted.has(id)) { this.watchers.delete(id); void w.stop().catch(() => undefined); }
    for (const [id, m] of wanted) {
      const existing = this.watchers.get(id);
      if (existing) existing.update(m); else this.watchers.set(id, new MailboxWatcher(this.d, m));
    }
    return Promise.resolve();
  }

  sweepAll(): void { for (const w of this.watchers.values()) w.signal('sweep'); }

  telemetry(mailboxId: string): WatcherTelemetry | null {
    return this.watchers.get(mailboxId)?.probe ?? null;
  }

  probe(mailboxId: string): WatcherProbe | null { return this.watchers.get(mailboxId)?.probe ?? null; }

  watched(): string[] { return [...this.watchers.keys()]; }

  restart(mailboxId: string): 'RESTARTED' | 'NOT_WATCHED' {
    const w = this.watchers.get(mailboxId);
    if (!w) return 'NOT_WATCHED';
    w.signal('restart');
    return 'RESTARTED';
  }

  session(mailboxId: string): ImapSession | null { return this.watchers.get(mailboxId)?.heldSession() ?? null; }

  /** ProcessWatchdog.registerLoop inputs (spec §6.4 "Süreç bekçisi": the IMAP watcher is a worker loop). Only a watcher
   *  that holds a session has pending work: a ladder wait of up to 6 h is not a stall. */
  hasPendingWork(): boolean {
    for (const w of this.watchers.values()) if (w.heldSession() !== null) return true;
    return false;
  }

  lastProgressMs(): number {
    let oldest = this.d.clock.monotonicMs();
    for (const w of this.watchers.values()) if (w.heldSession() !== null) oldest = Math.min(oldest, w.probe.lastProgressMono);
    return oldest;
  }

  /** The watchdog's rebuild: every held watcher without progress for 2 × WATCHER_LOOP_CADENCE_MS is abandoned (its session
   *  closed, its loop not awaited); the 1 s `mail.watchers` reconcile starts a fresh instance with a new client. */
  rebuild(): Promise<void> {
    const now = this.d.clock.monotonicMs();
    for (const [id, w] of this.watchers) {
      if (w.heldSession() !== null && now - w.probe.lastProgressMono > 2 * WATCHER_LOOP_CADENCE_MS) {
        this.watchers.delete(id);
        w.abandon();
        this.d.log('imap watcher rebuilt', { mailboxId: id, stalledMs: Math.round(now - w.probe.lastProgressMono) });
      }
    }
    return Promise.resolve();
  }

  async stopAll(): Promise<void> {
    const all = [...this.watchers.values()];
    this.watchers.clear();
    await Promise.all(all.map((w) => w.stop()));
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound/imap && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 13 tests, and `tsc` exits 0 — among them the three state-change cases ("writes mail.mailbox-state-changed for LANE_DOWN and VERIFY_FAILED on a credential rejection, and LANE_UP when a later login succeeds", "a session that comes up for a mailbox never seen down is no state change …", "keeps the state changes in memory while the database is down …"), LOGIN_CAP's single `LANE_DOWN`, "keeps the NOOP every 30 s while EXISTS wakes the IDLE more often …", "feeds the process watchdog …", Review Focus 5 ("a credential rejection climbs the login ladder …", "never logs in more than 12 times an hour …", "a connection the server closes during IDLE is reopened after the network ladder, never at once") and rule 12 ("watches exactly the ACTIVE BUSINESS mailboxes …"). The test advances the fake clock and lets real I/O callbacks run between steps (mailparser parses on streams).

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/inbound/imap services/mail/src/application/ports/mailbox-state-sink.port.ts services/mail/src/application/support/mailbox-state-writer.ts ../docs/v2/contracts.md
git commit -m "feat(v2-mail): IMAP watcher state machine with NOOP proof, ladders, the login budget and its lane state changes"
```

---

### Task 17: Supervision — the heartbeat checks and the tickers

Spec §9.1 (mail rows: imap-session, smtp-reachable, smtp-auth, outbound, mailbox, folder-sync, inbound-forward, retention), §9.2 (the heartbeat reads memory only, every second), §9.5; contracts §6.2(f) (the check names; the spec's heartbeat fields are their metric keys, D23), §6.2(c) ticker table, A9 (`mail.health-sample`, `mail.smtp-idle`). This is the "failure it reports for each outbound port" of PLAN-RULES 7: Postgres → `mail.db` (plan 01b standard checks, Task 19), NATS → `mail.bus` (the same standard checks: `bus.status()`, contracts §6.0(f)), the outbox relay → `mail.outbox`, the job runner → `mail.jobs`, the wall clock → `mail.clock-step`, SMTP → `smtp-reachable` / `smtp-auth` / `outbound`, IMAP → `imap-session` / `folder-sync`, the conversation (ack path) → `mail.inbound-forward`.

**Files:**
- Create: `v2/services/mail/src/adapters/inbound/health/mail-checks.ts`, `v2/services/mail/src/adapters/inbound/schedule/mail-tickers.ts`
- Test: `v2/services/mail/src/adapters/inbound/health/mail-checks.spec.ts`, `v2/services/mail/src/adapters/inbound/schedule/mail-tickers.spec.ts`

**Interfaces:**
- Consumes: `HealthRegistry` (`define<V>(spec): CheckHandle<V>`, `start()`, `stop()`, `evaluateAll(): HeartbeatCheck[]`), `type CheckHandle`, `type Evaluation`, `type SampleOutcome`, `startTicker(opts): Ticker`, `createLogger(opts)`, `type Logger` (plan 01b `@jeeta/platform`); `checkId(service, kind, subject)` (`@jeeta/contracts`); `imapSessionState` (Task 5); `WatcherSupervisor`, `MailboxStateWriter` (Task 16); `CheckSmtpUseCase`, `ReconcileForwardingUseCase`, `RecoverDispatchingUseCase`, `PruneMailUseCase` (Tasks 7–11).
- Produces: `class MailHealthChecks` with `syncMailboxes(boxes)`, `sample(): Promise<void>`, `recordReachability(mailboxId, check)`, `retentionOk(mono)`; `interface MailTicker extends Ticker { name; intervalMs; rebuild(): Promise<void> }`; `startMailTickers(d: MailTickerDeps): MailTicker[]`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/adapters/inbound/health/mail-checks.spec.ts`:

```ts
import { HealthRegistry } from '@jeeta/platform';
import { checkId } from '@jeeta/contracts';
import { mailWorld } from '../../../../test/support/mail-world';
import { BUSINESS_ID, mailboxRecord, PROBE_ID, probeMailboxRecord } from '../../../../test/support/fixtures';
import { MailboxStateWriter } from '../../../application/support/mailbox-state-writer';
import { WatcherSupervisor } from '../imap/watcher';
import { MailHealthChecks } from './mail-checks';

function rig() {
  const w = mailWorld();
  const registry = new HealthRegistry({ service: 'mail', clock: w.clock, scheduler: w.clock });
  const watchers = new WatcherSupervisor({ clock: w.clock, scheduler: w.clock, sleeper: w.clock, reader: w.reader, secrets: w.secrets, health: w.health,
    mailboxes: w.mailboxes, states: new MailboxStateWriter(w, () => undefined), sync: w.sync, tlsRejectUnauthorized: true, extraCaPem: null,
    log: () => undefined });
  const checks = new MailHealthChecks({ tenantId: w.settings.tenantId, clock: w.clock, registry, watchers, healthRepo: w.health, outbound: w.outbound, inbound: w.inbound });
  return { w, registry, watchers, checks };
}
const byName = (registry: HealthRegistry) => new Map(registry.evaluateAll().map((c) => [c.name, c]));

describe('MailHealthChecks (contracts §6.2(f): the heartbeat fields are the metric keys)', () => {
  it('defines the six per-mailbox checks for a BUSINESS mailbox and none for a PROBE mailbox', async () => {
    const { w, registry, watchers, checks } = rig();
    registry.start();
    checks.syncMailboxes([mailboxRecord(), probeMailboxRecord()]);
    await watchers.reconcile([mailboxRecord()]);
    await w.clock.advance(1000);
    const names = [...byName(registry).keys()];
    for (const n of ['imap-session', 'smtp-reachable', 'smtp-auth', 'outbound', 'mailbox', 'folder-sync']) {
      expect(names).toContain(checkId('mail', n, BUSINESS_ID));
      expect(names).not.toContain(checkId('mail', n, PROBE_ID));
    }
    expect(names).toEqual(expect.arrayContaining(['mail.inbound-forward', 'mail.retention']));
    await watchers.stopAll();
    await registry.stop();
  });

  it('imap-session is up while idling with a fresh NOOP proof and carries idle.state and loginsLastHour.imap', async () => {
    const { w, registry, watchers, checks } = rig();
    registry.start();
    checks.syncMailboxes([mailboxRecord()]);
    await watchers.reconcile([mailboxRecord()]);
    await w.clock.advance(1000);
    await checks.sample();
    const c = byName(registry).get(checkId('mail', 'imap-session', BUSINESS_ID));
    expect(c).toMatchObject({ state: 'up', metrics: { 'idle.state': 'idling', 'loginsLastHour.imap': 1 } });
    await watchers.stopAll();
    await registry.stop();
  });

  it('a push of a failed reachability check turns smtp-reachable down without any IO at heartbeat time', () => {
    const { registry, checks } = rig();
    checks.syncMailboxes([mailboxRecord()]);
    checks.recordReachability(BUSINESS_ID, { state: 'down', latencyMs: null, code: 'ECONNREFUSED', detail: null });
    expect(byName(registry).get(checkId('mail', 'smtp-reachable', BUSINESS_ID))).toMatchObject({ state: 'down', detail: 'ECONNREFUSED' });
  });
});
```

`v2/services/mail/src/adapters/inbound/schedule/mail-tickers.spec.ts`:

```ts
import { createLogger } from '@jeeta/platform';
import { mailWorld } from '../../../../test/support/mail-world';
import { mailboxRecord } from '../../../../test/support/fixtures';
import type { MailHealthChecks } from '../health/mail-checks';
import type { WatcherSupervisor } from '../imap/watcher';
import { startMailTickers } from './mail-tickers';

// The ticker table of contracts §6.2(c), driven by the fake clock (spec §13.1: never real timers).
function rig() {
  const w = mailWorld({ probe: false });
  w.mailboxes.rows.set(mailboxRecord().id, mailboxRecord());
  const calls: string[] = [];
  const watchers = { reconcile: () => { calls.push('reconcile'); return Promise.resolve(); }, sweepAll: () => { calls.push('sweep'); } } as unknown as WatcherSupervisor;
  const checks = { syncMailboxes: () => { calls.push('sync-checks'); }, recordReachability: () => { calls.push('reach'); }, sample: () => { calls.push('sample'); return Promise.resolve(); },
    retentionOk: () => { calls.push('retention-ok'); } } as unknown as MailHealthChecks;
  const tickers = startMailTickers({ tenantId: w.settings.tenantId, clock: w.clock, scheduler: w.clock, logger: createLogger({ service: 'mail', version: 't', level: 'error', sink: () => undefined }),
    mailboxes: w.mailboxes, watchers, checks, smtp: { reachability: () => { calls.push('reachability'); return Promise.resolve(null); }, authIfDue: () => { calls.push('auth'); return Promise.resolve('not-due'); } } as never,
    reconcile: { execute: () => { calls.push('reconcile-forward'); return Promise.resolve({ republished: 0, failed: 0 }); } } as never,
    recover: { queueGuard: () => { calls.push('queue-guard'); return Promise.resolve(0); } } as never,
    prune: { execute: () => { calls.push('prune'); return Promise.resolve({ ran: true, outbound: 0, inbound: 0, probeRunsSeen: 0 }); } } as never,
    closeIdleSmtp: () => { calls.push('smtp-idle'); return Promise.resolve(0); } });
  return { w, calls, tickers };
}
const count = (calls: string[], name: string) => calls.filter((c) => c === name).length;

describe('startMailTickers', () => {
  it('runs the watcher reconciliation and the health sample at once and every second', async () => {
    const { w, calls, tickers } = rig();
    await w.clock.advance(0);
    expect(count(calls, 'reconcile')).toBe(1);
    expect(count(calls, 'sample')).toBe(1);
    await w.clock.advance(3000);
    expect(count(calls, 'reconcile')).toBe(4);
    expect(count(calls, 'sync-checks')).toBe(4);
    await Promise.all(tickers.map((t) => t.stop()));
  });

  it('sweeps every 60 s, reconciles forwarding every 30 s, guards the queue and closes idle SMTP every 60 s, prunes at start', async () => {
    const { w, calls, tickers } = rig();
    await w.clock.advance(60_000);
    expect(count(calls, 'sweep')).toBe(1);
    expect(count(calls, 'reconcile-forward')).toBe(2);
    expect(count(calls, 'queue-guard')).toBe(1);
    expect(count(calls, 'smtp-idle')).toBe(1);
    expect(count(calls, 'prune')).toBe(1);
    expect(count(calls, 'retention-ok')).toBe(1);
    await Promise.all(tickers.map((t) => t.stop()));
  });

  it('names every ticker with its interval for the process watchdog, and rebuild() starts a stalled one again at once', async () => {
    const { w, calls, tickers } = rig();
    expect(tickers.map((t) => [t.name, t.intervalMs])).toEqual([
      ['mail.watchers', 1_000], ['mail.sweep', 60_000], ['mail.smtp-reachability', 60_000], ['mail.smtp-auth-check', 60_000],
      ['mail.forward-reconcile', 30_000], ['mail.queue-guard', 60_000], ['mail.retention', 3_600_000], ['mail.health-sample', 1_000],
      ['mail.smtp-idle', 60_000],
    ]);
    await w.clock.advance(0);
    expect(count(calls, 'sweep')).toBe(0);
    await tickers.find((t) => t.name === 'mail.sweep')?.rebuild();
    await w.clock.advance(0);
    expect(count(calls, 'sweep')).toBe(1);
    await w.clock.advance(60_000);
    expect(count(calls, 'sweep')).toBe(2);
    await Promise.all(tickers.map((t) => t.stop()));
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound/health src/adapters/inbound/schedule`   Expected: FAIL, 2 suites, `Cannot find module './mail-checks'` and `Cannot find module './mail-tickers'` (the tickers spec imports `mail-checks` as a type only).

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/inbound/health/mail-checks.ts`:

```ts
import type { HealthRegistry, CheckHandle, Evaluation, SampleOutcome } from '@jeeta/platform';
import type { Clock } from '@jeeta/kernel';
import { checkId } from '@jeeta/contracts';
import { imapSessionState } from '../../../domain/mailbox/ladders';
import { MAIL_LIMITS } from '../../../domain/mail-limits';
import type { InboundLedger } from '../../../application/ports/inbound-ledger.port';
import type { MailboxHealthRecord, MailboxHealthRepository } from '../../../application/ports/mailbox-health-repository.port';
import type { MailboxRecord } from '../../../application/ports/mailbox-repository.port';
import type { OutboundLedger } from '../../../application/ports/outbound-ledger.port';
import type { ServerCheck } from '../../../application/ports/mail-server-prober.port';
import type { WatcherSupervisor } from '../imap/watcher';

type Stats = Awaited<ReturnType<OutboundLedger['stats']>>;
type Counts = Awaited<ReturnType<InboundLedger['counts']>>;
const ageOf = (now: number, then: number | null): number | null => (then === null ? null : Math.max(0, Math.round(now - then)));
const hourCount = (xs: readonly Date[] | undefined, now: Date): number => (xs ?? []).filter((d) => d.getTime() > now.getTime() - 3_600_000).length;

/**
 * The mail heartbeat checks of contracts §6.2(f) (D23: the spec's heartbeat fields are their metric keys). The heartbeat
 * reads memory only (spec §9.2): the watcher probes, the board of K2 results, and the per-mailbox snapshot the
 * `mail.health-sample` ticker refreshes every second. A PROBE mailbox reports nothing.
 */
export class MailHealthChecks {
  private readonly handles = new Map<string, Array<CheckHandle<unknown>>>();
  private readonly mailboxes = new Map<string, MailboxRecord>();
  private readonly health = new Map<string, MailboxHealthRecord | null>();
  private readonly reach = new Map<string, CheckHandle<ServerCheck>>();
  /** Per-mailbox inbound counts (the `quarantined` metric of mail.mailbox:<id> is this mailbox's, not the tenant's). */
  private readonly boxCounts = new Map<string, Counts>();
  private retentionOkMono: number;

  constructor(private readonly d: { tenantId: string; clock: Clock; registry: HealthRegistry; watchers: WatcherSupervisor;
    healthRepo: MailboxHealthRepository; outbound: OutboundLedger; inbound: InboundLedger }) {
    this.retentionOkMono = d.clock.monotonicMs();
    d.registry.define<Counts>({ name: 'mail.inbound-forward', tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 900, sample: () => d.inbound.counts(d.tenantId, null) },
      evaluate: (o): Evaluation => (o.ok ? { state: o.value.forwardFailed > 0 ? 'down' : 'up', detail: o.value.forwardFailed > 0 ? 'FORWARD_FAILED' : null,
        metrics: { awaitingAck: o.value.awaitingAck, oldestAwaitingAckAgeMs: o.value.oldestAwaitingAckAgeMs, forwardFailed: o.value.forwardFailed }, ref: null }
        : { state: 'unknown', detail: o.error, metrics: {}, ref: null }) });
    d.registry.define<number>({ name: 'mail.retention', tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'memory', read: () => this.retentionOkMono },
      evaluate: (o) => {
        const age = o.ok ? Math.round(d.clock.monotonicMs() - o.value) : null;
        return { state: age !== null && age > 7_200_000 ? 'down' : 'up', detail: null, metrics: { lastOkAgeMs: age }, ref: null };
      } });
  }

  retentionOk(mono: number): void { this.retentionOkMono = mono; }

  recordReachability(mailboxId: string, c: ServerCheck): void {
    this.reach.get(mailboxId)?.record({ ok: true, value: c });
  }

  /** The 1 s sample behind the memory checks (no IO at heartbeat time). */
  async sample(): Promise<void> {
    for (const id of this.mailboxes.keys()) {
      this.health.set(id, await this.d.healthRepo.get(this.d.tenantId, id));
      this.boxCounts.set(id, await this.d.inbound.counts(this.d.tenantId, id));
    }
  }

  syncMailboxes(boxes: readonly MailboxRecord[]): void {
    const business = boxes.filter((m) => m.role === 'BUSINESS' && m.status === 'ACTIVE');
    const ids = new Set(business.map((m) => m.id));
    for (const [id, hs] of this.handles) if (!ids.has(id)) { hs.forEach((h) => h.remove()); this.handles.delete(id); this.mailboxes.delete(id); this.reach.delete(id); this.boxCounts.delete(id); this.health.delete(id); }
    for (const m of business) { this.mailboxes.set(m.id, m); if (!this.handles.has(m.id)) this.define(m.id); }
  }

  private define(id: string): void {
    const d = this.d;
    const r = d.registry;
    const mono = (): number => d.clock.monotonicMs();
    const session = r.define<null>({ name: checkId('mail', 'imap-session', id), tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'memory', read: () => null },
      evaluate: (): Evaluation => {
        const p = d.watchers.probe(id);
        const now = mono();
        if (p === null) return { state: 'unknown', detail: 'NOT_WATCHED', metrics: {}, ref: { service: 'mail', kind: 'mailbox', id } };
        const state = imapSessionState({ attempted: p.attempted, lastNoopFailed: p.lastNoopFailed, state: p.state, stateAgeMs: now - p.stateSinceMono, proofAgeMs: ageOf(now, p.proofMono) });
        return { state, detail: state === 'down' ? (p.lastNoopFailed ? 'NOOP_FAILED' : p.state) : null, ref: { service: 'mail', kind: 'mailbox', id },
          metrics: { 'idle.state': p.state, imapProofAgeMs: ageOf(now, p.proofMono), lastServerActivityAgeMs: ageOf(now, p.activityMono),
            lastDrainAgeMs: ageOf(now, p.drainMono), lastInboundAgeMs: ageOf(now, p.inboundMono),
            'loginsLastHour.imap': hourCount(this.health.get(id)?.imapLoginsAt, d.clock.wallNow()) } };
      } });
    const reach = r.define<ServerCheck>({ name: checkId('mail', 'smtp-reachable', id), tier: 'K2', readiness: false, cadenceMs: MAIL_LIMITS.smtpReachabilityIntervalMs,
      source: { kind: 'push' },
      evaluate: (o: SampleOutcome<ServerCheck>) => ({ state: o.ok ? o.value.state : 'unknown', detail: o.ok ? o.value.code : o.error,
        metrics: { smtpReachable: o.ok ? o.value.state : 'unknown' }, ref: null }) });
    this.reach.set(id, reach);
    const auth = r.define<null>({ name: checkId('mail', 'smtp-auth', id), tier: 'K2', readiness: false, cadenceMs: MAIL_LIMITS.smtpAuthCheckIntervalMs,
      source: { kind: 'memory', read: () => null },
      evaluate: () => {
        const h = this.health.get(id) ?? null;
        const state = h?.smtpAuthState ?? 'unknown';
        return { state, detail: null, metrics: { smtpAuth: state, 'loginsLastHour.smtp': hourCount(h?.smtpLoginsAt, d.clock.wallNow()) }, ref: null };
      } });
    const outbound = r.define<Stats>({ name: checkId('mail', 'outbound', id), tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 900, sample: () => d.outbound.stats(d.tenantId, id, d.clock.wallNow()) },
      evaluate: (o): Evaluation => {
        if (!o.ok) return { state: 'unknown', detail: o.error, metrics: {}, ref: null };
        const s = o.value;
        const down = s.failureStreak >= 3 || (s.oldestPendingAgeMs ?? 0) > 120_000;
        return { state: down ? 'down' : 'up', detail: down ? (s.failureStreak >= 3 ? 'FAILURE_STREAK' : 'PENDING_TOO_OLD') : null, ref: null,
          metrics: { 'outbound.pending': s.pending, oldestPendingAgeMs: s.oldestPendingAgeMs, unconfirmed: s.unconfirmed,
            lastSentAgeMs: s.lastSentAt ? Math.max(0, d.clock.wallNow().getTime() - s.lastSentAt.getTime()) : null, failureStreak: s.failureStreak } };
      } });
    const mailbox = r.define<null>({ name: checkId('mail', 'mailbox', id), tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'memory', read: () => null },
      evaluate: () => {
        const m = this.mailboxes.get(id);
        const paused = m?.pausedAt != null;
        return { state: paused ? 'unknown' : 'up', detail: paused ? m?.pauseReason ?? null : null, ref: null,
          metrics: { paused, quarantined: this.boxCounts.get(id)?.quarantined ?? 0, authResultsPresent: m?.authResultsPresent === true } };
      } });
    const folder = r.define<null>({ name: checkId('mail', 'folder-sync', id), tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'memory', read: () => null },
      evaluate: () => {
        const p = d.watchers.probe(id);
        const age = p?.lastResetMono == null ? null : Math.round(mono() - p.lastResetMono);
        const down = age !== null && age < MAIL_LIMITS.uidValidityResetSignalMs;
        return { state: down ? 'down' : 'up', detail: down ? 'UIDVALIDITY_RESET' : null, metrics: { lastSyncMode: p?.lastSyncMode ?? null, uidValidityResetAgeMs: age }, ref: null };
      } });
    this.handles.set(id, [session, reach, auth, outbound, mailbox, folder] as Array<CheckHandle<unknown>>);
  }
}
```

`v2/services/mail/src/adapters/inbound/schedule/mail-tickers.ts`:

```ts
import { startTicker, type Logger, type Ticker } from '@jeeta/platform';
import type { Clock, Scheduler } from '@jeeta/kernel';
import { MAIL_LIMITS } from '../../../domain/mail-limits';
import type { MailboxRepository } from '../../../application/ports/mailbox-repository.port';
import type { CheckSmtpUseCase } from '../../../application/use-cases/check-smtp.use-case';
import type { PruneMailUseCase } from '../../../application/use-cases/prune-mail.use-case';
import type { ReconcileForwardingUseCase } from '../../../application/use-cases/reconcile-forwarding.use-case';
import type { RecoverDispatchingUseCase } from '../../../application/use-cases/recover-dispatching.use-case';
import type { WatcherSupervisor } from '../imap/watcher';
import type { MailHealthChecks } from '../health/mail-checks';

export interface MailTickerDeps {
  tenantId: string; clock: Clock; scheduler: Scheduler; logger: Logger; mailboxes: MailboxRepository; watchers: WatcherSupervisor;
  smtp: CheckSmtpUseCase; reconcile: ReconcileForwardingUseCase; recover: RecoverDispatchingUseCase; prune: PruneMailUseCase;
  checks: MailHealthChecks; closeIdleSmtp: () => Promise<number>;
}

/** One ticker with what the process watchdog needs to judge and rebuild it (spec §6.4; contracts §3.5: "Tickers register
 *  with hasPendingWork = () => true"). `rebuild()` starts a fresh ticker at once and lets the stalled one go without
 *  awaiting its run (a run that never returns would block the rebuild). */
export interface MailTicker extends Ticker {
  readonly name: string;
  readonly intervalMs: number;
  rebuild(): Promise<void>;
}

/** The tickers of contracts §6.2(c) (self-rescheduling, monotonic, overlap-guarded; never @Cron). */
export function startMailTickers(d: MailTickerDeps): MailTicker[] {
  const base = { scheduler: d.scheduler, clock: d.clock, logger: d.logger };
  const active = () => d.mailboxes.list(d.tenantId, { role: 'BUSINESS', includeRemoved: false });
  const ticker = (name: string, intervalMs: number, run: (signal: AbortSignal) => Promise<void>, runImmediately = false): MailTicker => {
    let t = startTicker({ ...base, name, intervalMs, run, runImmediately });
    return {
      name, intervalMs,
      stop: () => t.stop(), lastRunAt: () => t.lastRunAt(), lastOkAt: () => t.lastOkAt(), overruns: () => t.overruns(),
      lastProgressMs: () => t.lastProgressMs(),
      rebuild: () => {
        const stalled = t;
        t = startTicker({ ...base, name, intervalMs, run, runImmediately: true });
        void stalled.stop().catch(() => undefined);
        d.logger.warn('ticker rebuilt', { ticker: name });
        return Promise.resolve();
      },
    };
  };
  return [
    ticker('mail.watchers', 1_000, async () => {
      const boxes = await active();
      await d.watchers.reconcile(boxes);
      d.checks.syncMailboxes(boxes);
    }, true),
    ticker('mail.sweep', MAIL_LIMITS.sweepIntervalMs, () => { d.watchers.sweepAll(); return Promise.resolve(); }),
    ticker('mail.smtp-reachability', MAIL_LIMITS.smtpReachabilityIntervalMs, async () => {
      for (const m of await active()) { const c = await d.smtp.reachability(m); if (c) d.checks.recordReachability(m.id, c); }
    }, true),
    ticker('mail.smtp-auth-check', 60_000, async () => {
      for (const m of await active()) await d.smtp.authIfDue(m);
    }),
    ticker('mail.forward-reconcile', 30_000, async () => { await d.reconcile.execute(d.tenantId); }),
    ticker('mail.queue-guard', 60_000, async () => { await d.recover.queueGuard(d.tenantId); }),
    ticker('mail.retention', 3_600_000, async () => {
      const r = await d.prune.execute();
      if (r.ran) d.checks.retentionOk(d.clock.monotonicMs());
    }, true),
    ticker('mail.health-sample', 1_000, () => d.checks.sample(), true),
    ticker('mail.smtp-idle', 60_000, async () => { await d.closeIdleSmtp(); }),
  ];
}
```

Apply the ticker rows of A9 to `docs/v2/contracts.md` if Task 10 has not already.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound/health src/adapters/inbound/schedule`   Expected: PASS, 2 suites, 6 tests.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/inbound/health services/mail/src/adapters/inbound/schedule
git commit -m "feat(v2-mail): heartbeat checks from memory and the mail tickers"
```

---

### Task 18: The bus edge — RPC responders, the conversation consumer, the job handlers

Spec §6.3 (commands idempotent, consumers deduped, admission before any handler), §7.3; contracts §2.3 (admission), §3.2 (`admitRequest`), §3.4 ("How every cmd handler uses it"), §5.3 (consumer `mail--conversation`), §6.2(c) (subject table, job kinds), A11 (one handler file).

**Files:**
- Create: `v2/services/mail/src/adapters/inbound/bus/reply.ts`, `mail-rpc.handlers.ts`, `conversation--mail.consumer.ts`; `v2/services/mail/src/adapters/inbound/jobs/mail-jobs.ts`
- Test: `mail-rpc.handlers.spec.ts`, `conversation--mail.consumer.spec.ts` (in `src/adapters/inbound/bus/`), `src/adapters/inbound/jobs/mail-jobs.spec.ts`

**Interfaces:**
- Consumes: `MessageBus.handle<S>(subject, handler: (req, call: RpcCall) => Promise<Result<RpcResponse<S>, AppError>>)`, `MessageBus.consume(consumer, handler, opts)`, `type EventHandler`, `PermanentEventError`, `type RpcCall { command; stepUpAt }`, `InMemoryBus`, `InMemoryBusNetwork` (plan 01b `@jeeta/bus`, re-exported by `@jeeta/test-kit`); `makeRequest`, `sendAttemptKey` (`@jeeta/contracts`); `type JobHandler`, `type JobRecord` (`@jeeta/persistence`); every use case of Tasks 7–11.
- Produces: `toAppError(e)`, `contextOf(req, call): UseCaseContext`, `replyOf(o: UowOutcome<T>, mode: { kind: 'stored' } | { kind: 'current'; current })`, `fromResult(r)`; `registerMailRpc(bus, u: MailRpcUseCases): Promise<BusSubscription[]>`; `MAIL_CONSUMER = 'mail--conversation'`, `conversationEventsHandler(u): EventHandler`, `consumeConversationEvents(bus, handler, gate)`; `mailJobHandlers(u): Record<'mail.dispatch' | 'mail.inbound-retry', JobHandler>`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/adapters/inbound/bus/mail-rpc.handlers.spec.ts`:

```ts
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/test-kit';
import { makeRequest, sendAttemptKey, type RpcRequest, type RpcSubject } from '@jeeta/contracts';
import { mailWorld } from '../../../../test/support/mail-world';
import { BUSINESS_ID, sendCommand, TENANT } from '../../../../test/support/fixtures';
import { ConnectMailboxUseCase } from '../../../application/use-cases/connect-mailbox.use-case';
import { MailboxQueriesUseCase } from '../../../application/use-cases/mailbox-queries.use-case';
import { PauseMailboxUseCase } from '../../../application/use-cases/pause-mailbox.use-case';
import { RecoverMailboxUseCase } from '../../../application/use-cases/recover-mailbox.use-case';
import { RetryInboundItemUseCase } from '../../../application/use-cases/retry-inbound-item.use-case';
import { SetProbeMarkerKeysUseCase } from '../../../application/use-cases/set-probe-marker-keys.use-case';
import { UpdateMailboxUseCase } from '../../../application/use-cases/update-mailbox.use-case';
import { VerifyMailboxUseCase } from '../../../application/use-cases/verify-mailbox.use-case';
import { registerMailRpc } from './mail-rpc.handlers';

// Unit lane over InMemoryBus (plan 01b: the same admitRequest as NATS). The caller is a second bus on the same network
// with the principal the RPC table allows (conversation for send, gateway for the operator commands).
async function rig() {
  const w = mailWorld();
  const network = new InMemoryBusNetwork();
  const mail = new InMemoryBus({ service: 'mail', tenantId: TENANT, clock: w.clock, scheduler: w.clock, network });
  const conversation = new InMemoryBus({ service: 'conversation', tenantId: TENANT, clock: w.clock, scheduler: w.clock, network });
  let reloaded = 0;
  await registerMailRpc(mail, { send: w.send, cancel: w.cancel, status: w.status, connect: new ConnectMailboxUseCase(w), update: new UpdateMailboxUseCase(w),
    verify: new VerifyMailboxUseCase(w), pause: new PauseMailboxUseCase(w), recover: new RecoverMailboxUseCase(w), retry: new RetryInboundItemUseCase(w),
    probeKeys: new SetProbeMarkerKeysUseCase(w), queries: new MailboxQueriesUseCase(w), onProbeKeysChanged: () => { reloaded++; return Promise.resolve(); } });
  const call = <S extends RpcSubject>(subject: S, data: RpcRequest<S>, key: string | null) => conversation.request(subject, makeRequest(subject, data, {
    id: w.ids.next(), occurredAt: w.clock.wallNowIso(), tenantId: TENANT, correlationId: w.ids.next(), causationId: null,
    actor: { kind: 'service', id: 'conversation' }, idempotencyKey: key, deadlineAt: new Date(w.clock.wallNow().getTime() + 5000).toISOString() }));
  return { w, call, reloaded: () => reloaded };
}

describe('registerMailRpc (contracts §6.2(c) subject table)', () => {
  it('v2.mail.cmd.send answers the current state, and a repeat with the same attempt key answers the same row', async () => {
    const { w, call } = await rig();
    const cmd = sendCommand({ replyToExternalMessageId: 'never@example.net' });
    const first = await call('v2.mail.cmd.send', cmd, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    const again = await call('v2.mail.cmd.send', cmd, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    expect(first.ok && first.value.turnId).toBe(cmd.turnId);
    expect(again).toEqual(first);
    expect(w.outbound.rows.size).toBe(1);
  });

  it('the same attempt key with a different request is COMMON_IDEMPOTENCY_MISMATCH', async () => {
    const { call } = await rig();
    const cmd = sendCommand({ replyToExternalMessageId: 'never@example.net' });
    await call('v2.mail.cmd.send', cmd, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    const changed = await call('v2.mail.cmd.send', { ...cmd, text: 'A different text.' }, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    expect(changed).toMatchObject({ ok: false, error: { code: 'COMMON_IDEMPOTENCY_MISMATCH' } });
  });

  it('queries answer without a key, and an unknown mailbox is MAIL_MAILBOX_NOT_FOUND', async () => {
    const { call } = await rig();
    expect(await call('v2.mail.q.send-status', { turnId: sendCommand().turnId }, null)).toEqual({ ok: true, value: { found: false } });
    expect(await call('v2.mail.q.mailbox-health', { mailboxId: BUSINESS_ID }, null)).toMatchObject({ ok: true, value: { mailboxId: BUSINESS_ID } });
    expect(await call('v2.mail.q.mailbox-health', { mailboxId: '0190a000-0000-7000-8000-0000000000ff' }, null))
      .toMatchObject({ ok: false, error: { code: 'MAIL_MAILBOX_NOT_FOUND' } });
  });
});
```

`v2/services/mail/src/adapters/inbound/bus/conversation--mail.consumer.spec.ts`:

```ts
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import { mailWorld } from '../../../../test/support/mail-world';
import { BUSINESS_ID, CONVERSATION_ID, TENANT } from '../../../../test/support/fixtures';
import { AckIngestedTurnUseCase } from '../../../application/use-cases/ack-ingested-turn.use-case';
import { EraseContactMailUseCase } from '../../../application/use-cases/erase-contact-mail.use-case';
import { conversationEventsHandler } from './conversation--mail.consumer';

const envelope = (type: EventType, data: unknown, id = '0190a000-0000-7000-8000-0000000000c9'): EventEnvelope<EventType> => ({ id, type, version: 1,
  occurredAt: '2026-10-02T00:00:00.000Z', tenantId: TENANT, correlationId: 'c', causationId: null, actor: { kind: 'service', id: 'conversation' }, data });

describe('the mail--conversation consumer (contracts §5.3)', () => {
  it('acks turn-ingested, skips a redelivery, and skips event types it does not own', async () => {
    const w = mailWorld();
    const handle = conversationEventsHandler({ ack: new AckIngestedTurnUseCase(w), erase: new EraseContactMailUseCase(w) });
    const ingested = envelope('conversation.turn-ingested', { channelAccountId: BUSINESS_ID, ledgerRef: { kind: 'inbound_item', id: '0190a000-0000-7000-8000-0000000000c8' },
      externalMessageId: 'x@example.net', turnId: '0190a000-0000-7000-8000-0000000000c7', conversationId: CONVERSATION_ID,
      contactId: '0190a000-0000-7000-8000-0000000000c6', duplicate: false });
    expect(await handle(ingested, { deliveryCount: 1 } as never)).toBeUndefined();
    expect(await handle(ingested, { deliveryCount: 2 } as never)).toBe('skip');
    expect(await handle(envelope('conversation.turn-settled', {}, '0190a000-0000-7000-8000-0000000000c5'), { deliveryCount: 1 } as never)).toBe('skip');
  });
});
```

`v2/services/mail/src/adapters/inbound/jobs/mail-jobs.spec.ts`:

```ts
import { ctx, mailWorld } from '../../../../test/support/mail-world';
import { sendCommand, TENANT } from '../../../../test/support/fixtures';
import { InboundRetryUseCase } from '../../../application/use-cases/inbound-retry.use-case';
import { mailJobHandlers } from './mail-jobs';

const job = (kind: string, payload: Record<string, unknown>) => ({ id: 'j1', tenantId: TENANT, kind, runAt: new Date('2026-10-02T00:00:00.000Z'),
  payload, dedupKey: null, attempts: 0, maxAttempts: 1, correlationId: 'c1', createdAt: new Date('2026-10-02T00:00:00.000Z') });

describe('mail job handlers (contracts §6.2(c) job kinds)', () => {
  it('mail.dispatch runs one attempt and is done even when the attempt failed (mail never retries a send)', async () => {
    const w = mailWorld();
    w.inbound.rows.clear();
    await w.send.execute(sendCommand({ replyToExternalMessageId: 'unknown@example.net' }), ctx());
    const h = mailJobHandlers({ dispatch: w.dispatch, retry: new InboundRetryUseCase(w, w.examine), ids: w.ids, clock: w.clock });
    const row = [...w.outbound.rows.values()][0];
    expect(await h['mail.dispatch']?.(job('mail.dispatch', { outboundMailId: row?.id, attemptNo: 1 }), new AbortController().signal)).toEqual({ kind: 'done' });
    expect(await h['mail.dispatch']?.(job('mail.dispatch', { outboundMailId: 7 }), new AbortController().signal)).toEqual({ kind: 'fail', error: 'BAD_PAYLOAD' });
  });

  it('mail.inbound-retry reschedules a minute from now (not from the job\'s runAt) while no IMAP session is held', async () => {
    const w = mailWorld();
    await w.clock.advance(3_600_000);   // the job runs an hour late
    const h = mailJobHandlers({ dispatch: w.dispatch, retry: new InboundRetryUseCase(w, w.examine), ids: w.ids, clock: w.clock });
    w.inbound.rows.set('0190a000-0000-7000-8000-00000000bb01', { ...(await (async () => {
      await w.inbound.open({} as never, { id: '0190a000-0000-7000-8000-00000000bb01', tenantId: TENANT, mailboxId: '0190a000-0000-7000-8000-0000000000b1',
        folder: 'INBOX', uidValidity: 7, uid: 3, dedupKey: 'r@example.net', messageId: 'r@example.net', syncMode: 'CONTINUE', source: 'imap-idle',
        receivedAt: new Date('2026-10-01T23:00:00.000Z'), correlationId: 'c', fromAddress: null, fromAddressNorm: null, fromName: null, subject: null });
      const r = w.inbound.rows.get('0190a000-0000-7000-8000-00000000bb01');
      if (!r) throw new Error('no row');
      return r;
    })()), state: 'FAILED' });
    const out = await h['mail.inbound-retry']?.(job('mail.inbound-retry', { inboundItemId: '0190a000-0000-7000-8000-00000000bb01' }), new AbortController().signal);
    expect(out).toEqual({ kind: 'reschedule', runAt: new Date('2026-10-02T01:01:00.000Z') });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound/bus src/adapters/inbound/jobs`   Expected: FAIL, 3 suites, `Cannot find module './mail-rpc.handlers'`, `'./conversation--mail.consumer'`, `'./mail-jobs'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/adapters/inbound/bus/reply.ts`:

```ts
import { domainError, err, ok, type DomainError, type Result } from '@jeeta/kernel';
import type { AppError, ErrorCode, RequestEnvelope } from '@jeeta/contracts';
import type { RpcCall } from '@jeeta/bus';
import type { UowOutcome } from '@jeeta/persistence';
import type { UseCaseContext } from '../../../application/use-case-context';

export function toAppError(e: DomainError): AppError {
  return { code: e.code as ErrorCode, message: e.message, retriable: e.retriable, ...(e.details ? { details: { ...e.details } } : {}) };
}

/** The UseCaseContext of one request (contracts §2.3 rule 7, §3.4 "How every cmd handler uses it"). */
export function contextOf(req: RequestEnvelope, call: RpcCall | null): UseCaseContext {
  return {
    tenantId: req.tenantId, actor: req.actor, correlationId: req.correlationId, causationId: req.id,
    ...(call?.command ? { command: { ...call.command, tenantId: req.tenantId } } : {}),
    stepUpAt: call?.stepUpAt ?? null,
  };
}

/** UowOutcome → reply (contracts §3.4): ran → value; replayed → the stored reply ('stored') or `current()` ('current');
 *  mismatch → COMMON_IDEMPOTENCY_MISMATCH; aborted → its DomainError. */
export async function replyOf<T>(o: UowOutcome<T>, mode: { kind: 'stored' } | { kind: 'current'; current: () => Promise<T | null> }): Promise<Result<T, AppError>> {
  switch (o.kind) {
    case 'ran': return ok(o.value);
    case 'replayed-command': {
      if (mode.kind === 'stored') return ok(o.response as T);
      const now = await mode.current();
      return now === null ? err(toAppError(domainError('COMMON_INTERNAL', 'replayed command lost its row', { retriable: true }))) : ok(now);
    }
    case 'idempotency-mismatch': return err(toAppError(domainError('COMMON_IDEMPOTENCY_MISMATCH', 'same key, different request')));
    case 'aborted': return err(toAppError(o.error));
    case 'duplicate-event': return err(toAppError(domainError('COMMON_INTERNAL', 'unexpected duplicate-event outcome')));
  }
}

export function fromResult<T>(r: Result<T, DomainError>): Result<T, AppError> {
  return r.ok ? r : err(toAppError(r.error));
}
```

`v2/services/mail/src/adapters/inbound/bus/mail-rpc.handlers.ts`:

```ts
import { ok } from '@jeeta/kernel';
import type { BusSubscription, MessageBus } from '@jeeta/bus';
import type { CancelSendUseCase } from '../../../application/use-cases/cancel-send.use-case';
import type { ConnectMailboxUseCase } from '../../../application/use-cases/connect-mailbox.use-case';
import type { GetSendStatusUseCase } from '../../../application/use-cases/get-send-status.use-case';
import type { MailboxQueriesUseCase } from '../../../application/use-cases/mailbox-queries.use-case';
import type { PauseMailboxUseCase } from '../../../application/use-cases/pause-mailbox.use-case';
import type { RecoverMailboxUseCase } from '../../../application/use-cases/recover-mailbox.use-case';
import type { RetryInboundItemUseCase } from '../../../application/use-cases/retry-inbound-item.use-case';
import type { SendMailUseCase } from '../../../application/use-cases/send-mail.use-case';
import type { SetProbeMarkerKeysUseCase } from '../../../application/use-cases/set-probe-marker-keys.use-case';
import type { UpdateMailboxUseCase } from '../../../application/use-cases/update-mailbox.use-case';
import type { VerifyMailboxUseCase } from '../../../application/use-cases/verify-mailbox.use-case';
import { contextOf, fromResult, replyOf } from './reply';

export interface MailRpcUseCases {
  send: SendMailUseCase; cancel: CancelSendUseCase; status: GetSendStatusUseCase; connect: ConnectMailboxUseCase;
  update: UpdateMailboxUseCase; verify: VerifyMailboxUseCase; pause: PauseMailboxUseCase; recover: RecoverMailboxUseCase;
  retry: RetryInboundItemUseCase; probeKeys: SetProbeMarkerKeysUseCase; queries: MailboxQueriesUseCase;
  /** Called after set-probe-marker-keys so the verifier's in-memory ring is current. */
  onProbeKeysChanged: () => Promise<unknown>;
}

/**
 * Every v2.mail.cmd.* / v2.mail.q.* responder (contracts §5.8 rows; §6.2(c) table). Admission (schema, tenant, actor,
 * deadline, step-up, idempotency-key shape) is done by MessageBus.handle via admitRequest before any of these run
 * (contracts §2.3); v2.mail.cmd.dlq-redrive is served by MessageBus.serveDlqRedrive() (plan 01b).
 */
export async function registerMailRpc(bus: MessageBus, u: MailRpcUseCases): Promise<BusSubscription[]> {
  return Promise.all([
    bus.handle('v2.mail.cmd.send', async (req, call) => replyOf(await u.send.execute(req.data, contextOf(req, call)),
      { kind: 'current', current: () => u.status.current(req.tenantId, req.data.turnId) })),
    bus.handle('v2.mail.cmd.cancel-send', async (req, call) => replyOf(await u.cancel.execute(req.data.turnId, contextOf(req, call)),
      { kind: 'current', current: async () => { const s = await u.status.current(req.tenantId, req.data.turnId); return s === null ? null : { cancelled: false, status: s }; } })),
    bus.handle('v2.mail.cmd.connect-mailbox', async (req, call) => replyOf(await u.connect.execute(req.data, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.update-mailbox', async (req, call) => replyOf(await u.update.execute(req.data, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.verify-mailbox', async (req, call) => replyOf(await u.verify.execute(req.data.mailboxId, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.pause-mailbox', async (req, call) => replyOf(await u.pause.pause(req.data.mailboxId, req.data.note, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.resume-mailbox', async (req, call) => replyOf(await u.pause.resume(req.data.mailboxId, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.recover-mailbox', async (req, call) => replyOf(await u.recover.execute(req.data.mailboxId, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.retry-inbound-item', async (req, call) => replyOf(await u.retry.execute(req.data.itemId, contextOf(req, call)), { kind: 'stored' })),
    bus.handle('v2.mail.cmd.set-probe-marker-keys', async (req, call) => {
      const r = await replyOf(await u.probeKeys.execute(req.data, contextOf(req, call)), { kind: 'stored' });
      await u.onProbeKeysChanged();
      return r;
    }),
    bus.handle('v2.mail.q.mailboxes', async (req) => ok(await u.queries.mailboxes(req.tenantId, req.data))),
    bus.handle('v2.mail.q.mailbox-health', async (req) => fromResult(await u.queries.health(req.tenantId, req.data.mailboxId))),
    bus.handle('v2.mail.q.ledger', async (req) => ok(await u.queries.ledger(req.tenantId, req.data))),
    bus.handle('v2.mail.q.send-status', async (req) => ok(await u.status.execute(req.tenantId, req.data.turnId))),
  ]);
}
```

`v2/services/mail/src/adapters/inbound/bus/conversation--mail.consumer.ts`:

```ts
import type { ConsumerSubscription, EventHandler, MessageBus } from '@jeeta/bus';
import { PermanentEventError } from '@jeeta/bus';
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { AckIngestedTurnUseCase } from '../../../application/use-cases/ack-ingested-turn.use-case';
import type { EraseContactMailUseCase } from '../../../application/use-cases/erase-contact-mail.use-case';

export const MAIL_CONSUMER = 'mail--conversation' as const;

/** Durable `mail--conversation` (contracts §5.3): conversation.turn-ingested → AckIngestedTurn (acks whose ledgerRef is not an
 *  inbound_item are skipped); conversation.contact-erased → EraseContactMail; nothing else. Pulls only while mail.db is up. */
export function conversationEventsHandler(u: { ack: AckIngestedTurnUseCase; erase: EraseContactMailUseCase }): EventHandler {
  return async (event) => {
    if (event.type === 'conversation.turn-ingested') {
      const o = await u.ack.execute(event as EventEnvelope<'conversation.turn-ingested', EventData<'conversation.turn-ingested'>>, MAIL_CONSUMER);
      return o.kind === 'duplicate-event' ? 'skip' : undefined;
    }
    if (event.type === 'conversation.contact-erased') {
      const o = await u.erase.execute(event as EventEnvelope<'conversation.contact-erased', EventData<'conversation.contact-erased'>>, MAIL_CONSUMER);
      if (o.kind === 'aborted') throw new PermanentEventError(o.error.code.replace(/[^A-Z0-9_]/g, '_'), o.error.message);
      return o.kind === 'duplicate-event' ? 'skip' : undefined;
    }
    return 'skip';
  };
}

export function consumeConversationEvents(bus: MessageBus, handler: EventHandler, gate: () => boolean): Promise<ConsumerSubscription> {
  return bus.consume(MAIL_CONSUMER, handler, { concurrency: 1, gate });
}
```

`v2/services/mail/src/adapters/inbound/jobs/mail-jobs.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { JobHandler } from '@jeeta/persistence';
import type { DispatchMailUseCase } from '../../../application/use-cases/dispatch-mail.use-case';
import type { InboundRetryUseCase } from '../../../application/use-cases/inbound-retry.use-case';

/** Job kinds of the mail service (contracts §6.2(c) table): `mail.dispatch` (maxAttempts 1: mail never retries a send)
 *  and `mail.inbound-retry`. */
export function mailJobHandlers(u: { dispatch: DispatchMailUseCase; retry: InboundRetryUseCase; ids: IdGenerator; clock: Clock }): Record<string, JobHandler> {
  return {
    'mail.dispatch': async (job, signal) => {
      const outboundMailId = typeof job.payload['outboundMailId'] === 'string' ? job.payload['outboundMailId'] : null;
      const attemptNo = typeof job.payload['attemptNo'] === 'number' ? job.payload['attemptNo'] : null;
      if (outboundMailId === null || attemptNo === null) return { kind: 'fail', error: 'BAD_PAYLOAD' };
      await u.dispatch.execute({ tenantId: job.tenantId, outboundMailId, attemptNo, correlationId: job.correlationId ?? u.ids.next() }, signal);
      return { kind: 'done' };
    },
    'mail.inbound-retry': async (job) => {
      const id = typeof job.payload['inboundItemId'] === 'string' ? job.payload['inboundItemId'] : null;
      if (id === null) return { kind: 'fail', error: 'BAD_PAYLOAD' };
      const r = await u.retry.execute(job.tenantId, id);
      // a minute from NOW: a job that ran late must not be rescheduled into the past (a busy loop while no session is held)
      return r === 'no-session' ? { kind: 'reschedule', runAt: new Date(u.clock.wallNow().getTime() + 60_000) } : { kind: 'done' };
    },
  };
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/adapters/inbound && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 6 suites, 25 tests (the watcher's 13, the checks' and the tickers' 3 each, the responders' 3, the consumer's 1, the jobs' 2); `tsc` exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/adapters/inbound/bus services/mail/src/adapters/inbound/jobs ../docs/v2/contracts.md
git commit -m "feat(v2-mail): RPC responders, the conversation consumer and the job handlers"
```

---
### Task 19: The composition root, the NestJS edge, the image and the compose entries — with the component test

Spec §6.1 (wiring only in the composition root), §6.4 (start order, graceful stop within the budget), §9.2 (heartbeat every second), §12.1 (compose, one-shot migrate step), §10.2 / T18 (secrets are 0400 files); contracts §3.5 "Composition order", §6.2(g) (HTTP: `/health/live`, `/health/ready`, `/metrics` only), §9.3 (`configureMailApp(config, overrides?)`), §9.5 (the template followed literally: uid 10120, port 4120, `stop_grace_period` 55 s = `SHUTDOWN_BUDGET_MS.mail` 50 s + `STOP_GRACE_EXTRA_MS` 5 s), §9.6, §11 b.10.

**Files:**
- Create: `v2/services/mail/src/composition/wiring.ts`, `app.module.ts`, `main.ts`
- Create: `v2/services/mail/test/support/mail-app-rig.ts`
- Create: `v2/services/mail/Dockerfile`
- Modify: `v2/deploy/compose/compose.yaml`
- Test: `v2/services/mail/test/component/mail.component.spec.ts`

**Interfaces:**
- Consumes: from plan 01b — `createNatsBus`, `type NatsMessageBus`, `BusCommandClient`, `HeartbeatPublisher`, `OutboxRelay` (`@jeeta/bus-nats`); `PrismaUnitOfWork`, `PgOutboxStore`, `OutboxEventSink`, `PgJobQueue`, `JobRunner`, `PgExclusiveLock`, `PgAuditLog`, `PgConsumedEvents`, `PgProcessedCommands`, `pgPing`, `probeFreshPg` (`@jeeta/persistence-pg`); `ClockStepDetector`, `GracefulShutdown`, `HealthRegistry`, `MetricsRegistry`, `ProcessWatchdog`, `createLogger`, `readSecretFile`, `readSecretFileBytes`, `registerStandardChecks`, `runWithContext`, `startTicker`, `PlatformModule.forRoot`, `bootstrapService`, `loadConfig` (`@jeeta/platform`); `SystemClock`, `RealScheduler`, `RealSleeper`, `UuidV7Generator` (`@jeeta/kernel`); `HEARTBEAT_INTERVAL_MS` (`@jeeta/contracts`); `WatcherSupervisor.{hasPendingWork,lastProgressMs,rebuild}`, `WATCHER_LOOP_CADENCE_MS`, `MailboxStateWriter` (Task 16; wired as the watchers' `states`, logging through `logger.warn`); `createPrismaClient(connectionString, { max, schema? })` (Task 1, A7); `MailTicker` (Task 17); every adapter and use case of Tasks 1–18. The compose services `postgres`, `nats`, `nats-provision` and the network `jeeta-v2` (plan 01b).
- Produces: `interface MailOverrides { clock?; ids?; bus?; prisma?; databaseUrl?; secretKeys?; transport?; reader?; dns?; permit?; halted?; logSink? }`, `interface MailApp { deps; registry; metrics; watchdog; shutdown; logger; watchers; relay; jobs; startedAt; version; start(); stop() }`, `configureMailApp(config: MailEnv, o?: MailOverrides): MailApp`; `buildAppModule(app: MailApp): Type<unknown>`; the images `jeeta-v2/mail` (`runtime`) and `jeeta-v2/mail-migrate` (`migrate`); `startMailAppRig(io): Promise<MailAppRig>`, `TEST_KEY_RING`.

The start order inside `start()` follows contracts §3.5: standard checks → RPC responders → the consumer (gated on `mail.db`) → the DLQ redrive responder → the probe-marker ring → `RecoverDispatching.atStartup` (before the job runner and the watchers) → clock-step detector, registry, relay, job runner → tickers → the watchdog's loops (outbox relay, job runner, IMAP watchers, every ticker, heartbeat — spec §6.4) and dependencies (`bootstrapService` starts the watchdog in `main.ts`, so the component lane runs without its worker thread) → heartbeat; shutdown phases stop intake (tickers, watchers), drain (jobs, relay), then close (SMTP sessions, heartbeat, bus, database).

- [ ] **Step 1: Write the failing test**

`v2/services/mail/test/support/mail-app-rig.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork, createTestSchema, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { makeRequest, type AppError, type RpcRequest, type RpcResponse, type RpcSubject, type ServiceName } from '@jeeta/contracts';
import type { Result } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import type { MailboxRecord } from '../../src/application/ports/mailbox-repository.port';
import type { DnsResolver } from '../../src/application/ports/dns-resolver.port';
import type { MailTransport } from '../../src/application/ports/mail-transport.port';
import type { MailboxReader } from '../../src/application/ports/mailbox-reader.port';
import { MailEnvSchema } from '../../src/composition/config';
import { configureMailApp, type MailApp } from '../../src/composition/wiring';
import { FakeDns } from '../fakes/dns-resolver.fake';
import { FakeSendPermit, FakeSendsHalted } from '../fakes/send-fence.fake';
import { SERVICE_DIR } from './pg-lane';
import { TENANT } from './fixtures';

export const TEST_KEY_RING = `test-1:${Buffer.alloc(32, 7).toString('base64')}`;

/** The whole mail service in one process (component lane, contracts §9.3): real Postgres schema, InMemoryBus network,
 *  FakeClock, and the IO ports the caller chooses (fakes or the real SMTP/IMAP adapters against GreenMail). */
export interface MailAppRig {
  app: MailApp; clock: FakeClock; prisma: PrismaClient; network: InMemoryBusNetwork; permit: FakeSendPermit; halted: FakeSendsHalted;
  call<S extends RpcSubject>(as: ServiceName, subject: S, data: RpcRequest<S>, idempotencyKey: string | null): Promise<Result<RpcResponse<S>, AppError>>;
  seedMailbox(m: MailboxRecord, passwords: { smtpPassword: string; imapPassword: string } | null): Promise<void>;
  outboxTypes(): Promise<string[]>;
  settle(ms?: number): Promise<void>;
  dispose(): Promise<void>;
}

export async function startMailAppRig(io: { transport: MailTransport; reader: MailboxReader; dns?: DnsResolver; allowPrivateHosts?: boolean }): Promise<MailAppRig> {
  const pg: PgContainer = await startPostgres();
  const schema: TestSchema = await createTestSchema(pg, { service: 'mail', serviceDir: SERVICE_DIR });
  const prisma = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
  const clock = new FakeClock();
  const network = new InMemoryBusNetwork();
  const bus = new InMemoryBus({ service: 'mail', tenantId: TENANT, clock, scheduler: clock, network });
  const permit = new FakeSendPermit();
  const halted = new FakeSendsHalted();
  const config = MailEnvSchema.parse({ NODE_ENV: 'test', TENANT_ID: TENANT, NATS_URL: 'nats://127.0.0.1:4222', NATS_NKEY_SEED_FILE: '/dev/null',
    DATABASE_URL_FILE: '/dev/null', MAIL_SECRET_KEYS_FILE: '/dev/null', MAIL_ALLOW_PRIVATE_HOSTS: io.allowPrivateHosts ? 'true' : 'false',
    MAIL_TLS_REJECT_UNAUTHORIZED: 'false', MAIL_INTERNAL_ADDRESSES: 'ops@example.com' });
  const app = configureMailApp(config, { clock, bus, prisma, databaseUrl: schema.runtimeUrl, secretKeys: TEST_KEY_RING, transport: io.transport,
    reader: io.reader, dns: io.dns ?? new FakeDns(), permit, halted, logSink: () => undefined });
  const buses = new Map<ServiceName, InMemoryBus>();
  const busOf = (s: ServiceName): InMemoryBus => {
    let b = buses.get(s);
    if (!b) { b = new InMemoryBus({ service: s, tenantId: TENANT, clock, scheduler: clock, network }); buses.set(s, b); }
    return b;
  };
  const settle = async (ms = 0): Promise<void> => {
    await clock.advance(ms);
    for (let i = 0; i < 10; i++) { await new Promise((r) => setTimeout(r, 10)); await clock.advance(0); }
  };
  await app.start();
  return {
    app, clock, prisma, network, permit, halted, settle,
    call: <S extends RpcSubject>(as: ServiceName, subject: S, data: RpcRequest<S>, idempotencyKey: string | null) => busOf(as).request(subject, makeRequest(subject, data, {
      id: app.deps.ids.next(), occurredAt: clock.wallNowIso(), tenantId: TENANT, correlationId: app.deps.ids.next(), causationId: null,
      actor: as === 'gateway' ? { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: Math.floor(clock.wallNow().getTime() / 1000) }
        : { kind: 'service', id: as }, idempotencyKey, deadlineAt: new Date(clock.wallNow().getTime() + 30_000).toISOString() })),
    seedMailbox: async (m, passwords) => {
      const r = await app.deps.uow.run(async (tx: TxHandle) => {
        await app.deps.mailboxes.insert(tx, m);
        if (passwords) await app.deps.secrets.put(tx, TENANT, m.id, passwords);
      });
      if (r.kind !== 'ran') throw new Error(`seed failed: ${r.kind}`);
    },
    outboxTypes: async () => (await prisma.outboxEvent.findMany({ orderBy: { createdAt: 'asc' } })).map((e) => e.type),
    dispose: async () => { await app.stop(); await prisma.$disconnect(); await schema.drop(); await pg.stop(); },
  };
}
```

`v2/services/mail/test/component/mail.component.spec.ts`:

```ts
import type { Heartbeat } from '@jeeta/contracts';
import { checkId, sendAttemptKey } from '@jeeta/contracts';
import { InMemoryBus } from '@jeeta/test-kit';
import { FakeMailTransport } from '../fakes/mail-transport.fake';
import { FakeMailboxReader } from '../fakes/mailbox-reader.fake';
import { BUSINESS_ID, mailboxRecord, probeMailboxRecord, rawMessage, sendCommand, TENANT } from '../support/fixtures';
import { startMailAppRig, type MailAppRig } from '../support/mail-app-rig';

// Component lane (contracts §9.3): the composed service, real Postgres, InMemoryBus, FakeClock, fake SMTP/IMAP.
describe('mail service component', () => {
  let rig: MailAppRig;
  const transport = new FakeMailTransport();
  const reader = new FakeMailboxReader();
  beforeAll(async () => {
    rig = await startMailAppRig({ transport, reader });
    await rig.seedMailbox(mailboxRecord(), { smtpPassword: 'test-smtp', imapPassword: 'test-imap' });
    await rig.seedMailbox(probeMailboxRecord(), null);
    await rig.settle(1000);
  }, 180_000);
  afterAll(async () => { await rig.dispose(); });

  it('opens exactly one IMAP connection, for the BUSINESS mailbox, never for the PROBE row (fitness rule 12)', () => {
    expect(reader.opened.map((e) => e.user)).toEqual(['sales@example.com']);
    expect(rig.app.watchers.telemetry(BUSINESS_ID)?.state).toBe('idling');
  });

  it('an arriving mail becomes mail.inbound-received in the outbox; a reply to it is sent once and settles SENT', async () => {
    reader.inbox().add(rawMessage(), rig.clock.wallNow());
    reader.sessions.at(-1)?.notifyExists();
    await rig.settle(100);
    expect(await rig.outboxTypes()).toContain('mail.inbound-received');
    const cmd = sendCommand();
    const reply = await rig.call('conversation', 'v2.mail.cmd.send', cmd, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    expect(reply).toMatchObject({ ok: true, value: { phase: 'QUEUED' } });
    await rig.settle(2000);
    expect(transport.sent).toHaveLength(1);
    expect((await rig.call('conversation', 'v2.mail.q.send-status', { turnId: cmd.turnId }, null)))
      .toMatchObject({ ok: true, value: { found: true, status: { phase: 'SETTLED', outcome: { status: 'SENT' } } } });
    expect(await rig.outboxTypes()).toContain('mail.send-settled');
  });

  it('publishes a heartbeat every second with the mail checks, from memory only', async () => {
    const monitor = new InMemoryBus({ service: 'monitor', tenantId: TENANT, clock: rig.clock, scheduler: rig.clock, network: rig.network });
    const beats: Heartbeat[] = [];
    await monitor.subscribeHeartbeats((h) => { beats.push(h); });
    await rig.settle(2000);
    const last = beats.filter((b) => b.service === 'mail').at(-1);
    expect(last?.checks.map((c) => c.name)).toEqual(expect.arrayContaining(['mail.db', 'mail.inbound-forward', checkId('mail', 'imap-session', BUSINESS_ID)]));
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component`   Expected: FAIL with `Cannot find module '../../src/composition/wiring' from 'test/support/mail-app-rig.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/composition/wiring.ts`:

```ts
import { hostname } from 'node:os';
import { readFileSync } from 'node:fs';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler, type Sleeper } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import { BusCommandClient, HeartbeatPublisher, OutboxRelay, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import {
  JobRunner, OutboxEventSink, PgAuditLog, PgConsumedEvents, PgExclusiveLock, PgJobQueue, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork,
  pgPing, probeFreshPg,
} from '@jeeta/persistence-pg';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import {
  ClockStepDetector, GracefulShutdown, HealthRegistry, MetricsRegistry, ProcessWatchdog, createLogger, readSecretFile, readSecretFileBytes,
  registerStandardChecks, runWithContext, type Logger,
} from '@jeeta/platform';
import { HEARTBEAT_INTERVAL_MS } from '@jeeta/contracts';
import type { MailDeps } from '../application/mail-deps';
import { KeyedMutex } from '../application/support/keyed-mutex';
import { MailboxStateWriter } from '../application/support/mailbox-state-writer';
import { AckIngestedTurnUseCase } from '../application/use-cases/ack-ingested-turn.use-case';
import { CancelSendUseCase } from '../application/use-cases/cancel-send.use-case';
import { CheckSmtpUseCase } from '../application/use-cases/check-smtp.use-case';
import { ConnectMailboxUseCase } from '../application/use-cases/connect-mailbox.use-case';
import { DispatchMailUseCase } from '../application/use-cases/dispatch-mail.use-case';
import { EraseContactMailUseCase } from '../application/use-cases/erase-contact-mail.use-case';
import { ExamineMessageUseCase } from '../application/use-cases/examine-message.use-case';
import { GetSendStatusUseCase } from '../application/use-cases/get-send-status.use-case';
import { InboundRetryUseCase } from '../application/use-cases/inbound-retry.use-case';
import { MailboxQueriesUseCase } from '../application/use-cases/mailbox-queries.use-case';
import { PauseMailboxUseCase } from '../application/use-cases/pause-mailbox.use-case';
import { PruneMailUseCase } from '../application/use-cases/prune-mail.use-case';
import { ReconcileForwardingUseCase } from '../application/use-cases/reconcile-forwarding.use-case';
import { RecoverDispatchingUseCase } from '../application/use-cases/recover-dispatching.use-case';
import { RecoverMailboxUseCase } from '../application/use-cases/recover-mailbox.use-case';
import { RetryInboundItemUseCase } from '../application/use-cases/retry-inbound-item.use-case';
import { SendMailUseCase } from '../application/use-cases/send-mail.use-case';
import { SetProbeMarkerKeysUseCase } from '../application/use-cases/set-probe-marker-keys.use-case';
import { SyncFolderUseCase } from '../application/use-cases/sync-folder.use-case';
import { UpdateMailboxUseCase } from '../application/use-cases/update-mailbox.use-case';
import { VerifyMailboxUseCase } from '../application/use-cases/verify-mailbox.use-case';
import { conversationEventsHandler, consumeConversationEvents } from '../adapters/inbound/bus/conversation--mail.consumer';
import { registerMailRpc } from '../adapters/inbound/bus/mail-rpc.handlers';
import { MailHealthChecks } from '../adapters/inbound/health/mail-checks';
import { WATCHER_LOOP_CADENCE_MS, WatcherSupervisor } from '../adapters/inbound/imap/watcher';
import { mailJobHandlers } from '../adapters/inbound/jobs/mail-jobs';
import { startMailTickers, type MailTicker } from '../adapters/inbound/schedule/mail-tickers';
import { BusHopMarks } from '../adapters/outbound/bus/hop-marks.adapter';
import { BusSendPermit, KvSendsHalted } from '../adapters/outbound/bus/send-fence.adapter';
import { RingMailHasher } from '../adapters/outbound/crypto/mail-hasher.adapter';
import { RingProbeMarkerVerifier } from '../adapters/outbound/crypto/probe-marker-verifier.adapter';
import { NodeDnsResolver } from '../adapters/outbound/dns/dns-resolver.adapter';
import { ImapFlowMailboxReader } from '../adapters/outbound/imap/imap-session.adapter';
import { MemoryServerCheckBoard } from '../adapters/outbound/memory/server-check-board.adapter';
import { MailparserParser } from '../adapters/outbound/parser/mailparser.adapter';
import { PgCursorRepository } from '../adapters/outbound/persistence/cursor.pg';
import { PgErasureTombstones } from '../adapters/outbound/persistence/erasure-tombstones.pg';
import { PgInboundLedger } from '../adapters/outbound/persistence/inbound-ledger.pg';
import { PgMailboxHealthRepository } from '../adapters/outbound/persistence/mailbox-health.pg';
import { PgMailboxRepository } from '../adapters/outbound/persistence/mailbox.pg';
import { PgMailboxSecretStore } from '../adapters/outbound/persistence/mailbox-secret.pg';
import { PgOutboundLedger } from '../adapters/outbound/persistence/outbound-ledger.pg';
import { PgProbeMarkerKeys } from '../adapters/outbound/persistence/probe-marker-keys.pg';
import { PgProbeRunsSeen } from '../adapters/outbound/persistence/probe-runs-seen.pg';
import { createPrismaClient, type PrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { PgSuppressionStore } from '../adapters/outbound/persistence/suppression.pg';
import { SmtpServerProber } from '../adapters/outbound/smtp/smtp-prober.adapter';
import { SmtpConnectionTransport } from '../adapters/outbound/smtp/smtp-transport.adapter';
import type { MailEnv } from './config';

/** What tests replace (contracts §9.3: `configureMailApp(config, overrides?)` is used by main and tests). */
export interface MailOverrides {
  clock?: Clock & Scheduler & Sleeper; ids?: IdGenerator; bus?: MessageBus; prisma?: PrismaClient; databaseUrl?: string;
  secretKeys?: string; transport?: MailDeps['transport']; reader?: MailDeps['reader']; dns?: MailDeps['dns'];
  permit?: MailDeps['permit']; halted?: MailDeps['halted']; logSink?: (line: string) => void;
}

export interface MailApp {
  deps: MailDeps; registry: HealthRegistry; metrics: MetricsRegistry; watchdog: ProcessWatchdog; shutdown: GracefulShutdown; logger: Logger;
  watchers: WatcherSupervisor; relay: OutboxRelay; jobs: JobRunner; startedAt: Date; version: string;
  start(): Promise<void>; stop(): Promise<void>;
}

/** The composition root (contracts §3.5 "Composition order"): the ONLY place adapters are bound to ports. */
export function configureMailApp(config: MailEnv, o: MailOverrides = {}): MailApp {
  const logger = createLogger({ service: 'mail', version: config.APP_VERSION, level: config.LOG_LEVEL, ...(o.logSink ? { sink: o.logSink } : {}) });
  const clock: Clock = o.clock ?? new SystemClock();
  const scheduler: Scheduler = o.clock ?? new RealScheduler();
  const sleeper: Sleeper = o.clock ?? new RealSleeper(scheduler);
  const ids = o.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const shutdown = new GracefulShutdown({ service: 'mail', logger });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: 'mail', clock, scheduler, clockStep });
  const metrics = new MetricsRegistry('mail');
  const databaseUrl = o.databaseUrl ?? readSecretFile(config.DATABASE_URL_FILE);
  const prisma = o.prisma ?? createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX });
  const natsBus: NatsMessageBus | null = o.bus ? null : createNatsBus({ service: 'mail', instance, servers: config.NATS_URL,
    nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE), tenantId: config.TENANT_ID, clock, ids, scheduler, logger,
    runInContext: (ctx, fn) => runWithContext(ctx, fn) });
  const bus: MessageBus = o.bus ?? (natsBus as NatsMessageBus);
  const commands = new BusCommandClient(bus, { tenantId: config.TENANT_ID, ids, clock, sleeper });
  const ring = parseKeyRing(o.secretKeys ?? readSecretFile(config.MAIL_SECRET_KEYS_FILE));
  const box = createSecretBox(ring);
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const uow = new PrismaUnitOfWork(prisma, { consumed, processed, clock });
  const outboxStore = new PgOutboxStore(prisma);
  const relay = new OutboxRelay({ store: outboxStore, bus, clock, scheduler, logger });
  const outbound = new PgOutboundLedger(prisma, config.TENANT_ID);
  const probeKeysPg = new PgProbeMarkerKeys(prisma, box);
  const verifier = new RingProbeMarkerVerifier(() => probeKeysPg.loadRing(config.TENANT_ID));
  const smtpTransport = new SmtpConnectionTransport(clock);
  const deps: MailDeps = {
    settings: { tenantId: config.TENANT_ID, internalAddresses: config.MAIL_INTERNAL_ADDRESSES, allowPrivateHosts: config.MAIL_ALLOW_PRIVATE_HOSTS,
      tlsRejectUnauthorized: config.MAIL_TLS_REJECT_UNAUTHORIZED, extraCaPem: config.MAIL_EXTRA_CA_FILE ? readFileSync(config.MAIL_EXTRA_CA_FILE, 'utf8') : null },
    clock, ids, scheduler, uow, consumed, processed,
    audit: new PgAuditLog(prisma), events: new OutboxEventSink(outboxStore, { onAppended: () => relay.wake() }),
    jobs: new PgJobQueue(prisma, { ids, clock }), outbox: outboxStore, lock: new PgExclusiveLock(prisma, { logger }),
    mailboxes: new PgMailboxRepository(prisma), secrets: new PgMailboxSecretStore(prisma, box), cursors: new PgCursorRepository(prisma),
    health: new PgMailboxHealthRepository(prisma), outbound, sentProof: outbound, inbound: new PgInboundLedger(prisma, config.TENANT_ID),
    suppressions: new PgSuppressionStore(prisma), probeRunsSeen: new PgProbeRunsSeen(prisma, config.TENANT_ID),
    tombstones: new PgErasureTombstones(prisma), probeKeys: probeKeysPg, probeVerifier: verifier, hasher: new RingMailHasher(ring),
    dns: o.dns ?? new NodeDnsResolver(), transport: o.transport ?? smtpTransport, prober: new SmtpServerProber(clock),
    reader: o.reader ?? new ImapFlowMailboxReader(), parser: new MailparserParser(), watchers: null as unknown as MailDeps['watchers'],
    board: new MemoryServerCheckBoard(), permit: o.permit ?? new BusSendPermit(commands), halted: o.halted ?? new KvSendsHalted(bus),
    hops: new BusHopMarks(bus),
  };
  const examine = new ExamineMessageUseCase(deps);
  const sync = new SyncFolderUseCase(deps, examine);
  const states = new MailboxStateWriter(deps, (msg, fields) => logger.warn(msg, fields));
  const watchers = new WatcherSupervisor({ clock, scheduler, sleeper, reader: deps.reader, secrets: deps.secrets, health: deps.health,
    mailboxes: deps.mailboxes, states, sync, tlsRejectUnauthorized: deps.settings.tlsRejectUnauthorized, extraCaPem: deps.settings.extraCaPem,
    log: (msg, fields) => logger.info(msg, fields) });
  deps.watchers = watchers;
  const recover = new RecoverDispatchingUseCase(deps);
  const jobs = new JobRunner({ db: prisma, workerId: instance, clock, scheduler, logger, handlers: mailJobHandlers({
    dispatch: new DispatchMailUseCase(deps, new KeyedMutex()), retry: new InboundRetryUseCase(deps, examine), ids, clock }) });
  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  const checks = new MailHealthChecks({ tenantId: config.TENANT_ID, clock, registry, watchers, healthRepo: deps.health, outbound, inbound: deps.inbound });
  const startedAt = clock.wallNow();
  let tickers: MailTicker[] = [];
  let heartbeat: HeartbeatPublisher | null = null;
  const app: MailApp = {
    deps, registry, metrics, watchdog, shutdown, logger, watchers, relay, jobs, startedAt, version: config.APP_VERSION,
    async start() {
      natsBus?.start();
      const { dbUp } = registerStandardChecks({ service: 'mail', registry, clockStep, bus, db: { ping: (t) => pgPing(prisma, t) },
        outbox: { stats: () => outboxStore.stats(clock.wallNow()) }, jobs: { stats: () => jobs.sampleStats() } });
      await registerMailRpc(bus, {
        send: new SendMailUseCase(deps), cancel: new CancelSendUseCase(deps), status: new GetSendStatusUseCase(deps),
        connect: new ConnectMailboxUseCase(deps), update: new UpdateMailboxUseCase(deps), verify: new VerifyMailboxUseCase(deps),
        pause: new PauseMailboxUseCase(deps), recover: new RecoverMailboxUseCase(deps), retry: new RetryInboundItemUseCase(deps),
        probeKeys: new SetProbeMarkerKeysUseCase(deps), queries: new MailboxQueriesUseCase(deps), onProbeKeysChanged: () => verifier.reload(),
      });
      await consumeConversationEvents(bus, conversationEventsHandler({ ack: new AckIngestedTurnUseCase(deps), erase: new EraseContactMailUseCase(deps) }), dbUp);
      await bus.serveDlqRedrive();
      await verifier.reload().catch((e: unknown) => logger.warn('probe ring not loaded', { err: e }));
      await recover.atStartup(config.TENANT_ID);
      clockStep.start();
      registry.start();
      relay.start();
      jobs.start();
      tickers = startMailTickers({ tenantId: config.TENANT_ID, clock, scheduler, logger, mailboxes: deps.mailboxes, watchers, checks,
        smtp: new CheckSmtpUseCase(deps), reconcile: new ReconcileForwardingUseCase(deps), recover, prune: new PruneMailUseCase(deps),
        closeIdleSmtp: () => smtpTransport.closeIdle() });
      // Spec §6.4 "Süreç bekçisi": every worker loop with a progress stamp — the outbox relay, the job runner, the IMAP
      // watchers, every ticker and the heartbeat (contracts §3.5 ProcessWatchdog duty 2). bootstrapService starts the
      // watchdog (contracts §3.5), so start() never does: the component lane runs without its worker thread.
      watchdog.registerLoop({ name: 'outbox-relay', cadenceMs: 250, lastProgressMs: () => relay.lastProgressMs(), hasPendingWork: () => relay.hasPendingWork(), rebuild: () => relay.restart() });
      watchdog.registerLoop({ name: 'job-runner', cadenceMs: 1_000, lastProgressMs: () => jobs.lastProgressMs(), hasPendingWork: () => jobs.hasPendingWork(), rebuild: () => jobs.restart() });
      watchdog.registerLoop({ name: 'imap-watchers', cadenceMs: WATCHER_LOOP_CADENCE_MS, lastProgressMs: () => watchers.lastProgressMs(),
        hasPendingWork: () => watchers.hasPendingWork(), rebuild: () => watchers.rebuild() });
      for (const t of tickers) {
        watchdog.registerLoop({ name: t.name, cadenceMs: t.intervalMs, lastProgressMs: () => t.lastProgressMs(), hasPendingWork: () => true, rebuild: () => t.rebuild() });
      }
      if (natsBus) watchdog.registerDependency({ name: 'nats', connected: () => bus.status().connected, probeFresh: (t) => natsBus.probeFreshConnection(t) });
      watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf('mail.db') === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });
      const hb = new HeartbeatPublisher({ bus, checks: () => registry.evaluateAll(), service: 'mail', instance, version: config.APP_VERSION, startedAt, clock, scheduler });
      heartbeat = hb;
      watchdog.registerLoop({ name: 'heartbeat', cadenceMs: HEARTBEAT_INTERVAL_MS, lastProgressMs: () => hb.lastProgressMs(), hasPendingWork: () => true, rebuild: () => hb.restart() });
      hb.start();
      shutdown.register({ name: 'tickers', phase: 'stop-intake', run: async () => { await Promise.all(tickers.map((t) => t.stop())); } });
      shutdown.register({ name: 'watchers', phase: 'stop-intake', run: () => watchers.stopAll() });
      // An attempt the 50 s budget cuts off after its DISPATCHING commit is already in the ledger (spec §6.4 "süren adım
      // deftere yazılarak çıkılır"): RecoverDispatching settles it UNCONFIRMED{PROCESS_RESTARTED} at the next start.
      shutdown.register({ name: 'jobs', phase: 'drain', run: () => jobs.stop() });
      shutdown.register({ name: 'relay', phase: 'drain', run: () => relay.stop() });
      shutdown.register({ name: 'smtp', phase: 'close', run: () => smtpTransport.closeAll() });
      shutdown.register({ name: 'heartbeat', phase: 'close', run: () => { heartbeat?.stop(); return Promise.resolve(); } });
      shutdown.register({ name: 'bus', phase: 'close', run: () => bus.close() });
      shutdown.register({ name: 'db', phase: 'close', run: () => prisma.$disconnect() });
    },
    async stop() {
      await Promise.all(tickers.map((t) => t.stop()));
      await watchers.stopAll();
      await jobs.stop();
      await relay.stop();
      heartbeat?.stop();
      watchdog.stop();
      clockStep.stop();
      await registry.stop();
      await smtpTransport.closeAll();
    },
  };
  return app;
}
```

`v2/services/mail/src/composition/app.module.ts`:

```ts
import { Module, type Type } from '@nestjs/common';
import { PlatformModule } from '@jeeta/platform';
import type { MailApp } from './wiring';

/** NestJS edge (contracts §6.2(g)): GET /health/live, /health/ready, /metrics only — mail serves no other HTTP (spec §6.3). */
export function buildAppModule(app: MailApp): Type<unknown> {
  @Module({
    imports: [PlatformModule.forRoot({ service: 'mail', version: app.version, startedAt: app.startedAt, registry: app.registry,
      metrics: app.metrics, watchdog: app.watchdog })],
  })
  class MailAppModule {}
  return MailAppModule;
}
```

`v2/services/mail/src/composition/main.ts`:

```ts
import 'reflect-metadata';
import { bootstrapService, loadConfig } from '@jeeta/platform';
import { buildAppModule } from './app.module';
import { MailEnvSchema } from './config';
import { configureMailApp } from './wiring';

/** mail's process entry (spec §7.2). Migrations are NOT run here: they are the one-shot mail-migrate step (spec §11.2).
 *  bootstrapService installs GracefulShutdown (SIGTERM → the 50 s budget of spec §6.4) and starts the watchdog (contracts
 *  §3.5), so neither is done twice here. */
async function main(): Promise<void> {
  const config = loadConfig(MailEnvSchema);
  const app = configureMailApp(config);
  await app.start();
  await bootstrapService({ service: 'mail', appModule: buildAppModule(app), host: config.HTTP_HOST, port: config.HTTP_PORT,
    logger: app.logger, shutdown: app.shutdown, watchdog: app.watchdog });
  app.logger.info('mail listening', { host: config.HTTP_HOST, port: config.HTTP_PORT });
}

main().catch((e: unknown) => {
  // one line, never a stack with values in it (ConfigError names keys only, contracts §3.5)
  console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'mail failed to start');
  process.exit(1);
});
```

`v2/services/mail/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# Build from the v2 root:
#   docker build -f services/mail/Dockerfile --target runtime -t jeeta-v2/mail:local .
#   docker build -f services/mail/Dockerfile --target migrate -t jeeta-v2/mail-migrate:local .
# The shape of plan 02's auth Dockerfile (contracts §11 b.10 with the base image pinned by digest, the whole workspace
# copied before the frozen install, and only this service and its libraries built).
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
# bookworm-slim has no libssl: without it Prisma's postinstall picks the openssl-1.1.x schema engine (§11 e.14)
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
WORKDIR /w
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm --filter @jeeta/mail exec prisma generate --config prisma.config.ts \
 && pnpm exec tsc -b services/mail/tsconfig.build.json \
 && pnpm --filter @jeeta/mail --prod deploy /out \
 && pnpm --filter @jeeta/mail deploy /out-migrate

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
EXPOSE 4120
# exec form: node is PID 1 and receives SIGTERM itself (GracefulShutdown exits 0 within 50 s, spec §6.4)
CMD ["node", "dist/composition/main.js"]

# One-shot step (compose: mail-migrate, `service_completed_successfully` before mail): the migrations only.
FROM ${NODE_IMAGE} AS migrate
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
ENV CHECKPOINT_DISABLE=1
WORKDIR /app
COPY --from=build --chown=node:node /out-migrate ./
USER node
CMD ["node_modules/.bin/prisma", "migrate", "deploy", "--config", "prisma.config.ts"]
```

In `v2/deploy/compose/compose.yaml`, append these two services at the end of the `services:` map (two-space indent, after the last service already there):

```yaml
  # ── mail (spec §7.2; contracts §9.5 template, uid 10120, port 4120, budget 50 s + 5 s) ─────────────────────────────
  mail:
    image: ghcr.io/<owner>/jeeta-v2-mail@sha256:<digest>          # §9.6; never a bare tag
    user: "10120:10120"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 55s                                        # SHUTDOWN_BUDGET_MS.mail + STOP_GRACE_EXTRA_MS
    env_file: ../env/mail.env                                     # keys = MailEnvSchema minus the three below (fitness rule 10)
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
      DATABASE_URL_FILE: /run/secrets/database_url
      MAIL_SECRET_KEYS_FILE: /run/secrets/secret_keys
    secrets:
      - { source: mail_nats_seed, target: nats_seed }
      - { source: mail_database_url, target: database_url }
      - { source: mail_secret_keys, target: secret_keys }
    tmpfs: ["/tmp:size=64m,mode=1777"]
    networks: [jeeta-v2]
    ports: ["127.0.0.1:4120:4120"]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }   # spec §9.7: 5 × 20 MB per service
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4120/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      mail-migrate: { condition: service_completed_successfully }
      nats-provision: { condition: service_completed_successfully }
  mail-migrate:
    image: ghcr.io/<owner>/jeeta-v2-mail-migrate@sha256:<digest>  # the `migrate` target of §11 b.10
    user: "10120:10120"
    read_only: true
    restart: "no"
    environment: { DATABASE_URL_FILE: /run/secrets/database_url }
    secrets: [{ source: mail_database_url, target: database_url }]
    networks: [jeeta-v2]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    depends_on: { postgres: { condition: service_healthy } }
```

and append these three entries at the end of the top-level `secrets:` map (if the file has no top-level `secrets:` key yet, add the line `secrets:` at the end of the file first):

```yaml
  # mail (contracts §9.5: host files owned by uid 10120, mode 0400)
  mail_nats_seed: { file: /etc/jeeta/secrets/mail/nats_seed }
  mail_database_url: { file: /etc/jeeta/secrets/mail/database_url }
  mail_secret_keys: { file: /etc/jeeta/secrets/mail/secret_keys }
```

The `MAIL_EXTRA_CA_FILE` read-only mount is not added: it is set only on a machine whose mail servers use a private CA (the owner adds `volumes: ["/etc/jeeta/mail/extra-ca.pem:/etc/jeeta/mail/extra-ca.pem:ro"]` and the env key together).

- [ ] **Step 4: Run it and see it pass; build, validate and smoke-test the image**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component`   Expected: PASS, 3 tests ("opens exactly one IMAP connection, for the BUSINESS mailbox, never for the PROBE row", "an arriving mail becomes mail.inbound-received …", "publishes a heartbeat every second …").

Both targets build, and the runtime image loads its whole module graph before refusing a missing configuration:

```bash
docker build -f services/mail/Dockerfile --target runtime -t jeeta-v2/mail:local .
docker build -f services/mail/Dockerfile --target migrate -t jeeta-v2/mail-migrate:local .
docker run --rm jeeta-v2/mail:local; echo "exit=$?"
```

Expected: both builds end with `naming to docker.io/jeeta-v2/mail:local` / `naming to docker.io/jeeta-v2/mail-migrate:local`; the run prints one line starting `ConfigError:` that names `NATS_URL` (and no value), then `exit=1`.

The migrate image applies the baseline, and a second run changes nothing:

```bash
docker network create --label jeeta-v2-test=1 jeeta-v2-mail-smoke
docker run -d --name jeeta-v2-mail-smoke-db --label jeeta-v2-test=1 --network jeeta-v2-mail-smoke \
  -e POSTGRES_PASSWORD=smoke -e POSTGRES_DB=v2_mail \
  --health-cmd 'pg_isready -U postgres -d v2_mail' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-mail-smoke-db)" = healthy ]; do sleep 1; done
SMOKE=$(mktemp -d)
printf 'postgresql://postgres:smoke@jeeta-v2-mail-smoke-db:5432/v2_mail' > "$SMOKE/database_url"
chmod 0400 "$SMOKE/database_url"
for run in 1 2; do
  docker run --rm --network jeeta-v2-mail-smoke --user "$(id -u):$(id -g)" -e HOME=/tmp -v "$SMOKE:/run/secrets:ro" \
    -e DATABASE_URL_FILE=/run/secrets/database_url jeeta-v2/mail-migrate:local; echo "exit=$?"
done
docker exec jeeta-v2-mail-smoke-db psql -U postgres -d v2_mail -Atc "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'"
docker rm -f jeeta-v2-mail-smoke-db && docker network rm jeeta-v2-mail-smoke && rm -rf "$SMOKE"
```

Expected: run 1 prints `All migrations have been successfully applied.` then `exit=0`; run 2 prints `No pending migrations to apply.` then `exit=0`; the count prints `16`.

The compose file validates with the mail entries (an `env_file` must exist for `config`, so it is copied from its template and removed again):

```bash
cp deploy/env/mail.env.example deploy/env/mail.env
docker compose -f deploy/compose/compose.yaml config --quiet; echo "exit=$?"
rm deploy/env/mail.env
```

Expected: `exit=0`.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/composition services/mail/test services/mail/Dockerfile deploy/compose/compose.yaml
git commit -m "feat(v2-mail): composition root, NestJS health edge, images and compose entries"
```

---

### Task 20: The architecture fitness test of the mail service

Spec §13.2 (rules 5, 6, 7, 10, 12, 13), §6.1 (hexagonal rule); contracts §3.9 (single import sites; the core's forbidden globals), §3.8 (the architecture helpers of `@jeeta/test-kit`); v1 M-47 (every call site that can put mail on a wire is the seam).

**Files:**
- Test: `v2/services/mail/test/arch/mail-architecture.spec.ts`

**Interfaces:**
- Consumes: `walkFiles`, `assertSingleImportSite`, `assertNoPattern`, `assertTenantScopedQueries`, `assertMigrationPairs`, `assertNoPersonalData`, `type PinnedExemption` (plan 01c `@jeeta/test-kit`); `MailEnvSchema` (Task 1).
- Produces: the unit-lane test `test/arch/mail-architecture.spec.ts`.

- [ ] **Step 1: Write the test**

`v2/services/mail/test/arch/mail-architecture.spec.ts`:

```ts
import { readFileSync } from 'node:fs';
import path from 'node:path';
import {
  assertMigrationPairs, assertNoPattern, assertNoPersonalData, assertSingleImportSite, assertTenantScopedQueries, walkFiles,
} from '@jeeta/test-kit';
import { MailEnvSchema } from '../../src/composition/config';

// The mail service's own fitness rules (spec §13.2; contracts §3.9), in the unit lane like every service's test/arch.
// Plan 01c's repo-wide rules also cover mail; these pin the mail-specific import sites and patterns, each with an exact
// (empty unless listed) exemption count, using the architecture helpers of @jeeta/test-kit (contracts §3.8).
const SVC = path.resolve(__dirname, '../..');
const V2 = path.resolve(SVC, '../..');
const SRC = path.join(SVC, 'src');
const src = (dir: string) => path.join(SRC, dir);
const notSpec = [/\.spec\.ts$/, /\/generated\//];
const core = [...walkFiles(src('domain'), { extensions: ['.ts'], ignore: notSpec }), ...walkFiles(src('application'), { extensions: ['.ts'], ignore: notSpec })];

describe('mail service architecture', () => {
  it('domain/ and application/ import no framework, driver, transport library or Node built-in (hexagonal rule)', () => {
    for (const moduleRe of [/^@nestjs\//, /^@prisma\//, /generated\/client/, /^nodemailer/, /^imapflow$/, /^mailparser$/, /^nats/, /^@jeeta\/(bus|bus-nats|persistence-pg|platform|crypto)$/, /^node:/, /^@jeeta\/contracts\/probe-marker$/]) {
      assertSingleImportSite({ roots: [src('domain'), src('application')], moduleRe, allowedDirs: [] });
    }
  });

  it('each IO library has one adapter directory', () => {
    assertSingleImportSite({ roots: [SRC], moduleRe: /^nodemailer/, allowedDirs: [src('adapters/outbound/smtp')] });
    assertSingleImportSite({ roots: [SRC], moduleRe: /^imapflow$/, allowedDirs: [src('adapters/outbound/imap')] });
    assertSingleImportSite({ roots: [SRC], moduleRe: /^mailparser$/, allowedDirs: [src('adapters/outbound/parser')] });
    assertSingleImportSite({ roots: [SRC], moduleRe: /generated\/client|^@prisma\/adapter-pg$/, allowedDirs: [src('adapters/outbound/persistence')] });
    assertSingleImportSite({ roots: [SRC], moduleRe: /^@nestjs\//, allowedDirs: [src('composition')] });
    assertSingleImportSite({ roots: [SRC], moduleRe: /^node:dns/, allowedDirs: [src('adapters/outbound/dns')] });
  });

  it('the core uses no Buffer, process, timer or wall clock (Clock / Scheduler / Sleeper ports instead)', () => {
    assertNoPattern({ files: core, patterns: [/\bBuffer\b/, /(?<![.\w])process\./, /(?<![.\w])setTimeout\(/, /(?<![.\w])setInterval\(/, /new Date\(\)/, /Date\.now\(\)/],
      reason: 'spec §6.1: the core is deterministic and testable with a fake clock' });
  });

  it('only the IMAP adapter creates an ImapFlow, and only the watcher and the BUSINESS save-time proof open a mailbox (rule 12)', () => {
    const all = walkFiles(SRC, { extensions: ['.ts'], ignore: notSpec });
    assertNoPattern({ files: all, patterns: [/new ImapFlow\(/], reason: 'one construction site',
      exemptions: [{ file: src('adapters/outbound/imap/imap-session.adapter.ts'), pattern: /new ImapFlow\(/, count: 1, reason: 'the adapter itself' }] });
    assertNoPattern({ files: all, patterns: [/reader\.open\(/], reason: 'a PROBE mailbox never gets an IMAP connection (spec §13.2 rule 12)',
      exemptions: [
        { file: src('adapters/inbound/imap/watcher.ts'), pattern: /reader\.open\(/, count: 1, reason: 'watches ACTIVE BUSINESS rows only' },
        { file: src('application/support/server-verification.ts'), pattern: /reader\.open\(/, count: 1, reason: 'connect/update/verify of a BUSINESS row' },
      ] });
  });

  it('one call site puts mail on the wire: MailTransport.dispatch is called only by DispatchMail (the send seam)', () => {
    const all = walkFiles(SRC, { extensions: ['.ts'], ignore: notSpec });
    assertNoPattern({ files: all, patterns: [/transport\.dispatch\(/], reason: 'every send passes the fence of DispatchMail (contracts §4.4)',
      exemptions: [{ file: src('application/use-cases/dispatch-mail.use-case.ts'), pattern: /transport\.dispatch\(/, count: 1, reason: 'the seam' }] });
  });

  it('every Prisma call on a mail table carries tenantId (rule 6)', () => {
    assertTenantScopedQueries({ root: src('adapters/outbound/persistence'), delegates: ['mailbox', 'mailboxSecret', 'mailboxCursor', 'mailboxHealth',
      'outboundMail', 'inboundItem', 'suppression', 'probeRunSeen', 'probeMarkerKey', 'erasureTombstone'] });
  });

  it('rule 7: every migration directory has migration.sql and down.sql; no test data holds personal data (rule 13)', () => {
    assertMigrationPairs(path.join(SVC, 'prisma/migrations'));
    // generated/ (the Prisma client, not committed) is left out: its doc comments carry Prisma's own sample addresses.
    assertNoPersonalData({ roots: [path.join(SVC, 'test'), src('domain'), src('application'), src('adapters/inbound'), src('composition'),
      ...['smtp', 'imap', 'parser', 'bus', 'crypto', 'dns', 'memory'].map((d) => src(`adapters/outbound/${d}`))] });
  });

  it('rule 10: deploy/env/mail.env.example lists exactly the MailEnvSchema keys minus the *_FILE keys compose sets', () => {
    // MAIL_EXTRA_CA_FILE is optional and deployment-specific (a read-only mount, contracts §9.5): the template documents it
    // in a comment, because an empty value would be refused by the schema.
    const notInTemplate = new Set(['NATS_NKEY_SEED_FILE', 'DATABASE_URL_FILE', 'MAIL_SECRET_KEYS_FILE', 'MAIL_EXTRA_CA_FILE']);
    const template = readFileSync(path.join(V2, 'deploy/env/mail.env.example'), 'utf8').split('\n')
      .map((l) => l.trim()).filter((l) => l !== '' && !l.startsWith('#')).map((l) => l.split('=')[0] ?? '');
    expect([...template].sort()).toEqual(Object.keys(MailEnvSchema.shape).filter((k) => !notInTemplate.has(k)).sort());
  });
});
```

- [ ] **Step 2: Prove it can fail**

Add the line `import nodemailer from 'nodemailer';` at the top of `v2/services/mail/src/application/use-cases/send-mail.use-case.ts`, then run `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs test/arch`   Expected: FAIL in "domain/ and application/ import no framework …" and "each IO library has one adapter directory", both naming `src/application/use-cases/send-mail.use-case.ts`. Remove the line again.

- [ ] **Step 3: Implement**

Nothing to implement: Tasks 1–19 already keep every rule. If a rule fails, fix the code it names, never add an exemption beyond the three pinned in the file.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs test/arch`   Expected: PASS, 8 tests.

- [ ] **Step 5: Commit**

```bash
git add services/mail/test/arch
git commit -m "test(v2-mail): architecture fitness rules of the mail service"
```

---

### Task 21: The channel-gateway contract suite against the real mail service

Spec §7.3 "Kanal sözleşmesi" (the laws: never throws; one row per turn, idempotent per attempt key; stable ids; three-valued health; refuses instead of altering text; zero sends on permit deny, permit timeout, halted sends and early cancel; a send-settled for every final state); contracts §4.5 (the laws), §3.8 (`describeChannelGatewayContract`, `ChannelGatewayHarness`), `CHANNEL_IMPLEMENTATIONS['EMAIL/smtp-imap']`. The gateway under test is a bus client calling the same `v2.mail.*` subjects the conversation service's `MailChannelGateway` (plan 07) will call.

**Files:**
- Create: `v2/services/mail/test/support/controllable-transport.ts`
- Test: `v2/services/mail/test/contracts/channel-gateway.contract.spec.ts`

**Interfaces:**
- Consumes: `describeChannelGatewayContract(name, makeHarness: () => Promise<ChannelGatewayHarness>)`, `ChannelGatewayHarness`, `startGreenMail`, `deliver`, `readMailbox` (plan 01c `@jeeta/test-kit`); `ChannelGateway`, `ChannelHealth`, `ChannelInboundEnvelopeSchema`, `ChannelSendSettledSchema`, `CHANNEL_IMPLEMENTATIONS`, `sendAttemptKey`, `SendPermitDecision` (`@jeeta/contracts`); `startMailAppRig` (Task 19); `SmtpConnectionTransport` (Task 14); `ImapFlowMailboxReader` (Task 15); `FakeSendPermit.perTurn`, `FakeSendsHalted.onRead` (Task 6).
- Produces: `class ControllableTransport(inner: MailTransport) implements MailTransport` with `breakNext(at)`; the harness's `holdBeforeTransmit` holds the attempt at the first step of the fence (`FakeSendsHalted.onRead`, Task 6), the last point where a cancel, a deny or a halt still stops it — after the fence, `DISPATCHING` is committed and nothing is checked again before `dispatch()` (spec §7.2 step 6).

- [ ] **Step 1: Write the test**

`v2/services/mail/test/support/controllable-transport.ts`:

```ts
import type { MailTransport, OutgoingMail, PrepareResult, SmtpEndpoint, SmtpSession, TransportResult } from '../../src/application/ports/mail-transport.port';

/** Wraps a real MailTransport so a contract harness can break the next attempt before or after transmission —
 *  ChannelGatewayHarness.breakNextSend (contracts §3.8). Everything else goes to the real transport. */
export class ControllableTransport implements MailTransport {
  private breakAt: 'before-transmit' | 'after-transmit' | null = null;
  readonly dispatched: OutgoingMail[] = [];

  constructor(private readonly inner: MailTransport) {}

  breakNext(at: 'before-transmit' | 'after-transmit'): void { this.breakAt = at; }

  prepare(mailboxId: string, endpoint: SmtpEndpoint, opts: { signal: AbortSignal }): Promise<PrepareResult> { return this.inner.prepare(mailboxId, endpoint, opts); }

  async dispatch(session: SmtpSession, mail: OutgoingMail, opts: { signal: AbortSignal }): Promise<TransportResult> {
    const b = this.breakAt;
    this.breakAt = null;
    if (b === 'before-transmit') return { kind: 'not-sent', phase: 'mail-from', error: 'ECONNRESET', retryAfterMs: null };
    this.dispatched.push(mail);
    const r = await this.inner.dispatch(session, mail, opts);
    if (b === 'after-transmit' && r.kind === 'sent') return { kind: 'outcome-unknown', phase: 'data-end', error: 'ETIMEDOUT' };
    return r;
  }

  release(session: SmtpSession, opts: { keep: boolean }): Promise<void> { return this.inner.release(session, opts); }
  close(mailboxId: string): Promise<void> { return this.inner.close(mailboxId); }
  sessionOpen(mailboxId: string): boolean { return this.inner.sessionOpen(mailboxId); }
}
```

`v2/services/mail/test/contracts/channel-gateway.contract.spec.ts`:

```ts
import {
  CHANNEL_IMPLEMENTATIONS, ChannelInboundEnvelopeSchema, ChannelSendSettledSchema, sendAttemptKey, type ChannelAccountRef, type ChannelGateway,
  type ChannelHealth, type ChannelInboundEnvelope, type ChannelSendSettled, type SendPermitDecision,
} from '@jeeta/contracts';
import { deliver, describeChannelGatewayContract, readMailbox, startGreenMail, type ChannelGatewayHarness, type GreenMail } from '@jeeta/test-kit';
import { ImapFlowMailboxReader } from '../../src/adapters/outbound/imap/imap-session.adapter';
import { SmtpConnectionTransport } from '../../src/adapters/outbound/smtp/smtp-transport.adapter';
import { ControllableTransport } from '../support/controllable-transport';
import { BUSINESS_ID, CONTACT_ADDRESS, mailboxRecord, TENANT } from '../support/fixtures';
import { startMailAppRig, type MailAppRig } from '../support/mail-app-rig';
import { FakeClock } from '@jeeta/kernel';

// The laws of contracts §4.5 against the REAL mail service: composed app, Postgres, SMTP and IMAP adapters against
// GreenMail (SMTPS/IMAPS, MAIL_ALLOW_PRIVATE_HOSTS on loopback). The gateway is the bus client the conversation service
// uses (plan 07 builds its production twin, MailChannelGateway; this test-local one calls the same subjects).
const ACCOUNT: ChannelAccountRef = { id: BUSINESS_ID, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' };

function busGateway(rig: MailAppRig): ChannelGateway {
  const impl = CHANNEL_IMPLEMENTATIONS['EMAIL/smtp-imap'];
  return {
    kind: 'EMAIL', transport: 'smtp-imap',
    capabilities: () => impl.capabilities,
    send: (command) => rig.call('conversation', 'v2.mail.cmd.send', command, sendAttemptKey(command.turnId, command.attemptNo)),
    cancel: (turnId) => rig.call('conversation', 'v2.mail.cmd.cancel-send', { turnId }, `cancel:${turnId}`),
    sendStatus: (turnId) => rig.call('conversation', 'v2.mail.q.send-status', { turnId }, null),
    health: async (account): Promise<ChannelHealth> => {
      const r = await rig.call('conversation', 'v2.mail.q.mailbox-health', { mailboxId: account.id }, null);
      const at = rig.clock.wallNowIso();
      if (!r.ok) return { account, send: 'unknown', receive: 'unknown', detail: r.error.code, observedAt: at };
      const lane = (ok: boolean | null) => (ok === null ? 'unknown' : ok ? 'up' : 'down');
      return { account, send: lane(r.value.lanes.send.ok), receive: lane(r.value.lanes.receive.ok), detail: r.value.lanes.receive.reason ?? r.value.lanes.send.reason, observedAt: at };
    },
  };
}

/** Outbox rows in write order: createdAt (database time) can tie inside one millisecond; the UUIDv7 id breaks the tie. */
async function envelopes(rig: MailAppRig, type: string): Promise<unknown[]> {
  return (await rig.prisma.outboxEvent.findMany({ where: { tenantId: TENANT, type }, orderBy: [{ createdAt: 'asc' }, { id: 'asc' }] }))
    .map((e) => (e.envelope as { data: unknown }).data);
}

describeChannelGatewayContract('mail (smtp-imap)', async (): Promise<ChannelGatewayHarness> => {
  const gm: GreenMail = await startGreenMail();
  const transport = new ControllableTransport(new SmtpConnectionTransport(new FakeClock()));
  const rig = await startMailAppRig({ transport, reader: new ImapFlowMailboxReader(), allowPrivateHosts: true,
    dns: { resolveHost: () => Promise.resolve(['127.0.0.1']), resolveMx: () => Promise.resolve([]) } });
  const box = mailboxRecord({ smtp: { host: gm.host, port: gm.smtpsPort, secure: true, user: 'sales@example.com' },
    imap: { host: gm.host, port: gm.imapsPort, secure: true, user: 'sales@example.com' } });
  await rig.seedMailbox(box, { smtpPassword: 'gm', imapPassword: 'gm' });
  await rig.settle(1000);
  let seen = 0;
  const newInbound = async (): Promise<ChannelInboundEnvelope[]> => {
    for (let i = 0; i < 50; i++) {
      await rig.settle(100);
      const all = await envelopes(rig, 'mail.inbound-received');
      if (all.length > seen) { const fresh = all.slice(seen); seen = all.length; return fresh.map((d) => ChannelInboundEnvelopeSchema.parse(d)); }
    }
    return [];
  };
  // Built as a value, not returned as a literal: the harness of plan 01c may carry optional members (injectExternalEcho,
  // DeliveredMessage.headers, X6) that an e-mail harness leaves out or adds; assignability is checked either way.
  const harness = {
    gateway: busGateway(rig), account: ACCOUNT, clock: rig.clock,
    injectInbound: async (text: string, opts?: { counterparty?: string }) => {
      await deliver(gm, { from: opts?.counterparty ?? CONTACT_ADDRESS, to: 'sales@example.com', subject: 'Contract', text });
      return newInbound();
    },
    reobserve: async () => { rig.app.watchers.restart(BUSINESS_ID); await rig.settle(2000); return newInbound(); },
    settledFor: async (turnId: string): Promise<ChannelSendSettled[]> => (await envelopes(rig, 'mail.send-settled'))
      .map((d) => ChannelSendSettledSchema.parse(d)).filter((s) => s.turnId === turnId),
    // Message-ID = <outbound_mail.id>@<domain>; header names lower-case (law L14 reads X-Jeeta-Probe-Echo on the wire)
    delivered: async () => (await readMailbox(gm, { user: CONTACT_ADDRESS, password: 'gm' })).map((m) => ({
      text: m.text.replace(/\r?\n$/, ''), externalMessageId: m.messageId?.replace(/^<|>$/g, '') ?? null,
      gatewayRefId: m.messageId?.replace(/^<|>$/g, '').split('@')[0] ?? '',
      headers: Object.fromEntries(Object.entries(m.headers).map(([k, v]) => [k.toLowerCase(), v])) })),
    breakNextSend: (at: 'before-transmit' | 'after-transmit') => transport.breakNext(at),
    setPermit: (d: SendPermitDecision | 'timeout') => { rig.permit.answer = d === 'timeout' ? { decision: 'timeout' } : d; },
    setSendsHalted: (state: 'halted' | 'running' | 'unreadable') => { rig.halted.state = state; },
    // the conversation's cancel path: cancel-send, and from then on the permit for that turn is deny{NOT_PENDING}
    cancel: async (turnId: string) => {
      rig.permit.perTurn.set(turnId, { decision: 'deny', code: 'NOT_PENDING' });
      const r = await rig.call('conversation', 'v2.mail.cmd.cancel-send', { turnId }, `cancel:${turnId}`);
      if (!r.ok) throw new Error(r.error.code);
    },
    // holds the next attempt at the first step of the fence (FakeSendsHalted.onRead): after release() the fence reads the
    // halt flag and asks the permit as they are THEN, so a cancel, deny or halt set during the hold stops the send
    holdBeforeTransmit: () => new Promise<{ release(): void }>((reached) => {
      let release!: () => void;
      const gate = new Promise<void>((r) => { release = r; });
      rig.halted.onRead = async () => { reached({ release }); await gate; };
    }),
    unreproducibleSample: () => null,
    dispose: async () => { await rig.dispose(); await gm.stop(); },
  };
  return harness;
});
```

- [ ] **Step 2: Run it and see it fail**

Before `controllable-transport.ts` exists the run fails with `Cannot find module '../support/controllable-transport'`. With both files written, first prove the laws catch a channel that ignores the permit: in `v2/services/mail/src/application/use-cases/dispatch-mail.use-case.ts` replace the line `const answer: SendPermitAnswer = await this.d.permit.check(row.turnId, { correlationId: job.correlationId, causationId: null });` with `const answer: SendPermitAnswer = { decision: 'allow' };`, then:

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/channel-gateway.contract.spec.ts`   Expected: FAIL in the permit-deny and permit-timeout laws (a delivered mail where zero were allowed). Restore the original line.

- [ ] **Step 3: Implement**

Nothing beyond the harness: the service already obeys the laws. A failing law is fixed in the use case it names.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/channel-gateway.contract.spec.ts`   Expected: PASS, every law of contracts §4.5 that `describeChannelGatewayContract` registers.

- [ ] **Step 5: Commit**

```bash
git add services/mail/test/support/controllable-transport.ts services/mail/test/contracts/channel-gateway.contract.spec.ts
git commit -m "test(v2-mail): the channel-gateway laws against the composed mail service"
```

---

### Task 22: The mail loop end to end and the PROBE-mailbox rule at run time, against GreenMail

Spec §8.1 (mail's half of "Gelen e-posta → AI yanıtı": IDLE announcement → `SyncFolder` → `ExamineMessage` → `inbound-received`; `cmd send` → ledger `QUEUED` → Message-ID → SMTP session → permit → `DISPATCHING` → `MAIL FROM … DATA` → the reply with correct `In-Reply-To` / `References` → `send-settled SENT`), success criterion B1 ("AI yanıtını aynı zincire gönderir"), §8.4 step 6 ("zincirin (`References`) büyüdüğünü doğrular"), §7.2 "ilk temas" (from mail's own ledger), §13.1 (one end-to-end test per plan), §13.2 rule 12 (contracts §3.9 row 12: the component test `probe-mailbox-no-imap.component.spec.ts`, "a PROBE mailbox registered → zero IMAP connections to GreenMail after 70 s of fake time"; plan 01c's detector names this file as its run-time half).

**Files:**
- Create: `v2/services/mail/test/support/greenmail-mailbox.ts`
- Test: `v2/services/mail/test/component/mail-loop.component.spec.ts`, `v2/services/mail/test/component/probe-mailbox-no-imap.component.spec.ts`

**Interfaces:**
- Consumes: `startGreenMail(): Promise<GreenMail>`, `deliver(gm, { from, to, subject, text, messageId?, inReplyTo?, references? }): Promise<{ messageId: string }>`, `readMailbox(gm, { user, password }): Promise<FetchedMail[]>` (`FetchedMail.messageId` without angle brackets, `headers` lower-case), `headerOf(mail, name): string | null` (plan 01c `@jeeta/test-kit`); `ChannelInboundEnvelopeSchema`, `sendAttemptKey` (`@jeeta/contracts`); `startMailAppRig(io)`, `MailAppRig` (Task 19); `SmtpConnectionTransport` (Task 14); `ImapFlowMailboxReader` (Task 15); `MailboxReader`, `ImapEndpoint`, `ImapSessionEvents` (Task 6); the fixtures of Task 6.
- Produces: `greenMailBusiness(gm: GreenMail): MailboxRecord`, `loopbackDns: DnsResolver` (`test/support/greenmail-mailbox.ts`).

- [ ] **Step 1: Write the tests**

`v2/services/mail/test/support/greenmail-mailbox.ts`:

```ts
import type { GreenMail } from '@jeeta/test-kit';
import type { DnsResolver } from '../../src/application/ports/dns-resolver.port';
import type { MailboxRecord } from '../../src/application/ports/mailbox-repository.port';
import { BUSINESS_ADDRESS, mailboxRecord } from './fixtures';

/** The BUSINESS mailbox on GreenMail's implicit-TLS ports (GreenMail has no STARTTLS; the rig sets
 *  MAIL_ALLOW_PRIVATE_HOSTS for loopback and MAIL_TLS_REJECT_UNAUTHORIZED=false for its self-signed certificate). */
export function greenMailBusiness(gm: GreenMail): MailboxRecord {
  return mailboxRecord({
    smtp: { host: gm.host, port: gm.smtpsPort, secure: true, user: BUSINESS_ADDRESS },
    imap: { host: gm.host, port: gm.imapsPort, secure: true, user: BUSINESS_ADDRESS },
  });
}

/** The SSRF guard's resolver for a loopback test server. */
export const loopbackDns: DnsResolver = { resolveHost: () => Promise.resolve(['127.0.0.1']), resolveMx: () => Promise.resolve([]) };
```

`v2/services/mail/test/component/mail-loop.component.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { ChannelInboundEnvelopeSchema, sendAttemptKey, type ChannelInboundEnvelope } from '@jeeta/contracts';
import { deliver, headerOf, readMailbox, startGreenMail, type FetchedMail, type GreenMail } from '@jeeta/test-kit';
import { ImapFlowMailboxReader } from '../../src/adapters/outbound/imap/imap-session.adapter';
import { SmtpConnectionTransport } from '../../src/adapters/outbound/smtp/smtp-transport.adapter';
import { BUSINESS_ADDRESS, BUSINESS_ID, CONTACT_ADDRESS, probeMailboxRecord, sendCommand, TENANT } from '../support/fixtures';
import { greenMailBusiness, loopbackDns } from '../support/greenmail-mailbox';
import { startMailAppRig, type MailAppRig } from '../support/mail-app-rig';

// The plan's goal end to end (spec §8.1, mail's half; B1 on the wire): a customer mail reaches the business mailbox on a
// real IMAP server, mail forwards it exactly once as mail.inbound-received, the reply the conversation asks for goes out
// through the real SMTP lane behind the fence, and the customer's mailbox holds it in the same thread — twice, so the
// References chain is seen to grow (spec §8.4 step 6). The composed service, Postgres, InMemoryBus, GreenMail SMTPS/IMAPS.
describe('the mail loop end to end (GreenMail)', () => {
  let gm: GreenMail;
  let rig: MailAppRig;
  let seen = 0;
  const bare = (id: string | null): string => (id ?? '').replace(/^<|>$/g, '');

  /** The next mail.inbound-received in the outbox; 70 s of fake time covers one 60 s sweep if IDLE stays silent. */
  async function nextInbound(): Promise<ChannelInboundEnvelope> {
    for (let i = 0; i < 140; i++) {
      await rig.settle(500);
      const rows = await rig.prisma.outboxEvent.findMany({ where: { tenantId: TENANT, type: 'mail.inbound-received' },
        orderBy: [{ createdAt: 'asc' }, { id: 'asc' }] });
      const row = rows[seen];
      if (row !== undefined) { seen += 1; return ChannelInboundEnvelopeSchema.parse((row.envelope as { data: unknown }).data); }
    }
    throw new Error('no mail.inbound-received within 70 s of fake time');
  }

  /** Answers `to` through v2.mail.cmd.send as the conversation would, and returns the copy the customer received. */
  async function reply(to: ChannelInboundEnvelope, text: string): Promise<{ messageId: string; mail: FetchedMail }> {
    const cmd = sendCommand({ replyToExternalMessageId: to.externalMessageId, text, author: 'AI' });
    const queued = await rig.call('conversation', 'v2.mail.cmd.send', cmd, sendAttemptKey(cmd.turnId, cmd.attemptNo));
    if (!queued.ok || queued.value.phase !== 'QUEUED' || queued.value.externalMessageId === null) throw new Error(`not queued: ${JSON.stringify(queued)}`);
    const messageId = queued.value.externalMessageId;
    for (let i = 0; i < 50; i++) {
      await rig.settle(1000);
      const got = (await readMailbox(gm, { user: CONTACT_ADDRESS, password: 'gm' })).find((m) => bare(m.messageId) === messageId);
      if (got !== undefined) {
        expect(await rig.call('conversation', 'v2.mail.q.send-status', { turnId: cmd.turnId }, null))
          .toMatchObject({ ok: true, value: { found: true, status: { phase: 'SETTLED', outcome: { status: 'SENT', externalMessageId: messageId } } } });
        return { messageId, mail: got };
      }
    }
    throw new Error(`the reply ${messageId} never reached the customer`);
  }

  beforeAll(async () => {
    gm = await startGreenMail();
    rig = await startMailAppRig({ transport: new SmtpConnectionTransport(new FakeClock()), reader: new ImapFlowMailboxReader(),
      allowPrivateHosts: true, dns: loopbackDns });
    await rig.seedMailbox(greenMailBusiness(gm), { smtpPassword: 'gm', imapPassword: 'gm' });
    await rig.seedMailbox(probeMailboxRecord(), null);
    for (let i = 0; i < 100 && rig.app.watchers.telemetry(BUSINESS_ID)?.state !== 'idling'; i++) await rig.settle(200);
    expect(rig.app.watchers.telemetry(BUSINESS_ID)?.state).toBe('idling');   // FIRST_CONNECT drained the empty INBOX
  }, 180_000);
  afterAll(async () => { await rig.dispose(); await gm.stop(); });

  it('forwards a customer mail once and answers it in the same thread; on the next turn the References chain grows', async () => {
    await deliver(gm, { from: CONTACT_ADDRESS, to: BUSINESS_ADDRESS, subject: 'Quote request', text: 'Twenty units, please.', messageId: 'loop-1@example.net' });
    const first = await nextInbound();
    expect(first).toMatchObject({ externalMessageId: 'loop-1@example.net', counterparty: { kind: 'EMAIL', value: CONTACT_ADDRESS },
      subject: 'Quote request', email: { messageId: 'loop-1@example.net', inReplyTo: null },
      // GreenMail stamps no Authentication-Results and nobody was mailed yet: spec §7.2 "ilk temas" → a human answers first
      automation: { state: 'suppressed', code: 'FIRST_CONTACT_UNAUTHENTICATED' } });
    expect(first.text).toContain('Twenty units, please.');

    const r1 = await reply(first, 'Thank you, twenty units are in stock.');
    expect(r1.messageId).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12}@example\.com$/);   // <outbound_mail.id>@<from-domain>
    expect(headerOf(r1.mail, 'in-reply-to')).toBe('<loop-1@example.net>');
    expect(headerOf(r1.mail, 'references')).toBe('<loop-1@example.net>');
    expect(headerOf(r1.mail, 'auto-submitted')).toBe('auto-replied');
    expect(r1.mail.subject).toBe('Re: Quote request');
    expect(r1.mail.text).toContain('Thank you, twenty units are in stock.');

    await deliver(gm, { from: CONTACT_ADDRESS, to: BUSINESS_ADDRESS, subject: 'Re: Quote request', text: 'Great. When can you ship?',
      messageId: 'loop-2@example.net', inReplyTo: r1.messageId, references: ['loop-1@example.net', r1.messageId] });
    const second = await nextInbound();
    expect(second).toMatchObject({ externalMessageId: 'loop-2@example.net', email: { inReplyTo: r1.messageId },
      // we have mailed this address from this mailbox now: no longer a first contact
      automation: { state: 'allowed' } });

    const r2 = await reply(second, 'We ship on Monday.');
    expect(headerOf(r2.mail, 'in-reply-to')).toBe('<loop-2@example.net>');
    expect(headerOf(r2.mail, 'references')).toBe(`<loop-1@example.net> <${r1.messageId}> <loop-2@example.net>`);
    expect(r2.mail.subject).toBe('Re: Quote request');
  }, 240_000);

  it('a re-delivered copy of the same mail (a second uid, same Message-ID) is recorded as a duplicate and forwarded nowhere', async () => {
    await deliver(gm, { from: CONTACT_ADDRESS, to: BUSINESS_ADDRESS, subject: 'Quote request', text: 'Twenty units, please.', messageId: 'loop-1@example.net' });
    for (let i = 0; i < 140; i++) {
      await rig.settle(500);
      const dup = await rig.prisma.inboundItem.findFirst({ where: { tenantId: TENANT, dedupKey: 'loop-1@example.net', reason: 'duplicate' } });
      if (dup !== null) break;
    }
    expect(await rig.prisma.inboundItem.count({ where: { tenantId: TENANT, dedupKey: 'loop-1@example.net' } })).toBe(2);
    expect(await rig.prisma.outboxEvent.count({ where: { tenantId: TENANT, type: 'mail.inbound-received' } })).toBe(2);   // the two turns above, no third
  }, 120_000);
});
```

`v2/services/mail/test/component/probe-mailbox-no-imap.component.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { startGreenMail, type GreenMail } from '@jeeta/test-kit';
import { ImapFlowMailboxReader } from '../../src/adapters/outbound/imap/imap-session.adapter';
import { SmtpConnectionTransport } from '../../src/adapters/outbound/smtp/smtp-transport.adapter';
import type { ImapEndpoint, ImapSessionEvents, MailboxReader } from '../../src/application/ports/mailbox-reader.port';
import { BUSINESS_ADDRESS, BUSINESS_ID, PROBE_ADDRESS } from '../support/fixtures';
import { greenMailBusiness, loopbackDns } from '../support/greenmail-mailbox';
import { startMailAppRig, type MailAppRig } from '../support/mail-app-rig';

/** In front of the real adapter: every IMAP open, by login user (MailboxReader.open is the only way to an IMAP
 *  connection — Task 20 pins `reader.open(` to the watcher and the save-time proof, and `new ImapFlow(` to the adapter). */
class CountingReader implements MailboxReader {
  readonly users: string[] = [];
  constructor(private readonly inner: MailboxReader) {}
  open(endpoint: ImapEndpoint, opts: { connectTimeoutMs: number; greetingTimeoutMs: number; socketTimeoutMs: number; events: ImapSessionEvents }) {
    this.users.push(endpoint.user);
    return this.inner.open(endpoint, opts);
  }
}

// Spec §13.2 rule 12, run-time half (contracts §3.9 row 12; plan 01c's probe-mailbox-no-imap detector is the static half):
// a PROBE mailbox registered through the real command gets no IMAP connection, ever — 70 s of fake time covers a sweep,
// two NOOP periods and seventy watcher reconciliations.
describe('a PROBE mailbox never gets an IMAP connection (spec §13.2 rule 12)', () => {
  let gm: GreenMail;
  let rig: MailAppRig;
  const reader = new CountingReader(new ImapFlowMailboxReader());

  beforeAll(async () => {
    gm = await startGreenMail();
    rig = await startMailAppRig({ transport: new SmtpConnectionTransport(new FakeClock()), reader, allowPrivateHosts: true, dns: loopbackDns });
    await rig.seedMailbox(greenMailBusiness(gm), { smtpPassword: 'gm', imapPassword: 'gm' });
  }, 180_000);
  afterAll(async () => { await rig.dispose(); await gm.stop(); });

  it('registers a PROBE mailbox with connect-mailbox and opens zero IMAP sessions for it in 70 s of fake time', async () => {
    const r = await rig.call('gateway', 'v2.mail.cmd.connect-mailbox',
      { role: 'PROBE', address: PROBE_ADDRESS, displayName: 'Probe', probesMailboxId: BUSINESS_ID }, 'connect-probe-1');
    expect(r).toMatchObject({ ok: true, value: { mailbox: { role: 'PROBE', address: PROBE_ADDRESS, smtp: null, imap: null }, verification: null } });
    for (let i = 0; i < 70; i++) await rig.settle(1000);
    expect(reader.users.length).toBeGreaterThan(0);                      // the BUSINESS mailbox is watched
    expect(reader.users.filter((u) => u !== BUSINESS_ADDRESS)).toEqual([]);
    expect(rig.app.watchers.watched()).toEqual([BUSINESS_ID]);
  }, 120_000);
});
```

- [ ] **Step 2: Prove the loop test can fail**

In `v2/services/mail/src/application/use-cases/send-mail.use-case.ts` replace the line `      inReplyTo: thread?.inReplyTo ?? null, references: thread?.references ?? [],` with `      inReplyTo: null, references: [],`, then:

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/mail-loop.component.spec.ts`   Expected: FAIL in "forwards a customer mail once and answers it in the same thread …" at `expect(headerOf(r1.mail, 'in-reply-to')).toBe('<loop-1@example.net>')` (received `null`). Restore the original line.

- [ ] **Step 3: Implement**

Nothing beyond the two specs and the support file: Tasks 1–21 already make the loop work. A failing expectation is fixed in the use case or adapter it names, never by loosening the test.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/mail-loop.component.spec.ts test/component/probe-mailbox-no-imap.component.spec.ts`   Expected: PASS, 2 suites, 3 tests ("forwards a customer mail once and answers it in the same thread; on the next turn the References chain grows", "a re-delivered copy of the same mail … is recorded as a duplicate and forwarded nowhere", "registers a PROBE mailbox with connect-mailbox and opens zero IMAP sessions for it in 70 s of fake time").

- [ ] **Step 5: Commit**

```bash
git add services/mail/test/support/greenmail-mailbox.ts services/mail/test/component/mail-loop.component.spec.ts services/mail/test/component/probe-mailbox-no-imap.component.spec.ts
git commit -m "test(v2-mail): the mail loop end to end and the PROBE-mailbox rule against GreenMail"
```

---

### Task 23: Verification — the goal end to end, the invariant map, and what this plan does not do

**Files:**
- Modify: none (verification only)

**Interfaces:**
- Consumes: everything above.
- Produces: the evidence that the plan's goal holds.

- [ ] **Step 1: The whole service, every lane**

```bash
pnpm install --frozen-lockfile
pnpm --filter @jeeta/mail run prisma:generate
pnpm --filter @jeeta/mail exec tsc -p tsconfig.json
pnpm exec eslint services/mail
pnpm --filter @jeeta/mail run test
pnpm --filter @jeeta/mail run test:contract
pnpm arch:test
```

Expected: `tsc` and `eslint` print nothing; `test` passes with 0 failed and 0 skipped (unit lane: domain, application, adapters on fakes, memory contract suites, the architecture test — a skipped test fails the lane, plan 01c); `test:contract` passes with 0 failed and 0 skipped (the ten Postgres contract suites, SMTP and IMAP against GreenMail and the scripted server, the three component suites, the channel-gateway laws); `pnpm arch:test` (plan 01c's repo-wide rules) passes with the mail service in scope.

The goal itself, named (each line must report its tests as passed):

```bash
pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/mail-loop.component.spec.ts
pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/probe-mailbox-no-imap.component.spec.ts
pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/contracts/channel-gateway.contract.spec.ts
pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases/dispatch-mail.use-case.spec.ts src/adapters/inbound/imap/watcher.spec.ts
```

Expected: PASS for each — "forwards a customer mail once and answers it in the same thread; on the next turn the References chain grows" and the duplicate case (Task 22); "registers a PROBE mailbox with connect-mailbox and opens zero IMAP sessions for it in 70 s of fake time" (Task 22); every law `describeChannelGatewayContract` registers (Task 21); the five Review Focus groups (Tasks 7 and 16).

- [ ] **Step 2: The migration round trip once more, on the final tree**

Run the two blocks of Task 1 Step 4 again. Expected: `round trip OK for mail`, `No difference detected.`.

- [ ] **Step 3: The image, once more**

Run the three blocks of Task 19 Step 4 again. Expected: as stated there.

- [ ] **Step 4: The manual checks only the owner can run (real provider credentials)**

These need a real mailbox; nothing here is automated, and nothing of it may be committed (no address, no password, no message text):

1. On a throw-away mailbox at the business's provider, run `v2.mail.cmd.connect-mailbox` from the console (plan 09, once it exists) with the provider's real SMTP/IMAP hosts on ports 587 (STARTTLS) and 993. Expected: `verification.smtp.state = up`, `verification.imap.state = up`, `authResultsPresent` true or false (not null) when the inbox has mail.
2. Watch the check `mail.imap-session:<id>` (`checkId('mail', 'imap-session', <id>)`) in the heartbeat for 2 minutes. Expected: `up`, `idle.state = idling`, `imapProofAgeMs` below 45,000 and resetting every 30 s.
3. From a second account, send a mail to the mailbox. Expected: within a few seconds `mail.inbound-received` in the outbox (`SELECT type FROM outbox ORDER BY "createdAt" DESC LIMIT 1` on `v2_mail`) and `\Seen` still unset in the provider's webmail.
4. Change the mailbox password at the provider. Expected: within one NOOP period `mail.imap-session` goes `down`; `mailbox_health."imapBackoffUntil"` is 1 minute ahead; `mailboxes."verifiedAt"` is NULL; at most 12 logins appear in `mailbox_health."imapLoginsAt"` over the next hour.
5. Pause the mailbox, send a `v2.mail.cmd.send` for a turn. Expected: the reply is `SETTLED` with `ACCOUNT_PAUSED`; the provider's sent folder shows nothing.

- [ ] **Step 5: Push and open the pull request**

```bash
git push -u origin feat/v2-06-mail-service
```

Open the pull request with a plain description (what the service does, the lanes that pass, the manual checks of Step 4 and their results). No AI/Claude line in the title, body or commits.

#### Invariant map (the v1 checklist M-01 … M-47, in v2 terms)

| Item | v2 rule | Pinned by |
|---|---|---|
| M-01 | one recipient; no CR/LF/NUL, at the gate and again before writing | `send-gates.spec.ts`; `rfc822.spec.ts` "writes nothing when a header value carries …"; `smtp-transport.contract.spec.ts` "refuses a header with CR/LF …" |
| M-02 | suppression and pause are decided before anything is enqueued | `send-mail.use-case.spec.ts` "refuses a recipient who complained …", "refuses from a paused mailbox …" |
| M-03 | a send ends in a typed outcome; nothing throws | `dispatch-mail.use-case.spec.ts` (every case); the "never throws" law of Task 21 |
| M-04 | a refusal is terminal, visible (row + send-settled), never retried | `send-mail.use-case.spec.ts` "refuses a reply whose target was never received …" |
| M-05 | the ledger row exists before the provider call; DISPATCHING is committed before transmission | `send-mail.use-case.spec.ts` "opens one QUEUED row …"; `dispatch-mail.use-case.spec.ts` "settles UNCONFIRMED when the process fails after DISPATCHING was committed" |
| M-06 | Message-ID `<rowId>@<from-domain>`, stored without brackets | `email-message-id.spec.ts`; `send-mail.use-case.spec.ts` "opens one QUEUED row with a deterministic Message-ID …" |
| M-07 | idempotency by `sendAttemptKey(turnId, attemptNo)` and one row per turn (v2 replaces the optional key and the 60 s window) | `send-mail.use-case.spec.ts` "is idempotent per turnId …"; `mail-rpc.handlers.spec.ts` |
| M-08 | only the dead-mailbox enhanced codes suppress; 530/534/535 are systemic | `smtp-error.spec.ts` |
| M-09 | a 5.1.1 at send time suppresses in this tenant only | `dispatch-mail.use-case.spec.ts` "suppresses an unknown recipient (550 5.1.1) once …"; `suppression-store` contract "… tenant-scoped" |
| M-10 | production wiring always binds the real transport; fakes only through `MailOverrides` in tests | `mail-architecture.spec.ts` (nodemailer only in `adapters/outbound/smtp`); `wiring.ts` |
| M-11 | every SMTP phase is bounded (45 s attempt deadline; connection/greeting/socket timeouts) | `smtp-transport.contract.spec.ts` "no answer to DATA → not-sent", "no answer after the body → outcome-unknown" |
| M-12 | verify and send authenticate | `connect-mailbox.use-case.spec.ts` "saves a BUSINESS mailbox only after one real SMTP AUTH and one IMAP LOGIN succeed …"; `smtp-transport.contract.spec.ts` "535 at AUTH …" |
| M-13 | send and receive health are separate lanes; `verifiedAt` cleared only by a credential rejection | `mailbox-health-repository` contract; `watcher.spec.ts` "a credential rejection …" vs "a NOOP that fails …" |
| M-14 | only connected (verified at save) ACTIVE BUSINESS mailboxes are watched | `watcher.spec.ts` "watches exactly the ACTIVE BUSINESS mailboxes …"; `connect-mailbox.use-case.spec.ts` "refuses and saves nothing when …" |
| M-15 | EXAMINE read-only; cursor in our database; `\Seen` unchanged | `imap-session.contract.spec.ts` "… leaves the messages unseen"; `cursor-repository` contract |
| M-16 | the cursor passes only concluded items; the 4th deterministic failure quarantines; UIDVALIDITY change re-reads a window | `sync-folder.use-case.spec.ts` "stops at an item that failed …", "UIDVALIDITY_RESET …"; `examine-message.use-case.spec.ts` "… quarantines the item at the 4th" |
| M-17 | one turn per mail (dedup key, partial unique index) | Review Focus 3 tests |
| M-18 | classification before forwarding; reports first | `mail-classify.spec.ts`; `examine-message.use-case.spec.ts` "skips %s without forwarding" (row "an auto-reply"), the bounce cases |
| M-19 | sender authentication is three-valued and fails open | `mail-auth.spec.ts`; `examine-message.use-case.spec.ts` (`authVerdict: 'pass'`) |
| M-20 | a large mail is read bounded, never dropped | `imap-session.contract.spec.ts` "reports a truncated body …"; `raw-mail.spec.ts` |
| M-21 | every examined item leaves one ledger state; retried and quarantined | `examine-message.use-case.spec.ts`; `reconcile-forwarding.use-case.spec.ts` |
| M-22 | a report suppresses only provably mailed addresses; 4.x.x never | Review Focus 4 test; `delivery-report.spec.ts` |
| M-23 | never answers itself; AI replies carry `Auto-Submitted` | `examine-message.use-case.spec.ts` "skips %s without forwarding" (row "an internal address"); `dispatch-mail.use-case.spec.ts` "sends once … Auto-Submitted for an AI turn" |
| M-24 | `In-Reply-To`, `References` ≤ 20, reply prefix not doubled | `threading.spec.ts`; `dispatch-mail.use-case.spec.ts` (headers) |
| M-25 | answering a person who wrote is allowed despite a bounce flag; reaching out first is not | `send-gates.spec.ts` (`suppressionBlocks`) |
| M-26 | erasure tombstones as HMACs; suppressions as HMACs with the reason in the key | `erase-contact-mail.use-case.spec.ts`; `erasure-tombstones` and `suppression-store` contracts; `mail-hasher.adapter.spec.ts` |
| M-27 | opt-out detection | not here: the conversation service owns opt-out (plan 07) |
| M-28 | mailbox health has typed columns and one adapter | `mailbox-health-repository` contract |
| M-29 | login ladder 1 → 60 min, 6 h for credentials, resets on success | `ladders.spec.ts`; Review Focus 5 tests |
| M-30 | a shared sweep's failure rule | not carried: v2 reports one check per mailbox (`mail-checks.spec.ts`) |
| M-31 | implicit TLS on 993/994, STARTTLS otherwise | `imap-target.spec.ts`; STARTTLS against a real server is the manual check of Step 4 item 1 |
| M-32 | credentials sealed (AES-256-GCM, AAD per row); replies never carry them | `mailbox-secret-store.pg.contract.spec.ts` "stores only the sealed form …"; `connect-mailbox.use-case.spec.ts` (no password in the reply) |
| M-33 | bare IP and private networks refused | `mail-host-guard.spec.ts`; `connect-mailbox.use-case.spec.ts` |
| M-34 | per-mailbox stranger policy; an unforwarded mail is still recorded with a reason | `examine-message.use-case.spec.ts` "skips a first-contact sender under REPLIES_AND_KNOWN …" |
| M-35 | the first-run backlog is stored but does not trigger the AI | `identity.spec.ts` (`FIRST_CONNECT` → suppressed); `sync-folder.use-case.spec.ts` "FIRST_CONNECT …" |
| M-36 | inbound text is capped | the 100,000-character cap of contracts §4.3 (`MAIL_LIMITS.maxForwardTextChars`; disagreement recorded in "Contract additions") |
| M-37 | row and event in one transaction; publish after commit | every use case writes events through `EventSink` inside `uow.run` (outbox); `mail.component.spec.ts` |
| M-38 | a failure keeps the provider's code (≤ 300 chars), never prose | `dispatch-mail.use-case.spec.ts` "… detail: '550 5.1.1'" |
| M-39 | a disabled channel refuses before spending | not here: channel enablement is the conversation's (plan 07); a paused mailbox refuses (`pause-mailbox.use-case.spec.ts`) |
| M-40 | the operator's stop switch stops AI and human mail | `pause-mailbox.use-case.spec.ts`; `dispatch-mail.use-case.spec.ts` "transmits nothing when sends are halted (FAILED SENDS_HALTED)" |
| M-41 | machine codes are not shown raw to a person | not here: the console (plan 09); mail stores codes only |
| M-42 | customer text is data | not here: the agent (plan 08) |
| M-43 | the OAuth sender | not carried: v2 has no OAuth mail (spec §7.2); CR/LF rule as M-01 |
| M-44 | an authenticated probe is cached 60 s | `connect-mailbox.use-case.spec.ts` "answers from the cache inside one minute …"; `pause-mailbox.use-case.spec.ts` (`authIfDue` "not-due") |
| M-45 | never mails as a domain it cannot sign for | v2 sends only as the mailbox's own address through its own SMTP (`send-mail.use-case.ts` builds `fromAddress` from the mailbox row) |
| M-46 | list mail and `List-Unsubscribe` | not carried: bulk mail is out of scope (spec §7.2 "Kapsam dışı") |
| M-47 | one seam puts mail on the wire | `mail-architecture.spec.ts` "one call site puts mail on the wire …" |

#### v1 end-to-end scenarios → v2 tests (spec §13.1)

Spec §13.1 carries over the 13 scenarios of v1's real-server loop test and the 25 of its inbound test. Each row names the v1 test (`file:line`, at commit `a08d21a9`) and the v2 test that covers it (file under `v2/services/mail/` and the test title), or why it does not apply to v2. The parts of a scenario that belong to another service (leads, conversations, notifications, the AI cue) are named with the plan that owns them; mail's half is what this plan tests. Two scenarios had no v2 test and got one (Task 12, marked **new**).

`backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` (13):

| v1 scenario | v2 test(s) |
|---|---|
| `:653` 1) connects the workspace mailbox by actually proving it against the server | `src/application/use-cases/connect-mailbox.use-case.spec.ts` "saves a BUSINESS mailbox only after one real SMTP AUTH and one IMAP LOGIN succeed, sealed secrets, audit with stepUpAt"; on the wire against GreenMail: `test/contracts/smtp-transport.contract.spec.ts` "the prober checks reachability without AUTH, and AUTH on its own connection" and `test/contracts/imap-session.contract.spec.ts` "examines read-only, searches, fetches head and body by PEEK, and leaves the messages unseen"; the host guard: `src/domain/mailbox/mail-host-guard.spec.ts` "refuses a name when ANY resolved address is private, link-local or reserved". v1's parked address claim (`pendingAddress`) does not apply: v2 has no sending-domain claim (spec §7.2 "Kapsam dışı": gönderim alan adları). |
| `:698` 2) a first tick against the real mailbox takes nothing and leaves a cursor | `src/application/use-cases/sync-folder.use-case.spec.ts` "FIRST_CONNECT: forwards only mail inside the look-back window and leaves the cursor at the end of the folder"; `src/domain/inbound/sync-plan.spec.ts` "FIRST_CONNECT without a cursor reads the last 24 h"; `test/component/mail-loop.component.spec.ts` (its `beforeAll` waits for `idling` after FIRST_CONNECT drained the empty INBOX). v2 differs on purpose: the first connect reads the last 24 h with automation suppressed (spec §7.2; `src/domain/inbound/identity.spec.ts` "applies the precedence UNAUTHENTICATED_SENDER > REPLY_TO_UNVERIFIED > FIRST_CONTACT_UNAUTHENTICATED > FIRST_CONNECT > UIDVALIDITY_RESET"). |
| `:716` 3) a cold stranger is read off the server, recorded, and deliberately not made a lead | `src/application/use-cases/examine-message.use-case.spec.ts` "skips a first-contact sender under REPLIES_AND_KNOWN unless the mail cites one of ours" (recorded with a reason, not forwarded). "Not a lead" is the conversation's (plan 07). |
| `:746` 4) a customer we already have writes in: one lead, a thread and an AI cue | `src/application/use-cases/examine-message.use-case.spec.ts` "forwards a human mail once: FORWARDED row, mail.inbound-received with the quote-stripped text, two hop marks"; `test/component/mail-loop.component.spec.ts` "forwards a customer mail once and answers it in the same thread; on the next turn the References chain grows". Lead adoption, the thread and the AI cue are plan 07's. |
| `:828` 5) the gateway's 1:1 answer really arrives, carrying our From, name, id and thread | `test/component/mail-loop.component.spec.ts` "forwards a customer mail once and answers it in the same thread; …" (read back over IMAP: Message-ID `<outbound_mail.id>@<from-domain>`, In-Reply-To, References, subject); `src/adapters/outbound/smtp/rfc822.spec.ts` "builds a text/plain message that a parser reads back exactly" (From address and the RFC 2047 display name `Örnek Satış`; no Reply-To, no List-*); `test/contracts/smtp-transport.contract.spec.ts` "logs in once, sends, reuses the session for the next send, and the mail arrives with our headers". |
| `:880` 6) platform-relay mail says whose it is and where a reply must land | Not applicable: the platform relay is out of scope (spec §7.2 "Kapsam dışı": platform rölesi); v2 sends only through the mailbox's own SMTP (invariant M-45). |
| `:913` 7) the customer replies over SMTP and it threads into the SAME conversation | `test/component/mail-loop.component.spec.ts` "… on the next turn the References chain grows" (the reply citing our Message-ID is forwarded with `email.inReplyTo` = our id); `src/application/use-cases/examine-message.use-case.spec.ts` "promotes an UNCONFIRMED send to SENT when the customer replies citing its Message-ID"; quote stripping: `src/domain/inbound/email-reply-text.spec.ts` "cuts at the Gmail English attribution". The conversation, the unread count and the notification are plan 07's. |
| `:965` 8) a DSN in the tenant mailbox suppresses the address and creates no lead | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses the recipient of a bounce that cites our Message-ID for that recipient, and links it to the turn"; `src/domain/inbound/mail-classify.spec.ts` "classifies the report BEFORE Auto-Submitted, or every DSN reads as an auto-reply". No lead: plan 07. |
| `:1025` 9) the next send to the bounced address is refused, and no mail leaves | `src/application/use-cases/dispatch-mail.use-case.spec.ts` "suppresses an unknown recipient (550 5.1.1) once, audits it, and the next send to them is refused"; `src/domain/outbound/send-gates.spec.ts` "lets a reply through a hard bounce only when the reply target was written by this recipient (v1 reply exemption)" (the gate reads the `HARD_BOUNCE` row a DSN writes in row 8). |
| `:1058` 10) a bulk mail arrives carrying the RFC 8058 header and its own footer link | Not applicable: the bulk class and the footer/RFC 8058 block are out of scope (spec §7.2 "Kapsam dışı"; invariant M-46). |
| `:1110` 11) pressing the link that arrived stops the next bulk send dead | Not applicable: no bulk mail and no unsubscribe link in v2 (spec §7.2 "Kapsam dışı"); opt-out is the conversation's (plan 07, invariant M-27). |
| `:1219` 12) a real bounce of mail the gateway really sent suppresses it — proved by our id coming back | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses the recipient of a bounce that cites our Message-ID for that recipient, and links it to the turn"; `src/domain/inbound/delivery-report.spec.ts` "falls back to the Message-ID inside the returned rfc822 headers". |
| `:1288` 13) a forged report naming people this workspace never mailed suppresses nobody | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID" (Review Focus 4). |

`backend/test/e2e/email-inbound.realdb.e2e-spec.ts` (25):

| v1 scenario | v2 test(s) |
|---|---|
| `:393` carries one mail from the mailbox to a message, a lead and the outbox | `src/application/use-cases/examine-message.use-case.spec.ts` "forwards a human mail once: FORWARDED row, mail.inbound-received with the quote-stripped text, two hop marks"; `test/component/mail.component.spec.ts` "an arriving mail becomes mail.inbound-received in the outbox; a reply to it is sent once and settles SENT". The message, lead and AI cue are plan 07's. |
| `:467` re-reading the same uid produces no second message | `src/application/use-cases/examine-message.use-case.spec.ts` "passes an already examined uid by its replay key without fetching it again"; `src/application/use-cases/sync-folder.use-case.spec.ts` "CONTINUE: a re-drain, an IDLE wake-up and a sweep over the same mail forward each message exactly once"; `test/contracts/inbound-ledger.contract.ts` "creates a NEW row, resumes it by replay key, and records a second copy and a third copy as duplicates" (memory and Postgres). |
| `:495` adopts the lead that already carries the address instead of making a second | Not applicable to mail: leads and contact identities are the conversation's (spec §7.3, plan 07); mail forwards only the authenticated `counterparty`. |
| `:528` routes on the envelope address, never on a display name that looks like one | `src/adapters/outbound/parser/raw-mail.spec.ts` "reads the REAL mailbox out of a forged display name" and "reads the structured identities rather than re-parsing a display name". |
| `:580` resolves a redelivery to the message it already has | `src/application/use-cases/examine-message.use-case.spec.ts` "records the same Message-ID under a second uid as a duplicate and forwards nothing new"; `test/component/mail-loop.component.spec.ts` "a re-delivered copy of the same mail (a second uid, same Message-ID) is recorded as a duplicate and forwarded nowhere". |
| `:592` survives the concurrent delivery the unique index exists to catch | **new** `test/contracts/inbound-ledger.pg.contract.spec.ts` "two drains racing on one Message-ID under different uids: one row is created and the loser is recorded as its duplicate" (Task 12). |
| `:622` gives a second tenant its own copy of a mail carrying the same Message-ID | **new** `test/contracts/inbound-ledger.pg.contract.spec.ts` "gives another mailbox and another tenant their own row for the same Message-ID (dedup is per tenant and mailbox, spec §7.2)" (Task 12). |
| `:686` suppresses the address a 5.x.x report names and projects it onto the lead | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses the recipient of a bounce that cites our Message-ID for that recipient, and links it to the turn" (`mail.bounce-recorded`, item SKIPPED, nothing forwarded for the report). The lead projection is plan 07's (it consumes `mail.bounce-recorded`). |
| `:736` suppresses nobody on a 4.x.x — that is a full mailbox, not a dead address | `src/domain/inbound/delivery-report.spec.ts` "never suppresses on a 4.x.x — that is a full mailbox or greylisting". |
| `:759` leaves the cursor put and files the uid that failed | `src/application/use-cases/sync-folder.use-case.spec.ts` "stops at an item that failed for an infrastructure reason and keeps the cursor before it"; `src/application/use-cases/examine-message.use-case.spec.ts` "reports an infrastructure failure (the session dropped mid-fetch) without writing a row". v2 differs on purpose: an infrastructure error stops the drain and is not counted against the item (spec §7.2), so no FAILED row is filed. |
| `:811` picks both mails up on the next tick, once the fetch works again | `src/application/use-cases/sync-folder.use-case.spec.ts` "stops at an item that failed for an infrastructure reason and keeps the cursor before it" (its second drain forwards both); `src/adapters/inbound/jobs/mail-jobs.spec.ts` "mail.inbound-retry reschedules a minute from now (not from the job's runAt) while no IMAP session is held". |
| `:850` answers 5xx and files the failure when the ingest breaks (tokenized webhook) | Not applicable: v2 mail has no inbound webhook; inbound is the IMAP watcher only (spec §7.2 "Gelen hat"). |
| `:875` takes the relay redelivery and lands the mail exactly once (tokenized webhook) | Not applicable: no inbound webhook in v2 (spec §7.2 "Gelen hat"). Redelivery over IMAP: row `:580`. |
| `:896` refuses a forged token without touching the database (tokenized webhook) | Not applicable: no inbound webhook in v2 (spec §7.2 "Gelen hat"). |
| `:911` climbs the ladder in the channel row and a good poll clears it | `src/adapters/inbound/imap/watcher.spec.ts` "a credential rejection climbs the login ladder from 1 min to the 6 h ceiling, clears verifiedAt, and waits it out" and "writes mail.mailbox-state-changed for LANE_DOWN and VERIFY_FAILED on a credential rejection, and LANE_UP when a later login succeeds" (the good login resets `imapLoginFailures` and `imapBackoffUntil`); `src/domain/mailbox/ladders.spec.ts` "climbs the login ladder 1, 2, 4, 8, 16, 32 minutes to 60 min, 6 h after a credential rejection (v1 nextBackoffMs)"; `test/contracts/mailbox-stores.contract.ts` "records lanes (since moves only on a change), logins of the last hour, back-off, auth state and last inbound" (typed `mailbox_health` columns replace v1's merged JSON, invariant M-28). |
| `:1018` suppresses the bounce of a mail the gateway sent, matched on the id the returned headers carry | `src/domain/inbound/delivery-report.spec.ts` "reads a returned Message-ID that the MTA folded onto its own line"; `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses the recipient of a bounce that cites our Message-ID for that recipient, and links it to the turn". |
| `:1060` suppresses the address that appears ONLY in the returned headers, beside our id | `src/domain/inbound/delivery-report.spec.ts` "takes the recipient from the returned To when the report names nobody it can read" (via `RawMail.returnedTo`, Task 3); the provenance check is the one of row `:1018`. |
| `:1082` suppresses the bounce of a mail the owner typed in their own client, read back from Sent | Not applicable: v2 reads INBOX only and keeps no Sent-folder echo; the only proof of a send is mail's own ledger (spec §7.2, "posta servisi bunu kendi gönderim defterinden bilir"; `SentMailProof`, Task 12), so such a report suppresses nobody — the safe side, a reply stays possible. |
| `:1120` refuses a forged report: a stranger naming a lead this workspace never mailed | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID" (its second report: an unknown id and an address never mailed). |
| `:1163` suppresses nobody on a 4.x.x, even for an address this workspace DID mail | `src/domain/inbound/delivery-report.spec.ts` "never suppresses on a 4.x.x — that is a full mailbox or greylisting" and "still suppresses nobody on a 4.x.x whose recipient came from the returned To". |
| `:1202` refuses a forgery that claims to be the tenant's OWN mail system | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID": the reporter's claimed identity (From, Reporting-MTA) is never an input of `corroborateReport` (Task 4), only the ledger is, so a report "from our own server" proves exactly as little. |
| `:1225` refuses a forgery that names nobody readable and points the returned To at a victim beside a REAL id | `src/application/use-cases/examine-message.use-case.spec.ts` "suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID" (its first report cites our real id for another address; `suppressions.rows` stays empty, so neither the named address nor our real recipient is suppressed); `src/domain/inbound/delivery-report.spec.ts` "takes the recipient from the returned To when the report names nobody it can read" (the returned To is only a candidate for that same check). |
| `:1254` refuses a forgery quoting the id of the owner's REAL Sent-folder mail to somebody else | The Sent-folder half does not apply (no Sent echo in v2, row `:1082`); the id-of-a-real-mail-to-somebody-else half is row `:1225`'s test. |
| `:1290` refuses the same forgery through the tokenized webhook | Not applicable: no inbound webhook in v2 (spec §7.2 "Gelen hat"); the forgery itself: row `:1225`. |
| `:1330` and the webhook still suppresses a genuine bounce of mail the gateway sent | Not applicable: no inbound webhook in v2 (spec §7.2 "Gelen hat"); the genuine bounce itself: row `:1018`. |

#### What this plan deliberately does not do

- No conversation logic: turns, opt-out, the reply policy, the send-permit answer and retries are plan 07; mail never retries a send on its own.
- No reply text and no AI: plan 08.
- No monitor e-mail probe (sending the probe mail, checking the echo): plan 09; mail only verifies the marker and echoes it.
- No console screens for mailboxes: plan 09.
- No deployment to the machine, no real `ghcr.io` digests, no secrets on disk: plan 10.
- No OAuth mail, no bulk or list mail, no İYS, no quotas, no quiet hours (spec §7.2 "Kapsam dışı").
- No provider auto-discovery (`smtp-autodiscover.ts` is not lifted: no use case calls it).
- No STARTTLS contract test (GreenMail has none); the owner's manual check covers it.
