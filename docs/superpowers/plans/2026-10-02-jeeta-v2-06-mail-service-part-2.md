# Jeeta v2 Mail Service (06, part 2 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `mail` service — mailbox connect/verify/pause/recover, the inbound line (one held IMAP connection per business mailbox, watcher state machine, NOOP proof, 60 s sweep, `SyncFolder`, `ExamineMessage`, dedup, identity and probe-marker rules, bounce handling, quarantine) and the outbound line (`SendMail` gates, ledger before dispatch, deterministic Message-ID, thread headers, two-step SMTP transport behind the send-permit fence, typed results, `cancel-send`, `send-status`) — with its heartbeat, health endpoints, retention, erasure consumer, and the channel-gateway contract suite passing against the real service.

**Architecture:** Hexagonal: `domain/` (pure rules, partly lifted from v1 as copies), `application/` (use cases over ports, tested with in-memory fakes), `adapters/` (Prisma 7 on PostgreSQL 16, nodemailer `SMTPConnection`, imapflow, mailparser, NATS through `@jeeta/bus`), and one composition root (`configureMailApp`). Every write goes through the transactional outbox; every command is idempotent through `processed_commands`; the conversation service decides, mail only carries (spec §7.2, §7.3).

**Tech Stack:** Node 24.21.0, TypeScript 6.0.3, pnpm 12.8.1 (catalog), NestJS 11.2.7 (HTTP edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, PostgreSQL 16.15, zod 4.6.5, Jest 30.5.2 + `@swc/jest`, ESLint 10.11.0 + typescript-eslint 8.71.0, nodemailer 8.0.11 + `@types/nodemailer` 7.0.11 and imapflow 2.0.0 (catalog pins of plan 01c), mailparser 3.9.23 + `@types/mailparser` 3.4.6 (new pins of this plan), GreenMail (the image digest pinned by plan 01b in `TEST_IMAGES.greenmail`).

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §6.1–§6.4, §7.2, §7.3 "Kanal sözleşmesi" and "Gönderim çiti", §8.1, §8.4 (mail's part), §9.1 (mail rows), §9.2, §9.5, §10.2, §10.4, §11.2, §11.3, §12.1, §13.1, §13.2, Ek A rows "mail (giden)" and "mail (gelen)") and
`docs/v2/contracts.md`

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (all three finished: the workspace and every `@jeeta/*` library, `v2/deploy/compose/compose.yaml` with `postgres`, `nats`, `nats-provision`, the database and role `v2_mail`, the `jeeta-migrate-down` / `jeeta-migration-roundtrip` CLIs, the test kit with its GreenMail rig and `describeChannelGatewayContract`, the CI lanes). Plan 02 (`2026-10-02-jeeta-v2-02-auth-service.md`) is not needed; this plan copies its package, Dockerfile and compose shapes.

> **Part 2 of 3.** Tasks 6–11. The Global Constraints, Review Focus, Contract additions and File map are in `2026-10-02-jeeta-v2-06-mail-service.md` (part 1), whose Tasks 1–5 must be finished first; Tasks 12–23 are in `2026-10-02-jeeta-v2-06-mail-service-part-3.md`.


---

### Task 6: Ports, use-case support, in-memory fakes and the repository contract suites (memory lane)

Spec §6.1 (ports in `application/ports/`), §13.1 ("every repository port has one contract suite run against the in-memory fake and the Postgres adapter"); contracts §6.2(e) (the port interfaces) with A1–A6 and A10, §9.3 (file naming: `test/fakes/<name>.fake.ts`, `test/contracts/<port-kebab>.contract.ts`, `<port-kebab>.memory.spec.ts`).

**Files:**
- Create: `v2/services/mail/src/application/use-case-context.ts`, `src/application/mail-deps.ts`
- Create: the 21 port files `v2/services/mail/src/application/ports/{cursor-repository,dns-resolver,erasure-tombstones,hop-marks,inbound-ledger,mail-hasher,mail-parser,mail-server-prober,mail-transport,mailbox-health-repository,mailbox-reader,mailbox-repository,mailbox-secret-store,outbound-ledger,probe-marker-key-store,probe-marker-verifier,probe-runs-seen,sent-mail-proof,server-check-board,suppression-store,watcher-registry}.port.ts`
- Create: `v2/services/mail/src/application/support/{unit-of-work,keyed-mutex,ledger-wire,events,settlement,mailbox-view,server-verification}.ts`
- Create: `v2/services/mail/src/adapters/outbound/memory/server-check-board.adapter.ts`
- Create: the 19 fakes `v2/services/mail/test/fakes/*.fake.ts`, `v2/services/mail/test/support/fixtures.ts`
- Test: `v2/services/mail/test/contracts/harness.ts`, `outbound-ledger.contract.ts`, `inbound-ledger.contract.ts`, `mailbox-stores.contract.ts` and the ten `*.memory.spec.ts`

**Interfaces:**
- Consumes: `UnitOfWork`, `UowOutcome`, `AbortUnitOfWork`, `TxHandle`, `CommandKey`, `DedupeKey`, `AuditLog`, `EventSink`, `JobQueue`, `OutboxStore`, `ExclusiveLock`, `ConsumedEvents`, `ProcessedCommands` (plan 01a `v2/libs/persistence/src/index.ts`); `Clock`, `IdGenerator`, `Scheduler`, `Result`, `DomainError` (plan 01a `@jeeta/kernel`); `SendPermitPort`, `SendsHaltedPort`, `makeEvent` and the mail schemas (plan 01a `@jeeta/contracts`); `describeRepositoryContract<P>(name, factories: { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> }, cases: (subject: () => P) => void): void` (plan 01c `@jeeta/test-kit`).
- Produces: every port interface named in the file list (exact members in the files); `interface UseCaseContext { tenantId; actor; correlationId; causationId; dedupe?; command?; stepUpAt? }`; `interface MailSettings`, `interface MailDeps`; `inUnitOfWork<T>(uow, ctx, fn: (tx) => Promise<Result<T, DomainError>>, responseOf?): Promise<UowOutcome<T>>`; `class KeyedMutex { run<T>(key: string, fn: () => Promise<T>): Promise<T> }`; `toSendStatus(r): ChannelSendStatus`, `settledEventData(r, promoted?): ChannelSendSettled`, `accountOf(mailboxId)`, `probeOf(r)`, `outcomeOf(r)`; `eventFor(deps, ctx, type, data)`; `settlementFor(r: TransportResult, now): { settlement; effect: 'none' | 'suppress-recipient' | 'halt-send-lane' | 'send-lane-ok' }`, `coreSettlement(...)`, `smtpDetail(...)`; `mailboxView(m, counterpart, hasCredentials): MailboxView`; `verifyServers(d, smtp, imap, imapLoginsAt): Promise<VerificationOutcome>`, `checkView(...)`; `class MemoryServerCheckBoard implements ServerCheckBoard`; the fakes `InMemory<Port>` (repositories) and `Fake<Port>` / `RecordingHopMarks` (IO ports), each exposing its rows for assertions; `interface RepoHarness<P> { subject: P; tx<T>(fn): Promise<T>; seedMailbox(m): Promise<void> }`, `memoryHarness(subject)`, `freshMailbox(h)`, `uid()`; the case functions `outboundLedgerCases`, `inboundLedgerCases`, `mailboxRepositoryCases`, `mailboxSecretStoreCases`, `cursorRepositoryCases`, `mailboxHealthCases`, `suppressionStoreCases`, `probeRunsSeenCases`, `erasureTombstonesCases`, `probeMarkerKeyStoreCases`; fixtures `TENANT`, `BUSINESS_ID`, `PROBE_ID`, `CONVERSATION_ID`, `RUN_ID`, `BUSINESS_ADDRESS`, `PROBE_ADDRESS`, `CONTACT_ADDRESS`, `mailboxRecord()`, `probeMailboxRecord()`, `nextTurnId()`, `sendCommand()`, `rawMessage()`, `dsnMessage()`.

The fakes keep the semantics the Postgres adapters must have (Task 12 runs the same suites against Postgres): conditional phase transitions, one row per turn, the partial dedup index, tenant scoping. A fake models no transaction: a write is immediate.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/test/contracts/harness.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { MailboxRecord } from '../../src/application/ports/mailbox-repository.port';
import { mailboxRecord, TENANT } from '../support/fixtures';

/** What every repository contract suite gets: the port, a way to run a write inside a transaction, and a way to create
 *  the mailbox rows the Postgres foreign keys require (a no-op in memory). */
export interface RepoHarness<P> {
  subject: P;
  tx<T>(fn: (tx: TxHandle) => Promise<T>): Promise<T>;
  seedMailbox(m: MailboxRecord): Promise<void>;
}

export function memoryHarness<P>(subject: P): RepoHarness<P> {
  return { subject, tx: (fn) => fn({} as TxHandle), seedMailbox: () => Promise.resolve() };
}

let seq = 0;
/** A fresh UUIDv7 per call, so cases never share rows (the Postgres lane keeps one schema per file). */
export function uid(): string { seq += 1; return `0190b000-0000-7000-8000-${seq.toString(16).padStart(12, '0')}`; }

/** A BUSINESS mailbox with a unique id and address, seeded through the harness. */
export async function freshMailbox<P>(h: RepoHarness<P>, over: Partial<MailboxRecord> = {}): Promise<MailboxRecord> {
  const id = uid();
  const m = mailboxRecord({ id, address: `box-${id.slice(-6)}@example.com`, ...over });
  await h.seedMailbox(m);
  return m;
}
export { TENANT };
export const OTHER_TENANT = '0190a000-0000-7000-8000-000000000002';
```

`v2/services/mail/test/contracts/outbound-ledger.contract.ts`:

```ts
import type { OutboundMailRecord, OutboundLedger, Settlement } from '../../src/application/ports/outbound-ledger.port';
import type { SentMailProof } from '../../src/application/ports/sent-mail-proof.port';
import { freshMailbox, OTHER_TENANT, TENANT, uid, type RepoHarness } from './harness';

export type OutboundSubject = OutboundLedger & SentMailProof;

export function outboundRow(mailboxId: string, over: Partial<OutboundMailRecord> = {}): OutboundMailRecord {
  const id = over.id ?? uid();
  const at = over.queuedAt ?? new Date('2026-10-02T00:00:00.000Z');
  return {
    id, tenantId: TENANT, turnId: uid(), mailboxId, conversationId: uid(), attemptNo: 1, mailClass: 'CONVERSATIONAL', author: 'AI',
    probeRunId: null, probeTurn: null, probeDepth: null, correlationId: uid(), replyToInboundItemId: null, toAddress: 'customer@example.net',
    toAddressNorm: 'customer@example.net', fromAddress: 'sales@example.com', fromName: 'Example Sales', subject: 'Re: Quote', textBody: 'Thanks.',
    messageId: `${id}@example.com`, inReplyTo: 'in-1@example.net', references: ['root@example.net', 'in-1@example.net'], autoSubmitted: true,
    phase: 'QUEUED', status: null, code: null, retriable: null, retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null,
    smtpCode: null, smtpEnhanced: null, notAfter: new Date('2026-10-02T01:00:00.000Z'), queuedAt: at, permitAt: null, dispatchingAt: null,
    sentAt: null, settledAt: null, promotedAt: null, promotedByInboundItemId: null, bouncedAt: null, complainedAt: null, tombstonedAt: null,
    createdAt: at, updatedAt: at, ...over,
  };
}
const sent = (at: Date): Settlement => ({ status: 'SENT', code: null, retriable: null, retryAfterMs: null, detail: null, transportResult: 'sent',
  smtpPhase: 'data-end', smtpCode: 250, smtpEnhanced: null, sentAt: at, settledAt: at });
const failed = (at: Date, retriable: boolean): Settlement => ({ status: 'FAILED', code: 'TRANSIENT', retriable, retryAfterMs: null, detail: 'NOT_SENT',
  transportResult: 'not-sent', smtpPhase: 'mail-from', smtpCode: null, smtpEnhanced: null, sentAt: null, settledAt: at });
const unconfirmed = (at: Date): Settlement => ({ status: 'UNCONFIRMED', code: 'OUTCOME_UNKNOWN', retriable: null, retryAfterMs: null, detail: null,
  transportResult: 'outcome-unknown', smtpPhase: 'data-end', smtpCode: null, smtpEnhanced: null, sentAt: null, settledAt: at });
const T = (s: string) => new Date(`2026-10-02T${s}.000Z`);

export function outboundLedgerCases(h: () => RepoHarness<OutboundSubject>): void {
  it('stores and returns a row field for field, by turn, id and Message-ID; another tenant sees nothing', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, row));
    expect(await h().subject.findByTurn(null, TENANT, row.turnId)).toEqual(row);
    expect(await h().subject.findById(TENANT, row.id)).toEqual(row);
    expect(await h().subject.findByMessageId(TENANT, row.messageId ?? '')).toEqual(row);
    expect(await h().subject.findById(OTHER_TENANT, row.id)).toBeNull();
  });

  it('refuses a second row for the same turnId', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, row));
    await expect(h().tx((tx) => h().subject.insert(tx, { ...outboundRow(m.id), turnId: row.turnId }))).rejects.toThrow();
  });

  it('moves QUEUED → DISPATCHING → SETTLED only from the expected phase (the conditional transitions)', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, row));
    expect(await h().tx((tx) => h().subject.markDispatching(tx, TENANT, row.id, T('00:00:01')))).toBe(true);
    expect(await h().tx((tx) => h().subject.markDispatching(tx, TENANT, row.id, T('00:00:02')))).toBe(false);
    expect(await h().tx((tx) => h().subject.settle(tx, TENANT, row.id, 'QUEUED', sent(T('00:00:03'))))).toBe(false);
    expect(await h().tx((tx) => h().subject.settle(tx, TENANT, row.id, 'DISPATCHING', sent(T('00:00:03'))))).toBe(true);
    expect(await h().subject.findById(TENANT, row.id)).toMatchObject({ phase: 'SETTLED', status: 'SENT', dispatchingAt: T('00:00:01'), sentAt: T('00:00:03'), smtpCode: 250 });
  });

  it('requeues only a retriable FAILED row for a higher attempt, clearing the settlement', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, row));
    await h().tx((tx) => h().subject.settle(tx, TENANT, row.id, 'QUEUED', failed(T('00:00:01'), true)));
    expect(await h().tx((tx) => h().subject.requeue(tx, TENANT, row.id, { attemptNo: 1, notAfter: T('01:00:00'), queuedAt: T('00:01:00') }))).toBe(false);
    expect(await h().tx((tx) => h().subject.requeue(tx, TENANT, row.id, { attemptNo: 2, notAfter: T('01:00:00'), queuedAt: T('00:01:00') }))).toBe(true);
    expect(await h().subject.findById(TENANT, row.id)).toMatchObject({ attemptNo: 2, phase: 'QUEUED', status: null, code: null, settledAt: null, messageId: row.messageId });
    const other = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, other));
    await h().tx((tx) => h().subject.settle(tx, TENANT, other.id, 'QUEUED', failed(T('00:00:01'), false)));
    expect(await h().tx((tx) => h().subject.requeue(tx, TENANT, other.id, { attemptNo: 2, notAfter: T('01:00:00'), queuedAt: T('00:01:00') }))).toBe(false);
  });

  it('promotes only an UNCONFIRMED row, once, and finds it by the Message-IDs a reply cites', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id);
    await h().tx((tx) => h().subject.insert(tx, row));
    await h().tx((tx) => h().subject.markDispatching(tx, TENANT, row.id, T('00:00:01')));
    await h().tx((tx) => h().subject.settle(tx, TENANT, row.id, 'DISPATCHING', unconfirmed(T('00:00:02'))));
    const found = await h().tx((tx) => h().subject.findUnconfirmedByMessageIds(tx, TENANT, m.id, ['x@example.net', row.messageId ?? '']));
    expect(found.map((r) => r.id)).toEqual([row.id]);
    const by = uid();
    expect(await h().tx((tx) => h().subject.promote(tx, TENANT, row.id, by, T('00:05:00')))).toBe(true);
    expect(await h().tx((tx) => h().subject.promote(tx, TENANT, row.id, by, T('00:06:00')))).toBe(false);
    expect(await h().subject.findById(TENANT, row.id)).toMatchObject({ status: 'SENT', promotedAt: T('00:05:00'), promotedByInboundItemId: by, sentAt: T('00:05:00') });
  });

  it('counts the rate window without REFUSED/CANCELLED rows, without the gate\'s own RATE_LIMITED delays and without the row being queued', async () => {
    const m = await freshMailbox(h());
    const rows = [outboundRow(m.id, { queuedAt: T('00:00:10') }), outboundRow(m.id, { queuedAt: T('00:00:20') }),
      outboundRow(m.id, { queuedAt: T('00:00:30'), phase: 'SETTLED', status: 'REFUSED', code: 'SUPPRESSED', settledAt: T('00:00:30') }),
      outboundRow(m.id, { queuedAt: T('00:00:40') }),
      outboundRow(m.id, { queuedAt: T('00:00:45'), phase: 'SETTLED', status: 'FAILED', code: 'RATE_LIMITED', retriable: true, retryAfterMs: 25_000, settledAt: T('00:00:45') })];
    for (const r of rows) await h().tx((tx) => h().subject.insert(tx, r));
    const w = await h().tx((tx) => h().subject.rateWindow(tx, TENANT, m.id, T('00:00:00'), rows[3]?.id ?? ''));
    expect(w).toEqual({ count: 2, oldestQueuedAt: T('00:00:10') });
    expect(await h().tx((tx) => h().subject.rateWindow(tx, TENANT, m.id, T('00:00:15'), rows[3]?.id ?? ''))).toEqual({ count: 1, oldestQueuedAt: T('00:00:20') });
  });

  it('lists DISPATCHING rows and QUEUED rows older than a time (tombstones excluded)', async () => {
    const m = await freshMailbox(h());
    const a = outboundRow(m.id, { queuedAt: T('00:00:00') });
    const b = outboundRow(m.id, { queuedAt: T('00:00:00') });
    await h().tx((tx) => h().subject.insert(tx, a));
    await h().tx((tx) => h().subject.insert(tx, b));
    await h().tx((tx) => h().subject.markDispatching(tx, TENANT, b.id, T('00:00:01')));
    const tomb = uid();
    await h().tx((tx) => h().subject.insertTombstone(tx, TENANT, tomb, uid(), T('00:00:00')));
    expect((await h().subject.listDispatching(TENANT)).map((r) => r.id)).toContain(b.id);
    const queued = (await h().subject.listQueuedBefore(TENANT, T('00:01:00'))).map((r) => r.id);
    expect(queued).toContain(a.id);
    expect(queued).not.toContain(tomb);
    expect(await h().subject.findById(TENANT, tomb)).toMatchObject({ phase: 'SETTLED', status: 'CANCELLED', tombstonedAt: T('00:00:00'), mailboxId: null });
  });

  it('answers the provenance questions: sent to an address within a window, and the sent row of a Message-ID', async () => {
    const m = await freshMailbox(h());
    const row = outboundRow(m.id, { toAddressNorm: 'proof@example.net' });
    await h().tx((tx) => h().subject.insert(tx, row));
    expect(await h().subject.sentToWithin(TENANT, 'proof@example.net', T('00:00:00'))).toBe(false);
    expect(await h().subject.findSentByMessageId(TENANT, row.messageId ?? '')).toBeNull();
    await h().tx((tx) => h().subject.markDispatching(tx, TENANT, row.id, T('00:00:01')));
    await h().tx((tx) => h().subject.settle(tx, TENANT, row.id, 'DISPATCHING', sent(T('00:00:02'))));
    expect(await h().subject.sentToWithin(TENANT, 'proof@example.net', T('00:00:00'))).toBe(true);
    expect(await h().subject.sentToWithin(TENANT, 'proof@example.net', T('00:00:03'))).toBe(false);
    expect(await h().subject.hasSentTo(TENANT, m.id, 'proof@example.net')).toBe(true);
    expect(await h().subject.findSentByMessageId(TENANT, row.messageId ?? '')).toMatchObject({ toAddressNorm: 'proof@example.net' });
    expect(await h().subject.findSentByMessageId(OTHER_TENANT, row.messageId ?? '')).toBeNull();
  });

  it('reports per-mailbox stats (pending, unconfirmed, failure streak)', async () => {
    const m = await freshMailbox(h());
    const ok = outboundRow(m.id, { queuedAt: T('00:00:00') });
    const bad = outboundRow(m.id, { queuedAt: T('00:00:10') });
    const pending = outboundRow(m.id, { queuedAt: T('00:00:20') });
    for (const r of [ok, bad, pending]) await h().tx((tx) => h().subject.insert(tx, r));
    await h().tx((tx) => h().subject.settle(tx, TENANT, ok.id, 'QUEUED', sent(T('00:00:05'))));
    await h().tx((tx) => h().subject.settle(tx, TENANT, bad.id, 'QUEUED', failed(T('00:00:15'), true)));
    expect(await h().subject.stats(TENANT, m.id, T('00:00:30'))).toMatchObject({ pending: 1, oldestPendingAgeMs: 10_000, unconfirmed: 0,
      lastSentAt: T('00:00:05'), failureStreak: 1, queuedLastMinute: 3, queuedLastHour: 3 });
  });

  it('pages the ledger newest id first and filters by turn', async () => {
    const m = await freshMailbox(h());
    const rows = [outboundRow(m.id), outboundRow(m.id), outboundRow(m.id)];
    for (const r of rows) await h().tx((tx) => h().subject.insert(tx, r));
    const q = { tenantId: TENANT, mailboxId: m.id, turnId: null, conversationId: null, probeRunId: null, state: null, limit: 2 };
    const p1 = await h().subject.list({ ...q, cursor: null });
    expect(p1.rows.map((r) => r.id)).toEqual([rows[2]?.id, rows[1]?.id]);
    const p2 = await h().subject.list({ ...q, cursor: p1.nextCursor });
    expect(p2).toEqual({ rows: [expect.objectContaining({ id: rows[0]?.id })], nextCursor: null });
    expect((await h().subject.list({ ...q, turnId: rows[1]?.turnId ?? null, cursor: null })).rows).toHaveLength(1);
  });

  it('finds rows for an erasure by conversation or address, and deletes them only in the tenant', async () => {
    const m = await freshMailbox(h());
    const a = outboundRow(m.id, { toAddressNorm: 'erase-me@example.net' });
    const b = outboundRow(m.id);
    for (const r of [a, b]) await h().tx((tx) => h().subject.insert(tx, r));
    const found = await h().tx((tx) => h().subject.findForErasure(tx, TENANT, { conversationIds: [b.conversationId ?? ''], addressNorms: ['erase-me@example.net'] }));
    expect(found.map((r) => r.id).sort()).toEqual([a.id, b.id].sort());
    expect(await h().tx((tx) => h().subject.deleteByIds(tx, OTHER_TENANT, [a.id]))).toBe(0);
    expect(await h().tx((tx) => h().subject.deleteByIds(tx, TENANT, [a.id, b.id]))).toBe(2);
    expect(await h().subject.findById(TENANT, a.id)).toBeNull();
  });
}
```

`v2/services/mail/test/contracts/inbound-ledger.contract.ts`:

```ts
import type { InboundLedger, NewInboundItem } from '../../src/application/ports/inbound-ledger.port';
import { freshMailbox, OTHER_TENANT, TENANT, uid, type RepoHarness } from './harness';

export function newInbound(mailboxId: string, over: Partial<NewInboundItem> = {}): NewInboundItem {
  return { id: uid(), tenantId: TENANT, mailboxId, folder: 'INBOX', uidValidity: 7, uid: 1, dedupKey: `${uid()}@example.net`, messageId: null,
    syncMode: 'CONTINUE', source: 'imap-idle', receivedAt: new Date('2026-10-01T23:59:00.000Z'), correlationId: uid(),
    fromAddress: 'customer@example.net', fromAddressNorm: 'customer@example.net', fromName: 'Customer', subject: 'Quote', ...over };
}
const T = (s: string) => new Date(`2026-10-02T${s}.000Z`);

export function inboundLedgerCases(h: () => RepoHarness<InboundLedger>): void {
  it('creates a NEW row, resumes it by replay key, and records a second copy and a third copy as duplicates', async () => {
    const m = await freshMailbox(h());
    const first = newInbound(m.id, { uid: 10 });
    const a = await h().tx((tx) => h().subject.open(tx, first));
    expect(a).toMatchObject({ outcome: 'created', row: { id: first.id, state: 'NEW', errorCount: 0, references: [], uidValidity: 7, uid: 10 } });
    expect(await h().tx((tx) => h().subject.open(tx, { ...first, id: uid() }))).toMatchObject({ outcome: 'resumed', row: { id: first.id } });
    const copy = await h().tx((tx) => h().subject.open(tx, newInbound(m.id, { uid: 11, dedupKey: first.dedupKey })));
    expect(copy).toMatchObject({ outcome: 'duplicate', row: { state: 'SKIPPED', reason: 'duplicate', duplicateOfItemId: first.id } });
    const third = await h().tx((tx) => h().subject.open(tx, newInbound(m.id, { uid: 12, dedupKey: first.dedupKey })));
    expect(third).toMatchObject({ outcome: 'duplicate', row: { duplicateOfItemId: first.id } });
    expect(await h().subject.findByDedupKey(TENANT, m.id, first.dedupKey)).toMatchObject({ id: first.id });
    expect(await h().subject.findByReplayKey(TENANT, m.id, 'INBOX', 7, 11)).toMatchObject({ reason: 'duplicate' });
    expect(await h().subject.findByReplayKey(TENANT, m.id, 'INBOX', 8, 11)).toBeNull();
  });

  it('keeps uidValidity and uid above 2^31 exactly', async () => {
    const m = await freshMailbox(h());
    const big = newInbound(m.id, { uidValidity: 4_294_967_295, uid: 4_294_967_290 });
    await h().tx((tx) => h().subject.open(tx, big));
    expect(await h().subject.findByReplayKey(TENANT, m.id, 'INBOX', 4_294_967_295, 4_294_967_290)).toMatchObject({ id: big.id, uid: 4_294_967_290 });
  });

  it('updates fields, counts item errors, and answers latestReceivedFrom', async () => {
    const m = await freshMailbox(h());
    const row = newInbound(m.id, { fromAddressNorm: 'latest@example.net', receivedAt: T('00:00:10') });
    await h().tx((tx) => h().subject.open(tx, row));
    await h().tx((tx) => h().subject.update(tx, TENANT, row.id, { state: 'FORWARDED', references: ['a@example.net', 'b@example.net'], eventId: uid(),
      lastPublishedAt: T('00:00:20'), probeRunId: uid(), probeTurn: 1, probeDepth: 'full' }));
    expect(await h().subject.findById(TENANT, row.id)).toMatchObject({ state: 'FORWARDED', references: ['a@example.net', 'b@example.net'], probeDepth: 'full' });
    expect(await h().tx((tx) => h().subject.recordItemError(tx, TENANT, row.id, 'PARSE'))).toEqual({ errorCount: 1 });
    expect(await h().tx((tx) => h().subject.recordItemError(tx, TENANT, row.id, 'PARSE'))).toEqual({ errorCount: 2 });
    expect(await h().subject.latestReceivedFrom(TENANT, m.id, 'latest@example.net')).toEqual(T('00:00:10'));
    expect(await h().subject.findById(OTHER_TENANT, row.id)).toBeNull();
  });

  it('lists FORWARDED rows due for a republish (published at least 2 minutes ago) and counts states', async () => {
    const m = await freshMailbox(h());
    const due = newInbound(m.id, { uid: 1 });
    const fresh = newInbound(m.id, { uid: 2 });
    for (const r of [due, fresh]) await h().tx((tx) => h().subject.open(tx, r));
    await h().tx((tx) => h().subject.update(tx, TENANT, due.id, { state: 'FORWARDED', eventId: uid(), lastPublishedAt: T('00:00:00') }));
    await h().tx((tx) => h().subject.update(tx, TENANT, fresh.id, { state: 'FORWARDED', eventId: uid(), lastPublishedAt: T('00:01:30') }));
    const ids = (await h().subject.dueForRepublish(TENANT, T('00:02:30'), 100)).map((r) => r.id);
    expect(ids).toContain(due.id);
    expect(ids).not.toContain(fresh.id);
    expect(await h().subject.counts(TENANT, m.id)).toMatchObject({ awaitingAck: 2, forwardFailed: 0, quarantined: 0 });
  });

  it('pages by id, finds erasure rows by id, conversation or address, and deletes only in the tenant', async () => {
    const m = await freshMailbox(h());
    const rows = [newInbound(m.id, { uid: 1, fromAddressNorm: 'gone@example.net' }), newInbound(m.id, { uid: 2 }), newInbound(m.id, { uid: 3 })];
    for (const r of rows) await h().tx((tx) => h().subject.open(tx, r));
    const page = await h().subject.list({ tenantId: TENANT, mailboxId: m.id, conversationId: null, probeRunId: null, state: null, cursor: null, limit: 2 });
    expect(page.rows.map((r) => r.id)).toEqual([rows[2]?.id, rows[1]?.id]);
    const found = await h().tx((tx) => h().subject.findForErasure(tx, TENANT, { ids: [rows[1]?.id ?? ''], conversationIds: [], addressNorms: ['gone@example.net'] }));
    expect(found.map((r) => r.id).sort()).toEqual([rows[0]?.id, rows[1]?.id].sort());
    expect(await h().tx((tx) => h().subject.deleteByIds(tx, OTHER_TENANT, [rows[0]?.id ?? '']))).toBe(0);
    expect(await h().tx((tx) => h().subject.deleteByIds(tx, TENANT, found.map((r) => r.id)))).toBe(2);
  });
}
```

`v2/services/mail/test/contracts/mailbox-stores.contract.ts`:

```ts
// Contract cases of the small mailbox stores. One file keeps the cases next to each other; each port still has its own
// describeRepositoryContract registration (contracts §9.3 "Port contract suite").
import type { CursorRepository } from '../../src/application/ports/cursor-repository.port';
import type { ErasureTombstones } from '../../src/application/ports/erasure-tombstones.port';
import type { MailboxHealthRepository } from '../../src/application/ports/mailbox-health-repository.port';
import type { MailboxRepository } from '../../src/application/ports/mailbox-repository.port';
import type { MailboxSecretStore } from '../../src/application/ports/mailbox-secret-store.port';
import type { ProbeMarkerKeyStore } from '../../src/application/ports/probe-marker-key-store.port';
import type { ProbeRunsSeen } from '../../src/application/ports/probe-runs-seen.port';
import type { SuppressionStore } from '../../src/application/ports/suppression-store.port';
import { freshMailbox, OTHER_TENANT, TENANT, uid, type RepoHarness } from './harness';
import { mailboxRecord } from '../support/fixtures';

const T = (s: string) => new Date(`2026-10-02T${s}.000Z`);

export function mailboxRepositoryCases(h: () => RepoHarness<MailboxRepository>): void {
  it('inserts, finds and lists a mailbox; one ACTIVE row per address; REMOVED rows only with includeRemoved', async () => {
    const id = uid();
    const m = mailboxRecord({ id, address: `repo-${id.slice(-6)}@example.com` });
    await h().tx((tx) => h().subject.insert(tx, m));
    expect(await h().subject.findById(null, TENANT, id)).toEqual(m);
    expect(await h().tx((tx) => h().subject.findById(tx, TENANT, id))).toEqual(m);
    expect(await h().subject.findActiveByAddress(TENANT, m.address)).toEqual(m);
    expect(await h().subject.findById(null, OTHER_TENANT, id)).toBeNull();
    await expect(h().tx((tx) => h().subject.insert(tx, { ...m, id: uid() }))).rejects.toThrow();
    await h().tx((tx) => h().subject.update(tx, TENANT, id, { status: 'REMOVED', removedAt: T('00:00:01'), pausedBy: { kind: 'system', id: 'mail:send-lane' } }));
    expect(await h().subject.findActiveByAddress(TENANT, m.address)).toBeNull();
    expect((await h().subject.list(TENANT, { role: 'BUSINESS', includeRemoved: false })).map((x) => x.id)).not.toContain(id);
    expect((await h().subject.list(TENANT, { role: 'BUSINESS', includeRemoved: true })).find((x) => x.id === id)).toMatchObject({ pausedBy: { kind: 'system' } });
  });

  it('finds the ACTIVE PROBE mailbox of a business mailbox', async () => {
    const id = uid();
    const business = mailboxRecord({ id, address: `biz-${id.slice(-6)}@example.com` });
    const probe = mailboxRecord({ id: uid(), role: 'PROBE', address: `probe-${id.slice(-6)}@example.org`, probesMailboxId: id, smtp: null, imap: null });
    await h().tx((tx) => h().subject.insert(tx, business));
    await h().tx((tx) => h().subject.insert(tx, probe));
    expect(await h().subject.findActiveProbeFor(TENANT, id)).toEqual(probe);
  });
}

export function mailboxSecretStoreCases(h: () => RepoHarness<MailboxSecretStore>): void {
  it('returns what was put, overwrites on put, and is unreadable for an unknown mailbox or tenant', async () => {
    const m = await freshMailbox(h());
    await h().tx((tx) => h().subject.put(tx, TENANT, m.id, { smtpPassword: 'test-smtp-1', imapPassword: 'test-imap-1' }));
    await h().tx((tx) => h().subject.put(tx, TENANT, m.id, { smtpPassword: 'test-smtp-2', imapPassword: 'test-imap-2' }));
    expect(await h().subject.get(TENANT, m.id)).toEqual({ ok: true, value: { smtpPassword: 'test-smtp-2', imapPassword: 'test-imap-2' } });
    expect(await h().subject.get(TENANT, uid())).toEqual({ ok: false, error: { code: 'MAIL_SECRET_UNREADABLE' } });
    expect(await h().subject.get(OTHER_TENANT, m.id)).toEqual({ ok: false, error: { code: 'MAIL_SECRET_UNREADABLE' } });
  });
}

export function cursorRepositoryCases(h: () => RepoHarness<CursorRepository>): void {
  it('saves and returns the cursor of a folder (upsert), null for another folder', async () => {
    const m = await freshMailbox(h());
    const c = { tenantId: TENANT, mailboxId: m.id, folder: 'INBOX', uidValidity: 3_000_000_000, lastUid: 41, lastDrainAt: T('00:00:01'), firstConnectAt: T('00:00:00'), lastResetAt: null };
    await h().subject.save(null, c);
    await h().tx((tx) => h().subject.save(tx, { ...c, lastUid: 42 }));
    expect(await h().subject.get(TENANT, m.id, 'INBOX')).toEqual({ uidValidity: 3_000_000_000, lastUid: 42, lastDrainAt: T('00:00:01'), firstConnectAt: T('00:00:00'), lastResetAt: null });
    expect(await h().subject.get(TENANT, m.id, 'Archive')).toBeNull();
  });
}

export function mailboxHealthCases(h: () => RepoHarness<MailboxHealthRepository>): void {
  it('records lanes (since moves only on a change), logins of the last hour, back-off, auth state and last inbound', async () => {
    const m = await freshMailbox(h());
    await h().subject.recordLane(TENANT, m.id, 'send', { ok: true, at: T('00:00:00'), error: null, reason: null });
    await h().subject.recordLane(TENANT, m.id, 'send', { ok: true, at: T('00:00:10'), error: null, reason: null });
    await h().subject.recordLane(TENANT, m.id, 'receive', { ok: false, at: T('00:00:20'), error: 'AUTHENTICATIONFAILED', reason: 'AUTH_FAILED' });
    const at = (min: number) => new Date(T('00:00:00').getTime() + min * 60_000);
    await h().subject.recordLogin(TENANT, m.id, 'imap', at(-70));
    const logins = await h().subject.recordLogin(TENANT, m.id, 'imap', at(0));
    expect(logins).toEqual([at(0)]);
    await h().subject.recordImapBackoff(TENANT, m.id, 2, at(5));
    await h().subject.recordSmtpAuth(TENANT, m.id, 'up', T('00:00:30'));
    await h().tx((tx) => h().subject.touchInbound(tx, TENANT, m.id, T('00:00:40')));
    expect(await h().subject.get(TENANT, m.id)).toMatchObject({ sendOk: true, sendSince: T('00:00:00'), sendLastOkAt: T('00:00:10'), receiveOk: false,
      receiveReason: 'AUTH_FAILED', receiveLastError: 'AUTHENTICATIONFAILED', imapLoginFailures: 2, imapBackoffUntil: at(5), imapLoginsAt: [at(0)],
      smtpAuthState: 'up', smtpAuthCheckedAt: T('00:00:30'), lastInboundAt: T('00:00:40') });
  });
}

export function suppressionStoreCases(h: () => RepoHarness<SuppressionStore>): void {
  it('inserts a suppression once per (address hash, reason) and finds it under any of the given hashes, tenant-scoped', async () => {
    const hash = `EMAIL:k2:${uid()}`;
    const s = { id: uid(), tenantId: TENANT, addressHash: hash, reason: 'HARD_BOUNCE' as const, source: 'dsn:1', at: T('00:00:00') };
    expect(await h().tx((tx) => h().subject.suppress(tx, s))).toBe('inserted');
    expect(await h().tx((tx) => h().subject.suppress(tx, { ...s, id: uid() }))).toBe('exists');
    expect(await h().subject.active(TENANT, ['EMAIL:k1:other', hash])).toEqual([{ reason: 'HARD_BOUNCE', createdAt: T('00:00:00') }]);
    expect(await h().subject.active(OTHER_TENANT, [hash])).toEqual([]);
  });
}

export function probeRunsSeenCases(h: () => RepoHarness<ProbeRunsSeen>): void {
  it('claims a (run, turn) once and prunes old claims', async () => {
    const m = await freshMailbox(h());
    const claim = { tenantId: TENANT, runId: uid(), turn: 2, mailboxId: m.id, inboundItemId: uid(), at: T('00:00:00') };
    expect(await h().tx((tx) => h().subject.claim(tx, claim))).toBe('new');
    expect(await h().tx((tx) => h().subject.claim(tx, { ...claim, inboundItemId: uid() }))).toBe('seen');
    expect(await h().tx((tx) => h().subject.claim(tx, { ...claim, turn: 3 }))).toBe('new');
    expect(await h().subject.prune(T('00:00:01'))).toBeGreaterThanOrEqual(2);
    expect(await h().tx((tx) => h().subject.claim(tx, claim))).toBe('new');
  });
}

export function erasureTombstonesCases(h: () => RepoHarness<ErasureTombstones>): void {
  it('writes each (mailbox, dedup hash) once and answers has() for any hash of the ring', async () => {
    const m = await freshMailbox(h());
    const erasureId = uid();
    const rows = [{ tenantId: TENANT, mailboxId: m.id, dedupKeyHash: `DEDUP:k2:${uid()}`, erasureId, at: T('00:00:00') }];
    expect(await h().tx((tx) => h().subject.write(tx, rows))).toBe(1);
    expect(await h().tx((tx) => h().subject.write(tx, rows))).toBe(0);
    expect(await h().subject.has(TENANT, m.id, ['DEDUP:k1:x', rows[0]?.dedupKeyHash ?? ''])).toBe(true);
    expect(await h().subject.has(OTHER_TENANT, m.id, [rows[0]?.dedupKeyHash ?? ''])).toBe(false);
  });
}

export type ProbeKeySubject = ProbeMarkerKeyStore & { loadRing(tenantId: string): Promise<Array<{ kid: string; keyBase64: string; active: boolean }>> };
export function probeMarkerKeyStoreCases(h: () => RepoHarness<ProbeKeySubject>): void {
  it('replaces the ring: unknown kids deleted, exactly one active row, keys come back as given', async () => {
    const k = (n: number) => Buffer.alloc(32, n).toString('base64');
    await h().tx((tx) => h().subject.replaceRing(tx, TENANT, { activeKid: 'k1', keys: [{ kid: 'k1', keyBase64: k(1) }, { kid: 'k0', keyBase64: k(2) }] }, T('00:00:00')));
    const out = await h().tx((tx) => h().subject.replaceRing(tx, TENANT, { activeKid: 'k2', keys: [{ kid: 'k2', keyBase64: k(3) }, { kid: 'k1', keyBase64: k(1) }] }, T('00:01:00')));
    expect(out).toEqual({ activeKid: 'k2', storedKids: ['k2', 'k1'] });
    const ring = (await h().subject.loadRing(TENANT)).sort((a, b) => a.kid.localeCompare(b.kid));
    expect(ring).toEqual([{ kid: 'k1', keyBase64: k(1), active: false }, { kid: 'k2', keyBase64: k(3), active: true }]);
  });
}
```

The ten memory-lane registrations:

`v2/services/mail/test/contracts/cursor-repository.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryCursorRepository } from '../fakes/cursor-repository.fake';
import { memoryHarness } from './harness';
import { cursorRepositoryCases } from './mailbox-stores.contract';

describeRepositoryContract('cursor-repository', { memory: () => Promise.resolve(memoryHarness(new InMemoryCursorRepository())) }, cursorRepositoryCases);
```

`v2/services/mail/test/contracts/erasure-tombstones.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryErasureTombstones } from '../fakes/erasure-tombstones.fake';
import { memoryHarness } from './harness';
import { erasureTombstonesCases } from './mailbox-stores.contract';

describeRepositoryContract('erasure-tombstones', { memory: () => Promise.resolve(memoryHarness(new InMemoryErasureTombstones())) }, erasureTombstonesCases);
```

`v2/services/mail/test/contracts/inbound-ledger.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryInboundLedger } from '../fakes/inbound-ledger.fake';
import { memoryHarness } from './harness';
import { inboundLedgerCases } from './inbound-ledger.contract';

describeRepositoryContract('inbound-ledger', { memory: () => Promise.resolve(memoryHarness(new InMemoryInboundLedger())) }, inboundLedgerCases);
```

`v2/services/mail/test/contracts/mailbox-health-repository.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryMailboxHealthRepository } from '../fakes/mailbox-health-repository.fake';
import { memoryHarness } from './harness';
import { mailboxHealthCases } from './mailbox-stores.contract';

describeRepositoryContract('mailbox-health-repository', { memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxHealthRepository())) }, mailboxHealthCases);
```

`v2/services/mail/test/contracts/mailbox-repository.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryMailboxRepository } from '../fakes/mailbox-repository.fake';
import { memoryHarness } from './harness';
import { mailboxRepositoryCases } from './mailbox-stores.contract';

describeRepositoryContract('mailbox-repository', { memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxRepository())) }, mailboxRepositoryCases);
```

`v2/services/mail/test/contracts/mailbox-secret-store.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryMailboxSecretStore } from '../fakes/mailbox-secret-store.fake';
import { memoryHarness } from './harness';
import { mailboxSecretStoreCases } from './mailbox-stores.contract';

describeRepositoryContract('mailbox-secret-store', { memory: () => Promise.resolve(memoryHarness(new InMemoryMailboxSecretStore())) }, mailboxSecretStoreCases);
```

`v2/services/mail/test/contracts/outbound-ledger.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryOutboundLedger } from '../fakes/outbound-ledger.fake';
import { memoryHarness } from './harness';
import { outboundLedgerCases } from './outbound-ledger.contract';

describeRepositoryContract('outbound-ledger', { memory: () => Promise.resolve(memoryHarness(new InMemoryOutboundLedger())) }, outboundLedgerCases);
```

`v2/services/mail/test/contracts/probe-marker-key-store.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryProbeMarkerKeyStore } from '../fakes/probe-marker-key-store.fake';
import { memoryHarness } from './harness';
import { probeMarkerKeyStoreCases } from './mailbox-stores.contract';

describeRepositoryContract('probe-marker-key-store', { memory: () => Promise.resolve(memoryHarness(new InMemoryProbeMarkerKeyStore())) }, probeMarkerKeyStoreCases);
```

`v2/services/mail/test/contracts/probe-runs-seen.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryProbeRunsSeen } from '../fakes/probe-runs-seen.fake';
import { memoryHarness } from './harness';
import { probeRunsSeenCases } from './mailbox-stores.contract';

describeRepositoryContract('probe-runs-seen', { memory: () => Promise.resolve(memoryHarness(new InMemoryProbeRunsSeen())) }, probeRunsSeenCases);
```

`v2/services/mail/test/contracts/suppression-store.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemorySuppressionStore } from '../fakes/suppression-store.fake';
import { memoryHarness } from './harness';
import { suppressionStoreCases } from './mailbox-stores.contract';

describeRepositoryContract('suppression-store', { memory: () => Promise.resolve(memoryHarness(new InMemorySuppressionStore())) }, suppressionStoreCases);
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs test/contracts`   Expected: FAIL, 10 suites, each with `Cannot find module '../fakes/<port>.fake' from 'test/contracts/<port>.memory.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-case-context.ts`:

```ts
import type { Actor } from '@jeeta/contracts';
import type { CommandKey, DedupeKey } from '@jeeta/persistence';

/** contracts §9.3 "Use-case context type", plus `command` (contract addition A5): the processed_commands key of the
 *  RPC that started the use case (spec §6.3 "Komutlar": recorded in the same transaction as the effect). */
export interface UseCaseContext {
  tenantId: string;
  actor: Actor;
  correlationId: string;
  causationId: string | null;
  dedupe?: DedupeKey;
  command?: CommandKey;
  /** The checked step-up time (unix s) of a step-up command (contracts §3.3 RpcCall.stepUpAt); written into the audit row. */
  stepUpAt?: number | null;
}
```

`v2/services/mail/src/application/mail-deps.ts`:

```ts
import type { Clock, IdGenerator, Scheduler } from '@jeeta/kernel';
import type { AuditLog, ConsumedEvents, EventSink, ExclusiveLock, JobQueue, OutboxStore, ProcessedCommands, UnitOfWork } from '@jeeta/persistence';
import type { SendPermitPort, SendsHaltedPort } from '@jeeta/contracts';
import type { CursorRepository } from './ports/cursor-repository.port';
import type { DnsResolver } from './ports/dns-resolver.port';
import type { ErasureTombstones } from './ports/erasure-tombstones.port';
import type { HopMarks } from './ports/hop-marks.port';
import type { InboundLedger } from './ports/inbound-ledger.port';
import type { MailHasher } from './ports/mail-hasher.port';
import type { MailParser } from './ports/mail-parser.port';
import type { MailServerProber } from './ports/mail-server-prober.port';
import type { MailTransport } from './ports/mail-transport.port';
import type { MailboxHealthRepository } from './ports/mailbox-health-repository.port';
import type { MailboxReader } from './ports/mailbox-reader.port';
import type { MailboxRepository } from './ports/mailbox-repository.port';
import type { MailboxSecretStore } from './ports/mailbox-secret-store.port';
import type { OutboundLedger } from './ports/outbound-ledger.port';
import type { ProbeMarkerKeyStore } from './ports/probe-marker-key-store.port';
import type { ProbeMarkerVerifier } from './ports/probe-marker-verifier.port';
import type { ProbeRunsSeen } from './ports/probe-runs-seen.port';
import type { SentMailProof } from './ports/sent-mail-proof.port';
import type { ServerCheckBoard } from './ports/server-check-board.port';
import type { SuppressionStore } from './ports/suppression-store.port';
import type { WatcherRegistry } from './ports/watcher-registry.port';

/** Settings the composition root reads from MailEnv (contracts §6.2(a)) and hands to the core. */
export interface MailSettings {
  tenantId: string;
  internalAddresses: readonly string[];
  allowPrivateHosts: boolean;
  tlsRejectUnauthorized: boolean;
  extraCaPem: string | null;
}

/** Every port the mail use cases may use; each use case takes the subset it names (Pick<MailDeps, 'clock' | 'uow'>, for example). */
export interface MailDeps {
  settings: MailSettings;
  clock: Clock;
  ids: IdGenerator;
  scheduler: Scheduler;
  uow: UnitOfWork;
  audit: AuditLog;
  events: EventSink;
  jobs: JobQueue;
  outbox: OutboxStore;
  lock: ExclusiveLock;
  consumed: ConsumedEvents;
  processed: ProcessedCommands;
  mailboxes: MailboxRepository;
  secrets: MailboxSecretStore;
  cursors: CursorRepository;
  health: MailboxHealthRepository;
  outbound: OutboundLedger;
  sentProof: SentMailProof;
  inbound: InboundLedger;
  suppressions: SuppressionStore;
  probeRunsSeen: ProbeRunsSeen;
  tombstones: ErasureTombstones;
  probeKeys: ProbeMarkerKeyStore;
  probeVerifier: ProbeMarkerVerifier;
  hasher: MailHasher;
  dns: DnsResolver;
  transport: MailTransport;
  prober: MailServerProber;
  reader: MailboxReader;
  parser: MailParser;
  watchers: WatcherRegistry;
  board: ServerCheckBoard;
  permit: SendPermitPort;
  halted: SendsHaltedPort;
  hops: HopMarks;
}
```

The ports (contracts §6.2(e), one interface per file, with the additions A1–A4, A6, A10 — apply those six additions to `docs/v2/contracts.md` in this commit):

`v2/services/mail/src/application/ports/cursor-repository.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { TxHandle } from '@jeeta/persistence';

export interface CursorRecord { uidValidity: number; lastUid: number; lastDrainAt: Date | null; firstConnectAt: Date; lastResetAt: Date | null }
export interface CursorRepository {
  get(tenantId: string, mailboxId: string, folder: string): Promise<CursorRecord | null>;
  save(tx: TxHandle | null, c: CursorRecord & { tenantId: string; mailboxId: string; folder: string }): Promise<void>;
}
```

`v2/services/mail/src/application/ports/dns-resolver.port.ts`:

```ts
// contracts §6.2(e) dns-resolver.port.ts — SSRF guard (lifted email-config.util.ts)
export interface DnsResolver { resolveHost(host: string): Promise<string[]>; resolveMx(domain: string): Promise<string[]> }
```

`v2/services/mail/src/application/ports/erasure-tombstones.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { TxHandle } from '@jeeta/persistence';

export interface ErasureTombstones {
  has(tenantId: string, mailboxId: string, dedupKeyHashes: readonly string[]): Promise<boolean>;
  write(tx: TxHandle, rows: ReadonlyArray<{ tenantId: string; mailboxId: string; dedupKeyHash: string; erasureId: string; at: Date }>): Promise<number>;
}
```

`v2/services/mail/src/application/ports/hop-marks.port.ts`:

```ts
// contracts §6.2(e) hop-marks.port.ts — over MessageBus.publishHop (core NATS, fire-and-forget, §2.7)
import type { HopName } from '@jeeta/contracts';

export interface HopMarks {
  mark(m: {
    hop: Extract<HopName, 'mail.inbound-announced' | 'mail.inbound-received' | 'mail.permit-granted' | 'mail.smtp-accepted'>;
    correlationId: string; at: Date; turnId: string | null;
    probeRunId: string | null; probeTurn: number | null; sourceAt: Date | null;
  }): void;
}
```

`v2/services/mail/src/application/ports/inbound-ledger.port.ts`:

```ts
// contracts §6.2(e) repositories (findByReplayKey: contract addition A6)
import type { TxHandle } from '@jeeta/persistence';
import type {
  AuthVerdict, ChannelSuppressionCode, InboundItemState, InboundSkipReason, MailInboundSource, MailKind, ProbeDepth,
  ProbeMarkerRejection, SyncFolderMode,
} from '@jeeta/contracts';

export interface InboundItemRecord {
  id: string; tenantId: string; mailboxId: string; folder: string; uidValidity: number; uid: number;
  dedupKey: string; messageId: string | null; syncMode: SyncFolderMode; source: MailInboundSource; state: InboundItemState;
  reason: InboundSkipReason | null; reasonDetail: ProbeMarkerRejection | null;
  duplicateOfItemId: string | null; duplicateOfTurnId: string | null;
  kind: MailKind | null; authVerdict: AuthVerdict | null; automationCode: ChannelSuppressionCode | null;
  firstContact: boolean | null; errorCount: number; lastError: string | null;
  fromAddress: string | null; fromAddressNorm: string | null; fromName: string | null; replyToAddress: string | null;
  subject: string | null; inReplyTo: string | null; references: string[]; receivedAt: Date;
  probeRunId: string | null; probeTurn: number | null; probeDepth: ProbeDepth | null; correlationId: string;
  eventId: string | null; forwardedAt: Date | null; republishCount: number; lastPublishedAt: Date | null;
  ingestedAt: Date | null; turnId: string | null; conversationId: string | null; createdAt: Date; updatedAt: Date;
}
export type NewInboundItem = Pick<InboundItemRecord,
  'id' | 'tenantId' | 'mailboxId' | 'folder' | 'uidValidity' | 'uid' | 'dedupKey' | 'messageId' | 'syncMode' |
  'source' | 'receivedAt' | 'correlationId' | 'fromAddress' | 'fromAddressNorm' | 'fromName' | 'subject'>;
export interface InboundLedger {
  /** ExamineMessage step 6: resume by replay key, else record a duplicate, else insert NEW. */
  open(tx: TxHandle, row: NewInboundItem): Promise<{ row: InboundItemRecord; outcome: 'resumed' | 'created' | 'duplicate' }>;
  findById(tenantId: string, id: string): Promise<InboundItemRecord | null>;
  /** Contract addition A6: the row of a replay key (folder, uidValidity, uid), so a re-drain skips a terminal item
   *  without fetching it again. */
  findByReplayKey(tenantId: string, mailboxId: string, folder: string, uidValidity: number, uid: number): Promise<InboundItemRecord | null>;
  /** Reply target: the non-duplicate row of the mailbox with this dedupKey (= externalMessageId). */
  findByDedupKey(tenantId: string, mailboxId: string, dedupKey: string): Promise<InboundItemRecord | null>;
  latestReceivedFrom(tenantId: string, mailboxId: string, addressNorm: string): Promise<Date | null>;
  update(tx: TxHandle, tenantId: string, id: string, patch: Partial<Omit<InboundItemRecord, 'id' | 'tenantId' | 'createdAt'>>): Promise<void>;
  /** Deterministic item error: errorCount + 1 (state FAILED); the caller quarantines at the 4th. */
  recordItemError(tx: TxHandle, tenantId: string, id: string, error: string): Promise<{ errorCount: number }>;
  dueForRepublish(tenantId: string, now: Date, limit: number): Promise<InboundItemRecord[]>;
  counts(tenantId: string, mailboxId: string | null): Promise<{ awaitingAck: number; oldestAwaitingAckAgeMs: number | null; forwardFailed: number; quarantined: number }>;
  list(q: { tenantId: string; mailboxId: string | null; conversationId: string | null; probeRunId: string | null;
            state: InboundItemState | null; cursor: string | null; limit: number }):
    Promise<{ rows: InboundItemRecord[]; nextCursor: string | null }>;
  /** Erasure: rows by id or conversation (seed), and, in a second call, every row from these addresses. */
  findForErasure(tx: TxHandle, tenantId: string, m: { ids: readonly string[]; conversationIds: readonly string[]; addressNorms: readonly string[] }): Promise<InboundItemRecord[]>;
  deleteByIds(tx: TxHandle, tenantId: string, ids: readonly string[]): Promise<number>;
  prune(createdBefore: Date): Promise<number>;
}
```

`v2/services/mail/src/application/ports/mail-hasher.port.ts`:

```ts
// contracts §6.2(e) mail-hasher.port.ts — HMACs under the MAIL_SECRET_KEYS ring (crypto stays in adapters)
export interface RingHashes { current: string; all: readonly string[] }   // hex; `all` = one per ring key, current first
export interface MailHasher {
  addressHashes(addressNorm: string): RingHashes;     // HMAC of "EMAIL:" + addressNorm
  dedupKeyHashes(dedupKey: string): RingHashes;       // HMAC of "DEDUP:" + dedupKey
}
```

`v2/services/mail/src/application/ports/mail-parser.port.ts`:

```ts
// contracts §6.2(e) mail-parser.port.ts — mailparser adapter → the lifted RawMail
import type { Result } from '@jeeta/kernel';
import type { RawMail } from '../../domain/inbound/inbound-mail.types';

export interface MailParser {
  parse(source: Uint8Array, meta: { uid: number; internalDate: Date; sizeBytes: number; truncated: boolean }):
    Promise<Result<RawMail, { deterministic: true; reason: string }>>;
}
```

`v2/services/mail/src/application/ports/mail-server-prober.port.ts`:

```ts
// contracts §6.2(e) mail-server-prober.port.ts — K2 checks (spec §9.1); never at K1 cadence
import type { CheckState } from '@jeeta/contracts';
import type { SmtpEndpoint } from './mail-transport.port';

export interface ServerCheck { state: CheckState; latencyMs: number | null; code: string | null; detail: string | null }
export interface MailServerProber {
  /** EHLO + STARTTLS (or implicit TLS) + QUIT; never AUTH, so never a login. */
  smtpReachable(endpoint: Omit<SmtpEndpoint, 'user' | 'password'>, timeoutMs: number): Promise<ServerCheck>;
  /** One AUTH + QUIT on a fresh connection; the caller records it as a login. */
  smtpAuth(endpoint: SmtpEndpoint, timeoutMs: number): Promise<ServerCheck>;
}
```

`v2/services/mail/src/application/ports/mail-transport.port.ts`:

```ts
// contracts §6.2(e) mail-transport.port.ts — the two-step SMTP port (spec §7.2 step 6); nodemailer SMTPConnection adapter
import type { SmtpPhase } from '@jeeta/contracts';

export interface SmtpEndpoint {
  host: string; port: number; secure: boolean; user: string; password: string;
  tlsRejectUnauthorized: boolean; extraCaPem: string | null;
}
/** A prepared (connected + authenticated) session; reused across sends of one mailbox until smtpIdleCloseMs. */
export interface SmtpSession { readonly mailboxId: string; readonly reused: boolean; readonly openedAtMs: number }
/** Spec §7.2 step 8: typed, with the SMTP phase reached. The application never re-classifies from text. */
export type TransportResult =
  | { kind: 'sent'; phase: 'data-end'; smtpCode: number | null; response: string | null }
  | { kind: 'rejected'; phase: SmtpPhase; permanent: boolean; recipientUnknown: boolean; smtpCode: number | null;
      enhanced: string | null; response: string | null; retryAfterMs: number | null }
  | { kind: 'not-sent'; phase: SmtpPhase; error: string; retryAfterMs: number | null }   // nothing was transmitted
  | { kind: 'systemic'; phase: SmtpPhase; smtpCode: number | null; enhanced: string | null; response: string | null }
  | { kind: 'outcome-unknown'; phase: 'data' | 'data-end'; error: string };              // envelope accepted, no answer
export type PrepareResult =
  | { ok: true; session: SmtpSession; loggedIn: boolean }               // loggedIn → record a login timestamp
  | { ok: false; result: Extract<TransportResult, { kind: 'not-sent' | 'systemic' }> };
export interface OutgoingMail {
  envelopeFrom: string;                                                 // the mailbox address
  to: string;                                                           // the single recipient
  fromName: string;
  subject: string;
  text: string;                                                         // text/plain; charset=utf-8, never HTML
  messageIdHeader: string;                                              // "<id@domain>"
  inReplyTo: string | null;                                             // header form "<id@domain>"
  references: string[];                                                 // header form, ≤ 20
  extraHeaders: Readonly<Record<string, string>>;                       // Auto-Submitted, X-Jeeta-Probe-Echo
}
export interface MailTransport {
  /** Connect + EHLO + STARTTLS + AUTH, or an RSET liveness check of the reusable session (kept up to smtpIdleCloseMs
   *  idle). SMTP logins are not capped by count (spec §7.2: the send gate bounds them). Never rejects. */
  prepare(mailboxId: string, endpoint: SmtpEndpoint, opts: { signal: AbortSignal }): Promise<PrepareResult>;
  /** MAIL FROM → RCPT TO → DATA → end, as one call with no hook between the commands (spec §7.2 step 6: the permit's
   *  freshness is checked before this call). The signal maps to not-sent before the DATA command is accepted, to
   *  outcome-unknown after. Repeats the CR/LF/NUL header check before writing (a hit → rejected, permanent, response
   *  'HEADER_INJECTION'). Never rejects. */
  dispatch(session: SmtpSession, mail: OutgoingMail, opts: { signal: AbortSignal }): Promise<TransportResult>;
  /** keep = true returns the session to the mailbox's slot; false sends QUIT and closes it. */
  release(session: SmtpSession, opts: { keep: boolean }): Promise<void>;
  /** Closes the mailbox's slot (pause, credential change, shutdown). */
  close(mailboxId: string): Promise<void>;
  /** Contract addition A3: an authenticated session is held for the mailbox (MailboxHealthView.smtp.sessionOpen). Memory only. */
  sessionOpen(mailboxId: string): boolean;
}
```

`v2/services/mail/src/application/ports/mailbox-health-repository.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { TxHandle } from '@jeeta/persistence';
import type { CheckState, MailboxLaneReason } from '@jeeta/contracts';

export interface MailboxHealthRecord {
  sendOk: boolean | null; sendSince: Date | null; sendLastOkAt: Date | null; sendLastErrorAt: Date | null;
  sendLastError: string | null; sendReason: MailboxLaneReason | null;
  receiveOk: boolean | null; receiveSince: Date | null; receiveLastOkAt: Date | null; receiveLastErrorAt: Date | null;
  receiveLastError: string | null; receiveReason: MailboxLaneReason | null;
  imapLoginFailures: number; imapBackoffUntil: Date | null; imapLoginsAt: Date[]; smtpLoginsAt: Date[];
  smtpAuthCheckedAt: Date | null; smtpAuthState: CheckState | null; lastInboundAt: Date | null;
}
export interface MailboxHealthRepository {
  get(tenantId: string, mailboxId: string): Promise<MailboxHealthRecord | null>;
  recordLane(tenantId: string, mailboxId: string, lane: 'send' | 'receive', r: { ok: boolean; at: Date; error: string | null; reason: MailboxLaneReason | null }): Promise<void>;
  /** Appends `at`, keeps only the entries of the last hour, returns them (IMAP never exceeds maxLoginsPerHour: the
   *  watcher checks the budget before it logs in; SMTP is counted, not capped). */
  recordLogin(tenantId: string, mailboxId: string, protocol: 'imap' | 'smtp', at: Date): Promise<Date[]>;
  recordImapBackoff(tenantId: string, mailboxId: string, failures: number, until: Date | null): Promise<void>;
  recordSmtpAuth(tenantId: string, mailboxId: string, state: CheckState, at: Date): Promise<void>;
  touchInbound(tx: TxHandle, tenantId: string, mailboxId: string, at: Date): Promise<void>;
}
```

`v2/services/mail/src/application/ports/mailbox-reader.port.ts`:

```ts
// contracts §6.2(e) mailbox-reader.port.ts — imapflow adapter; options set explicitly, never library defaults
import type { Result } from '@jeeta/kernel';
import type { ImapWatcherState } from '@jeeta/contracts';
import type { SmtpEndpoint } from './mail-transport.port';

export type ImapEndpoint = SmtpEndpoint;
export interface ImapError {
  kind: 'connect' | 'tls' | 'auth' | 'timeout' | 'protocol' | 'closed';
  reached: ImapWatcherState;                                            // chooses the ladder (login vs network)
  message: string;
  code: string | null;
}
export interface FetchedHead { uid: number; sizeBytes: number; internalDate: Date; headerSource: Uint8Array }
export interface ImapSessionEvents {
  onStateChange(state: ImapWatcherState): void;
  onExists(count: number): void;
  onServerActivity(): void;                                             // any untagged response
  onClose(reason: string): void;
}
export interface ImapSession {
  /** Read-only EXAMINE; never SELECT (spec §7.2: \Seen never changes). */
  examine(folder: string): Promise<Result<{ uidValidity: number; uidNext: number; exists: number }, ImapError>>;
  searchUids(query: { fromUid: number } | { sinceDate: Date }): Promise<Result<number[], ImapError>>;
  /** BODY.PEEK[HEADER] + RFC822.SIZE + INTERNALDATE; null when the uid no longer exists. */
  fetchHead(uid: number): Promise<Result<FetchedHead | null, ImapError>>;
  /** BODY.PEEK[] (partial when maxBytes < size). */
  fetchSource(uid: number, maxBytes: number): Promise<Result<{ source: Uint8Array; truncated: boolean } | null, ImapError>>;
  /** IDLE until EXISTS or the signal aborts (the 30 s NOOP timer, the sweep, shutdown). */
  idle(signal: AbortSignal): Promise<Result<'exists' | 'aborted', ImapError>>;
  noop(timeoutMs: number): Promise<Result<void, ImapError>>;
  close(): Promise<void>;
}
export interface MailboxReader {
  /** Always a NEW client instance. Called only for BUSINESS rows (spec §13.2 rule 12). */
  open(endpoint: ImapEndpoint, opts: {
    connectTimeoutMs: number; greetingTimeoutMs: number; socketTimeoutMs: number; events: ImapSessionEvents;
  }): Promise<Result<ImapSession, ImapError>>;
}
```

`v2/services/mail/src/application/ports/mailbox-repository.port.ts`:

```ts
// contracts §6.2(e) repositories — Postgres adapter in adapters/outbound/persistence/; one contract suite (spec §13.1)
import type { TxHandle } from '@jeeta/persistence';
import type { AccountRole, Actor, InboundPolicy, MailboxPauseReason, MailboxStatus } from '@jeeta/contracts';

export interface ServerConfig { host: string; port: number; secure: boolean; user: string }
export interface MailboxRecord {
  id: string; tenantId: string; role: AccountRole; address: string; displayName: string; status: MailboxStatus;
  probesMailboxId: string | null; smtp: ServerConfig | null; imap: ServerConfig | null; inboundPolicy: InboundPolicy;
  pausedAt: Date | null; pausedBy: Actor | null; pauseReason: MailboxPauseReason | null; pauseNote: string | null;
  verifiedAt: Date | null; authResultsPresent: boolean | null; authResultsCheckedAt: Date | null;
  v1ExclusivityConfirmedAt: Date | null; removedAt: Date | null; createdAt: Date; updatedAt: Date;
}
export interface MailboxRepository {
  list(tenantId: string, q: { role: AccountRole | null; includeRemoved: boolean }): Promise<MailboxRecord[]>;
  /** With tx: SELECT FOR UPDATE. */
  findById(tx: TxHandle | null, tenantId: string, id: string): Promise<MailboxRecord | null>;
  findActiveByAddress(tenantId: string, address: string): Promise<MailboxRecord | null>;
  findActiveProbeFor(tenantId: string, businessMailboxId: string): Promise<MailboxRecord | null>;
  insert(tx: TxHandle, m: MailboxRecord): Promise<void>;
  update(tx: TxHandle, tenantId: string, id: string, patch: Partial<Omit<MailboxRecord, 'id' | 'tenantId' | 'createdAt'>>): Promise<void>;
}
```

`v2/services/mail/src/application/ports/mailbox-secret-store.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { Result } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';

export interface MailboxSecrets { smtpPassword: string; imapPassword: string }
export interface MailboxSecretStore {
  put(tx: TxHandle, tenantId: string, mailboxId: string, secrets: MailboxSecrets): Promise<void>;
  get(tenantId: string, mailboxId: string): Promise<Result<MailboxSecrets, { code: 'MAIL_SECRET_UNREADABLE' }>>;
}
```

`v2/services/mail/src/application/ports/outbound-ledger.port.ts`:

```ts
// contracts §6.2(e) repositories (rateWindow replaces countQueuedSince: contract addition A1)
import type { TxHandle } from '@jeeta/persistence';
import type { MailClass, MailOutcomeCode, OutboundMailStatus, OutboundPhase, ProbeDepth, SmtpPhase, TransportResultKind } from '@jeeta/contracts';

export interface OutboundMailRecord {
  id: string; tenantId: string; turnId: string; mailboxId: string | null; conversationId: string | null; attemptNo: number;
  mailClass: MailClass | null; author: 'AI' | 'OPERATOR' | 'SYSTEM' | null;
  probeRunId: string | null; probeTurn: number | null; probeDepth: ProbeDepth | null;
  correlationId: string | null; replyToInboundItemId: string | null; toAddress: string | null; toAddressNorm: string | null;
  fromAddress: string | null; fromName: string | null; subject: string | null; textBody: string | null;
  messageId: string | null; inReplyTo: string | null; references: string[]; autoSubmitted: boolean;
  phase: OutboundPhase; status: OutboundMailStatus | null; code: MailOutcomeCode | null; retriable: boolean | null;
  retryAfterMs: number | null; detail: string | null; transportResult: TransportResultKind | null;
  smtpPhase: SmtpPhase | null; smtpCode: number | null; smtpEnhanced: string | null;
  notAfter: Date | null; queuedAt: Date | null; permitAt: Date | null; dispatchingAt: Date | null; sentAt: Date | null;
  settledAt: Date | null; promotedAt: Date | null; promotedByInboundItemId: string | null;
  bouncedAt: Date | null; complainedAt: Date | null; tombstonedAt: Date | null; createdAt: Date; updatedAt: Date;
}
export interface Settlement {
  status: OutboundMailStatus; code: MailOutcomeCode | null; retriable: boolean | null; retryAfterMs: number | null;
  detail: string | null; transportResult: TransportResultKind | null; smtpPhase: SmtpPhase | null;
  smtpCode: number | null; smtpEnhanced: string | null; sentAt: Date | null; settledAt: Date;
}
export interface OutboundLedger {
  /** With tx: SELECT FOR UPDATE. */
  findByTurn(tx: TxHandle | null, tenantId: string, turnId: string): Promise<OutboundMailRecord | null>;
  findById(tenantId: string, id: string): Promise<OutboundMailRecord | null>;
  findByMessageId(tenantId: string, messageId: string): Promise<OutboundMailRecord | null>;
  insert(tx: TxHandle, row: OutboundMailRecord): Promise<void>;
  insertTombstone(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<void>;
  /** FAILED{retriable:true} → QUEUED with the new attempt; false when the row is in any other state. */
  requeue(tx: TxHandle, tenantId: string, id: string, a: { attemptNo: number; notAfter: Date; queuedAt: Date }): Promise<boolean>;
  /** QUEUED → DISPATCHING (conditional); false = a cancel or another run won. */
  markDispatching(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean>;
  /** Conditional on `fromPhase`; false = the row moved meanwhile. */
  settle(tx: TxHandle, tenantId: string, id: string, fromPhase: 'QUEUED' | 'DISPATCHING', s: Settlement): Promise<boolean>;
  /** UNCONFIRMED → SENT (spec §7.2 step 8). */
  promote(tx: TxHandle, tenantId: string, id: string, byInboundItemId: string, at: Date): Promise<boolean>;
  markBounce(tx: TxHandle, tenantId: string, id: string, kind: 'HARD' | 'COMPLAINT', at: Date): Promise<void>;
  /** Startup: every DISPATCHING row (RecoverDispatching settles each). */
  listDispatching(tenantId: string): Promise<OutboundMailRecord[]>;
  listQueuedBefore(tenantId: string, before: Date): Promise<OutboundMailRecord[]>;
  /** Rate gate (A1): rows of the mailbox with queuedAt ≥ since, status not REFUSED/CANCELLED, code not RATE_LIMITED (the
   *  gate's own delays spent nothing; counting them would let held-back replies keep the window full for ever), excluding
   *  `exceptId`; the count and the oldest counted queuedAt (null when 0). */
  rateWindow(tx: TxHandle, tenantId: string, mailboxId: string, since: Date, exceptId: string): Promise<{ count: number; oldestQueuedAt: Date | null }>;
  /** First contact = !hasSentTo (mail-local, spec §7.2). */
  hasSentTo(tenantId: string, mailboxId: string, addressNorm: string): Promise<boolean>;
  findUnconfirmedByMessageIds(tx: TxHandle, tenantId: string, mailboxId: string, messageIds: readonly string[]): Promise<OutboundMailRecord[]>;
  stats(tenantId: string, mailboxId: string, now: Date): Promise<{
    pending: number; oldestPendingAgeMs: number | null; unconfirmed: number; lastSentAt: Date | null;
    failureStreak: number; queuedLastMinute: number; queuedLastHour: number;
  }>;
  list(q: { tenantId: string; mailboxId: string | null; turnId: string | null; conversationId: string | null;
            probeRunId: string | null; state: OutboundPhase | OutboundMailStatus | null; cursor: string | null; limit: number }):
    Promise<{ rows: OutboundMailRecord[]; nextCursor: string | null }>;
  /** Erasure: the rows of these conversations (seed) and, in a second call, the rows to these addresses. */
  findForErasure(tx: TxHandle, tenantId: string, m: { conversationIds: readonly string[]; addressNorms: readonly string[] }): Promise<OutboundMailRecord[]>;
  deleteByIds(tx: TxHandle, tenantId: string, ids: readonly string[]): Promise<number>;
  prune(createdBefore: Date): Promise<number>;
}
```

`v2/services/mail/src/application/ports/probe-marker-key-store.port.ts`:

```ts
// Contract addition A2 (contracts §6.2(e)): the writer of probe_marker_keys (v2.mail.cmd.set-probe-marker-keys, D154).
import type { TxHandle } from '@jeeta/persistence';

export interface ProbeMarkerKeyStore {
  /** Replaces the stored ring: kids not in `keys` are deleted, `activeKid` becomes the only active row; each key is
   *  sealed with SecretAad { service: 'mail', table: 'probe_marker_keys', column: 'sealed', rowId: kid }. */
  replaceRing(tx: TxHandle, tenantId: string, ring: { activeKid: string; keys: ReadonlyArray<{ kid: string; keyBase64: string }> }, at: Date):
    Promise<{ activeKid: string; storedKids: string[] }>;
}
```

`v2/services/mail/src/application/ports/probe-marker-verifier.port.ts`:

```ts
// contracts §6.2(e) probe-marker-verifier.port.ts — wraps checkMailProbe (§4.6) with the ring stored in
// probe_marker_keys (D154); no stored ring → every marker is UNKNOWN_KID
import type { ProbeMarker, ProbeMarkerRejection } from '@jeeta/contracts';

export interface ProbeMarkerVerifier {
  check(facts: { header: string | null; from: string; to: string; receivedAt: Date; probeAddress: string | null; dkimOrDmarcPass: boolean }):
    | { ok: true; marker: ProbeMarker }
    | { ok: false; reason: Exclude<ProbeMarkerRejection, 'REPLAYED'>; runId: string | null; turn: number | null };
}
```

`v2/services/mail/src/application/ports/probe-runs-seen.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { TxHandle } from '@jeeta/persistence';

export interface ProbeRunsSeen {
  claim(tx: TxHandle, s: { tenantId: string; runId: string; turn: number; mailboxId: string; inboundItemId: string; at: Date }): Promise<'new' | 'seen'>;
  prune(seenBefore: Date): Promise<number>;
}
```

`v2/services/mail/src/application/ports/sent-mail-proof.port.ts`:

```ts
// contracts §6.2(e) repositories — dsn-provenance's MailLogLookup, renamed (lifted dsn-provenance.ts:146)
import type { OutboundMailRecord } from './outbound-ledger.port';

export interface SentMailProof {
  sentToWithin(tenantId: string, addressNorm: string, since: Date): Promise<boolean>;
  findSentByMessageId(tenantId: string, messageId: string): Promise<OutboundMailRecord | null>;
}
```

`v2/services/mail/src/application/ports/server-check-board.port.ts`:

```ts
// Contract addition A4 (contracts §6.2(e)): the last K2 results per mailbox, kept in memory for the heartbeat and
// v2.mail.q.mailbox-health (spec §7.2 "smtpReachable", "smtpAuth"; spec §9.2: no IO at tick time).
import type { ServerCheck } from './mail-server-prober.port';

export type BoardKind = 'smtp-reachable' | 'smtp-auth' | 'imap-verify';
export interface BoardEntry extends ServerCheck { checkedAt: Date }
export interface ServerCheckBoard {
  record(mailboxId: string, kind: BoardKind, check: ServerCheck, at: Date): void;
  latest(mailboxId: string, kind: BoardKind): BoardEntry | null;
  forget(mailboxId: string): void;
}
```

`v2/services/mail/src/application/ports/suppression-store.port.ts`:

```ts
// contracts §6.2(e) repositories
import type { TxHandle } from '@jeeta/persistence';
import type { SuppressionReason } from '@jeeta/contracts';

export interface SuppressionStore {
  /** Rows matching any of the ring hashes. */
  active(tenantId: string, addressHashes: readonly string[]): Promise<Array<{ reason: SuppressionReason; createdAt: Date }>>;
  suppress(tx: TxHandle, s: { id: string; tenantId: string; addressHash: string; reason: SuppressionReason; source: string; at: Date }): Promise<'inserted' | 'exists'>;
}
```

`v2/services/mail/src/application/ports/watcher-registry.port.ts`:

```ts
// contracts §6.2(e) watcher-registry.port.ts — memory, implemented by the watcher adapter; read by heartbeat and queries
import type { ImapWatcherState, SyncFolderMode } from '@jeeta/contracts';
import type { ImapSession } from './mailbox-reader.port';

export interface WatcherTelemetry {
  state: ImapWatcherState; since: Date;
  lastServerActivityAt: Date | null; lastNoopOkAt: Date | null; lastNoopFailedAt: Date | null;
  lastDrainAt: Date | null; lastInboundAt: Date | null; lastSyncMode: SyncFolderMode | null;
}
export interface WatcherRegistry {
  telemetry(mailboxId: string): WatcherTelemetry | null;          // null = not watched
  restart(mailboxId: string): 'RESTARTED' | 'NOT_WATCHED';         // closes the session now; reconnect follows the ladder
  session(mailboxId: string): ImapSession | null;                  // the held session while selected/idling
}
```

The use-case support:

`v2/services/mail/src/application/support/events.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import { makeEvent, type EventData, type EventEnvelope, type EventType } from '@jeeta/contracts';
import type { UseCaseContext } from '../use-case-context';

/** Builds an outbox envelope (contracts §2.2): ids and time from the ports, chain fields from the context. */
export function eventFor<T extends EventType>(
  deps: { ids: IdGenerator; clock: Clock },
  ctx: Pick<UseCaseContext, 'tenantId' | 'correlationId' | 'causationId' | 'actor'>,
  type: T,
  data: EventData<T>,
): EventEnvelope<T, EventData<T>> {
  return makeEvent(type, data, {
    id: deps.ids.next(),
    occurredAt: deps.clock.wallNowIso(),
    tenantId: ctx.tenantId,
    correlationId: ctx.correlationId,
    causationId: ctx.causationId,
    actor: ctx.actor,
  });
}
```

`v2/services/mail/src/application/support/keyed-mutex.ts`:

```ts
/** One holder per key inside this process (contracts §6.2(c) job `mail.dispatch`: one dispatch per mailbox at a
 *  time, because one SMTP session per mailbox is reused, §4.1 maxConcurrentSends: 1). No timers: promise chaining. */
export class KeyedMutex {
  private readonly tails = new Map<string, Promise<void>>();

  async run<T>(key: string, fn: () => Promise<T>): Promise<T> {
    const previous = this.tails.get(key) ?? Promise.resolve();
    let release: () => void = () => undefined;
    const mine = new Promise<void>((resolve) => (release = resolve));
    const tail = previous.then(() => mine);
    this.tails.set(key, tail);
    await previous;
    try {
      return await fn();
    } finally {
      release();
      if (this.tails.get(key) === tail) this.tails.delete(key);
    }
  }

  busy(key: string): boolean {
    return this.tails.has(key);
  }
}
```

`v2/services/mail/src/application/support/ledger-wire.ts`:

```ts
import {
  isRetriableSendFailure, type ChannelAccountRef, type ChannelSendSettled, type ChannelSendStatus, type MailOutcomeCode,
  type ProbeMarker, type SendFailureCode, type SendOutcome,
} from '@jeeta/contracts';
import type { OutboundMailRecord } from '../ports/outbound-ledger.port';

/** contracts §6.2(c) "Ledger → wire". */
const UNCONFIRMED_CODES: ReadonlySet<MailOutcomeCode> = new Set<MailOutcomeCode>(['OUTCOME_UNKNOWN', 'PROCESS_RESTARTED']);

export function failureCodeOf(code: MailOutcomeCode | null): SendFailureCode {
  if (code === null || UNCONFIRMED_CODES.has(code)) return 'TRANSIENT';
  return code as SendFailureCode;
}

export function outcomeOf(r: OutboundMailRecord): SendOutcome | null {
  if (r.phase !== 'SETTLED' || r.status === null) return null;
  if (r.status === 'SENT') {
    return { status: 'SENT', externalMessageId: r.messageId ?? r.id, sentAt: (r.sentAt ?? r.settledAt ?? r.updatedAt).toISOString() };
  }
  if (r.status === 'UNCONFIRMED') {
    return { status: 'UNCONFIRMED', code: r.code === 'PROCESS_RESTARTED' ? 'PROCESS_RESTARTED' : 'OUTCOME_UNKNOWN', detail: r.detail };
  }
  const code = r.status === 'CANCELLED' ? 'CANCELLED' : failureCodeOf(r.code);
  const retriable = isRetriableSendFailure(code);
  return { status: 'FAILED', retriable, code, retryAfterMs: retriable ? r.retryAfterMs : null, detail: r.detail };
}

export function toSendStatus(r: OutboundMailRecord): ChannelSendStatus {
  if (r.tombstonedAt !== null) {
    return {
      turnId: r.turnId, attemptNo: null, ledgerRef: null, phase: 'SETTLED', tombstoned: true,
      outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null },
      externalMessageId: null,
    };
  }
  const phase = r.phase === 'QUEUED' ? 'QUEUED' : r.phase === 'DISPATCHING' ? 'COMMITTED' : 'SETTLED';
  return {
    turnId: r.turnId,
    attemptNo: r.attemptNo,
    ledgerRef: { kind: 'outbound_mail', id: r.id },
    phase,
    tombstoned: false,
    outcome: phase === 'SETTLED' ? outcomeOf(r) : null,
    externalMessageId: r.messageId,
  };
}

export function probeOf(r: OutboundMailRecord): ProbeMarker | null {
  return r.probeRunId !== null && r.probeTurn !== null && r.probeDepth !== null
    ? { runId: r.probeRunId, turn: r.probeTurn, depth: r.probeDepth }
    : null;
}

export function accountOf(mailboxId: string): ChannelAccountRef {
  return { id: mailboxId, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' };
}

/** Data of mail.send-settled for a settled (non-tombstone) row; `promotedFrom` only on the UNCONFIRMED → SENT promotion. */
export function settledEventData(r: OutboundMailRecord, promoted = false): ChannelSendSettled {
  const outcome = outcomeOf(r);
  if (outcome === null || r.mailboxId === null || r.conversationId === null) {
    throw new Error(`settledEventData: row ${r.id} is not a settled attempt`);
  }
  return {
    account: accountOf(r.mailboxId),
    conversationId: r.conversationId,
    turnId: r.turnId,
    attemptNo: Math.max(1, r.attemptNo),
    ledgerRef: { kind: 'outbound_mail', id: r.id },
    outcome,
    settledAt: (r.settledAt ?? r.updatedAt).toISOString(),
    probe: probeOf(r),
    promotedFrom: promoted ? 'UNCONFIRMED' : null,
  };
}
```

`v2/services/mail/src/application/support/mailbox-view.ts`:

```ts
import type { MailboxView } from '@jeeta/contracts';
import type { MailboxRecord } from '../ports/mailbox-repository.port';

/** MailboxRecord → MailboxView (contracts §6.2(c)); `counterpart` = the probe/business address on the other side. */
export function mailboxView(m: MailboxRecord, counterpart: string | null, hasCredentials: boolean): MailboxView {
  return {
    id: m.id, role: m.role, address: m.address, displayName: m.displayName, status: m.status,
    probesMailboxId: m.probesMailboxId, probeCounterpartAddress: counterpart,
    smtp: m.smtp, imap: m.imap, inboundPolicy: m.inboundPolicy,
    paused: m.pausedAt !== null && m.pausedBy !== null && m.pauseReason !== null
      ? { at: m.pausedAt.toISOString(), by: m.pausedBy, reason: m.pauseReason, note: m.pauseNote } : null,
    verifiedAt: m.verifiedAt?.toISOString() ?? null, authResultsPresent: m.authResultsPresent, hasCredentials,
    createdAt: m.createdAt.toISOString(), updatedAt: m.updatedAt.toISOString(),
  };
}
```

`v2/services/mail/src/application/support/server-verification.ts`:

```ts
import type { ServerCheckView } from '@jeeta/contracts';
import { loginBudgetWaitMs } from '../../domain/mailbox/ladders';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import type { ImapEndpoint } from '../ports/mailbox-reader.port';
import type { ServerCheck } from '../ports/mail-server-prober.port';
import type { SmtpEndpoint } from '../ports/mail-transport.port';

export interface VerificationOutcome {
  smtp: ServerCheck;
  imap: ServerCheck;
  /** true iff every one of the newest ≤ 20 INBOX messages has an Authentication-Results line above its first Received
   *  line; null when the INBOX is empty or IMAP failed (D139). */
  authResultsPresent: boolean | null;
  smtpLoggedIn: boolean;
  imapLoggedIn: boolean;
}

const NO_EVENTS = { onStateChange: () => undefined, onExists: () => undefined, onServerActivity: () => undefined, onClose: () => undefined };

/** The newest headers say whether the server stamps Authentication-Results (spec §7.2 "bağlama ve prob sırasında denetlenir"). */
export function authResultsAboveReceived(headerSource: Uint8Array): boolean {
  const text = new TextDecoder().decode(headerSource);
  const unfolded = text.split(/\r?\n(?![ \t])/).map((l) => l.toLowerCase());
  const ar = unfolded.findIndex((l) => l.startsWith('authentication-results:'));
  const rcv = unfolded.findIndex((l) => l.startsWith('received:'));
  return ar >= 0 && (rcv < 0 || ar < rcv);
}

export function checkView(c: ServerCheck | null, at: Date | null): ServerCheckView {
  return c === null
    ? { state: 'unknown', checkedAt: null, latencyMs: null, code: null, detail: null }
    : { state: c.state, checkedAt: at?.toISOString() ?? null, latencyMs: c.latencyMs, code: c.code, detail: c.detail };
}

/**
 * One real SMTP AUTH and one IMAP LOGIN + EXAMINE INBOX (v1 save-time proof, M-12/M-13). `imapLoginsAt` is the mailbox's
 * IMAP login history of the last hour (the 12/h budget, spec §7.2); a spent budget gives IMAP `unknown` / LOGIN_CAP.
 */
export async function verifyServers(
  d: Pick<MailDeps, 'prober' | 'reader' | 'clock'>, smtp: SmtpEndpoint, imap: ImapEndpoint, imapLoginsAt: readonly Date[],
): Promise<VerificationOutcome> {
  const smtpCheck = await d.prober.smtpAuth(smtp, MAIL_LIMITS.smtpAuthCheckTimeoutMs);
  const now = d.clock.wallNow();
  if (loginBudgetWaitMs(imapLoginsAt, now) > 0) {
    return { smtp: smtpCheck, imap: { state: 'unknown', latencyMs: null, code: 'LOGIN_CAP', detail: null }, authResultsPresent: null, smtpLoggedIn: true, imapLoggedIn: false };
  }
  const started = d.clock.monotonicMs();
  const opened = await d.reader.open(imap, { connectTimeoutMs: MAIL_LIMITS.imapConnectTimeoutMs, greetingTimeoutMs: MAIL_LIMITS.imapGreetingTimeoutMs,
    socketTimeoutMs: MAIL_LIMITS.imapSocketTimeoutMs, events: NO_EVENTS });
  if (!opened.ok) {
    return { smtp: smtpCheck, imap: { state: 'down', latencyMs: null, code: opened.error.kind === 'auth' ? 'AUTH_FAILED' : 'CONNECT_FAILED',
      detail: opened.error.message.slice(0, 300) }, authResultsPresent: null, smtpLoggedIn: true, imapLoggedIn: true };
  }
  const session = opened.value;
  try {
    const box = await session.examine('INBOX');
    if (!box.ok) return { smtp: smtpCheck, imap: { state: 'down', latencyMs: null, code: 'INBOX_UNAVAILABLE', detail: box.error.message.slice(0, 300) },
      authResultsPresent: null, smtpLoggedIn: true, imapLoggedIn: true };
    let present: boolean | null = null;
    if (box.value.exists > 0) {
      const uids = await session.searchUids({ fromUid: Math.max(1, box.value.uidNext - 20) });
      const newest = uids.ok ? [...uids.value].sort((a, b) => b - a).slice(0, 20) : [];
      for (const uid of newest) {
        const head = await session.fetchHead(uid);
        if (!head.ok || head.value === null) continue;
        const stamped = authResultsAboveReceived(head.value.headerSource);
        present = present === null ? stamped : present && stamped;
      }
    }
    return { smtp: smtpCheck, imap: { state: 'up', latencyMs: Math.round(d.clock.monotonicMs() - started), code: null, detail: null },
      authResultsPresent: present, smtpLoggedIn: true, imapLoggedIn: true };
  } finally {
    await session.close();
  }
}
```

`v2/services/mail/src/application/support/settlement.ts`:

```ts
import type { MailOutcomeCode } from '@jeeta/contracts';
import type { Settlement } from '../ports/outbound-ledger.port';
import type { TransportResult } from '../ports/mail-transport.port';

export type SettlementEffect = 'none' | 'suppress-recipient' | 'halt-send-lane' | 'send-lane-ok';

/** contracts §6.2(c) DispatchMail step 9: the typed transport result decides the ledger state; nothing is
 *  re-classified from text (spec §7.2 step 8). */
export function settlementFor(r: TransportResult, now: Date): { settlement: Settlement; effect: SettlementEffect } {
  const base = { settledAt: now, transportResult: r.kind, smtpPhase: r.phase } as const;
  const make = (status: Settlement['status'], code: MailOutcomeCode | null, retriable: boolean | null, retryAfterMs: number | null,
    detail: string | null, smtpCode: number | null, smtpEnhanced: string | null, sentAt: Date | null): Settlement =>
    ({ ...base, status, code, retriable, retryAfterMs, detail, smtpCode, smtpEnhanced, sentAt });
  switch (r.kind) {
    case 'sent':
      return { settlement: make('SENT', null, null, null, null, r.smtpCode, null, now), effect: 'send-lane-ok' };
    case 'rejected': {
      const detail = r.response === 'HEADER_INJECTION' ? 'HEADER_INJECTION' : smtpDetail(r.smtpCode, r.enhanced);
      if (!r.permanent) return { settlement: make('FAILED', 'TRANSIENT', true, r.retryAfterMs, 'TRANSIENT_REJECT', r.smtpCode, r.enhanced, null), effect: 'none' };
      if (r.recipientUnknown) return { settlement: make('FAILED', 'RECIPIENT_UNKNOWN', false, null, detail, r.smtpCode, r.enhanced, null), effect: 'suppress-recipient' };
      return { settlement: make('FAILED', 'REJECTED', false, null, detail, r.smtpCode, r.enhanced, null), effect: 'none' };
    }
    case 'not-sent':
      return { settlement: make('FAILED', 'TRANSIENT', true, r.retryAfterMs, r.error === 'DEADLINE' ? 'DEADLINE' : 'NOT_SENT', null, null, null), effect: 'none' };
    case 'systemic':
      return { settlement: make('FAILED', 'SYSTEMIC', false, null, smtpDetail(r.smtpCode, r.enhanced), r.smtpCode, r.enhanced, null), effect: 'halt-send-lane' };
    case 'outcome-unknown':
      return { settlement: make('UNCONFIRMED', 'OUTCOME_UNKNOWN', null, null, null, null, null, null), effect: 'none' };
  }
}

/** "SMTP code + enhanced status" (≤ 300 chars, never text or an address): e.g. "550 5.1.1". */
export function smtpDetail(code: number | null, enhanced: string | null): string | null {
  const parts = [code === null ? null : String(code), enhanced].filter((p): p is string => p !== null);
  return parts.length ? parts.join(' ') : null;
}

/** A settlement written by the core itself (fence, deadline, cancel, crash), not by a transport result. */
export function coreSettlement(status: Settlement['status'], code: MailOutcomeCode, retriable: boolean | null, now: Date, detail: string | null = null): Settlement {
  return { status, code, retriable, retryAfterMs: null, detail, transportResult: null, smtpPhase: null, smtpCode: null,
    smtpEnhanced: null, sentAt: null, settledAt: now };
}
```

`v2/services/mail/src/application/support/unit-of-work.ts`:

```ts
import { type DomainError, type Result } from '@jeeta/kernel';
import { AbortUnitOfWork, type TxHandle, type UnitOfWork, type UowOutcome } from '@jeeta/persistence';
import type { UseCaseContext } from '../use-case-context';

/**
 * Runs one transactional step of a use case. A use case returns Result and never throws (spec §6.4); a DomainError
 * becomes AbortUnitOfWork so the transaction rolls back and processed_commands records nothing (contracts §1.6 rule 6).
 * `responseOf` maps the value to the stored reply of the command (contracts §3.4 "How every cmd handler uses it").
 */
export async function inUnitOfWork<T>(
  uow: UnitOfWork,
  ctx: UseCaseContext,
  fn: (tx: TxHandle) => Promise<Result<T, DomainError>>,
  responseOf: (value: T) => unknown = (v) => v,
): Promise<UowOutcome<T>> {
  return uow.run(
    async (tx) => {
      const r = await fn(tx);
      if (!r.ok) throw new AbortUnitOfWork(r.error);
      return r.value;
    },
    {
      ...(ctx.dedupe ? { dedupe: ctx.dedupe } : {}),
      ...(ctx.command ? { command: { ...ctx.command, responseOf } } : {}),
    },
  );
}
```

`v2/services/mail/src/adapters/outbound/memory/server-check-board.adapter.ts`:

```ts
import type { BoardEntry, BoardKind, ServerCheckBoard } from '../../../application/ports/server-check-board.port';
import type { ServerCheck } from '../../../application/ports/mail-server-prober.port';

/** In-memory K2 results (contract addition A4); the heartbeat reads it every second without IO (spec §9.2). */
export class MemoryServerCheckBoard implements ServerCheckBoard {
  private readonly entries = new Map<string, BoardEntry>();

  record(mailboxId: string, kind: BoardKind, check: ServerCheck, at: Date): void {
    this.entries.set(`${mailboxId}|${kind}`, { ...check, checkedAt: at });
  }

  latest(mailboxId: string, kind: BoardKind): BoardEntry | null {
    return this.entries.get(`${mailboxId}|${kind}`) ?? null;
  }

  forget(mailboxId: string): void {
    for (const key of [...this.entries.keys()]) if (key.startsWith(`${mailboxId}|`)) this.entries.delete(key);
  }
}
```

The fakes and the fixtures:

`v2/services/mail/test/fakes/cursor-repository.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { CursorRecord, CursorRepository } from '../../src/application/ports/cursor-repository.port';

const clone = <T>(v: T): T => structuredClone(v);

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryCursorRepository implements CursorRepository {
  readonly rows = new Map<string, CursorRecord>();
  async get(tenantId: string, mailboxId: string, folder: string) { return clone(this.rows.get(`${tenantId}|${mailboxId}|${folder}`) ?? null); }
  async save(_tx: TxHandle | null, c: CursorRecord & { tenantId: string; mailboxId: string; folder: string }) {
    this.rows.set(`${c.tenantId}|${c.mailboxId}|${c.folder}`, { uidValidity: c.uidValidity, lastUid: c.lastUid, lastDrainAt: c.lastDrainAt, firstConnectAt: c.firstConnectAt, lastResetAt: c.lastResetAt });
  }
}
```

`v2/services/mail/test/fakes/dns-resolver.fake.ts`:

```ts
// 93.184.215.14 is the IANA-reserved address of example.com: public, so the SSRF guard lets it through, and owned by no person.
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { DnsResolver } from '../../src/application/ports/dns-resolver.port';

export class FakeDns implements DnsResolver {
  readonly hosts = new Map<string, string[]>([['smtp.example.com', ['93.184.215.14']], ['imap.example.com', ['93.184.215.14']]]);
  async resolveHost(host: string): Promise<string[]> { return this.hosts.get(host) ?? []; }
  async resolveMx(): Promise<string[]> { return ['mx.example.com']; }
}
```

`v2/services/mail/test/fakes/erasure-tombstones.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { ErasureTombstones } from '../../src/application/ports/erasure-tombstones.port';

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryErasureTombstones implements ErasureTombstones {
  readonly rows = new Set<string>();
  async has(tenantId: string, mailboxId: string, hashes: readonly string[]) { return hashes.some((h) => this.rows.has(`${tenantId}|${mailboxId}|${h}`)); }
  async write(_tx: TxHandle, rows: ReadonlyArray<{ tenantId: string; mailboxId: string; dedupKeyHash: string }>) {
    let n = 0;
    for (const r of rows) { const k = `${r.tenantId}|${r.mailboxId}|${r.dedupKeyHash}`; if (!this.rows.has(k)) { this.rows.add(k); n++; } }
    return n;
  }
}
```

`v2/services/mail/test/fakes/hop-marks.fake.ts`:

```ts
import type { HopMarks } from '../../src/application/ports/hop-marks.port';

export class RecordingHopMarks implements HopMarks {
  readonly marks: Array<Parameters<HopMarks['mark']>[0]> = [];
  mark(m: Parameters<HopMarks['mark']>[0]): void { this.marks.push(m); }
}
```

`v2/services/mail/test/fakes/inbound-ledger.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { InboundItemState } from '@jeeta/contracts';
import type { InboundItemRecord, InboundLedger, NewInboundItem } from '../../src/application/ports/inbound-ledger.port';

const clone = <T>(v: T): T => structuredClone(v);

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryInboundLedger implements InboundLedger {
  readonly rows = new Map<string, InboundItemRecord>();
  async open(_tx: TxHandle, row: NewInboundItem) {
    const all = [...this.rows.values()];
    const replay = all.find((r) => r.tenantId === row.tenantId && r.mailboxId === row.mailboxId && r.folder === row.folder && r.uidValidity === row.uidValidity && r.uid === row.uid);
    if (replay) return { row: clone(replay), outcome: 'resumed' as const };
    const original = all.find((r) => r.tenantId === row.tenantId && r.mailboxId === row.mailboxId && r.dedupKey === row.dedupKey && r.reason !== 'duplicate');
    const base: InboundItemRecord = { ...row, state: 'NEW', reason: null, reasonDetail: null, duplicateOfItemId: null, duplicateOfTurnId: null, kind: null,
      authVerdict: null, automationCode: null, firstContact: null, errorCount: 0, lastError: null, replyToAddress: null, inReplyTo: null, references: [],
      probeRunId: null, probeTurn: null, probeDepth: null, eventId: null, forwardedAt: null, republishCount: 0, lastPublishedAt: null, ingestedAt: null,
      turnId: null, conversationId: null, createdAt: row.receivedAt, updatedAt: row.receivedAt };
    if (original) {
      const dup = { ...base, state: 'SKIPPED' as const, reason: 'duplicate' as const, duplicateOfItemId: original.id, duplicateOfTurnId: original.turnId };
      this.rows.set(dup.id, dup);
      return { row: clone(dup), outcome: 'duplicate' as const };
    }
    this.rows.set(base.id, base);
    return { row: clone(base), outcome: 'created' as const };
  }
  async findById(tenantId: string, id: string) { const r = this.rows.get(id); return r && r.tenantId === tenantId ? clone(r) : null; }
  async findByReplayKey(tenantId: string, mailboxId: string, folder: string, uidValidity: number, uid: number) {
    return clone([...this.rows.values()].find((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.folder === folder && r.uidValidity === uidValidity && r.uid === uid) ?? null);
  }
  async findByDedupKey(tenantId: string, mailboxId: string, dedupKey: string) {
    return clone([...this.rows.values()].find((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.dedupKey === dedupKey && r.reason !== 'duplicate') ?? null);
  }
  async latestReceivedFrom(tenantId: string, mailboxId: string, addressNorm: string) {
    const ds = [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.fromAddressNorm === addressNorm).map((r) => r.receivedAt).sort((a, b) => b.getTime() - a.getTime());
    return ds[0] ?? null;
  }
  async update(_tx: TxHandle, tenantId: string, id: string, patch: Partial<InboundItemRecord>) { const r = this.rows.get(id); if (r && r.tenantId === tenantId) this.rows.set(id, { ...r, ...clone(patch) }); }
  async recordItemError(_tx: TxHandle, _t: string, id: string, error: string) {
    const r = this.rows.get(id);
    if (!r) return { errorCount: 0 };
    const next = { ...r, errorCount: r.errorCount + 1, lastError: error, state: 'FAILED' as InboundItemState };
    this.rows.set(id, next);
    return { errorCount: next.errorCount };
  }
  async dueForRepublish(tenantId: string, now: Date, limit: number) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.state === 'FORWARDED' && r.lastPublishedAt !== null && r.lastPublishedAt.getTime() <= now.getTime() - 120_000).slice(0, limit).map(clone);
  }
  async counts(tenantId: string, mailboxId: string | null) {
    const mine = [...this.rows.values()].filter((r) => r.tenantId === tenantId && (mailboxId === null || r.mailboxId === mailboxId));
    return { awaitingAck: mine.filter((r) => r.state === 'FORWARDED').length, oldestAwaitingAckAgeMs: null, forwardFailed: mine.filter((r) => r.state === 'FORWARD_FAILED').length,
      quarantined: mine.filter((r) => r.state === 'QUARANTINED').length };
  }
  async list(q: { tenantId: string; mailboxId: string | null; conversationId: string | null; probeRunId: string | null; state: InboundItemState | null; cursor: string | null; limit: number }) {
    const rows = [...this.rows.values()].filter((r) => r.tenantId === q.tenantId && (!q.mailboxId || r.mailboxId === q.mailboxId) && (!q.conversationId || r.conversationId === q.conversationId)
      && (!q.probeRunId || r.probeRunId === q.probeRunId) && (!q.state || r.state === q.state) && (!q.cursor || r.id < q.cursor)).sort((a, b) => (a.id < b.id ? 1 : -1));
    const page = rows.slice(0, q.limit).map(clone);
    return { rows: page, nextCursor: rows.length > q.limit ? page[page.length - 1]?.id ?? null : null };
  }
  async findForErasure(_tx: TxHandle, tenantId: string, m: { ids: readonly string[]; conversationIds: readonly string[]; addressNorms: readonly string[] }) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && (m.ids.includes(r.id) || (r.conversationId !== null && m.conversationIds.includes(r.conversationId))
      || (r.fromAddressNorm !== null && m.addressNorms.includes(r.fromAddressNorm)))).map(clone);
  }
  async deleteByIds(_tx: TxHandle, tenantId: string, ids: readonly string[]) { let n = 0; for (const id of ids) if (this.rows.get(id)?.tenantId === tenantId && this.rows.delete(id)) n++; return n; }
  async prune(createdBefore: Date) { let n = 0; for (const [id, r] of this.rows) if (r.createdAt < createdBefore) { this.rows.delete(id); n++; } return n; }
}
```

`v2/services/mail/test/fakes/mail-hasher.fake.ts`:

```ts
import type { MailHasher, RingHashes } from '../../src/application/ports/mail-hasher.port';

/** Deterministic stand-in for the HMAC ring: the "hash" is visible in assertions; `previous` simulates a rotated key. */
export class FakeMailHasher implements MailHasher {
  previous = false;
  private ring(prefix: string, v: string): RingHashes { const current = `${prefix}:k2:${v}`; return { current, all: this.previous ? [current, `${prefix}:k1:${v}`] : [current] }; }
  addressHashes(addressNorm: string): RingHashes { return this.ring('EMAIL', addressNorm); }
  dedupKeyHashes(dedupKey: string): RingHashes { return this.ring('DEDUP', dedupKey); }
}
```

`v2/services/mail/test/fakes/mail-server-prober.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { MailServerProber, ServerCheck } from '../../src/application/ports/mail-server-prober.port';

export class FakeProber implements MailServerProber {
  reachable: ServerCheck = { state: 'up', latencyMs: 5, code: null, detail: null };
  auth: ServerCheck = { state: 'up', latencyMs: 7, code: null, detail: null };
  readonly calls: string[] = [];
  async smtpReachable(): Promise<ServerCheck> { this.calls.push('reachable'); return this.reachable; }
  async smtpAuth(): Promise<ServerCheck> { this.calls.push('auth'); return this.auth; }
}
```

`v2/services/mail/test/fakes/mail-transport.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { MailTransport, OutgoingMail, PrepareResult, SmtpEndpoint, SmtpSession, TransportResult } from '../../src/application/ports/mail-transport.port';

/** Scripted SMTP: `prepareNext` / `dispatchNext` queue results (default: logged-in session, then `sent`). */
export class FakeMailTransport implements MailTransport {
  readonly sent: Array<{ mailboxId: string; mail: OutgoingMail }> = [];
  readonly prepared: Array<{ mailboxId: string; endpoint: SmtpEndpoint }> = [];
  readonly releases: Array<{ keep: boolean }> = [];
  readonly closed: string[] = [];
  private readonly prepareQ: PrepareResult[] = [];
  private readonly dispatchQ: Array<TransportResult | ((mail: OutgoingMail) => Promise<TransportResult>)> = [];
  private readonly open = new Set<string>();
  prepareNext(r: Extract<PrepareResult, { ok: false }>['result']): void { this.prepareQ.push({ ok: false, result: r }); }
  dispatchNext(r: TransportResult | ((mail: OutgoingMail) => Promise<TransportResult>)): void { this.dispatchQ.push(r); }
  async prepare(mailboxId: string, endpoint: SmtpEndpoint): Promise<PrepareResult> {
    this.prepared.push({ mailboxId, endpoint });
    const scripted = this.prepareQ.shift();
    if (scripted) return scripted;
    const reused = this.open.has(mailboxId);
    this.open.add(mailboxId);
    return { ok: true, session: { mailboxId, reused, openedAtMs: 0 }, loggedIn: !reused };
  }
  async dispatch(session: SmtpSession, mail: OutgoingMail): Promise<TransportResult> {
    const next = this.dispatchQ.shift();
    const r = next === undefined ? { kind: 'sent' as const, phase: 'data-end' as const, smtpCode: 250, response: '250 2.0.0 queued' }
      : typeof next === 'function' ? await next(mail) : next;
    if (r.kind === 'sent' || r.kind === 'outcome-unknown') this.sent.push({ mailboxId: session.mailboxId, mail });
    return r;
  }
  async release(session: SmtpSession, opts: { keep: boolean }): Promise<void> { this.releases.push(opts); if (!opts.keep) this.open.delete(session.mailboxId); }
  async close(mailboxId: string): Promise<void> { this.closed.push(mailboxId); this.open.delete(mailboxId); }
  sessionOpen(mailboxId: string): boolean { return this.open.has(mailboxId); }
}
```

`v2/services/mail/test/fakes/mailbox-health-repository.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { CheckState, MailboxLaneReason } from '@jeeta/contracts';
import type { MailboxHealthRecord, MailboxHealthRepository } from '../../src/application/ports/mailbox-health-repository.port';

const clone = <T>(v: T): T => structuredClone(v);

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
const emptyHealth = (): MailboxHealthRecord => ({ sendOk: null, sendSince: null, sendLastOkAt: null, sendLastErrorAt: null, sendLastError: null, sendReason: null,
  receiveOk: null, receiveSince: null, receiveLastOkAt: null, receiveLastErrorAt: null, receiveLastError: null, receiveReason: null, imapLoginFailures: 0,
  imapBackoffUntil: null, imapLoginsAt: [], smtpLoginsAt: [], smtpAuthCheckedAt: null, smtpAuthState: null, lastInboundAt: null });

export class InMemoryMailboxHealthRepository implements MailboxHealthRepository {
  readonly rows = new Map<string, MailboxHealthRecord>();
  private row(mailboxId: string): MailboxHealthRecord { const r = this.rows.get(mailboxId) ?? emptyHealth(); this.rows.set(mailboxId, r); return r; }
  async get(_tenantId: string, mailboxId: string) { return clone(this.rows.get(mailboxId) ?? null); }
  async recordLane(_t: string, mailboxId: string, lane: 'send' | 'receive', r: { ok: boolean; at: Date; error: string | null; reason: MailboxLaneReason | null }) {
    const h = this.row(mailboxId);
    if (lane === 'send') { if (h.sendOk !== r.ok) h.sendSince = r.at; h.sendOk = r.ok; if (r.ok) { h.sendLastOkAt = r.at; h.sendReason = null; } else { h.sendLastErrorAt = r.at; h.sendLastError = r.error; h.sendReason = r.reason; } }
    else { if (h.receiveOk !== r.ok) h.receiveSince = r.at; h.receiveOk = r.ok; if (r.ok) { h.receiveLastOkAt = r.at; h.receiveReason = null; } else { h.receiveLastErrorAt = r.at; h.receiveLastError = r.error; h.receiveReason = r.reason; } }
  }
  async recordLogin(_t: string, mailboxId: string, protocol: 'imap' | 'smtp', at: Date) {
    const h = this.row(mailboxId);
    const kept = [...(protocol === 'imap' ? h.imapLoginsAt : h.smtpLoginsAt).filter((d) => d.getTime() > at.getTime() - 3_600_000), at];
    if (protocol === 'imap') h.imapLoginsAt = kept; else h.smtpLoginsAt = kept;
    return [...kept];
  }
  async recordImapBackoff(_t: string, mailboxId: string, failures: number, until: Date | null) { const h = this.row(mailboxId); h.imapLoginFailures = failures; h.imapBackoffUntil = until; }
  async recordSmtpAuth(_t: string, mailboxId: string, state: CheckState, at: Date) { const h = this.row(mailboxId); h.smtpAuthState = state; h.smtpAuthCheckedAt = at; }
  async touchInbound(_tx: TxHandle, _t: string, mailboxId: string, at: Date) { this.row(mailboxId).lastInboundAt = at; }
}
```

`v2/services/mail/test/fakes/mailbox-reader.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import { err, ok, type Result } from '@jeeta/kernel';
import type { ImapWatcherState } from '@jeeta/contracts';
import type { FetchedHead, ImapEndpoint, ImapError, ImapSession, ImapSessionEvents, MailboxReader } from '../../src/application/ports/mailbox-reader.port';

/** One in-memory IMAP folder: uids ascend from 1; `failNext` injects one error into the next call of a method. */
export interface FakeMessage { uid: number; source: string; internalDate: Date }
export class FakeImapFolder {
  uidValidity = 7;
  readonly messages: FakeMessage[] = [];
  private nextUid = 1;
  add(source: string, internalDate: Date): number { const uid = this.nextUid++; this.messages.push({ uid, source, internalDate }); return uid; }
  resetUidValidity(v: number): void { this.uidValidity = v; for (const m of this.messages) m.uid += 1000; this.nextUid += 1000; }
}
export class FakeImapSession implements ImapSession {
  readonly calls: string[] = [];
  readonly failNext = new Map<string, ImapError>();
  closed = false;
  constructor(private readonly folders: Map<string, FakeImapFolder>, private readonly events: ImapSessionEvents | null) {}
  private fail(name: string): ImapError | null { const e = this.failNext.get(name); if (e) this.failNext.delete(name); return e ?? null; }
  async examine(folder: string): Promise<Result<{ uidValidity: number; uidNext: number; exists: number }, ImapError>> {
    this.calls.push(`EXAMINE ${folder}`);
    const e = this.fail('examine'); if (e) return err(e);
    const f = this.folders.get(folder);
    if (!f) return err({ kind: 'protocol', reached: 'authenticated', message: 'NO such folder', code: null });
    this.events?.onStateChange('selected');
    return ok({ uidValidity: f.uidValidity, uidNext: (f.messages.at(-1)?.uid ?? 0) + 1, exists: f.messages.length });
  }
  private folder(): FakeImapFolder { const f = this.folders.get('INBOX'); if (!f) throw new Error('no INBOX'); return f; }
  async searchUids(q: { fromUid: number } | { sinceDate: Date }): Promise<Result<number[], ImapError>> {
    this.calls.push('UID SEARCH');
    const e = this.fail('search'); if (e) return err(e);
    const ms = this.folder().messages;
    return ok(('fromUid' in q ? ms.filter((m) => m.uid >= q.fromUid) : ms.filter((m) => m.internalDate >= q.sinceDate)).map((m) => m.uid));
  }
  async fetchHead(uid: number): Promise<Result<FetchedHead | null, ImapError>> {
    this.calls.push(`FETCH ${uid} HEAD`);
    const e = this.fail('fetchHead'); if (e) return err(e);
    const m = this.folder().messages.find((x) => x.uid === uid);
    if (!m) return ok(null);
    const head = m.source.split(/\r?\n\r?\n/)[0] ?? '';
    return ok({ uid, sizeBytes: Buffer.byteLength(m.source), internalDate: m.internalDate, headerSource: new TextEncoder().encode(`${head}\r\n\r\n`) });
  }
  async fetchSource(uid: number, maxBytes: number): Promise<Result<{ source: Uint8Array; truncated: boolean } | null, ImapError>> {
    this.calls.push(`FETCH ${uid} BODY`);
    const e = this.fail('fetchSource'); if (e) return err(e);
    const m = this.folder().messages.find((x) => x.uid === uid);
    if (!m) return ok(null);
    const bytes = new TextEncoder().encode(m.source);
    return ok({ source: bytes.slice(0, maxBytes), truncated: bytes.length > maxBytes });
  }
  private idling: ((r: Result<'exists' | 'aborted', ImapError>) => void) | null = null;
  async idle(signal: AbortSignal): Promise<Result<'exists' | 'aborted', ImapError>> {
    this.calls.push('IDLE');
    this.events?.onStateChange('idling');
    if (signal.aborted) return ok('aborted');
    return new Promise((resolve) => {
      this.idling = resolve;
      signal.addEventListener('abort', () => { this.idling = null; resolve(ok('aborted')); }, { once: true });
    });
  }
  /** The server's untagged EXISTS during IDLE (a new message arrived). */
  notifyExists(): void { const r = this.idling; this.idling = null; this.events?.onExists(1); r?.(ok('exists')); }
  async noop(): Promise<Result<void, ImapError>> { this.calls.push('NOOP'); const e = this.fail('noop'); return e ? err(e) : ok(undefined); }
  async close(): Promise<void> { this.closed = true; this.events?.onClose('closed'); }
}
/** The IMAP server double. `openFails` makes the next open() fail with that error. */
export class FakeMailboxReader implements MailboxReader {
  readonly folders = new Map<string, FakeImapFolder>([['INBOX', new FakeImapFolder()]]);
  readonly opened: ImapEndpoint[] = [];
  readonly sessions: FakeImapSession[] = [];
  openFails: ImapError[] = [];
  inbox(): FakeImapFolder { const f = this.folders.get('INBOX'); if (!f) throw new Error('no INBOX'); return f; }
  async open(endpoint: ImapEndpoint, opts: { events: ImapSessionEvents }): Promise<Result<ImapSession, ImapError>> {
    this.opened.push(endpoint);
    const e = this.openFails.shift();
    if (e) return err(e);
    opts.events.onStateChange('authenticated' satisfies ImapWatcherState);
    const s = new FakeImapSession(this.folders, opts.events);
    this.sessions.push(s);
    return ok(s);
  }
  /** A session with no event sink, for use-case tests that drive SyncFolder directly. */
  bareSession(): FakeImapSession { const s = new FakeImapSession(this.folders, null); this.sessions.push(s); return s; }
}
```

`v2/services/mail/test/fakes/mailbox-repository.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { AccountRole } from '@jeeta/contracts';
import type { MailboxRecord, MailboxRepository } from '../../src/application/ports/mailbox-repository.port';

const clone = <T>(v: T): T => structuredClone(v);

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryMailboxRepository implements MailboxRepository {
  readonly rows = new Map<string, MailboxRecord>();
  async list(tenantId: string, q: { role: AccountRole | null; includeRemoved: boolean }) {
    return [...this.rows.values()].filter((m) => m.tenantId === tenantId && (q.role === null || m.role === q.role) && (q.includeRemoved || m.status === 'ACTIVE'))
      .sort((a, b) => a.createdAt.getTime() - b.createdAt.getTime()).map(clone);
  }
  async findById(_tx: TxHandle | null, tenantId: string, id: string) { const m = this.rows.get(id); return m && m.tenantId === tenantId ? clone(m) : null; }
  async findActiveByAddress(tenantId: string, address: string) { return clone([...this.rows.values()].find((m) => m.tenantId === tenantId && m.address === address && m.status === 'ACTIVE') ?? null); }
  async findActiveProbeFor(tenantId: string, businessId: string) {
    return clone([...this.rows.values()].find((m) => m.tenantId === tenantId && m.probesMailboxId === businessId && m.role === 'PROBE' && m.status === 'ACTIVE') ?? null);
  }
  async insert(_tx: TxHandle, m: MailboxRecord) {
    if ([...this.rows.values()].some((x) => x.tenantId === m.tenantId && x.address === m.address && x.status === 'ACTIVE')) throw new Error('unique mailboxes_active_address');
    this.rows.set(m.id, clone(m));
  }
  async update(_tx: TxHandle, tenantId: string, id: string, patch: Partial<MailboxRecord>) {
    const m = this.rows.get(id);
    if (m && m.tenantId === tenantId) this.rows.set(id, { ...m, ...clone(patch) });
  }
}
```

`v2/services/mail/test/fakes/mailbox-secret-store.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import { err, ok, type Result } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import type { MailboxSecrets, MailboxSecretStore } from '../../src/application/ports/mailbox-secret-store.port';

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryMailboxSecretStore implements MailboxSecretStore {
  readonly rows = new Map<string, MailboxSecrets>();
  async put(_tx: TxHandle, tenantId: string, mailboxId: string, s: MailboxSecrets) { this.rows.set(`${tenantId}|${mailboxId}`, { ...s }); }
  async get(tenantId: string, mailboxId: string): Promise<Result<MailboxSecrets, { code: 'MAIL_SECRET_UNREADABLE' }>> {
    const s = this.rows.get(`${tenantId}|${mailboxId}`);
    return s ? ok({ ...s }) : err({ code: 'MAIL_SECRET_UNREADABLE' });
  }
}
```

`v2/services/mail/test/fakes/outbound-ledger.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { OutboundMailStatus, OutboundPhase } from '@jeeta/contracts';
import type { OutboundLedger, OutboundMailRecord, Settlement } from '../../src/application/ports/outbound-ledger.port';
import type { SentMailProof } from '../../src/application/ports/sent-mail-proof.port';

const clone = <T>(v: T): T => structuredClone(v);

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryOutboundLedger implements OutboundLedger, SentMailProof {
  readonly rows = new Map<string, OutboundMailRecord>();
  private byTurn(tenantId: string, turnId: string) { return [...this.rows.values()].find((r) => r.tenantId === tenantId && r.turnId === turnId) ?? null; }
  async findByTurn(_tx: TxHandle | null, tenantId: string, turnId: string) { return clone(this.byTurn(tenantId, turnId)); }
  async findById(tenantId: string, id: string) { const r = this.rows.get(id); return r && r.tenantId === tenantId ? clone(r) : null; }
  async findByMessageId(tenantId: string, messageId: string) { return clone([...this.rows.values()].find((r) => r.tenantId === tenantId && r.messageId === messageId) ?? null); }
  async insert(_tx: TxHandle, row: OutboundMailRecord) {
    if (this.byTurn(row.tenantId, row.turnId)) throw new Error('unique outbound_mail_tenantId_turnId_key');
    this.rows.set(row.id, clone(row));
  }
  async insertTombstone(_tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date) {
    await this.insert(_tx, { id, tenantId, turnId, mailboxId: null, conversationId: null, attemptNo: 0, mailClass: null, author: null, probeRunId: null, probeTurn: null,
      probeDepth: null, correlationId: null, replyToInboundItemId: null, toAddress: null, toAddressNorm: null, fromAddress: null, fromName: null, subject: null,
      textBody: null, messageId: null, inReplyTo: null, references: [], autoSubmitted: false, phase: 'SETTLED', status: 'CANCELLED', code: 'CANCELLED', retriable: false,
      retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null, smtpCode: null, smtpEnhanced: null, notAfter: null, queuedAt: null, permitAt: null,
      dispatchingAt: null, sentAt: null, settledAt: at, promotedAt: null, promotedByInboundItemId: null, bouncedAt: null, complainedAt: null, tombstonedAt: at, createdAt: at, updatedAt: at });
  }
  private patch(id: string, p: Partial<OutboundMailRecord>) { const r = this.rows.get(id); if (r) this.rows.set(id, { ...r, ...p }); }
  async requeue(_tx: TxHandle, _t: string, id: string, a: { attemptNo: number; notAfter: Date; queuedAt: Date }) {
    const r = this.rows.get(id);
    if (!r || r.status !== 'FAILED' || r.retriable !== true || r.attemptNo >= a.attemptNo) return false;
    this.patch(id, { ...a, phase: 'QUEUED', status: null, code: null, retriable: null, retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null,
      smtpCode: null, smtpEnhanced: null, permitAt: null, dispatchingAt: null, settledAt: null });
    return true;
  }
  async markDispatching(_tx: TxHandle, _t: string, id: string, at: Date) {
    if (this.rows.get(id)?.phase !== 'QUEUED') return false;
    this.patch(id, { phase: 'DISPATCHING', permitAt: at, dispatchingAt: at });
    return true;
  }
  async settle(_tx: TxHandle, _t: string, id: string, fromPhase: 'QUEUED' | 'DISPATCHING', s: Settlement) {
    if (this.rows.get(id)?.phase !== fromPhase) return false;
    this.patch(id, { ...s, phase: 'SETTLED' });
    return true;
  }
  async promote(_tx: TxHandle, _t: string, id: string, by: string, at: Date) {
    const r = this.rows.get(id);
    if (r?.status !== 'UNCONFIRMED') return false;
    this.patch(id, { status: 'SENT', code: null, promotedAt: at, promotedByInboundItemId: by, sentAt: r.sentAt ?? at });
    return true;
  }
  async markBounce(_tx: TxHandle, _t: string, id: string, kind: 'HARD' | 'COMPLAINT', at: Date) { this.patch(id, kind === 'HARD' ? { bouncedAt: at } : { complainedAt: at }); }
  async listDispatching(tenantId: string) { return [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.phase === 'DISPATCHING').map(clone); }
  async listQueuedBefore(tenantId: string, before: Date) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.phase === 'QUEUED' && r.tombstonedAt === null && r.queuedAt !== null && r.queuedAt < before).map(clone);
  }
  /** A1: REFUSED, CANCELLED and the gate's own delays (FAILED / RATE_LIMITED: nothing was spent) are not counted. */
  private counted(tenantId: string, mailboxId: string, since: Date, exceptId: string | null) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.queuedAt !== null && r.queuedAt >= since && r.id !== exceptId
      && r.status !== 'REFUSED' && r.status !== 'CANCELLED' && r.code !== 'RATE_LIMITED');
  }
  async rateWindow(_tx: TxHandle, tenantId: string, mailboxId: string, since: Date, exceptId: string) {
    const rows = this.counted(tenantId, mailboxId, since, exceptId).sort((a, b) => (a.queuedAt?.getTime() ?? 0) - (b.queuedAt?.getTime() ?? 0));
    return { count: rows.length, oldestQueuedAt: rows[0]?.queuedAt ?? null };
  }
  async hasSentTo(tenantId: string, mailboxId: string, addressNorm: string) {
    return [...this.rows.values()].some((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.toAddressNorm === addressNorm && r.status === 'SENT');
  }
  async findUnconfirmedByMessageIds(_tx: TxHandle, tenantId: string, mailboxId: string, ids: readonly string[]) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.mailboxId === mailboxId && r.status === 'UNCONFIRMED' && r.messageId !== null && ids.includes(r.messageId)).map(clone);
  }
  async stats(tenantId: string, mailboxId: string, now: Date) {
    const mine = [...this.rows.values()].filter((r) => r.tenantId === tenantId && r.mailboxId === mailboxId);
    const pending = mine.filter((r) => r.phase !== 'SETTLED');
    const oldest = pending.map((r) => r.queuedAt?.getTime() ?? now.getTime()).sort((a, b) => a - b)[0];
    const settled = mine.filter((r) => r.phase === 'SETTLED').sort((a, b) => (b.settledAt?.getTime() ?? 0) - (a.settledAt?.getTime() ?? 0));
    let failureStreak = 0;
    for (const r of settled) { if (r.code === 'RATE_LIMITED') continue; if (r.status === 'SENT') break; failureStreak++; }
    const sent = mine.filter((r) => r.status === 'SENT').map((r) => r.sentAt).filter((d): d is Date => d !== null).sort((a, b) => b.getTime() - a.getTime());
    return { pending: pending.length, oldestPendingAgeMs: oldest === undefined ? null : now.getTime() - oldest, unconfirmed: mine.filter((r) => r.status === 'UNCONFIRMED').length,
      lastSentAt: sent[0] ?? null, failureStreak, queuedLastMinute: this.counted(tenantId, mailboxId, new Date(now.getTime() - 60_000), null).length,
      queuedLastHour: this.counted(tenantId, mailboxId, new Date(now.getTime() - 3_600_000), null).length };
  }
  async list(q: { tenantId: string; mailboxId: string | null; turnId: string | null; conversationId: string | null; probeRunId: string | null;
    state: OutboundPhase | OutboundMailStatus | null; cursor: string | null; limit: number }) {
    const rows = [...this.rows.values()].filter((r) => r.tenantId === q.tenantId && (!q.mailboxId || r.mailboxId === q.mailboxId) && (!q.turnId || r.turnId === q.turnId)
      && (!q.conversationId || r.conversationId === q.conversationId) && (!q.probeRunId || r.probeRunId === q.probeRunId)
      && (!q.state || r.phase === q.state || r.status === q.state) && (!q.cursor || r.id < q.cursor)).sort((a, b) => (a.id < b.id ? 1 : -1));
    const page = rows.slice(0, q.limit).map(clone);
    return { rows: page, nextCursor: rows.length > q.limit ? page[page.length - 1]?.id ?? null : null };
  }
  async findForErasure(_tx: TxHandle, tenantId: string, m: { conversationIds: readonly string[]; addressNorms: readonly string[] }) {
    return [...this.rows.values()].filter((r) => r.tenantId === tenantId && ((r.conversationId !== null && m.conversationIds.includes(r.conversationId))
      || (r.toAddressNorm !== null && m.addressNorms.includes(r.toAddressNorm)))).map(clone);
  }
  async deleteByIds(_tx: TxHandle, tenantId: string, ids: readonly string[]) {
    let n = 0;
    for (const id of ids) if (this.rows.get(id)?.tenantId === tenantId && this.rows.delete(id)) n++;
    return n;
  }
  async prune(createdBefore: Date) { let n = 0; for (const [id, r] of this.rows) if (r.createdAt < createdBefore) { this.rows.delete(id); n++; } return n; }
  async sentToWithin(tenantId: string, addressNorm: string, since: Date) {
    return [...this.rows.values()].some((r) => r.tenantId === tenantId && r.toAddressNorm === addressNorm && r.status === 'SENT' && r.sentAt !== null && r.sentAt >= since);
  }
  async findSentByMessageId(tenantId: string, messageId: string) {
    return clone([...this.rows.values()].find((r) => r.tenantId === tenantId && r.messageId === messageId && (r.status === 'SENT' || r.status === 'UNCONFIRMED')) ?? null);
  }
}
```

`v2/services/mail/test/fakes/probe-marker-key-store.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { ProbeMarkerKeyStore } from '../../src/application/ports/probe-marker-key-store.port';

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryProbeMarkerKeyStore implements ProbeMarkerKeyStore {
  ring: Array<{ kid: string; keyBase64: string; active: boolean }> = [];
  async replaceRing(_tx: TxHandle, _t: string, ring: { activeKid: string; keys: ReadonlyArray<{ kid: string; keyBase64: string }> }) {
    this.ring = ring.keys.map((k) => ({ ...k, active: k.kid === ring.activeKid }));
    return { activeKid: ring.activeKid, storedKids: ring.keys.map((k) => k.kid) };
  }
  async loadRing(): Promise<Array<{ kid: string; keyBase64: string; active: boolean }>> { return this.ring.map((k) => ({ ...k })); }
}
```

`v2/services/mail/test/fakes/probe-marker-verifier.fake.ts`:

```ts
import type { ProbeMarkerVerifier } from '../../src/application/ports/probe-marker-verifier.port';

/** Verifier double with checkMailProbe's order (contracts §4.6): not from the probe address → NOT_PROBE_SENDER; no header →
 *  ABSENT; a header "VALID:<runId>:<turn>" is a correctly signed, fresh marker, accepted only when `dkimOrDmarcPass` (else
 *  AUTH_NOT_PASS with its run and turn, as the real verifier reports them); anything else non-null is BAD_SIGNATURE. */
export class FakeProbeVerifier implements ProbeMarkerVerifier {
  check(f: Parameters<ProbeMarkerVerifier['check']>[0]): ReturnType<ProbeMarkerVerifier['check']> {
    if (f.probeAddress === null || f.from !== f.probeAddress) return { ok: false, reason: 'NOT_PROBE_SENDER', runId: null, turn: null };
    if (f.header === null) return { ok: false, reason: 'ABSENT', runId: null, turn: null };
    const m = /^VALID:([0-9a-f-]{36}):(\d+)$/.exec(f.header);
    if (m?.[1] && m[2]) {
      if (!f.dkimOrDmarcPass) return { ok: false, reason: 'AUTH_NOT_PASS', runId: m[1], turn: Number(m[2]) };
      return { ok: true, marker: { runId: m[1], turn: Number(m[2]), depth: 'full' } };
    }
    return { ok: false, reason: 'BAD_SIGNATURE', runId: null, turn: null };
  }
}
```

`v2/services/mail/test/fakes/probe-runs-seen.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { ProbeRunsSeen } from '../../src/application/ports/probe-runs-seen.port';

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemoryProbeRunsSeen implements ProbeRunsSeen {
  readonly rows = new Map<string, Date>();
  async claim(_tx: TxHandle, s: { tenantId: string; runId: string; turn: number; at: Date }) {
    const k = `${s.tenantId}|${s.runId}|${s.turn}`;
    if (this.rows.has(k)) return 'seen' as const;
    this.rows.set(k, s.at);
    return 'new' as const;
  }
  async prune(seenBefore: Date) { let n = 0; for (const [k, at] of this.rows) if (at < seenBefore) { this.rows.delete(k); n++; } return n; }
}
```

`v2/services/mail/test/fakes/send-fence.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { SendPermitAnswer, SendPermitPort, SendsHaltedPort } from '@jeeta/contracts';

/** The conversation's send-permit answer. `perTurn` overrides `answer` for one turn (the channel-gateway harness's
 *  cancel: from then on that turn is deny{NOT_PENDING}, as the real conversation answers a cancelled turn). */
export class FakeSendPermit implements SendPermitPort {
  answer: SendPermitAnswer = { decision: 'allow' };
  readonly perTurn = new Map<string, SendPermitAnswer>();
  readonly asked: string[] = [];
  onAsk: (() => Promise<void>) | null = null;
  async check(turnId: string): Promise<SendPermitAnswer> {
    this.asked.push(turnId);
    if (this.onAsk) await this.onAsk();
    return this.perTurn.get(turnId) ?? this.answer;
  }
}
/** `onRead` runs before the state is read: the first step of the fence (contracts §4.4), i.e. the last moment before the
 *  point of no return where a cancel, a deny or a halt still stops the send (the harness's holdBeforeTransmit). */
export class FakeSendsHalted implements SendsHaltedPort {
  state: 'halted' | 'running' | 'unreadable' = 'running';
  onRead: (() => Promise<void>) | null = null;
  async read(): Promise<'halted' | 'running' | 'unreadable'> {
    const hook = this.onRead;
    if (hook) { this.onRead = null; await hook(); }
    return this.state;
  }
}
```

`v2/services/mail/test/fakes/suppression-store.fake.ts`:

```ts
/* eslint-disable @typescript-eslint/require-await -- an in-memory fake implements an async port synchronously */
import type { TxHandle } from '@jeeta/persistence';
import type { SuppressionReason } from '@jeeta/contracts';
import type { SuppressionStore } from '../../src/application/ports/suppression-store.port';

/** In-memory fake (contracts §9.3 `test/fakes/<name>.fake.ts`; spec §13.1: the same contract suite runs against this and the
 *  Postgres adapter). Transactions are not modelled: a write is immediate. */
export class InMemorySuppressionStore implements SuppressionStore {
  readonly rows: Array<{ id: string; tenantId: string; addressHash: string; reason: SuppressionReason; source: string; at: Date }> = [];
  async active(tenantId: string, hashes: readonly string[]) { return this.rows.filter((r) => r.tenantId === tenantId && hashes.includes(r.addressHash)).map((r) => ({ reason: r.reason, createdAt: r.at })); }
  async suppress(_tx: TxHandle, s: { id: string; tenantId: string; addressHash: string; reason: SuppressionReason; source: string; at: Date }) {
    if (this.rows.some((r) => r.tenantId === s.tenantId && r.addressHash === s.addressHash && r.reason === s.reason)) return 'exists' as const;
    this.rows.push({ ...s });
    return 'inserted' as const;
  }
}
```

`v2/services/mail/test/fakes/watcher-registry.fake.ts`:

```ts
import type { ImapSession } from '../../src/application/ports/mailbox-reader.port';
import type { WatcherRegistry, WatcherTelemetry } from '../../src/application/ports/watcher-registry.port';

export class FakeWatcherRegistry implements WatcherRegistry {
  readonly states = new Map<string, WatcherTelemetry>();
  readonly sessions = new Map<string, ImapSession>();
  readonly restarted: string[] = [];
  telemetry(id: string): WatcherTelemetry | null { return this.states.get(id) ?? null; }
  restart(id: string): 'RESTARTED' | 'NOT_WATCHED' { if (!this.states.has(id)) return 'NOT_WATCHED'; this.restarted.push(id); return 'RESTARTED'; }
  session(id: string): ImapSession | null { return this.sessions.get(id) ?? null; }
}
```

`v2/services/mail/test/support/fixtures.ts`:

```ts
import type { ChannelSendCommand } from '@jeeta/contracts';
import type { MailboxRecord } from '../../src/application/ports/mailbox-repository.port';

export const TENANT = '0190a000-0000-7000-8000-000000000001';
export const BUSINESS_ID = '0190a000-0000-7000-8000-0000000000b1';
export const PROBE_ID = '0190a000-0000-7000-8000-0000000000c1';
export const CONVERSATION_ID = '0190a000-0000-7000-8000-0000000000d1';
export const RUN_ID = '0190a000-0000-7000-8000-0000000000e1';
export const BUSINESS_ADDRESS = 'sales@example.com';
export const PROBE_ADDRESS = 'probe@example.org';
export const CONTACT_ADDRESS = 'customer@example.net';

export function mailboxRecord(over: Partial<MailboxRecord> = {}): MailboxRecord {
  const at = new Date('2026-10-01T00:00:00.000Z');
  return {
    id: BUSINESS_ID, tenantId: TENANT, role: 'BUSINESS', address: BUSINESS_ADDRESS, displayName: 'Example Sales', status: 'ACTIVE',
    probesMailboxId: null, smtp: { host: 'smtp.example.com', port: 465, secure: true, user: BUSINESS_ADDRESS },
    imap: { host: 'imap.example.com', port: 993, secure: true, user: BUSINESS_ADDRESS }, inboundPolicy: 'ALL_SENDERS',
    pausedAt: null, pausedBy: null, pauseReason: null, pauseNote: null, verifiedAt: at, authResultsPresent: true,
    authResultsCheckedAt: at, v1ExclusivityConfirmedAt: at, removedAt: null, createdAt: at, updatedAt: at, ...over,
  };
}
/** A PROBE row holds the address only: no server, no credential (CHECK mailboxes_role_shape_check, spec §7.2). */
export function probeMailboxRecord(over: Partial<MailboxRecord> = {}): MailboxRecord {
  return mailboxRecord({ id: PROBE_ID, role: 'PROBE', address: PROBE_ADDRESS, displayName: 'Probe', probesMailboxId: BUSINESS_ID,
    smtp: null, imap: null, ...over });
}

let turnSeq = 0;
/** A fresh UUIDv7 turn id per call (the sequence is in the last group). */
export function nextTurnId(): string { turnSeq += 1; return `0190a000-0000-7000-8000-${turnSeq.toString(16).padStart(12, '0')}`; }

export function sendCommand(over: Partial<ChannelSendCommand> = {}): ChannelSendCommand {
  return {
    account: { id: BUSINESS_ID, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' },
    conversationId: CONVERSATION_ID, turnId: nextTurnId(), attemptNo: 1, author: 'AI', policyException: null,
    recipient: { kind: 'EMAIL', value: CONTACT_ADDRESS }, text: 'Thank you, the quote is attached below.',
    replyToExternalMessageId: 'inbound-1@example.net', notAfter: '2026-10-02T01:00:00.000Z', probe: null, ...over,
  };
}

/** An RFC 5322 message as a string (CRLF line ends). */
export function rawMessage(o: { from?: string; to?: string; subject?: string; messageId?: string | null; inReplyTo?: string;
  references?: string; date?: string; headers?: Record<string, string>; body?: string } = {}): string {
  const h: string[] = [
    `From: ${o.from ?? `Customer <${CONTACT_ADDRESS}>`}`, `To: ${o.to ?? BUSINESS_ADDRESS}`, `Subject: ${o.subject ?? 'Quote request'}`,
    `Date: ${o.date ?? 'Thu, 01 Oct 2026 23:59:00 +0000'}`,
  ];
  if (o.messageId !== null) h.push(`Message-ID: <${o.messageId ?? 'inbound-1@example.net'}>`);
  if (o.inReplyTo) h.push(`In-Reply-To: <${o.inReplyTo}>`);
  if (o.references) h.push(`References: ${o.references}`);
  h.push('Authentication-Results: mx.example.com; dkim=pass header.d=example.net; spf=pass; dmarc=pass');
  for (const [k, v] of Object.entries(o.headers ?? {})) h.push(`${k}: ${v}`);
  h.push('MIME-Version: 1.0', 'Content-Type: text/plain; charset=utf-8');
  return `${h.join('\r\n')}\r\n\r\n${o.body ?? 'Hello, could you send me a quote for 20 units?'}\r\n`;
}

/** A delivery status notification (RFC 3464) about `originalMessageId`, naming `recipient` as failed with `status`. */
export function dsnMessage(o: { originalMessageId: string; recipient: string; status?: string; messageId?: string }): string {
  const b = 'dsn-boundary-1';
  return [
    'From: Mail Delivery System <mailer-daemon@mx.example.com>', `To: ${BUSINESS_ADDRESS}`, 'Subject: Undelivered Mail Returned to Sender',
    'Date: Thu, 01 Oct 2026 23:59:30 +0000', `Message-ID: <${o.messageId ?? 'dsn-1@mx.example.com'}>`, 'Auto-Submitted: auto-replied', 'MIME-Version: 1.0',
    `Content-Type: multipart/report; report-type=delivery-status; boundary="${b}"`, '',
    `--${b}`, 'Content-Type: text/plain; charset=utf-8', '', 'Your message could not be delivered.', '',
    `--${b}`, 'Content-Type: message/delivery-status', '', 'Reporting-MTA: dns; mx.example.com', '',
    `Final-Recipient: rfc822; ${o.recipient}`, 'Action: failed', `Status: ${o.status ?? '5.1.1'}`, 'Diagnostic-Code: smtp; 550 5.1.1 user unknown', '',
    `--${b}`, 'Content-Type: text/rfc822-headers', '', `From: ${BUSINESS_ADDRESS}`, `To: ${o.recipient}`, `Message-ID: <${o.originalMessageId}>`, '',
    `--${b}--`, '',
  ].join('\r\n');
}
```

Also apply A5 (the `UseCaseContext` row of contracts §9.3) to `docs/v2/contracts.md`.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs test/contracts && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json && pnpm exec eslint services/mail/src services/mail/test`   Expected: PASS, 10 suites, 25 tests; `tsc` and `eslint` print nothing.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application services/mail/src/adapters/outbound/memory services/mail/test ../docs/v2/contracts.md
git commit -m "feat(v2-mail): ports, use-case support, in-memory fakes and the repository contract suites"
```

---

### Task 7: The outbound line — SendMail, CancelSend, GetSendStatus, DispatchMail, RecoverDispatching

Spec §7.2 steps 1–9 ("Giden hat"), §7.3 "Gönderim çiti" and "Genel durdurma", §6.3 (outbox, idempotent commands); contracts §6.2(c) "SendMail", "DispatchMail", the `mail.dispatch` job and `RecoverDispatching`, §4.4 (the fence), §4.5 laws L8, L9, L12.

**Files:**
- Create: `v2/services/mail/src/application/use-cases/{send-mail,cancel-send,get-send-status,dispatch-mail,recover-dispatching}.use-case.ts`
- Create: `v2/services/mail/test/support/mail-world.ts`
- Test: `v2/services/mail/src/application/use-cases/send-mail.use-case.spec.ts`, `dispatch-mail.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 2 (`newMessageId`, `toHeaderMessageId`, `evaluateSendGates`, `RATE_MINUTE_MS`, `RATE_HOUR_MS`, `replyThreadFor`, `probeEchoHeaders`); Task 6 (ports, support, fakes, fixtures); `outboundTextLength`, `SEND_PERMIT_VALID_MS`, `ChannelSendCommand`, `ChannelSendStatus`, `ChannelCancelSendResponse` (`@jeeta/contracts`); `FakeClock`, `SequenceIdGenerator`, `InMemoryUnitOfWork`, `InMemoryConsumedEvents`, `InMemoryProcessedCommands`, `InMemoryAuditLog`, `RecordingEventSink`, `InMemoryJobQueue`, `InMemoryOutboxStore`, `InMemoryExclusiveLock` (plan 01a fakes, re-exported by plan 01c `@jeeta/test-kit`).
- Produces: `class SendMailUseCase { execute(cmd: ChannelSendCommand, ctx: UseCaseContext): Promise<UowOutcome<ChannelSendStatus>> }`; `class CancelSendUseCase { execute(turnId: string, ctx): Promise<UowOutcome<ChannelCancelSendResponse>> }`, `tombstoneView(...)`; `class GetSendStatusUseCase { execute(tenantId, turnId): Promise<ChannelSendStatusResponse>; current(tenantId, turnId): Promise<ChannelSendStatus | null> }`; `class DispatchMailUseCase { constructor(d: DispatchMailDeps, mutex: KeyedMutex); execute(job: DispatchJob, outer: AbortSignal): Promise<'skipped' | 'settled' | 'lost-race'> }`, `interface DispatchJob { tenantId; outboundMailId; attemptNo; correlationId }`; `class RecoverDispatchingUseCase { atStartup(tenantId): Promise<number>; queueGuard(tenantId): Promise<number> }`; `mailWorld(opts?)`, `type MailWorld`, `ctx(over?)`, `runDispatchJobs(w)` (`test/support/mail-world.ts`).

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/test/support/mail-world.ts` (this task's version; Tasks 8 and 9 add `examine` and `sync`):

```ts
import {
  FakeClock, InMemoryAuditLog, InMemoryConsumedEvents, InMemoryExclusiveLock, InMemoryJobQueue, InMemoryOutboxStore,
  InMemoryProcessedCommands, InMemoryUnitOfWork, RecordingEventSink, SequenceIdGenerator,
} from '@jeeta/test-kit';
import type { MailDeps } from '../../src/application/mail-deps';
import { KeyedMutex } from '../../src/application/support/keyed-mutex';
import type { UseCaseContext } from '../../src/application/use-case-context';
import { CancelSendUseCase } from '../../src/application/use-cases/cancel-send.use-case';
import { DispatchMailUseCase } from '../../src/application/use-cases/dispatch-mail.use-case';
import { GetSendStatusUseCase } from '../../src/application/use-cases/get-send-status.use-case';
import { RecoverDispatchingUseCase } from '../../src/application/use-cases/recover-dispatching.use-case';
import { SendMailUseCase } from '../../src/application/use-cases/send-mail.use-case';
import { MemoryServerCheckBoard } from '../../src/adapters/outbound/memory/server-check-board.adapter';
import { MailparserParser } from '../../src/adapters/outbound/parser/mailparser.adapter';
import { FakeDns } from '../fakes/dns-resolver.fake';
import { RecordingHopMarks } from '../fakes/hop-marks.fake';
import { FakeMailHasher } from '../fakes/mail-hasher.fake';
import { FakeProber } from '../fakes/mail-server-prober.fake';
import { FakeMailTransport } from '../fakes/mail-transport.fake';
import { FakeMailboxReader } from '../fakes/mailbox-reader.fake';
import { FakeProbeVerifier } from '../fakes/probe-marker-verifier.fake';
import { FakeSendPermit, FakeSendsHalted } from '../fakes/send-fence.fake';
import { FakeWatcherRegistry } from '../fakes/watcher-registry.fake';
import { InMemoryCursorRepository } from '../fakes/cursor-repository.fake';
import { InMemoryErasureTombstones } from '../fakes/erasure-tombstones.fake';
import { InMemoryInboundLedger } from '../fakes/inbound-ledger.fake';
import { InMemoryMailboxHealthRepository } from '../fakes/mailbox-health-repository.fake';
import { InMemoryMailboxRepository } from '../fakes/mailbox-repository.fake';
import { InMemoryMailboxSecretStore } from '../fakes/mailbox-secret-store.fake';
import { InMemoryOutboundLedger } from '../fakes/outbound-ledger.fake';
import { InMemoryProbeMarkerKeyStore } from '../fakes/probe-marker-key-store.fake';
import { InMemoryProbeRunsSeen } from '../fakes/probe-runs-seen.fake';
import { InMemorySuppressionStore } from '../fakes/suppression-store.fake';
import { BUSINESS_ID, mailboxRecord, PROBE_ID, probeMailboxRecord, TENANT } from './fixtures';

/** Every port of MailDeps as an in-memory double, with the concrete types kept so tests can script and inspect them. */
export function mailWorld(opts: { probe?: boolean } = {}) {
  const clock = new FakeClock('2026-10-02T00:00:00.000Z');
  const consumed = new InMemoryConsumedEvents();
  const processed = new InMemoryProcessedCommands();
  const outbound = new InMemoryOutboundLedger();
  const w = {
    settings: { tenantId: TENANT, internalAddresses: ['ops@example.com'], allowPrivateHosts: false, tlsRejectUnauthorized: true, extraCaPem: null },
    clock, ids: new SequenceIdGenerator(clock), scheduler: clock,
    uow: new InMemoryUnitOfWork({ consumed, processed }), consumed, processed,
    audit: new InMemoryAuditLog(), events: new RecordingEventSink(), jobs: new InMemoryJobQueue({ ids: new SequenceIdGenerator(clock, 9) }),
    outbox: new InMemoryOutboxStore(), lock: new InMemoryExclusiveLock(),
    mailboxes: new InMemoryMailboxRepository(), secrets: new InMemoryMailboxSecretStore(), cursors: new InMemoryCursorRepository(),
    health: new InMemoryMailboxHealthRepository(), outbound, sentProof: outbound, inbound: new InMemoryInboundLedger(),
    suppressions: new InMemorySuppressionStore(), probeRunsSeen: new InMemoryProbeRunsSeen(), tombstones: new InMemoryErasureTombstones(),
    probeKeys: new InMemoryProbeMarkerKeyStore(), probeVerifier: new FakeProbeVerifier(), hasher: new FakeMailHasher(), dns: new FakeDns(),
    transport: new FakeMailTransport(), prober: new FakeProber(), reader: new FakeMailboxReader(), parser: new MailparserParser(),
    watchers: new FakeWatcherRegistry(), board: new MemoryServerCheckBoard(), permit: new FakeSendPermit(), halted: new FakeSendsHalted(),
    hops: new RecordingHopMarks(),
  } satisfies MailDeps;
  w.mailboxes.rows.set(BUSINESS_ID, mailboxRecord());
  w.secrets.rows.set(`${TENANT}|${BUSINESS_ID}`, { smtpPassword: 'test-smtp-password', imapPassword: 'test-imap-password' });
  if (opts.probe !== false) w.mailboxes.rows.set(PROBE_ID, probeMailboxRecord());
  return {
    ...w,
    send: new SendMailUseCase(w),
    dispatch: new DispatchMailUseCase(w, new KeyedMutex()),
    cancel: new CancelSendUseCase(w),
    status: new GetSendStatusUseCase(w),
    recover: new RecoverDispatchingUseCase(w),
  };
}
export type MailWorld = ReturnType<typeof mailWorld>;

export function ctx(over: Partial<UseCaseContext> = {}): UseCaseContext {
  return { tenantId: TENANT, actor: { kind: 'service', id: 'conversation' }, correlationId: '0190a000-0000-7000-8000-0000000000f1', causationId: null, ...over };
}

/** Runs every pending mail.dispatch job of the world once (the jobs runner of plan 01b does this in production). */
export async function runDispatchJobs(w: MailWorld): Promise<string[]> {
  const out: string[] = [];
  for (const j of w.jobs.pending('mail.dispatch')) {
    const p = j.payload as { outboundMailId: string; attemptNo: number };
    out.push(await w.dispatch.execute({ tenantId: TENANT, outboundMailId: p.outboundMailId, attemptNo: p.attemptNo, correlationId: j.correlationId ?? 'c' },
      new AbortController().signal));
    await w.jobs.cancel(null, TENANT, 'mail.dispatch', j.dedupKey ?? '');
  }
  return out;
}
```

`v2/services/mail/src/application/use-cases/send-mail.use-case.spec.ts`:

```ts
import { ctx, mailWorld, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, CONTACT_ADDRESS, mailboxRecord, sendCommand, TENANT } from '../../../test/support/fixtures';
import type { InboundItemRecord } from '../ports/inbound-ledger.port';

/** The inbound row a reply threads onto (ExamineMessage writes it in production). */
function seedReplyTarget(w: MailWorld, over: Partial<InboundItemRecord> = {}): InboundItemRecord {
  const at = new Date('2026-10-01T23:59:00.000Z');
  const row: InboundItemRecord = {
    id: '0190a000-0000-7000-8000-00000000aa01', tenantId: TENANT, mailboxId: BUSINESS_ID, folder: 'INBOX', uidValidity: 7, uid: 1,
    dedupKey: 'inbound-1@example.net', messageId: 'inbound-1@example.net', syncMode: 'CONTINUE', source: 'imap-idle', state: 'INGESTED',
    reason: null, reasonDetail: null, duplicateOfItemId: null, duplicateOfTurnId: null, kind: 'HUMAN', authVerdict: 'pass',
    automationCode: null, firstContact: true, errorCount: 0, lastError: null, fromAddress: CONTACT_ADDRESS, fromAddressNorm: CONTACT_ADDRESS,
    fromName: 'Customer', replyToAddress: null, subject: 'Quote request', inReplyTo: null, references: [], receivedAt: at,
    probeRunId: null, probeTurn: null, probeDepth: null, correlationId: '0190a000-0000-7000-8000-0000000000f1', eventId: null,
    forwardedAt: at, republishCount: 0, lastPublishedAt: at, ingestedAt: at, turnId: null, conversationId: null, createdAt: at, updatedAt: at, ...over,
  };
  w.inbound.rows.set(row.id, row);
  return row;
}

describe('SendMailUseCase (spec §7.2 steps 1–5)', () => {
  it('opens one QUEUED row with a deterministic Message-ID and the reply thread, and enqueues mail.dispatch', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const cmd = sendCommand();
    const out = await w.send.execute(cmd, ctx());
    expect(out.kind).toBe('ran');
    if (out.kind !== 'ran') return;
    expect(out.value).toMatchObject({ turnId: cmd.turnId, attemptNo: 1, phase: 'QUEUED', tombstoned: false, outcome: null });
    const row = [...w.outbound.rows.values()][0];
    expect(row?.messageId).toBe(`${row?.id}@example.com`);
    expect(out.value.externalMessageId).toBe(row?.messageId);
    expect(row).toMatchObject({ subject: 'Re: Quote request', inReplyTo: 'inbound-1@example.net', references: ['inbound-1@example.net'], autoSubmitted: true });
    expect(w.jobs.pending('mail.dispatch')).toHaveLength(1);
    expect(w.jobs.pending('mail.dispatch')[0]).toMatchObject({ dedupKey: `dispatch:${row?.id}:1`, maxAttempts: 1 });
  });

  it('is idempotent per turnId: the same command again returns the same row and enqueues nothing new', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const cmd = sendCommand();
    await w.send.execute(cmd, ctx());
    const again = await w.send.execute(cmd, ctx());
    expect(again.kind).toBe('ran');
    expect(w.outbound.rows.size).toBe(1);
    expect(w.jobs.pending('mail.dispatch')).toHaveLength(1);
  });

  it('refuses a reply whose target was never received (REFUSED REPLY_TARGET_UNKNOWN, send-settled emitted)', async () => {
    const w = mailWorld();
    const out = await w.send.execute(sendCommand({ replyToExternalMessageId: 'never-seen@example.net' }), ctx());
    expect(out.kind === 'ran' && out.value.outcome).toEqual({ status: 'FAILED', retriable: false, code: 'REPLY_TARGET_UNKNOWN', retryAfterMs: null, detail: null });
    expect(w.events.ofType('mail.send-settled')).toHaveLength(1);
    expect(w.jobs.pending('mail.dispatch')).toHaveLength(0);
  });

  it('refuses a recipient who complained after their last mail, matched under an older key of the hash ring', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    w.hasher.previous = true;
    w.suppressions.rows.push({ id: 's1', tenantId: TENANT, addressHash: `EMAIL:k1:${CONTACT_ADDRESS}`, reason: 'COMPLAINT', source: 'arf',
      at: new Date('2026-10-01T23:59:30.000Z') });
    const out = await w.send.execute(sendCommand(), ctx());
    expect(out.kind === 'ran' && out.value.outcome?.status).toBe('FAILED');
    expect(out.kind === 'ran' && out.value.outcome).toMatchObject({ code: 'SUPPRESSED', retriable: false });
  });

  it('refuses from a paused mailbox (ACCOUNT_PAUSED) and from a PROBE mailbox (error, no row)', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    w.mailboxes.rows.set(BUSINESS_ID, mailboxRecord({ pausedAt: new Date(0), pauseReason: 'OPERATOR' }));
    const paused = await w.send.execute(sendCommand(), ctx());
    expect(paused.kind === 'ran' && paused.value.outcome).toMatchObject({ code: 'ACCOUNT_PAUSED' });
    const probe = await w.send.execute(sendCommand({ account: { id: '0190a000-0000-7000-8000-0000000000c1', kind: 'EMAIL', transport: 'smtp-imap', role: 'PROBE' } }), ctx());
    expect(probe).toEqual({ kind: 'aborted', error: expect.objectContaining({ code: 'MAIL_ROLE_NOT_SENDABLE' }) as unknown });
  });

  it('delays instead of refusing at the rate limit: the 11th send in a minute is FAILED{retriable, RATE_LIMITED, retryAfterMs}', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    for (let i = 0; i < 10; i++) {
      const r = await w.send.execute(sendCommand(), ctx());
      expect(r.kind === 'ran' && r.value.phase).toBe('QUEUED');
      await w.clock.advance(1000);
    }
    const eleventh = await w.send.execute(sendCommand(), ctx());
    expect(eleventh.kind === 'ran' && eleventh.value.outcome).toEqual({ status: 'FAILED', retriable: true, code: 'RATE_LIMITED', retryAfterMs: 50_000, detail: null });
  });

  it('does not count its own delays: a reply the rate gate held back goes out as soon as the window has room', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    for (let i = 0; i < 10; i++) {
      await w.send.execute(sendCommand(), ctx());
      await w.clock.advance(1000);
    }
    // three replies held back at t = 10 s; counting them would keep the minute window full for ever
    const held = [sendCommand(), sendCommand(), sendCommand()];
    for (const c of held) {
      const r = await w.send.execute(c, ctx());
      expect(r.kind === 'ran' && r.value.outcome).toMatchObject({ code: 'RATE_LIMITED', retriable: true });
    }
    await w.clock.advance(51_000);   // t = 61 s: the sends of t = 1 … 9 s are still in the window (9 < 10)
    const first = held[0];
    if (first === undefined) throw new Error('no held command');
    const retry = await w.send.execute({ ...first, attemptNo: 2, notAfter: '2026-10-02T02:00:00.000Z' }, ctx());
    expect(retry.kind === 'ran' && retry.value).toMatchObject({ attemptNo: 2, phase: 'QUEUED' });
  });

  it('settles an already expired command as FAILED{retriable, EXPIRED} without enqueueing', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const out = await w.send.execute(sendCommand({ notAfter: '2026-10-01T23:00:00.000Z' }), ctx());
    expect(out.kind === 'ran' && out.value.outcome).toMatchObject({ status: 'FAILED', retriable: true, code: 'EXPIRED' });
    expect(w.jobs.pending('mail.dispatch')).toHaveLength(0);
  });

  it('requeues the same row for a new attempt after a retriable failure and keeps the Message-ID (D146)', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const cmd = sendCommand({ notAfter: '2026-10-01T23:00:00.000Z' });
    await w.send.execute(cmd, ctx());
    const first = [...w.outbound.rows.values()][0];
    const retry = await w.send.execute({ ...cmd, attemptNo: 2, notAfter: '2026-10-02T02:00:00.000Z' }, ctx());
    expect(retry.kind === 'ran' && retry.value).toMatchObject({ attemptNo: 2, phase: 'QUEUED' });
    expect(w.outbound.rows.size).toBe(1);
    expect([...w.outbound.rows.values()][0]?.messageId).toBe(first?.messageId);
  });
});

describe('CancelSendUseCase and GetSendStatusUseCase', () => {
  it('cancels a QUEUED row (CANCELLED, send-settled) and the later dispatch job does nothing', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const cmd = sendCommand();
    await w.send.execute(cmd, ctx());
    const c = await w.cancel.execute(cmd.turnId, ctx());
    expect(c.kind === 'ran' && c.value.cancelled).toBe(true);
    const job = w.jobs.pending('mail.dispatch')[0]?.payload as { outboundMailId: string };
    expect(await w.dispatch.execute({ tenantId: TENANT, outboundMailId: job.outboundMailId, attemptNo: 1, correlationId: 'c' }, new AbortController().signal)).toBe('skipped');
    expect(w.transport.sent).toHaveLength(0);
  });

  it('writes a tombstone for an unseen turn so a late send-request opens nothing', async () => {
    const w = mailWorld();
    seedReplyTarget(w);
    const cmd = sendCommand();
    const c = await w.cancel.execute(cmd.turnId, ctx());
    expect(c.kind === 'ran' && c.value.status).toMatchObject({ tombstoned: true, phase: 'SETTLED', ledgerRef: null, attemptNo: null });
    const late = await w.send.execute(cmd, ctx());
    expect(late.kind === 'ran' && late.value.tombstoned).toBe(true);
    expect(w.jobs.pending('mail.dispatch')).toHaveLength(0);
  });

  it('get-send-status reports UNKNOWN_TURN for a turn never seen', async () => {
    const w = mailWorld();
    expect(await w.status.execute(TENANT, sendCommand().turnId)).toEqual({ found: false });
  });
});
```

`v2/services/mail/src/application/use-cases/dispatch-mail.use-case.spec.ts`:

```ts
import type { SendPermitAnswer } from '@jeeta/contracts';
import { ctx, mailWorld, runDispatchJobs, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, CONTACT_ADDRESS, sendCommand, TENANT } from '../../../test/support/fixtures';

async function queued(w: MailWorld, over: Parameters<typeof sendCommand>[0] = {}) {
  const at = new Date('2026-10-01T23:59:00.000Z');
  w.inbound.rows.set('0190a000-0000-7000-8000-00000000aa01', {
    id: '0190a000-0000-7000-8000-00000000aa01', tenantId: TENANT, mailboxId: BUSINESS_ID, folder: 'INBOX', uidValidity: 7, uid: 1,
    dedupKey: 'inbound-1@example.net', messageId: 'inbound-1@example.net', syncMode: 'CONTINUE', source: 'imap-idle', state: 'INGESTED',
    reason: null, reasonDetail: null, duplicateOfItemId: null, duplicateOfTurnId: null, kind: 'HUMAN', authVerdict: 'pass', automationCode: null,
    firstContact: true, errorCount: 0, lastError: null, fromAddress: CONTACT_ADDRESS, fromAddressNorm: CONTACT_ADDRESS, fromName: 'Customer',
    replyToAddress: null, subject: 'Quote request', inReplyTo: null, references: ['root@example.net'], receivedAt: at, probeRunId: null, probeTurn: null,
    probeDepth: null, correlationId: 'c0', eventId: null, forwardedAt: at, republishCount: 0, lastPublishedAt: at, ingestedAt: at, turnId: null,
    conversationId: null, createdAt: at, updatedAt: at,
  });
  const cmd = sendCommand(over);
  const r = await w.send.execute(cmd, ctx());
  if (r.kind !== 'ran' || r.value.phase !== 'QUEUED') throw new Error('not queued');
  return cmd;
}
const rowOf = (w: MailWorld, turnId: string) => [...w.outbound.rows.values()].find((r) => r.turnId === turnId);

describe('DispatchMailUseCase (spec §7.2 steps 6–9, the fence of contracts §4.4)', () => {
  it('sends once and settles SENT with the stored Message-ID, threading headers and Auto-Submitted for an AI turn', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    expect(await runDispatchJobs(w)).toEqual(['settled']);
    const row = rowOf(w, cmd.turnId);
    expect(row).toMatchObject({ phase: 'SETTLED', status: 'SENT', transportResult: 'sent' });
    expect(w.transport.sent).toHaveLength(1);
    expect(w.transport.sent[0]?.mail).toMatchObject({
      to: CONTACT_ADDRESS, subject: 'Re: Quote request', messageIdHeader: `<${row?.messageId}>`, inReplyTo: '<inbound-1@example.net>',
      references: ['<root@example.net>', '<inbound-1@example.net>'], extraHeaders: { 'Auto-Submitted': 'auto-replied' },
    });
    const settled = w.events.ofType('mail.send-settled');
    expect(settled.at(-1)?.data).toMatchObject({ turnId: cmd.turnId, outcome: { status: 'SENT', externalMessageId: row?.messageId } });
    expect(w.hops.marks.map((m) => m.hop)).toEqual(['mail.permit-granted', 'mail.smtp-accepted']);
    expect((await w.health.get(TENANT, BUSINESS_ID))?.smtpLoginsAt).toHaveLength(1);
    expect((await w.health.get(TENANT, BUSINESS_ID))?.sendOk).toBe(true);
  });

  it.each<[string, (w: MailWorld) => void, string, boolean]>([
    ['the conversation denies the permit', (w) => { w.permit.answer = { decision: 'deny', code: 'OPTED_OUT' } satisfies SendPermitAnswer; }, 'OPTED_OUT', false],
    ['the permit question times out', (w) => { w.permit.answer = { decision: 'timeout' }; }, 'PERMIT_TIMEOUT', true],
    ['sends are halted', (w) => { w.halted.state = 'halted'; }, 'SENDS_HALTED', false],
    ['the halt flag cannot be read', (w) => { w.halted.state = 'unreadable'; }, 'PERMIT_TIMEOUT', true],
  ])('transmits nothing when %s (FAILED %s)', async (_label, arrange, code, retriable) => {
    const w = mailWorld();
    const cmd = await queued(w);
    arrange(w);
    await runDispatchJobs(w);
    expect(w.transport.sent).toHaveLength(0);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ phase: 'SETTLED', status: 'FAILED', code, retriable, dispatchingAt: null });
  });

  it('transmits nothing when cancel-send lands while the permit is being asked (the DISPATCHING transition loses)', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.permit.onAsk = async () => { await w.cancel.execute(cmd.turnId, ctx()); };
    expect(await runDispatchJobs(w)).toEqual(['lost-race']);
    expect(w.transport.sent).toHaveLength(0);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'CANCELLED' });
  });

  it('asks again when the permit is older than 5 s at dispatch time, and a deny then still transmits nothing', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    const mark = w.outbound.markDispatching.bind(w.outbound);
    w.outbound.markDispatching = async (tx, tenantId, id, at) => {
      await w.clock.advance(6000);
      w.permit.answer = { decision: 'deny', code: 'PAUSED' };
      return mark(tx, tenantId, id, at);
    };
    await runDispatchJobs(w);
    expect(w.permit.asked).toHaveLength(2);
    expect(w.transport.sent).toHaveLength(0);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'FAILED', code: 'PAUSED', dispatchingAt: expect.any(Date) as unknown });
  });

  it('settles UNCONFIRMED when the envelope was accepted but no answer came, and never transmits that turn again', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.transport.dispatchNext({ kind: 'outcome-unknown', phase: 'data-end', error: 'ETIMEDOUT' });
    await runDispatchJobs(w);
    const row = rowOf(w, cmd.turnId);
    expect(row).toMatchObject({ status: 'UNCONFIRMED', code: 'OUTCOME_UNKNOWN', retriable: null });
    expect(w.transport.releases.at(-1)).toEqual({ keep: false });
    // a duplicate job for the same attempt and a new attempt of the same turn both do nothing
    expect(await w.dispatch.execute({ tenantId: TENANT, outboundMailId: row?.id ?? '', attemptNo: 1, correlationId: 'c' }, new AbortController().signal)).toBe('skipped');
    const again = await w.send.execute({ ...cmd, attemptNo: 2 }, ctx());
    expect(again.kind === 'ran' && again.value.phase).toBe('SETTLED');
    await runDispatchJobs(w);
    expect(w.transport.sent).toHaveLength(1);
  });

  it('settles UNCONFIRMED when the process fails after DISPATCHING was committed', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.transport.dispatchNext(() => Promise.reject(new Error('socket destroyed')));
    await runDispatchJobs(w);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'UNCONFIRMED', code: 'OUTCOME_UNKNOWN' });
  });

  it('suppresses an unknown recipient (550 5.1.1) once, audits it, and the next send to them is refused', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.transport.dispatchNext({ kind: 'rejected', phase: 'rcpt-to', permanent: true, recipientUnknown: true, smtpCode: 550, enhanced: '5.1.1', response: '550 5.1.1 no such user', retryAfterMs: null });
    await runDispatchJobs(w);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'FAILED', code: 'RECIPIENT_UNKNOWN', detail: '550 5.1.1', retriable: false });
    expect(w.suppressions.rows).toEqual([expect.objectContaining({ addressHash: `EMAIL:k2:${CONTACT_ADDRESS}`, reason: 'RECIPIENT_UNKNOWN' })]);
    expect(w.audit.entries()).toEqual(expect.arrayContaining([expect.objectContaining({ action: 'SUPPRESSION_WRITTEN' })]));
  });

  it('halts the send lane on a systemic answer (credentials rejected): mailbox PAUSED, event, session closed', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.transport.prepareNext({ kind: 'systemic', phase: 'auth', smtpCode: 535, enhanced: '5.7.8', response: '535 5.7.8 authentication failed' });
    await runDispatchJobs(w);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'FAILED', code: 'SYSTEMIC', retriable: false });
    expect(w.mailboxes.rows.get(BUSINESS_ID)).toMatchObject({ pauseReason: 'SMTP_AUTH_FAILED', pausedBy: { kind: 'system', id: 'mail:send-lane' } });
    expect(w.events.ofType('mail.mailbox-state-changed').at(-1)?.data).toMatchObject({ change: 'SEND_HALTED', lane: 'send' });
    expect(w.transport.closed).toEqual([BUSINESS_ID]);
    expect((await w.health.get(TENANT, BUSINESS_ID))?.sendReason).toBe('AUTH_FAILED');
  });

  it('settles FAILED{retriable} when nothing was transmitted (connection refused before MAIL FROM)', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    w.transport.dispatchNext({ kind: 'not-sent', phase: 'mail-from', error: 'ECONNRESET', retryAfterMs: null });
    await runDispatchJobs(w);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'FAILED', code: 'TRANSIENT', retriable: true, detail: 'NOT_SENT' });
  });
});

describe('RecoverDispatchingUseCase', () => {
  it('at start-up turns every DISPATCHING row into UNCONFIRMED{PROCESS_RESTARTED} with a send-settled', async () => {
    const w = mailWorld();
    const cmd = await queued(w);
    const row = rowOf(w, cmd.turnId);
    await w.outbound.markDispatching({} as never, TENANT, row?.id ?? '', w.clock.wallNow());
    expect(await w.recover.atStartup(TENANT)).toBe(1);
    expect(rowOf(w, cmd.turnId)).toMatchObject({ status: 'UNCONFIRMED', code: 'PROCESS_RESTARTED' });
    expect(w.events.ofType('mail.send-settled').at(-1)?.data).toMatchObject({ turnId: cmd.turnId });
  });

  it('re-enqueues a QUEUED row whose job was lost, once (dedup key per attempt)', async () => {
    const w = mailWorld();
    await queued(w);
    await w.jobs.cancel(null, TENANT, 'mail.dispatch', w.jobs.pending('mail.dispatch')[0]?.dedupKey ?? '');
    await w.clock.advance(61_000);
    expect(await w.recover.queueGuard(TENANT)).toBe(1);
    expect(await w.recover.queueGuard(TENANT)).toBe(0);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases`   Expected: FAIL, 2 suites, `Cannot find module '../../src/application/use-cases/cancel-send.use-case' from 'test/support/mail-world.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-cases/send-mail.use-case.ts`:

```ts
import { domainError, err, normalizeAddress, ok, type Result } from '@jeeta/kernel';
import { outboundTextLength, type ChannelSendCommand, type ChannelSendStatus, type MailOutcomeCode } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import { newMessageId } from '../../domain/outbound/email-message-id';
import { evaluateSendGates, RATE_HOUR_MS, RATE_MINUTE_MS } from '../../domain/outbound/send-gates';
import { replyThreadFor } from '../../domain/outbound/threading';
import type { MailDeps } from '../mail-deps';
import type { OutboundMailRecord, Settlement } from '../ports/outbound-ledger.port';
import { eventFor } from '../support/events';
import { settledEventData, toSendStatus } from '../support/ledger-wire';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export type SendMailDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'mailboxes' | 'outbound' | 'inbound' | 'suppressions' | 'hasher' | 'jobs' | 'events'>;

/**
 * v2.mail.cmd.send (spec §7.2 steps 1–5; contracts §6.2(c) "SendMail"). One transaction: the mailbox row is locked
 * (the rate gate counts under that lock), the ledger row is opened before anything is dispatched, a gate refusal is
 * a ledger outcome (REFUSED + send-settled), and a pass enqueues `mail.dispatch`. The reply is the row's current state.
 */
export class SendMailUseCase {
  constructor(private readonly d: SendMailDeps) {}

  execute(cmd: ChannelSendCommand, ctx: UseCaseContext): Promise<UowOutcome<ChannelSendStatus>> {
    return inUnitOfWork(this.d.uow, ctx, (tx) => this.inTx(tx, cmd, ctx));
  }

  private async inTx(tx: TxHandle, cmd: ChannelSendCommand, ctx: UseCaseContext): Promise<Result<ChannelSendStatus>> {
    const now = this.d.clock.wallNow();
    const mailbox = await this.d.mailboxes.findById(tx, ctx.tenantId, cmd.account.id);
    if (mailbox === null || mailbox.status !== 'ACTIVE') return err(domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox'));
    if (mailbox.role !== 'BUSINESS') return err(domainError('MAIL_ROLE_NOT_SENDABLE', 'a PROBE mailbox is never sent from'));

    const existing = await this.d.outbound.findByTurn(tx, ctx.tenantId, cmd.turnId);
    const notAfter = new Date(cmd.notAfter);
    let row: OutboundMailRecord;
    let replyTargetKnown = true;
    if (existing === null) {
      const built = await this.buildRow(cmd, ctx, mailbox.address, mailbox.displayName, notAfter, now);
      row = built.row;
      replyTargetKnown = built.replyTargetKnown;
      await this.d.outbound.insert(tx, row);
    } else if (existing.tombstonedAt !== null) {
      return ok(toSendStatus(existing));
    } else if (existing.status === 'FAILED' && existing.retriable === true && cmd.attemptNo > existing.attemptNo) {
      await this.d.outbound.requeue(tx, ctx.tenantId, existing.id, { attemptNo: cmd.attemptNo, notAfter, queuedAt: now });
      row = { ...existing, attemptNo: cmd.attemptNo, notAfter, queuedAt: now, phase: 'QUEUED', status: null, code: null,
        retriable: null, retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null, smtpCode: null, smtpEnhanced: null,
        permitAt: null, dispatchingAt: null, settledAt: null };
    } else {
      return ok(toSendStatus(existing));
    }

    if (notAfter.getTime() <= now.getTime()) return this.settle(tx, row, ctx, 'FAILED', 'EXPIRED', true, null, null, now);
    if (!replyTargetKnown) return this.settle(tx, row, ctx, 'REFUSED', 'REPLY_TARGET_UNKNOWN', false, null, null, now);

    const recipientNorm = normalizeAddress(cmd.recipient.value);
    const replyTarget = row.replyToInboundItemId === null ? null : await this.d.inbound.findById(ctx.tenantId, row.replyToInboundItemId);
    const hashes = recipientNorm === null ? [] : this.d.hasher.addressHashes(recipientNorm).all;
    const verdict = evaluateSendGates({
      recipient: cmd.recipient,
      textLength: outboundTextLength(cmd.text),
      paused: mailbox.pausedAt !== null,
      mailClass: row.mailClass ?? 'CONVERSATIONAL',
      suppressions: hashes.length === 0 ? [] : await this.d.suppressions.active(ctx.tenantId, hashes),
      replyTargetFromRecipient: replyTarget !== null && recipientNorm !== null && replyTarget.fromAddressNorm === recipientNorm,
      latestInboundFromRecipientAt: recipientNorm === null ? null : await this.d.inbound.latestReceivedFrom(ctx.tenantId, mailbox.id, recipientNorm),
      minute: await this.d.outbound.rateWindow(tx, ctx.tenantId, mailbox.id, new Date(now.getTime() - RATE_MINUTE_MS), row.id),
      hour: await this.d.outbound.rateWindow(tx, ctx.tenantId, mailbox.id, new Date(now.getTime() - RATE_HOUR_MS), row.id),
      now,
    });
    if (verdict.kind === 'refuse') return this.settle(tx, row, ctx, 'REFUSED', verdict.code, false, null, verdict.detail, now);
    if (verdict.kind === 'rate-limited') return this.settle(tx, row, ctx, 'FAILED', 'RATE_LIMITED', true, verdict.retryAfterMs, null, now);

    await this.d.jobs.enqueue(tx, {
      tenantId: ctx.tenantId,
      kind: 'mail.dispatch',
      runAt: now,
      payload: { outboundMailId: row.id, attemptNo: row.attemptNo },
      dedupKey: `dispatch:${row.id}:${row.attemptNo}`,
      maxAttempts: 1,
      correlationId: ctx.correlationId,
    });
    return ok(toSendStatus(row));
  }

  /** Step 4 (first attempt only): the stored mail every later attempt reuses (D146). */
  private async buildRow(cmd: ChannelSendCommand, ctx: UseCaseContext, fromAddress: string, fromName: string, notAfter: Date, now: Date):
    Promise<{ row: OutboundMailRecord; replyTargetKnown: boolean }> {
    const id = this.d.ids.next();
    const target = await this.d.inbound.findByDedupKey(ctx.tenantId, cmd.account.id, cmd.replyToExternalMessageId);
    const thread = target === null ? null : replyThreadFor({ messageId: target.messageId, references: target.references, subject: target.subject });
    const toAddress = cmd.recipient.value.replace(/[\r\n\0]/g, ' ');
    const row: OutboundMailRecord = {
      id, tenantId: ctx.tenantId, turnId: cmd.turnId, mailboxId: cmd.account.id, conversationId: cmd.conversationId,
      attemptNo: cmd.attemptNo, mailClass: cmd.author === 'SYSTEM' ? 'SYSTEM' : 'CONVERSATIONAL', author: cmd.author,
      probeRunId: cmd.probe?.runId ?? null, probeTurn: cmd.probe?.turn ?? null, probeDepth: cmd.probe?.depth ?? null,
      correlationId: ctx.correlationId, replyToInboundItemId: target?.id ?? null,
      toAddress, toAddressNorm: normalizeAddress(toAddress) ?? toAddress.toLowerCase(),
      fromAddress, fromName, subject: thread?.subject ?? '', textBody: cmd.text,
      messageId: newMessageId(id, fromAddress) ?? `${id}@mail.invalid`,
      inReplyTo: thread?.inReplyTo ?? null, references: thread?.references ?? [],
      autoSubmitted: cmd.author === 'AI',
      phase: 'QUEUED', status: null, code: null, retriable: null, retryAfterMs: null, detail: null, transportResult: null,
      smtpPhase: null, smtpCode: null, smtpEnhanced: null, notAfter, queuedAt: now, permitAt: null, dispatchingAt: null,
      sentAt: null, settledAt: null, promotedAt: null, promotedByInboundItemId: null, bouncedAt: null, complainedAt: null,
      tombstonedAt: null, createdAt: now, updatedAt: now,
    };
    return { row, replyTargetKnown: target !== null };
  }

  private async settle(
    tx: TxHandle, row: OutboundMailRecord, ctx: UseCaseContext, status: 'FAILED' | 'REFUSED', code: MailOutcomeCode,
    retriable: boolean, retryAfterMs: number | null, detail: string | null, now: Date,
  ): Promise<Result<ChannelSendStatus>> {
    const s: Settlement = { status, code, retriable, retryAfterMs, detail, transportResult: null, smtpPhase: null,
      smtpCode: null, smtpEnhanced: null, sentAt: null, settledAt: now };
    await this.d.outbound.settle(tx, ctx.tenantId, row.id, 'QUEUED', s);
    const settled: OutboundMailRecord = { ...row, ...s, phase: 'SETTLED', updatedAt: now };
    await this.d.events.emit(tx, [eventFor(this.d, ctx, 'mail.send-settled', settledEventData(settled))]);
    return ok(toSendStatus(settled));
  }
}
```

`v2/services/mail/src/application/use-cases/cancel-send.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { ChannelCancelSendResponse } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import type { OutboundMailRecord } from '../ports/outbound-ledger.port';
import { eventFor } from '../support/events';
import { settledEventData, toSendStatus } from '../support/ledger-wire';
import { coreSettlement } from '../support/settlement';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export type CancelSendDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'outbound' | 'events' | 'audit'>;

/** v2.mail.cmd.cancel-send {turnId} (spec §7.3 step 7, §4.5 L10; contracts §6.2(c) "CancelSend"). */
export class CancelSendUseCase {
  constructor(private readonly d: CancelSendDeps) {}

  execute(turnId: string, ctx: UseCaseContext): Promise<UowOutcome<ChannelCancelSendResponse>> {
    return inUnitOfWork(this.d.uow, ctx, (tx) => this.inTx(tx, turnId, ctx));
  }

  private async inTx(tx: TxHandle, turnId: string, ctx: UseCaseContext): Promise<Result<ChannelCancelSendResponse>> {
    const now = this.d.clock.wallNow();
    const row = await this.d.outbound.findByTurn(tx, ctx.tenantId, turnId);
    if (row === null) {
      const id = this.d.ids.next();
      await this.d.outbound.insertTombstone(tx, ctx.tenantId, id, turnId, now);
      await this.audit(tx, ctx, 'SEND_TOMBSTONED', id, now);
      const tomb = await this.d.outbound.findByTurn(tx, ctx.tenantId, turnId);
      return ok({ cancelled: true, status: toSendStatus(tomb ?? tombstoneView(id, ctx.tenantId, turnId, now)) });
    }
    if (row.phase !== 'QUEUED' || row.tombstonedAt !== null) return ok({ cancelled: false, status: toSendStatus(row) });
    const s = coreSettlement('CANCELLED', 'CANCELLED', false, now);
    const moved = await this.d.outbound.settle(tx, ctx.tenantId, row.id, 'QUEUED', s);
    if (!moved) {
      const current = await this.d.outbound.findByTurn(tx, ctx.tenantId, turnId);
      return ok({ cancelled: false, status: toSendStatus(current ?? row) });
    }
    const settled: OutboundMailRecord = { ...row, ...s, phase: 'SETTLED', updatedAt: now };
    await this.d.events.emit(tx, [eventFor(this.d, ctx, 'mail.send-settled', settledEventData(settled))]);
    await this.audit(tx, ctx, 'SEND_CANCELLED', row.id, now);
    return ok({ cancelled: true, status: toSendStatus(settled) });
  }

  private audit(tx: TxHandle, ctx: UseCaseContext, action: 'SEND_CANCELLED' | 'SEND_TOMBSTONED', id: string, at: Date): Promise<void> {
    return this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at, actor: ctx.actor, action,
      targetKind: 'outbound_mail', targetId: id, correlationId: ctx.correlationId, detail: null });
  }
}

/** The tombstone's identity columns only (D132). */
export function tombstoneView(id: string, tenantId: string, turnId: string, at: Date): OutboundMailRecord {
  return {
    id, tenantId, turnId, mailboxId: null, conversationId: null, attemptNo: 0, mailClass: null, author: null,
    probeRunId: null, probeTurn: null, probeDepth: null, correlationId: null, replyToInboundItemId: null, toAddress: null,
    toAddressNorm: null, fromAddress: null, fromName: null, subject: null, textBody: null, messageId: null, inReplyTo: null,
    references: [], autoSubmitted: false, phase: 'SETTLED', status: 'CANCELLED', code: 'CANCELLED', retriable: false,
    retryAfterMs: null, detail: null, transportResult: null, smtpPhase: null, smtpCode: null, smtpEnhanced: null,
    notAfter: null, queuedAt: null, permitAt: null, dispatchingAt: null, sentAt: null, settledAt: at, promotedAt: null,
    promotedByInboundItemId: null, bouncedAt: null, complainedAt: null, tombstonedAt: at, createdAt: at, updatedAt: at,
  };
}
```

`v2/services/mail/src/application/use-cases/get-send-status.use-case.ts`:

```ts
import type { ChannelSendStatus, ChannelSendStatusResponse } from '@jeeta/contracts';
import type { MailDeps } from '../mail-deps';
import { toSendStatus } from '../support/ledger-wire';

/** v2.mail.q.send-status {turnId} (spec §7.3 step 7: the reconciler asks, mail never re-dispatches), and the
 *  "current state" replay of send / cancel-send (replyOnRepeat 'current', D57). */
export class GetSendStatusUseCase {
  constructor(private readonly d: Pick<MailDeps, 'outbound'>) {}

  async execute(tenantId: string, turnId: string): Promise<ChannelSendStatusResponse> {
    const row = await this.d.outbound.findByTurn(null, tenantId, turnId);
    return row === null ? { found: false } : { found: true, status: toSendStatus(row) };
  }

  async current(tenantId: string, turnId: string): Promise<ChannelSendStatus | null> {
    const r = await this.execute(tenantId, turnId);
    return r.found ? r.status : null;
  }
}
```

`v2/services/mail/src/application/use-cases/dispatch-mail.use-case.ts`:

```ts
import { SEND_PERMIT_VALID_MS, type EventEnvelope, type EventType, type SendPermitAnswer } from '@jeeta/contracts';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import { toHeaderMessageId } from '../../domain/outbound/email-message-id';
import { probeEchoHeaders } from '../../domain/outbound/probe-echo';
import type { MailDeps } from '../mail-deps';
import type { OutgoingMail, SmtpEndpoint, SmtpSession, TransportResult } from '../ports/mail-transport.port';
import type { MailboxRecord } from '../ports/mailbox-repository.port';
import type { OutboundMailRecord, Settlement } from '../ports/outbound-ledger.port';
import { eventFor } from '../support/events';
import type { KeyedMutex } from '../support/keyed-mutex';
import { accountOf, probeOf, settledEventData } from '../support/ledger-wire';
import { coreSettlement, settlementFor, type SettlementEffect } from '../support/settlement';
import type { UseCaseContext } from '../use-case-context';

export type DispatchMailDeps = Pick<MailDeps,
  'uow' | 'clock' | 'ids' | 'scheduler' | 'settings' | 'mailboxes' | 'secrets' | 'outbound' | 'health' | 'suppressions' |
  'hasher' | 'transport' | 'permit' | 'halted' | 'hops' | 'events' | 'audit'>;

export interface DispatchJob { tenantId: string; outboundMailId: string; attemptNo: number; correlationId: string }
export type DispatchOutcome = 'skipped' | 'settled' | 'lost-race';

const SEND_LANE_ACTOR = { kind: 'system', id: 'mail:send-lane' } as const;

/**
 * Job `mail.dispatch` (spec §7.2 steps 6–9; contracts §6.2(c) "DispatchMail", the fence of §4.4). One physical attempt:
 * prepare → fence → DISPATCHING committed → (fresh permit) → dispatch → settle. Mail never retries on its own (§4.5 L12).
 */
export class DispatchMailUseCase {
  constructor(private readonly d: DispatchMailDeps, private readonly mutex: KeyedMutex) {}

  async execute(job: DispatchJob, outer: AbortSignal): Promise<DispatchOutcome> {
    const first = await this.d.outbound.findById(job.tenantId, job.outboundMailId);
    if (first === null || first.mailboxId === null || first.phase !== 'QUEUED' || first.attemptNo !== job.attemptNo) return 'skipped';
    return this.mutex.run(first.mailboxId, () => this.attempt(job, outer));
  }

  private ctx(job: DispatchJob, actor: UseCaseContext['actor'] = { kind: 'service', id: 'mail' }): UseCaseContext {
    return { tenantId: job.tenantId, actor, correlationId: job.correlationId, causationId: null };
  }

  private async attempt(job: DispatchJob, outer: AbortSignal): Promise<DispatchOutcome> {
    const row = await this.d.outbound.findById(job.tenantId, job.outboundMailId);
    if (row === null || row.mailboxId === null || row.phase !== 'QUEUED' || row.attemptNo !== job.attemptNo) return 'skipped';
    const ac = new AbortController();
    const timer = this.d.scheduler.setTimeout(() => ac.abort(), MAIL_LIMITS.attemptDeadlineMs);
    const onOuter = (): void => ac.abort();
    outer.addEventListener('abort', onOuter);
    let committed = false;
    let session: SmtpSession | null = null;
    try {
      const now = this.d.clock.wallNow();
      if (row.notAfter !== null && row.notAfter.getTime() <= now.getTime()) {
        return this.settle(job, row, 'QUEUED', coreSettlement('FAILED', 'EXPIRED', true, now), 'none');
      }
      const mailbox = await this.d.mailboxes.findById(null, job.tenantId, row.mailboxId);
      if (mailbox === null || mailbox.smtp === null) {
        return this.settle(job, row, 'QUEUED', coreSettlement('FAILED', 'TRANSIENT', true, now, 'INTERNAL'), 'none');
      }
      if (mailbox.pausedAt !== null) return this.settle(job, row, 'QUEUED', coreSettlement('REFUSED', 'ACCOUNT_PAUSED', false, now), 'none');
      const secrets = await this.d.secrets.get(job.tenantId, mailbox.id);
      if (!secrets.ok) return this.settle(job, row, 'QUEUED', coreSettlement('FAILED', 'TRANSIENT', true, now, 'INTERNAL'), 'none');
      const endpoint: SmtpEndpoint = {
        host: mailbox.smtp.host, port: mailbox.smtp.port, secure: mailbox.smtp.secure, user: mailbox.smtp.user,
        password: secrets.value.smtpPassword, tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized,
        extraCaPem: this.d.settings.extraCaPem,
      };

      const prepared = await this.d.transport.prepare(mailbox.id, endpoint, { signal: ac.signal });
      if (!prepared.ok) {
        const s = settlementFor(prepared.result, this.d.clock.wallNow());
        return this.settle(job, row, 'QUEUED', s.settlement, s.effect, mailbox);
      }
      session = prepared.session;
      if (prepared.loggedIn) await this.d.health.recordLogin(job.tenantId, mailbox.id, 'smtp', this.d.clock.wallNow());

      const fence1 = await this.fence(job, row);
      if (fence1 !== null) {
        await this.d.transport.release(session, { keep: true });
        session = null;
        return this.settle(job, row, 'QUEUED', fence1, 'none');
      }
      const permitAt = this.d.clock.monotonicMs();
      this.d.hops.mark({ hop: 'mail.permit-granted', correlationId: job.correlationId, at: this.d.clock.wallNow(), turnId: row.turnId,
        probeRunId: row.probeRunId, probeTurn: row.probeTurn, sourceAt: null });

      const marked = await this.d.uow.run((tx) => this.d.outbound.markDispatching(tx, job.tenantId, row.id, this.d.clock.wallNow()));
      if (marked.kind !== 'ran' || !marked.value) {
        await this.d.transport.release(session, { keep: true });
        session = null;
        return 'lost-race';
      }
      committed = true;

      if (this.d.clock.monotonicMs() - permitAt > SEND_PERMIT_VALID_MS) {
        const fence2 = await this.fence(job, row);
        if (fence2 !== null) {
          await this.d.transport.release(session, { keep: true });
          session = null;
          return this.settle(job, row, 'DISPATCHING', fence2, 'none');
        }
      }

      const result: TransportResult = await this.d.transport.dispatch(session, this.outgoing(row), { signal: ac.signal });
      const keep = result.kind !== 'systemic' && result.kind !== 'outcome-unknown';
      await this.d.transport.release(session, { keep });
      session = null;
      const s = settlementFor(result, this.d.clock.wallNow());
      const outcome = await this.settle(job, row, 'DISPATCHING', s.settlement, s.effect, mailbox);
      if (result.kind === 'sent') {
        this.d.hops.mark({ hop: 'mail.smtp-accepted', correlationId: job.correlationId, at: this.d.clock.wallNow(), turnId: row.turnId,
          probeRunId: row.probeRunId, probeTurn: row.probeTurn, sourceAt: null });
      }
      return outcome;
    } catch {
      if (session !== null) await this.d.transport.release(session, { keep: false }).catch(() => undefined);
      const now = this.d.clock.wallNow();
      return committed
        ? this.settle(job, row, 'DISPATCHING', coreSettlement('UNCONFIRMED', 'OUTCOME_UNKNOWN', null, now), 'none')
        : this.settle(job, row, 'QUEUED', coreSettlement('FAILED', 'TRANSIENT', true, now, 'INTERNAL'), 'none');
    } finally {
      timer.cancel();
      outer.removeEventListener('abort', onOuter);
    }
  }

  /** The fence of contracts §4.4 steps 1–2; null = allow. */
  private async fence(job: DispatchJob, row: OutboundMailRecord): Promise<Settlement | null> {
    const halted = await this.d.halted.read();
    const now = (): Date => this.d.clock.wallNow();
    if (halted === 'halted') return coreSettlement('FAILED', 'SENDS_HALTED', false, now());
    if (halted === 'unreadable') return coreSettlement('FAILED', 'PERMIT_TIMEOUT', true, now());
    const answer: SendPermitAnswer = await this.d.permit.check(row.turnId, { correlationId: job.correlationId, causationId: null });
    if (answer.decision === 'deny') return coreSettlement('FAILED', answer.code, false, now());
    if (answer.decision === 'timeout') return coreSettlement('FAILED', 'PERMIT_TIMEOUT', true, now());
    return null;
  }

  private outgoing(row: OutboundMailRecord): OutgoingMail {
    const headers: Record<string, string> = { ...probeEchoHeaders(probeOf(row)) };
    if (row.autoSubmitted) headers['Auto-Submitted'] = 'auto-replied';
    return {
      envelopeFrom: row.fromAddress ?? '',
      to: row.toAddress ?? '',
      fromName: row.fromName ?? '',
      subject: row.subject ?? '',
      text: row.textBody ?? '',
      messageIdHeader: toHeaderMessageId(row.messageId) ?? `<${row.id}@mail.invalid>`,
      inReplyTo: toHeaderMessageId(row.inReplyTo),
      references: row.references.map((r) => toHeaderMessageId(r)).filter((r): r is string => r !== null),
      extraHeaders: headers,
    };
  }

  /** Settles the row (conditional on the phase it left), emits send-settled and applies the side effect, in one transaction. */
  private async settle(job: DispatchJob, row: OutboundMailRecord, from: 'QUEUED' | 'DISPATCHING', s: Settlement,
    effect: SettlementEffect, mailbox?: MailboxRecord): Promise<DispatchOutcome> {
    const ctx = this.ctx(job);
    const done = await this.d.uow.run(async (tx) => {
      const moved = await this.d.outbound.settle(tx, job.tenantId, row.id, from, s);
      if (!moved) return false;
      const settled: OutboundMailRecord = { ...row, ...s, phase: 'SETTLED', updatedAt: s.settledAt };
      const events: EventEnvelope<EventType>[] = [eventFor(this.d, ctx, 'mail.send-settled', settledEventData(settled))];
      if (effect === 'suppress-recipient' && row.toAddressNorm !== null) {
        const written = await this.d.suppressions.suppress(tx, { id: this.d.ids.next(), tenantId: job.tenantId,
          addressHash: this.d.hasher.addressHashes(row.toAddressNorm).current, reason: 'RECIPIENT_UNKNOWN', source: `smtp:${row.id}`, at: s.settledAt });
        if (written === 'inserted') {
          await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: job.tenantId, at: s.settledAt, actor: ctx.actor,
            action: 'SUPPRESSION_WRITTEN', targetKind: 'outbound_mail', targetId: row.id, correlationId: job.correlationId, detail: { reason: 'RECIPIENT_UNKNOWN' } });
        }
      }
      if (effect === 'halt-send-lane' && mailbox !== undefined && mailbox.pausedAt === null) {
        await this.d.mailboxes.update(tx, job.tenantId, mailbox.id, { pausedAt: s.settledAt, pausedBy: SEND_LANE_ACTOR,
          pauseReason: 'SMTP_AUTH_FAILED', pauseNote: null, verifiedAt: null });
        await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: job.tenantId, at: s.settledAt, actor: SEND_LANE_ACTOR,
          action: 'SEND_LANE_HALTED', targetKind: 'mailbox', targetId: mailbox.id, correlationId: job.correlationId, detail: { code: s.smtpCode } });
        events.push(eventFor(this.d, { ...ctx, actor: SEND_LANE_ACTOR }, 'mail.mailbox-state-changed', {
          account: accountOf(mailbox.id), status: 'PAUSED', change: 'SEND_HALTED', lane: 'send', reason: 'SMTP_AUTH_FAILED',
          at: s.settledAt.toISOString() }));
      }
      await this.d.events.emit(tx, events);
      return true;
    });
    if (row.mailboxId !== null && done.kind === 'ran' && done.value) {
      if (effect === 'send-lane-ok') {
        await this.d.health.recordLane(job.tenantId, row.mailboxId, 'send', { ok: true, at: s.settledAt, error: null, reason: null });
        await this.d.health.recordSmtpAuth(job.tenantId, row.mailboxId, 'up', s.settledAt);
      }
      if (effect === 'halt-send-lane') {
        await this.d.health.recordLane(job.tenantId, row.mailboxId, 'send', { ok: false, at: s.settledAt, error: s.detail, reason: 'AUTH_FAILED' });
        await this.d.health.recordSmtpAuth(job.tenantId, row.mailboxId, 'down', s.settledAt);
        await this.d.transport.close(row.mailboxId);
      }
    }
    return done.kind === 'ran' && done.value ? 'settled' : 'lost-race';
  }
}
```

`v2/services/mail/src/application/use-cases/recover-dispatching.use-case.ts`:

```ts
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import type { OutboundMailRecord } from '../ports/outbound-ledger.port';
import { eventFor } from '../support/events';
import { settledEventData } from '../support/ledger-wire';
import { coreSettlement } from '../support/settlement';

export type RecoverDispatchingDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'outbound' | 'events' | 'jobs'>;

/**
 * Startup (spec §7.2 step 7; contracts §6.2(c) "RecoverDispatching"): every DISPATCHING row → UNCONFIRMED{PROCESS_RESTARTED}
 * + send-settled, one transaction per row; never sent again. And the `mail.queue-guard` ticker (D147): QUEUED rows older
 * than 60 s get their dispatch job enqueued again (idempotent: markDispatching is conditional).
 */
export class RecoverDispatchingUseCase {
  constructor(private readonly d: RecoverDispatchingDeps) {}

  async atStartup(tenantId: string): Promise<number> {
    let n = 0;
    for (const row of await this.d.outbound.listDispatching(tenantId)) {
      const now = this.d.clock.wallNow();
      const s = coreSettlement('UNCONFIRMED', 'PROCESS_RESTARTED', null, now);
      const r = await this.d.uow.run(async (tx) => {
        if (!(await this.d.outbound.settle(tx, tenantId, row.id, 'DISPATCHING', s))) return false;
        const settled: OutboundMailRecord = { ...row, ...s, phase: 'SETTLED', updatedAt: now };
        const ev: EventEnvelope<EventType> = eventFor(this.d, {
          tenantId, actor: { kind: 'system', id: 'mail:recovery' }, correlationId: row.correlationId ?? this.d.ids.next(), causationId: null,
        }, 'mail.send-settled', settledEventData(settled));
        await this.d.events.emit(tx, [ev]);
        return true;
      });
      if (r.kind === 'ran' && r.value) n++;
    }
    return n;
  }

  async queueGuard(tenantId: string): Promise<number> {
    const before = new Date(this.d.clock.wallNow().getTime() - 60_000);
    let n = 0;
    for (const row of await this.d.outbound.listQueuedBefore(tenantId, before)) {
      const enq = await this.d.jobs.enqueue(null, {
        tenantId, kind: 'mail.dispatch', runAt: this.d.clock.wallNow(),
        payload: { outboundMailId: row.id, attemptNo: row.attemptNo }, dedupKey: `dispatch:${row.id}:${row.attemptNo}`,
        maxAttempts: 1, ...(row.correlationId ? { correlationId: row.correlationId } : {}),
      });
      if (!enq.deduplicated) n++;
    }
    return n;
  }
}

export const QUEUE_GUARD_INTERVAL_MS = 60_000;
export const ATTEMPT_DEADLINE_MS = MAIL_LIMITS.attemptDeadlineMs;
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 2 suites, 26 tests — among them "does not count its own delays …" (the rate gate never starves a held-back reply), the Review Focus 1 case "settles UNCONFIRMED when the envelope was accepted but no answer came, and never transmits that turn again" and the Review Focus 2 cases "transmits nothing when …" (4), "transmits nothing when cancel-send lands while the permit is being asked" and "asks again when the permit is older than 5 s …".

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application/use-cases services/mail/test/support/mail-world.ts
git commit -m "feat(v2-mail): the outbound line behind the send-permit fence"
```

---

### Task 8: The inbound item — ExamineMessage, PromoteUnconfirmed, RecordDeliveryReport

Spec §7.2 "Öğe başına ExamineMessage" (steps 1–13), "Kimlik kuralı" (D140), "Sonda işareti" (§4.6), bounce handling, quarantine at the 4th deterministic failure (D145), erasure tombstones (§10.4); contracts §6.2(c) "ExamineMessage". Lifted as an algorithm from v1 `email-imap-poll.service.ts:661-905` behind ports. The probe marker's DKIM/DMARC condition is read from the probe mail's own `Authentication-Results` line, never gated on `mailboxes.authResultsPresent` (spec §7.2 "Prob işareti"; see the disagreement recorded in the plan header): the probe mail refreshes the flag, and the refreshed flag is what step 11's identity rule reads.

**Files:**
- Create: `v2/services/mail/src/application/use-cases/{examine-message,promote-unconfirmed,record-delivery-report}.use-case.ts`
- Modify: `v2/services/mail/test/support/mail-world.ts`
- Test: `v2/services/mail/src/application/use-cases/examine-message.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 3–4 (`RawMail` helpers, `classifyMail`, `assessAuth`, `stripQuotedReply`, `parseDeliveryReport`, `suppressibleRecipients`, `corroborateReport`, `dedupKeyOf`, `automationCodeFor`, `withinWindow`, `planSync`); Task 6; Task 7 (`mailWorld`, `runDispatchJobs`); `PROBE_HEADER`, `ChannelInboundEnvelope` (`@jeeta/contracts`).
- Produces: `class ExamineMessageUseCase { execute(x: ExamineInput): Promise<ExamineResult> }`, `interface ExamineInput { mailbox; probeAddress; folder; uidValidity; uid; plan: SyncPlan; lastDrainAt; source: MailInboundSource; discoveredAt: Date; session: ImapSession }`, `type ExamineResult = { kind: 'terminal'; state: 'FORWARDED' | 'SKIPPED' | 'QUARANTINED' | 'PASSED'; itemId; marker?; correlationId? } | { kind: 'item-failed'; itemId; errorCount } | { kind: 'infra-failed'; error }`, `normalizedFrom(raw)`; `class PromoteUnconfirmedUseCase { inTx(tx, ctx, mailboxId, citedIds, byInboundItemId): Promise<EventEnvelope[]> }`; `class RecordDeliveryReportUseCase { inTx(tx, ctx, mailboxId, raw, reportItemId): Promise<EventEnvelope[]> }`.

- [ ] **Step 1: Write the failing test**

In `v2/services/mail/test/support/mail-world.ts` make three edits. After the line `import { DispatchMailUseCase } from '../../src/application/use-cases/dispatch-mail.use-case';` insert:

```ts
import { ExamineMessageUseCase } from '../../src/application/use-cases/examine-message.use-case';
```

Replace

```ts
  if (opts.probe !== false) w.mailboxes.rows.set(PROBE_ID, probeMailboxRecord());
  return {
```

with

```ts
  if (opts.probe !== false) w.mailboxes.rows.set(PROBE_ID, probeMailboxRecord());
  const examine = new ExamineMessageUseCase(w);
  return {
```

and replace

```ts
    recover: new RecoverDispatchingUseCase(w),
  };
```

with

```ts
    recover: new RecoverDispatchingUseCase(w),
    examine,
  };
```

`v2/services/mail/src/application/use-cases/examine-message.use-case.spec.ts`:

```ts
import { err } from '@jeeta/kernel';
import { planSync } from '../../domain/inbound/sync-plan';
import { ctx, mailWorld, runDispatchJobs, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, CONTACT_ADDRESS, dsnMessage, mailboxRecord, PROBE_ADDRESS, rawMessage, RUN_ID, sendCommand, TENANT } from '../../../test/support/fixtures';
import { ExamineMessageUseCase, type ExamineInput } from './examine-message.use-case';

const RECEIVED = new Date('2026-10-01T23:59:00.000Z');

function examineInput(w: MailWorld, uid: number, over: Partial<ExamineInput> = {}): ExamineInput {
  const mailbox = w.mailboxes.rows.get(BUSINESS_ID) ?? mailboxRecord();
  return { mailbox, probeAddress: PROBE_ADDRESS, folder: 'INBOX', uidValidity: w.reader.inbox().uidValidity, uid,
    plan: planSync({ uidValidity: 7, lastUid: 0, lastDrainAt: new Date('2026-10-01T23:00:00.000Z'), firstConnectAt: new Date('2026-09-01T00:00:00.000Z') }, 7, w.clock.wallNow()),
    lastDrainAt: new Date('2026-10-01T23:00:00.000Z'), source: 'imap-idle', discoveredAt: w.clock.wallNow(), session: w.reader.bareSession(), ...over };
}
const forwarded = (w: MailWorld) => w.events.ofType('mail.inbound-received');

/** Sends one mail through the world so the ledger holds a SENT (or, with `unknown`, an UNCONFIRMED) row to CONTACT_ADDRESS. */
async function sentMail(w: MailWorld, unknown = false): Promise<string> {
  const target = rawMessage();
  const uid = w.reader.inbox().add(target, RECEIVED);
  await w.examine.execute(examineInput(w, uid));
  if (unknown) w.transport.dispatchNext({ kind: 'outcome-unknown', phase: 'data-end', error: 'ETIMEDOUT' });
  await w.send.execute(sendCommand(), ctx());
  await runDispatchJobs(w);
  const row = [...w.outbound.rows.values()][0];
  if (!row?.messageId) throw new Error('no outbound row');
  return row.messageId;
}

describe('ExamineMessageUseCase (spec §7.2 "Öğe başına ExamineMessage")', () => {
  it('forwards a human mail once: FORWARDED row, mail.inbound-received with the quote-stripped text, two hop marks', async () => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(rawMessage({ body: 'Twenty units, please.\r\n\r\nOn Mon, someone wrote:\r\n> old text\r\n' }), RECEIVED);
    const r = await w.examine.execute(examineInput(w, uid));
    expect(r).toMatchObject({ kind: 'terminal', state: 'FORWARDED' });
    const env = forwarded(w)[0]?.data;
    expect(env).toMatchObject({ counterparty: { kind: 'EMAIL', value: CONTACT_ADDRESS }, externalMessageId: 'inbound-1@example.net',
      text: 'Twenty units, please.', automation: { state: 'allowed' }, authVerdict: 'pass', email: { messageId: 'inbound-1@example.net' } });
    expect(w.hops.marks.map((m) => m.hop)).toEqual(['mail.inbound-announced', 'mail.inbound-received']);
    expect([...w.inbound.rows.values()][0]).toMatchObject({ state: 'FORWARDED', uid, kind: 'HUMAN', firstContact: true });
  });

  it('records the same Message-ID under a second uid as a duplicate and forwards nothing new', async () => {
    const w = mailWorld();
    const a = w.reader.inbox().add(rawMessage(), RECEIVED);
    const b = w.reader.inbox().add(rawMessage(), RECEIVED);
    await w.examine.execute(examineInput(w, a));
    const second = await w.examine.execute(examineInput(w, b));
    expect(second).toMatchObject({ kind: 'terminal', state: 'SKIPPED' });
    expect(forwarded(w)).toHaveLength(1);
    expect([...w.inbound.rows.values()].find((r) => r.uid === b)).toMatchObject({ reason: 'duplicate', duplicateOfItemId: expect.any(String) as unknown });
  });

  it('passes an already examined uid by its replay key without fetching it again', async () => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(rawMessage(), RECEIVED);
    await w.examine.execute(examineInput(w, uid));
    const session = w.reader.bareSession();
    expect(await w.examine.execute(examineInput(w, uid, { session }))).toMatchObject({ kind: 'terminal', state: 'PASSED' });
    expect(session.calls).toEqual([]);
  });

  it('dedups a mail without Message-ID by its synthetic key (same From, subject, date and body start)', async () => {
    const w = mailWorld();
    const a = w.reader.inbox().add(rawMessage({ messageId: null }), RECEIVED);
    const b = w.reader.inbox().add(rawMessage({ messageId: null }), RECEIVED);
    await w.examine.execute(examineInput(w, a));
    await w.examine.execute(examineInput(w, b));
    expect(forwarded(w)).toHaveLength(1);
    expect((forwarded(w)[0]?.data as { externalMessageId: string } | undefined)?.externalMessageId).toMatch(/^syn:[0-9a-f]{64}$/);
  });

  it('suppresses the recipient of a bounce that cites our Message-ID for that recipient, and links it to the turn', async () => {
    const w = mailWorld();
    const ours = await sentMail(w);
    const uid = w.reader.inbox().add(dsnMessage({ originalMessageId: ours, recipient: CONTACT_ADDRESS }), RECEIVED);
    expect(await w.examine.execute(examineInput(w, uid))).toMatchObject({ kind: 'terminal', state: 'SKIPPED' });
    expect(w.suppressions.rows).toEqual([expect.objectContaining({ addressHash: `EMAIL:k2:${CONTACT_ADDRESS}`, reason: 'HARD_BOUNCE' })]);
    expect(w.events.ofType('mail.bounce-recorded')).toHaveLength(1);
    expect(forwarded(w)).toHaveLength(1);
  });

  it('suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID', async () => {
    const w = mailWorld();
    const ours = await sentMail(w);
    const forgedA = w.reader.inbox().add(dsnMessage({ originalMessageId: ours, recipient: 'stranger@example.org', messageId: 'dsn-2@mx.example.com' }), RECEIVED);
    const forgedB = w.reader.inbox().add(dsnMessage({ originalMessageId: 'unknown@example.org', recipient: 'other@example.org', messageId: 'dsn-3@mx.example.com' }), RECEIVED);
    await w.examine.execute(examineInput(w, forgedA));
    await w.examine.execute(examineInput(w, forgedB));
    expect(w.suppressions.rows).toEqual([]);
    expect(w.events.ofType('mail.bounce-recorded')).toEqual([]);
  });

  it('promotes an UNCONFIRMED send to SENT when the customer replies citing its Message-ID', async () => {
    const w = mailWorld();
    const ours = await sentMail(w, true);
    const uid = w.reader.inbox().add(rawMessage({ messageId: 'reply-2@example.net', inReplyTo: ours, references: `<${ours}>` }), RECEIVED);
    await w.examine.execute(examineInput(w, uid));
    expect([...w.outbound.rows.values()][0]).toMatchObject({ status: 'SENT', promotedAt: expect.any(Date) as unknown });
    expect(w.events.ofType('mail.send-settled').at(-1)?.data).toMatchObject({ promotedFrom: 'UNCONFIRMED', outcome: { status: 'SENT' } });
  });

  it.each([
    ['an internal address', rawMessage({ from: 'Ops <ops@example.com>' }), 'own-address'],
    ['an auto-reply', rawMessage({ headers: { 'Auto-Submitted': 'auto-replied' } }), 'auto-reply'],
  ])('skips %s without forwarding', async (_l, source, reason) => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(source, RECEIVED);
    await w.examine.execute(examineInput(w, uid));
    expect(forwarded(w)).toEqual([]);
    expect([...w.inbound.rows.values()][0]).toMatchObject({ state: 'SKIPPED', reason });
  });

  it('skips a first-contact sender under REPLIES_AND_KNOWN unless the mail cites one of ours', async () => {
    const w = mailWorld();
    w.mailboxes.rows.set(BUSINESS_ID, mailboxRecord({ inboundPolicy: 'REPLIES_AND_KNOWN' }));
    const uid = w.reader.inbox().add(rawMessage(), RECEIVED);
    await w.examine.execute(examineInput(w, uid));
    expect([...w.inbound.rows.values()][0]).toMatchObject({ state: 'SKIPPED', reason: 'policy-unknown-sender' });
  });

  it('forwards a probe mail with a valid marker once, and records a replay of the same marker as REPLAYED', async () => {
    const w = mailWorld();
    const probe = (id: string) => rawMessage({ from: `Probe <${PROBE_ADDRESS}>`, messageId: id, headers: { 'X-Jeeta-Probe': `VALID:${RUN_ID}:3` } });
    const a = w.reader.inbox().add(probe('p-1@example.org'), RECEIVED);
    const b = w.reader.inbox().add(probe('p-2@example.org'), RECEIVED);
    expect(await w.examine.execute(examineInput(w, a))).toMatchObject({ state: 'FORWARDED', marker: { runId: RUN_ID, turn: 3 } });
    expect(await w.examine.execute(examineInput(w, b))).toMatchObject({ state: 'SKIPPED' });
    expect(w.events.ofType('mail.probe-marker-missing').at(-1)?.data).toMatchObject({ reason: 'REPLAYED', runId: RUN_ID, turn: 3 });
    expect(forwarded(w)).toHaveLength(1);
  });

  it('refuses a mail from the probe address without a marker (probe-marker-missing ABSENT)', async () => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(rawMessage({ from: `Probe <${PROBE_ADDRESS}>` }), RECEIVED);
    await w.examine.execute(examineInput(w, uid));
    expect(forwarded(w)).toEqual([]);
    expect([...w.inbound.rows.values()][0]).toMatchObject({ reason: 'probe-marker-missing', reasonDetail: 'ABSENT' });
  });

  it('passes an erased contact\'s mail without writing a row (erasure tombstone)', async () => {
    const w = mailWorld();
    await w.tombstones.write({} as never, [{ tenantId: TENANT, mailboxId: BUSINESS_ID, dedupKeyHash: 'DEDUP:k2:inbound-1@example.net' }]);
    const uid = w.reader.inbox().add(rawMessage(), RECEIVED);
    expect(await w.examine.execute(examineInput(w, uid))).toEqual({ kind: 'terminal', state: 'PASSED', itemId: null });
    expect(w.inbound.rows.size).toBe(0);
  });

  it('counts a deterministic parse failure and quarantines the item at the 4th (the drain is not blocked forever)', async () => {
    const w = mailWorld();
    const failing = new ExamineMessageUseCase({ ...w, parser: { parse: () => Promise.resolve(err({ deterministic: true as const, reason: 'MIME_BROKEN' })) } });
    const uid = w.reader.inbox().add(rawMessage(), RECEIVED);
    const results = [];
    for (let i = 0; i < 4; i++) results.push(await failing.execute(examineInput(w, uid)));
    expect(results.map((r) => r.kind)).toEqual(['item-failed', 'item-failed', 'item-failed', 'terminal']);
    expect(w.events.ofType('mail.inbound-quarantined')).toHaveLength(1);
  });

  it('treats a mail the envelope cannot carry (a Message-ID over the 998 characters of externalMessageId) as a deterministic item error, never as an outage', async () => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(rawMessage({ messageId: `${'x'.repeat(1000)}@example.net` }), RECEIVED);
    const results = [];
    for (let i = 0; i < 4; i++) results.push(await w.examine.execute(examineInput(w, uid)));
    expect(results.map((r) => r.kind)).toEqual(['item-failed', 'item-failed', 'item-failed', 'terminal']);
    expect(forwarded(w)).toEqual([]);
    expect(w.events.ofType('mail.inbound-quarantined').at(-1)?.data).toMatchObject({ lastErrorCode: 'ENVELOPE_INVALID', errorCount: 4 });
  });

  it('accepts a probe mail by its own Authentication-Results pass on a mailbox whose authResultsPresent is still false, then refreshes the flag (AUTH_RESULTS_CHANGED)', async () => {
    const w = mailWorld();
    w.mailboxes.rows.set(BUSINESS_ID, mailboxRecord({ authResultsPresent: false }));
    const uid = w.reader.inbox().add(rawMessage({ from: `Probe <${PROBE_ADDRESS}>`, messageId: 'p-9@example.org', headers: { 'X-Jeeta-Probe': `VALID:${RUN_ID}:1` } }), RECEIVED);
    expect(await w.examine.execute(examineInput(w, uid))).toMatchObject({ state: 'FORWARDED', marker: { runId: RUN_ID, turn: 1 } });
    expect(forwarded(w)[0]?.data).toMatchObject({ probe: { runId: RUN_ID, turn: 1 }, authVerdict: 'pass', automation: { state: 'allowed' } });
    expect(w.events.ofType('mail.probe-marker-missing')).toEqual([]);
    expect(w.mailboxes.rows.get(BUSINESS_ID)?.authResultsPresent).toBe(true);
    expect(w.events.ofType('mail.mailbox-state-changed').at(-1)?.data).toMatchObject({ change: 'AUTH_RESULTS_CHANGED', lane: 'receive', status: 'ACTIVE' });
  });

  it('refuses a probe mail whose own Authentication-Results does not pass (AUTH_NOT_PASS), although the mailbox flag is true', async () => {
    const w = mailWorld();
    const source = rawMessage({ from: `Probe <${PROBE_ADDRESS}>`, messageId: 'p-10@example.org', headers: { 'X-Jeeta-Probe': `VALID:${RUN_ID}:2` } })
      .replace('dkim=pass header.d=example.net; spf=pass; dmarc=pass', 'dkim=fail header.d=example.net; spf=fail; dmarc=fail');
    const uid = w.reader.inbox().add(source, RECEIVED);
    expect(await w.examine.execute(examineInput(w, uid))).toMatchObject({ kind: 'terminal', state: 'SKIPPED' });
    expect(forwarded(w)).toEqual([]);
    expect([...w.inbound.rows.values()][0]).toMatchObject({ reason: 'probe-marker-missing', reasonDetail: 'AUTH_NOT_PASS' });
    expect(w.events.ofType('mail.probe-marker-missing').at(-1)?.data).toMatchObject({ reason: 'AUTH_NOT_PASS', runId: RUN_ID, turn: 2 });
  });

  it('reports an infrastructure failure (the session dropped mid-fetch) without writing a row', async () => {
    const w = mailWorld();
    const uid = w.reader.inbox().add(rawMessage(), RECEIVED);
    const session = w.reader.bareSession();
    session.failNext.set('fetchSource', { kind: 'closed', reached: 'idling', message: 'connection closed', code: null });
    expect(await w.examine.execute(examineInput(w, uid, { session }))).toEqual({ kind: 'infra-failed', error: 'closed' });
    expect(w.inbound.rows.size).toBe(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases/examine-message`   Expected: FAIL with `Cannot find module '../../src/application/use-cases/examine-message.use-case' from 'test/support/mail-world.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-cases/promote-unconfirmed.use-case.ts`:

```ts
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import type { OutboundMailRecord } from '../ports/outbound-ledger.port';
import { eventFor } from '../support/events';
import { settledEventData } from '../support/ledger-wire';
import type { UseCaseContext } from '../use-case-context';

/** Spec §7.2 step 8 "satır kendiliğinden SENT olur" (contracts §6.2(c) "PromoteUnconfirmed"): an UNCONFIRMED row of
 *  this mailbox whose Message-ID a later inbound mail cites becomes SENT, with one more send-settled
 *  (promotedFrom: 'UNCONFIRMED'), in the caller's transaction. */
export class PromoteUnconfirmedUseCase {
  constructor(private readonly d: Pick<MailDeps, 'clock' | 'ids' | 'outbound'>) {}

  async inTx(tx: TxHandle, ctx: UseCaseContext, mailboxId: string, citedIds: readonly string[], byInboundItemId: string):
    Promise<EventEnvelope<EventType>[]> {
    if (citedIds.length === 0) return [];
    const rows = await this.d.outbound.findUnconfirmedByMessageIds(tx, ctx.tenantId, mailboxId, citedIds);
    const out: EventEnvelope<EventType>[] = [];
    for (const row of rows) {
      const now = this.d.clock.wallNow();
      if (!(await this.d.outbound.promote(tx, ctx.tenantId, row.id, byInboundItemId, now))) continue;
      const promoted: OutboundMailRecord = { ...row, status: 'SENT', code: null, sentAt: row.sentAt ?? now, promotedAt: now,
        promotedByInboundItemId: byInboundItemId, updatedAt: now };
      out.push(eventFor(this.d, ctx, 'mail.send-settled', settledEventData(promoted, true)));
    }
    return out;
  }
}
```

`v2/services/mail/src/application/use-cases/record-delivery-report.use-case.ts`:

```ts
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { parseDeliveryReport, suppressibleRecipients } from '../../domain/inbound/delivery-report';
import { corroborateReport } from '../../domain/inbound/dsn-provenance';
import type { RawMail } from '../../domain/inbound/inbound-mail.types';
import type { MailDeps } from '../mail-deps';
import { eventFor } from '../support/events';
import type { UseCaseContext } from '../use-case-context';
import { PromoteUnconfirmedUseCase } from './promote-unconfirmed.use-case';

export type RecordDeliveryReportDeps = Pick<MailDeps, 'clock' | 'ids' | 'outbound' | 'sentProof' | 'suppressions' | 'hasher' | 'audit'>;

/**
 * Spec §7.2 bounces (contracts §6.2(c) "RecordDeliveryReport"; v1 invariant M-22): parse (lifted delivery-report.ts),
 * corroborate against our own ledger (lifted dsn-provenance.ts: SENT within 30 days, ≤ 10 per report), suppress only
 * HARD_BOUNCE and COMPLAINT; a report tied to a ledger row by our deterministic Message-ID stamps it and emits
 * mail.bounce-recorded with its turnId (an UNCONFIRMED row is promoted first: the bounce proves transmission).
 */
export class RecordDeliveryReportUseCase {
  private readonly promote: PromoteUnconfirmedUseCase;

  constructor(private readonly d: RecordDeliveryReportDeps) {
    this.promote = new PromoteUnconfirmedUseCase(d);
  }

  async inTx(tx: TxHandle, ctx: UseCaseContext, mailboxId: string, raw: RawMail, reportItemId: string): Promise<EventEnvelope<EventType>[]> {
    const now = this.d.clock.wallNow();
    const report = parseDeliveryReport({ headerLines: raw.headerLines, contentType: raw.contentType, reportParts: raw.reportParts,
      text: raw.text, returnedTo: raw.returnedTo });
    const targets = suppressibleRecipients(report);
    const corroborated = await corroborateReport(this.d.sentProof, ctx.tenantId, report, targets, now);
    const events: EventEnvelope<EventType>[] = [];
    const tied = report.originalMessageId === null ? null : await this.d.outbound.findByMessageId(ctx.tenantId, report.originalMessageId);
    for (const t of corroborated.corroborated) {
      const reason = t.reason === 'COMPLAINT' ? 'COMPLAINT' : 'HARD_BOUNCE';
      const written = await this.d.suppressions.suppress(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId,
        addressHash: this.d.hasher.addressHashes(t.address).current, reason,
        source: `${reason === 'COMPLAINT' ? 'arf' : 'dsn'}:${reportItemId}`, at: now });
      if (written === 'inserted') {
        await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor,
          action: 'SUPPRESSION_WRITTEN', targetKind: 'inbound_item', targetId: reportItemId, correlationId: ctx.correlationId, detail: { reason } });
      }
      if (tied !== null && tied.toAddressNorm === t.address && tied.mailboxId === mailboxId && tied.conversationId !== null) {
        if (tied.status === 'UNCONFIRMED') events.push(...(await this.promote.inTx(tx, ctx, mailboxId, [tied.messageId ?? ''], reportItemId)));
        const kind = reason === 'COMPLAINT' ? 'COMPLAINT' : 'HARD';
        await this.d.outbound.markBounce(tx, ctx.tenantId, tied.id, kind, now);
        events.push(eventFor(this.d, ctx, 'mail.bounce-recorded', {
          mailboxId, reportItemId, outboundMailId: tied.id, conversationId: tied.conversationId, turnId: tied.turnId, kind,
          dsnStatus: t.status, suppressed: written === 'inserted' || written === 'exists',
        }));
      }
    }
    return events;
  }
}
```

`v2/services/mail/src/application/use-cases/examine-message.use-case.ts`:

```ts
import { normalizeAddress } from '@jeeta/kernel';
import {
  ChannelInboundEnvelopeSchema, PROBE_HEADER, type ChannelInboundEnvelope, type ChannelSuppressionCode, type EventEnvelope, type EventType,
  type InboundSkipReason, type MailInboundSource, type MediaMarker, type ProbeMarker,
} from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { dedupKeyOf } from '../../domain/inbound/dedup-key';
import { stripQuotedReply } from '../../domain/inbound/email-reply-text';
import { automationCodeFor } from '../../domain/inbound/identity';
import {
  headerLineValue, isTooOldToIngest, primaryAddress, primaryName, synthesizeAttachmentBody, type RawMail,
} from '../../domain/inbound/inbound-mail.types';
import { assessAuth } from '../../domain/inbound/mail-auth';
import { classifyMail } from '../../domain/inbound/mail-classify';
import { withinWindow, type SyncPlan } from '../../domain/inbound/sync-plan';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import type { InboundItemRecord } from '../ports/inbound-ledger.port';
import type { ImapSession } from '../ports/mailbox-reader.port';
import type { MailboxRecord } from '../ports/mailbox-repository.port';
import { eventFor } from '../support/events';
import { accountOf } from '../support/ledger-wire';
import type { UseCaseContext } from '../use-case-context';
import { PromoteUnconfirmedUseCase } from './promote-unconfirmed.use-case';
import { RecordDeliveryReportUseCase } from './record-delivery-report.use-case';

export type ExamineMessageDeps = Pick<MailDeps,
  'uow' | 'clock' | 'ids' | 'settings' | 'inbound' | 'outbound' | 'sentProof' | 'suppressions' | 'hasher' | 'tombstones' |
  'probeRunsSeen' | 'probeVerifier' | 'parser' | 'events' | 'health' | 'hops' | 'audit' | 'mailboxes'>;

export interface ExamineInput {
  mailbox: MailboxRecord;
  /** The ACTIVE PROBE mailbox address bound to this mailbox, normalised (null when none). */
  probeAddress: string | null;
  folder: string;
  uidValidity: number;
  uid: number;
  plan: SyncPlan;
  /** cursor.lastDrainAt before this drain (the UIDVALIDITY_RESET rule). */
  lastDrainAt: Date | null;
  source: MailInboundSource;
  /** Wall time of the IDLE EXISTS / the sweep that found the uid: `at` of mail.inbound-announced (D223). */
  discoveredAt: Date;
  session: ImapSession;
}

export type ExamineResult =
  | { kind: 'terminal'; state: 'FORWARDED' | 'SKIPPED' | 'QUARANTINED' | 'PASSED'; itemId: string | null;
      /** FORWARDED only: the probe marker and the chain's correlationId (the hop marks are sent after the commit). */
      marker?: ProbeMarker | null; correlationId?: string }
  | { kind: 'item-failed'; itemId: string; errorCount: number }
  | { kind: 'infra-failed'; error: string };

const TERMINAL = new Set(['FORWARDED', 'INGESTED', 'FORWARD_FAILED', 'SKIPPED', 'QUARANTINED']);

function mediaOf(raw: RawMail): MediaMarker[] {
  return raw.attachments.slice(0, 20).map((a) => {
    const t = (a.contentType ?? '').toLowerCase();
    const kind = t.startsWith('image/') ? 'image' : t.startsWith('video/') ? 'video' : t.startsWith('audio/') ? 'audio'
      : t.startsWith('application/') ? 'document' : 'other';
    return { kind, caption: null };
  });
}

/**
 * ExamineMessage (spec §7.2 "Öğe başına ExamineMessage"; contracts §6.2(c) steps 1–13), lifted as an algorithm from v1
 * `email-imap-poll.service.ts:661-905` behind ports. Every item ends in exactly one ledger state; the cursor may pass it
 * only when the result is `terminal`.
 */
export class ExamineMessageUseCase {
  private readonly promote: PromoteUnconfirmedUseCase;
  private readonly reports: RecordDeliveryReportUseCase;

  constructor(private readonly d: ExamineMessageDeps) {
    this.promote = new PromoteUnconfirmedUseCase(d);
    this.reports = new RecordDeliveryReportUseCase(d);
  }

  async execute(x: ExamineInput): Promise<ExamineResult> {
    const tenantId = x.mailbox.tenantId;
    const known = await this.d.inbound.findByReplayKey(tenantId, x.mailbox.id, x.folder, x.uidValidity, x.uid);
    if (known !== null && TERMINAL.has(known.state)) return { kind: 'terminal', state: 'PASSED', itemId: known.id };

    // 1. head (BODY.PEEK[HEADER], RFC822.SIZE, INTERNALDATE)
    const head = await x.session.fetchHead(x.uid);
    if (!head.ok) return { kind: 'infra-failed', error: head.error.kind };
    if (head.value === null) return { kind: 'terminal', state: 'PASSED', itemId: null };
    const internalDate = head.value.internalDate;
    if (!withinWindow(x.plan, internalDate)) return { kind: 'terminal', state: 'PASSED', itemId: null };

    // 3. size: bounded body fetch
    const src = await x.session.fetchSource(x.uid, MAIL_LIMITS.maxSourceBytes);
    if (!src.ok) return { kind: 'infra-failed', error: src.error.kind };
    if (src.value === null) return { kind: 'terminal', state: 'PASSED', itemId: null };
    const parsed = await this.d.parser.parse(src.value.source, { uid: x.uid, internalDate, sizeBytes: head.value.sizeBytes, truncated: src.value.truncated });
    const raw = parsed.ok ? parsed.value : null;
    const fromNorm = raw ? primaryAddress(raw.from) : '';

    // 4. dedup key (D35)
    const dedupKey = await dedupKeyOf(raw?.messageId ?? null, { mailboxId: x.mailbox.id, folder: x.folder, internalDate,
      fromNorm, subject: raw?.subject ?? null, source: src.value.source });
    // 5. erasure tombstone: no row, the cursor passes (spec §10.4)
    if (await this.d.tombstones.has(tenantId, x.mailbox.id, this.d.hasher.dedupKeyHashes(dedupKey).all)) {
      return { kind: 'terminal', state: 'PASSED', itemId: null };
    }

    const ctxBase: UseCaseContext = { tenantId, actor: { kind: 'system', id: 'mail:inbound' }, correlationId: this.d.ids.next(), causationId: null };
    const outcome = await this.d.uow.run(async (tx) => {
      // 6. open the ledger row
      const opened = await this.d.inbound.open(tx, {
        id: this.d.ids.next(), tenantId, mailboxId: x.mailbox.id, folder: x.folder, uidValidity: x.uidValidity, uid: x.uid,
        dedupKey, messageId: raw?.messageId ?? null, syncMode: x.plan.mode, source: x.source, receivedAt: internalDate,
        correlationId: ctxBase.correlationId, fromAddress: fromNorm || null, fromAddressNorm: fromNorm || null,
        fromName: raw ? primaryName(raw.from) || null : null, subject: raw?.subject?.replace(/[\r\n\0]+/g, ' ') ?? null,
      });
      if (opened.outcome === 'duplicate') { const dup: ExamineResult = { kind: 'terminal', state: 'SKIPPED', itemId: opened.row.id }; return dup; }
      const row = opened.row;
      if (TERMINAL.has(row.state)) { const passed: ExamineResult = { kind: 'terminal', state: 'PASSED', itemId: row.id }; return passed; }
      const ctx: UseCaseContext = { ...ctxBase, correlationId: row.correlationId };

      // deterministic item error (MIME parse): count, quarantine at the 4th (D145)
      if (raw === null) return this.itemError(tx, ctx, x, row, parsed.ok ? 'PARSE' : parsed.error.reason);

      const now = this.d.clock.wallNow();
      // 2. age (CONTINUE only)
      if (x.plan.mode === 'CONTINUE' && isTooOldToIngest(internalDate, { resuming: true, now: now.getTime() })) {
        return this.skip(tx, ctx, row, 'too-old', null, raw);
      }
      // 7. probe marker, before classification
      const probe = await this.probeCheck(tx, ctx, x, row, raw, now);
      if (probe.kind === 'refused') { const refused: ExamineResult = { kind: 'terminal', state: 'SKIPPED', itemId: row.id }; return refused; }
      const marker = probe.kind === 'accepted' ? probe.marker : null;
      const chainCtx: UseCaseContext = marker ? { ...ctx, correlationId: marker.runId } : ctx;

      // 8. classify (lifted mail-classify.ts); PromoteUnconfirmed for every kind except BOUNCE_DSN
      const own = [x.mailbox.address, x.mailbox.smtp?.user ?? '', x.mailbox.imap?.user ?? ''].map((a) => a.toLowerCase()).filter(Boolean);
      const cls = classifyMail(raw, { ownAddresses: own });
      const events: EventEnvelope<EventType>[] = [];
      if (cls.kind !== 'BOUNCE_DSN') {
        const cited = [raw.inReplyTo, ...raw.references].filter((v): v is string => v !== null);
        events.push(...(await this.promote.inTx(tx, chainCtx, x.mailbox.id, cited, row.id)));
      }
      // 9. delivery-report lane
      if (cls.kind === 'BOUNCE_DSN') {
        events.push(...(await this.reports.inTx(tx, chainCtx, x.mailbox.id, raw, row.id)));
        return this.skip(tx, chainCtx, row, 'dsn', 'BOUNCE_DSN', raw, events);
      }
      if (cls.kind !== 'HUMAN') return this.skip(tx, chainCtx, row, cls.reason ?? 'daemon', cls.kind, raw, events);

      // 10. quote strip
      const text = stripQuotedReply(raw.text ?? raw.strippedText ?? synthesizeAttachmentBody(raw.attachments) ?? '').slice(0, MAIL_LIMITS.maxForwardTextChars);
      // 11. identity
      const internal = new Set([...own, ...this.d.settings.internalAddresses.map((a) => a.toLowerCase())]);
      if (internal.has(fromNorm)) return this.skip(tx, chainCtx, row, 'own-address', 'HUMAN', raw, events);
      // the flag as this transaction leaves it: an accepted probe mail refreshed it from its own header in step 7
      const authResultsPresent = probe.kind === 'accepted' ? probe.authResultsPresent : x.mailbox.authResultsPresent === true;
      const verdict = authResultsPresent ? assessAuth(raw).verdict : 'unknown';
      const firstContact = !(await this.d.outbound.hasSentTo(tenantId, x.mailbox.id, fromNorm));
      const replyTo = raw.replyTo[0]?.address ?? null;
      const automationCode: ChannelSuppressionCode | null = automationCodeFor({
        verdict, from: fromNorm, replyTo, firstContact, syncMode: x.plan.mode, internalDate, lastDrainAt: x.lastDrainAt,
      });
      // 12. policy
      if (x.mailbox.inboundPolicy === 'REPLIES_AND_KNOWN' && firstContact && !(await this.citesOurs(tenantId, raw))) {
        return this.skip(tx, chainCtx, row, 'policy-unknown-sender', 'HUMAN', raw, events);
      }
      // 13. forward
      const envelope: ChannelInboundEnvelope = {
        account: accountOf(x.mailbox.id),
        ledgerRef: { kind: 'inbound_item', id: row.id },
        direction: 'INBOUND',
        externalMessageId: dedupKey,
        counterparty: { kind: 'EMAIL', value: fromNorm },
        counterpartyDisplayName: primaryName(raw.from).slice(0, 200) || null,
        subject: raw.subject === null ? null : raw.subject.replace(/[\r\n\0]+/g, ' ').slice(0, 998),
        text,
        media: mediaOf(raw),
        sentAt: dateHeader(raw),
        observedAt: now.toISOString(),
        automation: automationCode === null ? { state: 'allowed' } : { state: 'suppressed', code: automationCode },
        channelMode: 'AUTO',
        authVerdict: verdict,
        probe: marker,
        email: { messageId: headerId(raw.messageId), inReplyTo: headerId(raw.inReplyTo),
          references: raw.references.filter((r) => headerId(r) !== null).slice(-100) },
        phone: null,
      };
      // A mail the contract cannot carry (e.g. a Message-ID longer than the 998 characters of externalMessageId, D291) is a
      // deterministic item error: counted, quarantined at the 4th, never an infrastructure error that would stop every
      // later drain at this uid (spec §7.2: only infrastructure errors stop the drain without counting).
      const valid = ChannelInboundEnvelopeSchema.safeParse(envelope);
      if (!valid.success) return this.itemError(tx, ctx, x, row, `ENVELOPE_INVALID ${valid.error.issues[0]?.path.join('.') ?? ''}`, events);
      const ev = eventFor(this.d, chainCtx, 'mail.inbound-received', envelope);
      await this.d.inbound.update(tx, tenantId, row.id, {
        state: 'FORWARDED', kind: 'HUMAN', authVerdict: verdict, automationCode, firstContact, replyToAddress: replyTo,
        inReplyTo: raw.inReplyTo, references: raw.references, eventId: ev.id, forwardedAt: now, lastPublishedAt: now,
        correlationId: chainCtx.correlationId,
        ...(marker ? { probeRunId: marker.runId, probeTurn: marker.turn, probeDepth: marker.depth } : {}),
      });
      await this.d.health.touchInbound(tx, tenantId, x.mailbox.id, now);
      await this.d.events.emit(tx, [...events, ev]);
      const forwarded: ExamineResult = { kind: 'terminal', state: 'FORWARDED', itemId: row.id, marker, correlationId: chainCtx.correlationId };
      return forwarded;
    });
    if (outcome.kind !== 'ran') return { kind: 'infra-failed', error: outcome.kind };
    const result = outcome.value;
    if (result.kind === 'terminal' && result.state === 'FORWARDED') {
      const corr = result.correlationId ?? ctxBase.correlationId;
      const m = result.marker ?? null;
      this.d.hops.mark({ hop: 'mail.inbound-announced', correlationId: corr, at: x.discoveredAt, turnId: null,
        probeRunId: m?.runId ?? null, probeTurn: m?.turn ?? null, sourceAt: internalDate });
      this.d.hops.mark({ hop: 'mail.inbound-received', correlationId: corr, at: this.d.clock.wallNow(), turnId: null,
        probeRunId: m?.runId ?? null, probeTurn: m?.turn ?? null, sourceAt: null });
    }
    return result;
  }

  private async probeCheck(tx: TxHandle, ctx: UseCaseContext, x: ExamineInput, row: InboundItemRecord, raw: RawMail, now: Date):
    Promise<{ kind: 'ordinary' } | { kind: 'accepted'; marker: ProbeMarker; authResultsPresent: boolean } | { kind: 'refused' }> {
    const fromNorm = primaryAddress(raw.from);
    const hasAuthResults = headerLineValue(raw, 'authentication-results') !== null;
    const auth = assessAuth(raw);
    // Condition 5 is read from the probe mail's OWN topmost Authentication-Results line (spec §7.2 "Prob işareti": "prob
    // kabulü bayrağın eski değerine bağlı değildir"); mailboxes.authResultsPresent is not a precondition — it is refreshed
    // from this mail below and feeds only the first-contact rule (step 11) and the console warning (D139).
    const verdict = this.d.probeVerifier.check({
      header: headerLineValue(raw, PROBE_HEADER), from: fromNorm, to: x.mailbox.address, receivedAt: now, probeAddress: x.probeAddress,
      dkimOrDmarcPass: auth.dkim === 'pass' || auth.dmarc === 'pass',
    });
    if (!verdict.ok && verdict.reason === 'NOT_PROBE_SENDER') return { kind: 'ordinary' };
    const rejection = verdict.ok || verdict.reason === 'NOT_PROBE_SENDER' ? null : verdict.reason;
    // side effect: a probe mail refreshes authResultsPresent (D139) and reports a flip (contracts §6.2(c) ExamineMessage step 7)
    if (x.mailbox.authResultsPresent !== hasAuthResults) {
      await this.d.mailboxes.update(tx, ctx.tenantId, x.mailbox.id, { authResultsPresent: hasAuthResults, authResultsCheckedAt: now });
      await this.d.events.emit(tx, [eventFor(this.d, ctx, 'mail.mailbox-state-changed', {
        account: accountOf(x.mailbox.id), status: x.mailbox.pausedAt !== null ? 'PAUSED' : x.mailbox.verifiedAt === null ? 'DISCONNECTED' : 'ACTIVE',
        change: 'AUTH_RESULTS_CHANGED', lane: 'receive', reason: null, at: now.toISOString() })]);
    }
    const reason: InboundSkipReason = 'probe-marker-missing';
    let detail: 'ABSENT' | 'MALFORMED' | 'UNKNOWN_KID' | 'BAD_SIGNATURE' | 'TOO_OLD' | 'AUTH_NOT_PASS' | 'REPLAYED';
    let runId: string | null;
    let turn: number | null;
    if (verdict.ok) {
      const claim = await this.d.probeRunsSeen.claim(tx, { tenantId: ctx.tenantId, runId: verdict.marker.runId, turn: verdict.marker.turn,
        mailboxId: x.mailbox.id, inboundItemId: row.id, at: now });
      if (claim === 'new') return { kind: 'accepted', marker: verdict.marker, authResultsPresent: hasAuthResults };
      detail = 'REPLAYED'; runId = verdict.marker.runId; turn = verdict.marker.turn;
    } else {
      detail = rejection ?? 'ABSENT'; runId = verdict.runId; turn = verdict.turn;
    }
    await this.d.inbound.update(tx, ctx.tenantId, row.id, { state: 'SKIPPED', reason, reasonDetail: detail, kind: 'HUMAN' });
    await this.d.events.emit(tx, [eventFor(this.d, ctx, 'mail.probe-marker-missing', {
      mailboxId: x.mailbox.id, inboundItemId: row.id, reason: detail, runId, turn, receivedAt: row.receivedAt.toISOString(),
    })]);
    return { kind: 'refused' };
  }

  private async skip(tx: TxHandle, ctx: UseCaseContext, row: InboundItemRecord, reason: InboundSkipReason,
    kind: InboundItemRecord['kind'], raw: RawMail, events: EventEnvelope<EventType>[] = []): Promise<ExamineResult> {
    await this.d.inbound.update(tx, ctx.tenantId, row.id, { state: 'SKIPPED', reason, kind, inReplyTo: raw.inReplyTo, references: raw.references });
    if (events.length) await this.d.events.emit(tx, events);
    return { kind: 'terminal', state: 'SKIPPED', itemId: row.id };
  }

  /** `events` = what this examination already produced in the transaction (a promotion's send-settled): it commits with the
   *  error count, so the row change it describes is never left without its event. */
  private async itemError(tx: TxHandle, ctx: UseCaseContext, x: ExamineInput, row: InboundItemRecord, reason: string,
    events: EventEnvelope<EventType>[] = []): Promise<ExamineResult> {
    const { errorCount } = await this.d.inbound.recordItemError(tx, ctx.tenantId, row.id, reason.slice(0, 300));
    if (errorCount < MAIL_LIMITS.itemMaxDeterministicFailures) {
      if (events.length) await this.d.events.emit(tx, events);
      return { kind: 'item-failed', itemId: row.id, errorCount };
    }
    await this.d.inbound.update(tx, ctx.tenantId, row.id, { state: 'QUARANTINED' });
    await this.d.events.emit(tx, [...events, eventFor(this.d, ctx, 'mail.inbound-quarantined', {
      mailboxId: x.mailbox.id, itemId: row.id, itemKey: `${x.uidValidity}:${x.uid}`, errorCount,
      lastErrorCode: reason.startsWith('ENVELOPE_INVALID') ? 'ENVELOPE_INVALID' : 'PARSE_FAILED',
    })]);
    return { kind: 'terminal', state: 'QUARANTINED', itemId: row.id };
  }

  private async citesOurs(tenantId: string, raw: RawMail): Promise<boolean> {
    for (const id of [raw.inReplyTo, ...raw.references]) {
      if (id !== null && (await this.d.outbound.findByMessageId(tenantId, id)) !== null) return true;
    }
    return false;
  }
}

/** A thread header id the envelope can carry (1–998 characters, contracts §4.3 EmailInboundExtension), else null. */
function headerId(v: string | null): string | null {
  return v !== null && v.length > 0 && v.length <= 998 ? v : null;
}

function dateHeader(raw: RawMail): string | null {
  const v = headerLineValue(raw, 'date');
  const t = v === null ? NaN : Date.parse(v);
  return Number.isFinite(t) ? new Date(t).toISOString() : null;
}

export function normalizedFrom(raw: RawMail): string | null {
  return normalizeAddress(primaryAddress(raw.from));
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 3 suites, 44 tests — among them "treats a mail the envelope cannot carry … as a deterministic item error, never as an outage", Review Focus 3 ("records the same Message-ID under a second uid as a duplicate", "dedups a mail without Message-ID by its synthetic key") and Review Focus 4 ("suppresses nobody for a bounce naming an address we never mailed, even when it cites our Message-ID").

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application/use-cases services/mail/test/support/mail-world.ts
git commit -m "feat(v2-mail): ExamineMessage with dedup, identity, probe-marker and bounce rules"
```

---

### Task 9: Drains and the source ledger — SyncFolder, ReconcileForwarding, AckIngestedTurn, RetryInboundItem, InboundRetry

Spec §7.2 SyncFolder (`FIRST_CONNECT` 24 h, `CONTINUE` batches of 50, `UIDVALIDITY_RESET` from `lastDrainAt` − 1 h), §6.3 "Kaynak defteri uzlaştırıcıları" (republish at +2 m, +10 m, +30 m, +1 h, +2 h with the same envelope id, then `FORWARD_FAILED`); contracts §6.2(c) "SyncFolder", "ReconcileForwarding", the `mail.inbound-retry` job, the `mail--conversation` consumer (A12).

**Files:**
- Create: `v2/services/mail/src/application/use-cases/{sync-folder,reconcile-forwarding,ack-ingested-turn,retry-inbound-item,inbound-retry}.use-case.ts`
- Modify: `v2/services/mail/test/support/mail-world.ts`
- Test: `v2/services/mail/src/application/use-cases/sync-folder.use-case.spec.ts`, `reconcile-forwarding.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 4 (`planSync`, `selectUids`); Task 8 (`ExamineMessageUseCase`); `OutboxStore.requeue(tx, tenantId, eventId, at): Promise<RequeueResult>` (plan 01a); `TurnIngestedSchema` data (`@jeeta/contracts`).
- Produces: `class SyncFolderUseCase { constructor(d, examine: ExamineMessageUseCase); execute(x: { mailbox; probeAddress; folder; source; session; discoveredAt }): Promise<SyncOutcome> }`, `type SyncOutcome = { kind: 'drained'; mode; examined; reachedEnd; stoppedAt } | { kind: 'skipped' } | { kind: 'failed'; reason: 'EXAMINE' | 'SEARCH' }`; `nextRepublishDueAt(lastPublishedAt, republishCount)`, `class ReconcileForwardingUseCase { execute(tenantId): Promise<{ republished; failed }> }`; `class AckIngestedTurnUseCase { execute(event, consumer): Promise<UowOutcome<'acked' | 'ignored'>> }`; `class RetryInboundItemUseCase { execute(itemId, ctx): Promise<UowOutcome<InboundItemView>> }`, `inboundView(r)`; `class InboundRetryUseCase { constructor(d, examine); execute(tenantId, inboundItemId): Promise<'done' | 'no-session' | 'uidvalidity-changed' | 'gone'> }`.

- [ ] **Step 1: Write the failing tests**

In `v2/services/mail/test/support/mail-world.ts`, after the line `import { SendMailUseCase } from '../../src/application/use-cases/send-mail.use-case';` insert

```ts
import { SyncFolderUseCase } from '../../src/application/use-cases/sync-folder.use-case';
```

and replace

```ts
    examine,
  };
```

with

```ts
    examine,
    sync: new SyncFolderUseCase(w, examine),
  };
```

The file now equals:

```ts
import {
  FakeClock, InMemoryAuditLog, InMemoryConsumedEvents, InMemoryExclusiveLock, InMemoryJobQueue, InMemoryOutboxStore,
  InMemoryProcessedCommands, InMemoryUnitOfWork, RecordingEventSink, SequenceIdGenerator,
} from '@jeeta/test-kit';
import type { MailDeps } from '../../src/application/mail-deps';
import { KeyedMutex } from '../../src/application/support/keyed-mutex';
import type { UseCaseContext } from '../../src/application/use-case-context';
import { CancelSendUseCase } from '../../src/application/use-cases/cancel-send.use-case';
import { DispatchMailUseCase } from '../../src/application/use-cases/dispatch-mail.use-case';
import { ExamineMessageUseCase } from '../../src/application/use-cases/examine-message.use-case';
import { GetSendStatusUseCase } from '../../src/application/use-cases/get-send-status.use-case';
import { RecoverDispatchingUseCase } from '../../src/application/use-cases/recover-dispatching.use-case';
import { SendMailUseCase } from '../../src/application/use-cases/send-mail.use-case';
import { SyncFolderUseCase } from '../../src/application/use-cases/sync-folder.use-case';
import { MemoryServerCheckBoard } from '../../src/adapters/outbound/memory/server-check-board.adapter';
import { MailparserParser } from '../../src/adapters/outbound/parser/mailparser.adapter';
import { FakeDns } from '../fakes/dns-resolver.fake';
import { RecordingHopMarks } from '../fakes/hop-marks.fake';
import { FakeMailHasher } from '../fakes/mail-hasher.fake';
import { FakeProber } from '../fakes/mail-server-prober.fake';
import { FakeMailTransport } from '../fakes/mail-transport.fake';
import { FakeMailboxReader } from '../fakes/mailbox-reader.fake';
import { FakeProbeVerifier } from '../fakes/probe-marker-verifier.fake';
import { FakeSendPermit, FakeSendsHalted } from '../fakes/send-fence.fake';
import { FakeWatcherRegistry } from '../fakes/watcher-registry.fake';
import { InMemoryCursorRepository } from '../fakes/cursor-repository.fake';
import { InMemoryErasureTombstones } from '../fakes/erasure-tombstones.fake';
import { InMemoryInboundLedger } from '../fakes/inbound-ledger.fake';
import { InMemoryMailboxHealthRepository } from '../fakes/mailbox-health-repository.fake';
import { InMemoryMailboxRepository } from '../fakes/mailbox-repository.fake';
import { InMemoryMailboxSecretStore } from '../fakes/mailbox-secret-store.fake';
import { InMemoryOutboundLedger } from '../fakes/outbound-ledger.fake';
import { InMemoryProbeMarkerKeyStore } from '../fakes/probe-marker-key-store.fake';
import { InMemoryProbeRunsSeen } from '../fakes/probe-runs-seen.fake';
import { InMemorySuppressionStore } from '../fakes/suppression-store.fake';
import { BUSINESS_ID, mailboxRecord, PROBE_ID, probeMailboxRecord, TENANT } from './fixtures';

/** Every port of MailDeps as an in-memory double, with the concrete types kept so tests can script and inspect them. */
export function mailWorld(opts: { probe?: boolean } = {}) {
  const clock = new FakeClock('2026-10-02T00:00:00.000Z');
  const consumed = new InMemoryConsumedEvents();
  const processed = new InMemoryProcessedCommands();
  const outbound = new InMemoryOutboundLedger();
  const w = {
    settings: { tenantId: TENANT, internalAddresses: ['ops@example.com'], allowPrivateHosts: false, tlsRejectUnauthorized: true, extraCaPem: null },
    clock, ids: new SequenceIdGenerator(clock), scheduler: clock,
    uow: new InMemoryUnitOfWork({ consumed, processed }), consumed, processed,
    audit: new InMemoryAuditLog(), events: new RecordingEventSink(), jobs: new InMemoryJobQueue({ ids: new SequenceIdGenerator(clock, 9) }),
    outbox: new InMemoryOutboxStore(), lock: new InMemoryExclusiveLock(),
    mailboxes: new InMemoryMailboxRepository(), secrets: new InMemoryMailboxSecretStore(), cursors: new InMemoryCursorRepository(),
    health: new InMemoryMailboxHealthRepository(), outbound, sentProof: outbound, inbound: new InMemoryInboundLedger(),
    suppressions: new InMemorySuppressionStore(), probeRunsSeen: new InMemoryProbeRunsSeen(), tombstones: new InMemoryErasureTombstones(),
    probeKeys: new InMemoryProbeMarkerKeyStore(), probeVerifier: new FakeProbeVerifier(), hasher: new FakeMailHasher(), dns: new FakeDns(),
    transport: new FakeMailTransport(), prober: new FakeProber(), reader: new FakeMailboxReader(), parser: new MailparserParser(),
    watchers: new FakeWatcherRegistry(), board: new MemoryServerCheckBoard(), permit: new FakeSendPermit(), halted: new FakeSendsHalted(),
    hops: new RecordingHopMarks(),
  } satisfies MailDeps;
  w.mailboxes.rows.set(BUSINESS_ID, mailboxRecord());
  w.secrets.rows.set(`${TENANT}|${BUSINESS_ID}`, { smtpPassword: 'test-smtp-password', imapPassword: 'test-imap-password' });
  if (opts.probe !== false) w.mailboxes.rows.set(PROBE_ID, probeMailboxRecord());
  const examine = new ExamineMessageUseCase(w);
  return {
    ...w,
    send: new SendMailUseCase(w),
    dispatch: new DispatchMailUseCase(w, new KeyedMutex()),
    cancel: new CancelSendUseCase(w),
    status: new GetSendStatusUseCase(w),
    recover: new RecoverDispatchingUseCase(w),
    examine,
    sync: new SyncFolderUseCase(w, examine),
  };
}
export type MailWorld = ReturnType<typeof mailWorld>;

export function ctx(over: Partial<UseCaseContext> = {}): UseCaseContext {
  return { tenantId: TENANT, actor: { kind: 'service', id: 'conversation' }, correlationId: '0190a000-0000-7000-8000-0000000000f1', causationId: null, ...over };
}

/** Runs every pending mail.dispatch job of the world once (the jobs runner of plan 01b does this in production). */
export async function runDispatchJobs(w: MailWorld): Promise<string[]> {
  const out: string[] = [];
  for (const j of w.jobs.pending('mail.dispatch')) {
    const p = j.payload as { outboundMailId: string; attemptNo: number };
    out.push(await w.dispatch.execute({ tenantId: TENANT, outboundMailId: p.outboundMailId, attemptNo: p.attemptNo, correlationId: j.correlationId ?? 'c' },
      new AbortController().signal));
    await w.jobs.cancel(null, TENANT, 'mail.dispatch', j.dedupKey ?? '');
  }
  return out;
}
```

`v2/services/mail/src/application/use-cases/sync-folder.use-case.spec.ts`:

```ts
import { mailWorld, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, mailboxRecord, PROBE_ADDRESS, rawMessage, TENANT } from '../../../test/support/fixtures';

const drain = (w: MailWorld, source: 'imap-idle' | 'imap-sweep' | 'imap-reconnect' = 'imap-idle', session = w.reader.bareSession()) =>
  w.sync.execute({ mailbox: w.mailboxes.rows.get(BUSINESS_ID) ?? mailboxRecord(), probeAddress: PROBE_ADDRESS, folder: 'INBOX', source, session,
    discoveredAt: w.clock.wallNow() });
const forwardedCount = (w: MailWorld) => w.events.ofType('mail.inbound-received').length;
const mail = (n: number) => rawMessage({ messageId: `m-${n}@example.net`, subject: `Question ${n}` });

describe('SyncFolderUseCase (spec §7.2 SyncFolder; contracts §6.2(c))', () => {
  it('FIRST_CONNECT: forwards only mail inside the look-back window and leaves the cursor at the end of the folder', async () => {
    const w = mailWorld();
    w.reader.inbox().add(mail(1), new Date('2026-09-20T00:00:00.000Z'));   // older than the first-connect look-back
    w.reader.inbox().add(mail(2), new Date('2026-10-01T23:00:00.000Z'));
    const r = await drain(w);
    expect(r).toMatchObject({ kind: 'drained', mode: 'FIRST_CONNECT', reachedEnd: true });
    expect(forwardedCount(w)).toBe(1);
    expect(await w.cursors.get(TENANT, BUSINESS_ID, 'INBOX')).toMatchObject({ uidValidity: 7, lastUid: 2 });
  });

  it('CONTINUE: a re-drain, an IDLE wake-up and a sweep over the same mail forward each message exactly once', async () => {
    const w = mailWorld();
    await drain(w);
    w.reader.inbox().add(mail(1), new Date('2026-10-01T23:59:00.000Z'));
    w.reader.inbox().add(mail(2), new Date('2026-10-01T23:59:10.000Z'));
    await drain(w, 'imap-idle');
    await drain(w, 'imap-sweep');
    await drain(w, 'imap-reconnect');
    expect(forwardedCount(w)).toBe(2);
    expect((await w.cursors.get(TENANT, BUSINESS_ID, 'INBOX'))?.lastUid).toBe(2);
  });

  it('UIDVALIDITY_RESET: every uid changes, nothing is forwarded twice, and mail.mailbox-state-changed reports the reset', async () => {
    const w = mailWorld();
    await drain(w);
    w.reader.inbox().add(mail(1), new Date('2026-10-01T23:59:00.000Z'));
    await drain(w);
    w.reader.inbox().resetUidValidity(8);
    w.reader.inbox().add(mail(2), new Date('2026-10-01T23:59:30.000Z'));
    const r = await drain(w);
    expect(r).toMatchObject({ kind: 'drained', mode: 'UIDVALIDITY_RESET', reachedEnd: true });
    expect(forwardedCount(w)).toBe(2);
    expect(w.events.ofType('mail.mailbox-state-changed').at(-1)?.data).toMatchObject({ change: 'UIDVALIDITY_RESET', lane: 'receive' });
    expect(await w.cursors.get(TENANT, BUSINESS_ID, 'INBOX')).toMatchObject({ uidValidity: 8 });
  });

  it('stops at an item that failed for an infrastructure reason and keeps the cursor before it', async () => {
    const w = mailWorld();
    await drain(w);
    w.reader.inbox().add(mail(1), new Date('2026-10-01T23:59:00.000Z'));
    w.reader.inbox().add(mail(2), new Date('2026-10-01T23:59:10.000Z'));
    const session = w.reader.bareSession();
    let calls = 0;
    const fetch = session.fetchSource.bind(session);
    session.fetchSource = (uid, max) => (++calls === 2 ? Promise.resolve({ ok: false as const, error: { kind: 'timeout' as const, reached: 'selected' as const, message: 'timeout', code: null } }) : fetch(uid, max));
    expect(await drain(w, 'imap-idle', session)).toMatchObject({ kind: 'drained', reachedEnd: false, stoppedAt: 2 });
    expect((await w.cursors.get(TENANT, BUSINESS_ID, 'INBOX'))?.lastUid).toBe(1);
    await drain(w);
    expect(forwardedCount(w)).toBe(2);
  });

  it('is single-flight per mailbox: a second drain while one holds the lock is skipped', async () => {
    const w = mailWorld();
    let inner: unknown;
    await w.lock.runExclusive(`mail.sync:${BUSINESS_ID}`, async () => { inner = await drain(w); });
    expect(inner).toEqual({ kind: 'skipped' });
  });

  it('reports EXAMINE when the folder cannot be opened read-only', async () => {
    const w = mailWorld();
    const session = w.reader.bareSession();
    session.failNext.set('examine', { kind: 'protocol', reached: 'authenticated', message: 'NO', code: null });
    expect(await drain(w, 'imap-idle', session)).toEqual({ kind: 'failed', reason: 'EXAMINE' });
    expect(session.calls).toEqual(['EXAMINE INBOX']);
  });
});
```

`v2/services/mail/src/application/use-cases/reconcile-forwarding.use-case.spec.ts`:

```ts
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import { ctx, mailWorld, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, CONVERSATION_ID, mailboxRecord, PROBE_ADDRESS, rawMessage, TENANT } from '../../../test/support/fixtures';
import { AckIngestedTurnUseCase } from './ack-ingested-turn.use-case';
import { nextRepublishDueAt, ReconcileForwardingUseCase } from './reconcile-forwarding.use-case';
import { RetryInboundItemUseCase } from './retry-inbound-item.use-case';

async function forwardedItem(w: MailWorld): Promise<string> {
  const session = w.reader.bareSession();
  await w.sync.execute({ mailbox: mailboxRecord(), probeAddress: PROBE_ADDRESS, folder: 'INBOX', source: 'imap-idle', session, discoveredAt: w.clock.wallNow() });
  w.reader.inbox().add(rawMessage(), new Date('2026-10-01T23:59:00.000Z'));
  await w.sync.execute({ mailbox: mailboxRecord(), probeAddress: PROBE_ADDRESS, folder: 'INBOX', source: 'imap-idle', session, discoveredAt: w.clock.wallNow() });
  await w.outbox.append({} as never, w.events.events());   // the EventSink of production writes the outbox
  const row = [...w.inbound.rows.values()].find((r) => r.state === 'FORWARDED');
  if (!row) throw new Error('nothing forwarded');
  return row.id;
}
function ingested(itemId: string, eventId: string): EventEnvelope<'conversation.turn-ingested', EventData<'conversation.turn-ingested'>> {
  return { id: eventId, type: 'conversation.turn-ingested', version: 1, occurredAt: '2026-10-02T00:00:05.000Z', tenantId: TENANT,
    correlationId: 'c1', causationId: null, actor: { kind: 'service', id: 'conversation' },
    data: { channelAccountId: BUSINESS_ID, ledgerRef: { kind: 'inbound_item', id: itemId }, externalMessageId: 'inbound-1@example.net',
      turnId: '0190a000-0000-7000-8000-0000000000a9', conversationId: CONVERSATION_ID, contactId: '0190a000-0000-7000-8000-0000000000a8', duplicate: false } };
}

describe('ReconcileForwardingUseCase (D142 republish schedule)', () => {
  it('schedules republish n at +2 m, +10 m, +30 m, +1 h, +2 h, then FORWARD_FAILED', () => {
    const t0 = new Date('2026-10-02T00:00:00.000Z');
    expect([0, 1, 2, 3, 4].map((n) => nextRepublishDueAt(t0, n).at.getTime() - t0.getTime())).toEqual([120_000, 600_000, 1_800_000, 3_600_000, 7_200_000]);
    expect(nextRepublishDueAt(t0, 5).kind).toBe('fail');
  });

  it('republishes an unacknowledged FORWARDED item with the same event id, and stops once turn-ingested arrives', async () => {
    const w = mailWorld();
    const itemId = await forwardedItem(w);
    const reconcile = new ReconcileForwardingUseCase(w);
    await w.clock.advance(119_000);
    expect(await reconcile.execute(TENANT)).toEqual({ republished: 0, failed: 0 });
    await w.clock.advance(2_000);
    const eventId = w.inbound.rows.get(itemId)?.eventId;
    expect(await reconcile.execute(TENANT)).toEqual({ republished: 1, failed: 0 });
    expect(w.inbound.rows.get(itemId)).toMatchObject({ republishCount: 1, eventId });
    const ack = new AckIngestedTurnUseCase(w);
    expect(await ack.execute(ingested(itemId, '0190a000-0000-7000-8000-0000000000a7'), 'mail.conversation')).toEqual({ kind: 'ran', value: 'acked' });
    expect(await ack.execute(ingested(itemId, '0190a000-0000-7000-8000-0000000000a7'), 'mail.conversation')).toEqual({ kind: 'duplicate-event' });
    await w.clock.advance(3_600_000);
    expect(await reconcile.execute(TENANT)).toEqual({ republished: 0, failed: 0 });
    expect(w.inbound.rows.get(itemId)).toMatchObject({ state: 'INGESTED', conversationId: CONVERSATION_ID });
  });

  it('closes the item FORWARD_FAILED after the fifth republish without an ack, and an operator retry republishes it', async () => {
    const w = mailWorld();
    const itemId = await forwardedItem(w);
    const reconcile = new ReconcileForwardingUseCase(w);
    for (const step of [120_000, 600_000, 1_800_000, 3_600_000, 7_200_000]) { await w.clock.advance(step + 1000); await reconcile.execute(TENANT); }
    expect(w.inbound.rows.get(itemId)?.republishCount).toBe(5);
    await w.clock.advance(24 * 3_600_000);
    expect((await reconcile.execute(TENANT)).failed).toBe(1);
    expect(w.inbound.rows.get(itemId)?.state).toBe('FORWARD_FAILED');
    const retry = new RetryInboundItemUseCase(w);
    const out = await retry.execute(itemId, ctx({ actor: { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: 1_790_000_000 } }));
    expect(out.kind === 'ran' && out.value).toMatchObject({ state: 'FORWARDED' });
    expect(w.audit.entries()).toEqual(expect.arrayContaining([expect.objectContaining({ action: 'INBOUND_ITEM_RETRIED' })]));
  });

  it('refuses to retry an item that is not FAILED, QUARANTINED or FORWARD_FAILED', async () => {
    const w = mailWorld();
    const itemId = await forwardedItem(w);
    const out = await new RetryInboundItemUseCase(w).execute(itemId, ctx());
    expect(out).toEqual({ kind: 'aborted', error: expect.objectContaining({ code: 'MAIL_INBOUND_ITEM_NOT_RETRIABLE' }) as unknown });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases/sync-folder src/application/use-cases/reconcile-forwarding`   Expected: FAIL, 2 suites, `Cannot find module '../../src/application/use-cases/sync-folder.use-case' from 'test/support/mail-world.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-cases/sync-folder.use-case.ts`:

```ts
import type { MailInboundSource } from '@jeeta/contracts';
import { planSync, selectUids, type SyncPlan } from '../../domain/inbound/sync-plan';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import type { ImapSession } from '../ports/mailbox-reader.port';
import type { MailboxRecord } from '../ports/mailbox-repository.port';
import { eventFor } from '../support/events';
import { accountOf } from '../support/ledger-wire';
import type { ExamineMessageUseCase } from './examine-message.use-case';

export type SyncFolderDeps = Pick<MailDeps, 'clock' | 'ids' | 'lock' | 'cursors' | 'mailboxes' | 'uow' | 'events'>;

export type SyncOutcome =
  | { kind: 'drained'; mode: SyncPlan['mode']; examined: number; reachedEnd: boolean; stoppedAt: number | null }
  | { kind: 'skipped' }                                       // another drain of this mailbox holds the lock
  | { kind: 'failed'; reason: 'EXAMINE' | 'SEARCH' };

/**
 * SyncFolder (spec §7.2; contracts §6.2(c) "SyncFolder"), lifted from v1 `email-imap-poll.service.ts:559-651` behind ports.
 * Single flight per mailbox (ExclusiveLock `mail.sync:<mailboxId>`), on the held session. The cursor passes an item
 * only when it reached a terminal state; a deterministic item failure or an infrastructure error ends the drain.
 */
export class SyncFolderUseCase {
  constructor(private readonly d: SyncFolderDeps, private readonly examine: ExamineMessageUseCase) {}

  async execute(x: { mailbox: MailboxRecord; probeAddress: string | null; folder: string; source: MailInboundSource;
    session: ImapSession; discoveredAt: Date }): Promise<SyncOutcome> {
    let out: SyncOutcome = { kind: 'skipped' };
    const ran = await this.d.lock.runExclusive(`mail.sync:${x.mailbox.id}`, async () => {
      out = await this.drain(x);
    }, { timeoutMs: 300_000 });
    return ran === 'skipped' ? { kind: 'skipped' } : out;
  }

  private async drain(x: { mailbox: MailboxRecord; probeAddress: string | null; folder: string; source: MailInboundSource;
    session: ImapSession; discoveredAt: Date }): Promise<SyncOutcome> {
    const tenantId = x.mailbox.tenantId;
    const exam = await x.session.examine(x.folder);
    if (!exam.ok) return { kind: 'failed', reason: 'EXAMINE' };
    const now = this.d.clock.wallNow();
    const cursor = await this.d.cursors.get(tenantId, x.mailbox.id, x.folder);
    const plan = planSync(cursor, exam.value.uidValidity, now);
    const found = await x.session.searchUids(plan.search);
    if (!found.ok) return { kind: 'failed', reason: 'SEARCH' };
    const all = selectUids(plan, found.value);
    let highest = plan.mode === 'CONTINUE' && cursor ? cursor.lastUid : 0;
    let examined = 0;
    let stoppedAt: number | null = null;
    for (const uid of all) {
      const r = await this.examine.execute({ mailbox: x.mailbox, probeAddress: x.probeAddress, folder: x.folder,
        uidValidity: exam.value.uidValidity, uid, plan, lastDrainAt: cursor?.lastDrainAt ?? null, source: x.source,
        discoveredAt: x.discoveredAt, session: x.session });
      examined++;
      if (r.kind !== 'terminal') { stoppedAt = uid; break; }
      highest = Math.max(highest, uid);
    }
    const candidates = plan.mode === 'CONTINUE' ? found.value.filter((u) => u >= plan.search.fromUid).length : all.length;
    const reachedEnd = stoppedAt === null && all.length >= candidates;
    const drainedAt = this.d.clock.wallNow();
    if (plan.mode === 'CONTINUE' && cursor !== null) {
      if (highest > cursor.lastUid || reachedEnd) {
        await this.d.cursors.save(null, { tenantId, mailboxId: x.mailbox.id, folder: x.folder, uidValidity: cursor.uidValidity,
          lastUid: highest, lastDrainAt: reachedEnd ? drainedAt : cursor.lastDrainAt, firstConnectAt: cursor.firstConnectAt, lastResetAt: cursor.lastResetAt });
      }
    } else if (reachedEnd) {
      const lastUid = Math.max(exam.value.uidNext - 1, highest);
      const reset = plan.mode === 'UIDVALIDITY_RESET';
      await this.d.uow.run(async (tx) => {
        await this.d.cursors.save(tx, { tenantId, mailboxId: x.mailbox.id, folder: x.folder, uidValidity: exam.value.uidValidity,
          lastUid, lastDrainAt: drainedAt, firstConnectAt: reset && cursor ? cursor.firstConnectAt : drainedAt,
          lastResetAt: reset ? drainedAt : null });
        if (reset) {
          await this.d.events.emit(tx, [eventFor(this.d, { tenantId, actor: { kind: 'system', id: 'mail:inbound' },
            correlationId: this.d.ids.next(), causationId: null }, 'mail.mailbox-state-changed', {
            account: accountOf(x.mailbox.id), status: x.mailbox.pausedAt ? 'PAUSED' : 'ACTIVE', change: 'UIDVALIDITY_RESET',
            lane: 'receive', reason: null, at: drainedAt.toISOString() })]);
        }
      });
    }
    return { kind: 'drained', mode: plan.mode, examined, reachedEnd, stoppedAt };
  }
}

export const SWEEP_INTERVAL_MS = MAIL_LIMITS.sweepIntervalMs;
```

`v2/services/mail/src/application/use-cases/reconcile-forwarding.use-case.ts`:

```ts
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';

export type ReconcileForwardingDeps = Pick<MailDeps, 'clock' | 'uow' | 'inbound' | 'outbox'>;

/** The republish schedule of D142: republish n (1 to 5) is due at lastPublishedAt + [2 m, 10 m, 30 m, 1 h, 2 h][n−1];
 *  after the 5th, no ack within forwardAckTimeoutMs → FORWARD_FAILED. */
export function nextRepublishDueAt(lastPublishedAt: Date, republishCount: number): { kind: 'republish' | 'fail'; at: Date } {
  const delays = MAIL_LIMITS.forwardRepublishDelaysMs;
  if (republishCount < delays.length) return { kind: 'republish', at: new Date(lastPublishedAt.getTime() + (delays[republishCount] ?? 0)) };
  return { kind: 'fail', at: new Date(lastPublishedAt.getTime() + MAIL_LIMITS.forwardAckTimeoutMs) };
}

/**
 * Ticker `mail.forward-reconcile`, 30 s (spec §6.3 "Kaynak defteri uzlaştırıcıları"; contracts §6.2(c) "ReconcileForwarding"):
 * a FORWARDED row without its turn-ingested ack is republished with the SAME envelope id (Nats-Msg-Id `<id>:r<n>`) at
 * most 5 times, then closed FORWARD_FAILED (mail.inbound-forward goes down: one P1).
 */
export class ReconcileForwardingUseCase {
  constructor(private readonly d: ReconcileForwardingDeps) {}

  async execute(tenantId: string): Promise<{ republished: number; failed: number }> {
    const now = this.d.clock.wallNow();
    let republished = 0;
    let failed = 0;
    for (const row of await this.d.inbound.dueForRepublish(tenantId, now, 100)) {
      if (row.state !== 'FORWARDED' || row.eventId === null || row.lastPublishedAt === null) continue;
      const due = nextRepublishDueAt(row.lastPublishedAt, row.republishCount);
      if (due.at.getTime() > now.getTime()) continue;
      if (due.kind === 'fail') {
        await this.d.uow.run((tx) => this.d.inbound.update(tx, tenantId, row.id, { state: 'FORWARD_FAILED' }));
        failed++;
        continue;
      }
      const eventId = row.eventId;
      const r = await this.d.uow.run(async (tx) => {
        const q = await this.d.outbox.requeue(tx, tenantId, eventId, now);
        if (q.result === 'requeued') await this.d.inbound.update(tx, tenantId, row.id, { republishCount: q.republishNo, lastPublishedAt: now });
        if (q.result === 'missing') await this.d.inbound.update(tx, tenantId, row.id, { state: 'FORWARD_FAILED' });
        return q.result;
      });
      if (r.kind === 'ran' && r.value === 'requeued') republished++;
      if (r.kind === 'ran' && r.value === 'missing') failed++;
    }
    return { republished, failed };
  }
}
```

`v2/services/mail/src/application/use-cases/ack-ingested-turn.use-case.ts`:

```ts
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';

/** conversation.turn-ingested (contracts §6.2(c) "AckIngestedTurn"): FORWARDED or FORWARD_FAILED → INGESTED with the
 *  turn and conversation ids (the erasure consumer later finds the rows by conversation id); anything else is a no-op. */
export class AckIngestedTurnUseCase {
  constructor(private readonly d: Pick<MailDeps, 'clock' | 'uow' | 'inbound'>) {}

  execute(event: EventEnvelope<'conversation.turn-ingested', EventData<'conversation.turn-ingested'>>, consumer: string): Promise<UowOutcome<'acked' | 'ignored'>> {
    const data = event.data;
    return this.d.uow.run(async (tx) => {
      if (data.ledgerRef.kind !== 'inbound_item') return 'ignored';
      const row = await this.d.inbound.findById(event.tenantId, data.ledgerRef.id);
      if (row === null || (row.state !== 'FORWARDED' && row.state !== 'FORWARD_FAILED')) return 'ignored';
      await this.d.inbound.update(tx, event.tenantId, row.id, { state: 'INGESTED', turnId: data.turnId,
        conversationId: data.conversationId, ingestedAt: this.d.clock.wallNow() });
      return 'acked';
    }, { dedupe: { tenantId: event.tenantId, consumer, eventId: event.id, eventType: event.type } });
  }
}
```

`v2/services/mail/src/application/use-cases/retry-inbound-item.use-case.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { InboundItemView } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import type { InboundItemRecord } from '../ports/inbound-ledger.port';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export function inboundView(r: InboundItemRecord): InboundItemView {
  return {
    direction: 'inbound', id: r.id, mailboxId: r.mailboxId, folder: r.folder, itemKey: `${r.uidValidity}:${r.uid}`,
    dedupKey: r.dedupKey, messageId: r.messageId, syncMode: r.syncMode, source: r.source, state: r.state, reason: r.reason,
    reasonDetail: r.reasonDetail, duplicateOfItemId: r.duplicateOfItemId, duplicateOfTurnId: r.duplicateOfTurnId, kind: r.kind,
    authVerdict: r.authVerdict, automationCode: r.automationCode, firstContact: r.firstContact, errorCount: r.errorCount,
    lastError: r.lastError, fromAddress: r.fromAddress, fromName: r.fromName, subject: r.subject,
    receivedAt: r.receivedAt.toISOString(), probeRunId: r.probeRunId, probeTurn: r.probeTurn, turnId: r.turnId,
    conversationId: r.conversationId, republishCount: r.republishCount, forwardedAt: r.forwardedAt?.toISOString() ?? null,
    ingestedAt: r.ingestedAt?.toISOString() ?? null, createdAt: r.createdAt.toISOString(), updatedAt: r.updatedAt.toISOString(),
  };
}

/** v2.mail.cmd.retry-inbound-item (contracts §6.2(c)): FAILED / QUARANTINED → errorCount reset + job mail.inbound-retry;
 *  FORWARD_FAILED → republishCount reset and republished at once (the reconciler's next pass). */
export class RetryInboundItemUseCase {
  constructor(private readonly d: Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'inbound' | 'jobs' | 'outbox' | 'audit'>) {}

  execute(itemId: string, ctx: UseCaseContext): Promise<UowOutcome<InboundItemView>> {
    return inUnitOfWork(this.d.uow, ctx, (tx) => this.inTx(tx, itemId, ctx));
  }

  private async inTx(tx: TxHandle, itemId: string, ctx: UseCaseContext): Promise<Result<InboundItemView>> {
    const row = await this.d.inbound.findById(ctx.tenantId, itemId);
    if (row === null) return err(domainError('MAIL_INBOUND_ITEM_NOT_FOUND', 'no such inbound item'));
    const now = this.d.clock.wallNow();
    let next: InboundItemRecord;
    if (row.state === 'FAILED' || row.state === 'QUARANTINED') {
      await this.d.inbound.update(tx, ctx.tenantId, row.id, { state: 'FAILED', errorCount: 0 });
      await this.d.jobs.enqueue(tx, { tenantId: ctx.tenantId, kind: 'mail.inbound-retry', runAt: now, payload: { inboundItemId: row.id },
        dedupKey: `inbound-retry:${row.id}`, maxAttempts: 1, correlationId: row.correlationId });
      next = { ...row, state: 'FAILED', errorCount: 0, updatedAt: now };
    } else if (row.state === 'FORWARD_FAILED' && row.eventId !== null) {
      await this.d.outbox.requeue(tx, ctx.tenantId, row.eventId, now);
      await this.d.inbound.update(tx, ctx.tenantId, row.id, { state: 'FORWARDED', republishCount: 0, lastPublishedAt: now });
      next = { ...row, state: 'FORWARDED', republishCount: 0, lastPublishedAt: now, updatedAt: now };
    } else {
      return err(domainError('MAIL_INBOUND_ITEM_NOT_RETRIABLE', `state ${row.state} is not retriable`));
    }
    await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'INBOUND_ITEM_RETRIED',
      targetKind: 'inbound_item', targetId: row.id, correlationId: ctx.correlationId, detail: { from: row.state } });
    return ok(inboundView(next));
  }
}
```

`v2/services/mail/src/application/use-cases/inbound-retry.use-case.ts`:

```ts
import type { SyncPlan } from '../../domain/inbound/sync-plan';
import type { MailDeps } from '../mail-deps';
import type { InboundItemRecord } from '../ports/inbound-ledger.port';
import type { ExamineMessageUseCase } from './examine-message.use-case';

/** Job `mail.inbound-retry` (contracts §6.2(c)): re-fetches exactly that (uidValidity, uid) on the held session and runs
 *  ExamineMessage(source 'imap-replay'); refuses when the server's UIDVALIDITY differs. The row's own sync mode is kept,
 *  so a backlog item stays FIRST_CONNECT-suppressed on replay. It runs under the drain's single-flight lock
 *  (`mail.sync:<mailboxId>`), so a replay never interleaves with a drain on the same held connection; a drain in
 *  progress answers 'no-session' and the job comes back a minute later. */
export class InboundRetryUseCase {
  constructor(private readonly d: Pick<MailDeps, 'clock' | 'uow' | 'inbound' | 'mailboxes' | 'watchers' | 'lock'>, private readonly examine: ExamineMessageUseCase) {}

  async execute(tenantId: string, inboundItemId: string): Promise<'done' | 'no-session' | 'uidvalidity-changed' | 'gone'> {
    const row = await this.d.inbound.findById(tenantId, inboundItemId);
    if (row === null) return 'gone';
    let out: 'done' | 'no-session' | 'uidvalidity-changed' = 'no-session';
    const ran = await this.d.lock.runExclusive(`mail.sync:${row.mailboxId}`, async () => { out = await this.replay(tenantId, row); }, { timeoutMs: 120_000 });
    return ran === 'skipped' ? 'no-session' : out;
  }

  private async replay(tenantId: string, row: InboundItemRecord): Promise<'done' | 'no-session' | 'uidvalidity-changed'> {
    const mailbox = await this.d.mailboxes.findById(null, tenantId, row.mailboxId);
    const session = this.d.watchers.session(row.mailboxId);
    if (mailbox === null || session === null) return 'no-session';
    const box = await session.examine(row.folder);
    if (!box.ok) return 'no-session';
    if (box.value.uidValidity !== row.uidValidity) {
      await this.d.uow.run((tx) => this.d.inbound.update(tx, tenantId, row.id, { lastError: 'UIDVALIDITY_CHANGED' }));
      return 'uidvalidity-changed';
    }
    const plan: SyncPlan = row.syncMode === 'CONTINUE'
      ? { mode: 'CONTINUE', search: { fromUid: row.uid }, notBefore: null }
      : { mode: row.syncMode, search: { sinceDate: new Date(0) }, notBefore: new Date(0) };
    const probe = await this.d.mailboxes.findActiveProbeFor(tenantId, mailbox.id);
    await this.examine.execute({ mailbox, probeAddress: probe?.address ?? null, folder: row.folder, uidValidity: row.uidValidity,
      uid: row.uid, plan, lastDrainAt: null, source: 'imap-replay', discoveredAt: this.d.clock.wallNow(), session });
    return 'done';
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 5 suites, 54 tests — among them Review Focus 3 ("CONTINUE: a re-drain, an IDLE wake-up and a sweep over the same mail forward each message exactly once", "UIDVALIDITY_RESET: every uid changes, nothing is forwarded twice …").

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application/use-cases services/mail/test/support/mail-world.ts
git commit -m "feat(v2-mail): SyncFolder drains and the forwarding reconciler"
```

---

### Task 10: Mailbox administration — connect, update, verify, pause/resume, recover, probe-marker keys, queries, K2 checks

Spec §7.2 "Posta kutusu türü", "v1 ile aynı kutuyu paylaşma yasağı", "verify", §9.1 (K2 rows `smtpReachable`, `smtpAuth`), §9.5 (self-heal: watcher restart at most 3 times an hour), §10.2 (sealed secrets); contracts §6.2(c) `connect-mailbox`, `update-mailbox`, `verify-mailbox`, `pause-mailbox`, `resume-mailbox`, `recover-mailbox`, `set-probe-marker-keys` (D154), the queries; v1 M-12 (verify forces AUTH), M-13, M-33, M-44 (verify cached 60 s). A9 (use-case list).

**Files:**
- Create: `v2/services/mail/src/application/use-cases/{connect-mailbox,update-mailbox,verify-mailbox,pause-mailbox,recover-mailbox,set-probe-marker-keys,mailbox-queries,check-smtp}.use-case.ts`
- Modify: `docs/v2/contracts.md` (A9)
- Test: `v2/services/mail/src/application/use-cases/connect-mailbox.use-case.spec.ts`, `pause-mailbox.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 5 (`checkHostShape`, `checkResolved`, `loginBudgetWaitMs`); Task 6 (`verifyServers`, `checkView`, `mailboxView`); the request/response types `RpcRequest<S>` / `RpcResponse<S>` of the `v2.mail.cmd.*` and `v2.mail.q.*` subjects (`@jeeta/contracts`).
- Produces: `class ConnectMailboxUseCase { execute(req, ctx): Promise<UowOutcome<RpcResponse<'v2.mail.cmd.connect-mailbox'>>> }`, `guardHost(d, host, field)`, `verificationError(v)`, `verificationView(...)`; `class UpdateMailboxUseCase { execute(req, ctx) }`; `class VerifyMailboxUseCase { execute(mailboxId, ctx): Promise<UowOutcome<MailboxVerificationView>> }`; `class PauseMailboxUseCase { pause(mailboxId, note, ctx); resume(mailboxId, ctx) }`; `class RecoverMailboxUseCase { execute(mailboxId, ctx) }`; `class SetProbeMarkerKeysUseCase { execute(req, ctx) }`; `class MailboxQueriesUseCase { mailboxes(tenantId, q); health(tenantId, mailboxId): Promise<Result<MailboxHealthView>>; ledger(tenantId, q) }`, `outboundView(r)`; `class CheckSmtpUseCase { reachability(m): Promise<ServerCheck | null>; authIfDue(m): Promise<ServerCheck | 'not-due' | null> }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/application/use-cases/connect-mailbox.use-case.spec.ts`:

```ts
import type { RpcRequest } from '@jeeta/contracts';
import { ctx, mailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, PROBE_ID, rawMessage, TENANT } from '../../../test/support/fixtures';
import { ConnectMailboxUseCase } from './connect-mailbox.use-case';
import { VerifyMailboxUseCase } from './verify-mailbox.use-case';

type Connect = RpcRequest<'v2.mail.cmd.connect-mailbox'>;
const business = (over: Partial<Extract<Connect, { role: 'BUSINESS' }>> = {}): Connect => ({
  role: 'BUSINESS', address: 'support@example.com', displayName: 'Example Support', inboundPolicy: 'ALL_SENDERS', v1ExclusivityConfirmed: true,
  smtp: { host: 'smtp.example.com', port: 465, secure: true, user: 'support@example.com', password: 'test-password-1' },
  imap: { host: 'imap.example.com', port: 993, secure: true, user: 'support@example.com', password: 'test-password-2' }, ...over,
});
const owner = ctx({ actor: { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: 1_790_000_000 }, stepUpAt: 1_790_000_000 });

describe('ConnectMailboxUseCase (spec §7.2; contracts §6.2(c) ConnectMailbox)', () => {
  it('saves a BUSINESS mailbox only after one real SMTP AUTH and one IMAP LOGIN succeed, sealed secrets, audit with stepUpAt', async () => {
    const w = mailWorld();
    w.reader.inbox().add(rawMessage(), new Date('2026-10-01T23:00:00.000Z'));
    const out = await new ConnectMailboxUseCase(w).execute(business(), owner);
    expect(out.kind).toBe('ran');
    if (out.kind !== 'ran') return;
    expect(out.value.mailbox).toMatchObject({ role: 'BUSINESS', address: 'support@example.com', hasCredentials: true });
    expect(out.value.verification).toMatchObject({ smtp: { state: 'up' }, imap: { state: 'up' }, authResultsPresent: true });
    expect(w.prober.calls).toEqual(['auth']);
    expect(w.reader.sessions.at(-1)?.calls).toEqual(['EXAMINE INBOX', 'UID SEARCH', 'FETCH 1 HEAD']);
    expect(w.reader.sessions.at(-1)?.closed).toBe(true);
    expect(w.secrets.rows.get(`${TENANT}|${out.value.mailbox.id}`)).toEqual({ smtpPassword: 'test-password-1', imapPassword: 'test-password-2' });
    expect(w.audit.entries()).toEqual([expect.objectContaining({ action: 'MAILBOX_CONNECTED', detail: { stepUpAt: 1_790_000_000 } })]);
    expect(w.events.ofType('mail.mailbox-registered')).toHaveLength(1);
    expect(JSON.stringify(out.value)).not.toContain('test-password');
  });

  it.each<[string, Partial<Extract<Connect, { role: 'BUSINESS' }>>, string]>([
    ['the v1 exclusivity is not confirmed', { v1ExclusivityConfirmed: false }, 'MAIL_V1_EXCLUSIVITY_NOT_CONFIRMED'],
    ['the SMTP host is a private address', { smtp: { host: '10.0.0.5', port: 465, secure: true, user: 'u', password: 'p' } }, 'MAIL_HOST_FORBIDDEN'],
    ['the IMAP host resolves to nothing', { imap: { host: 'nowhere.example.com', port: 993, secure: true, user: 'u', password: 'p' } }, 'MAIL_HOST_FORBIDDEN'],
    ['the address is already connected', { address: 'sales@example.com' }, 'MAIL_MAILBOX_EXISTS'],
  ])('refuses and saves nothing when %s', async (_l, over, code) => {
    const w = mailWorld();
    const before = w.mailboxes.rows.size;
    const out = await new ConnectMailboxUseCase(w).execute(business(over), owner);
    expect(out).toEqual({ kind: 'aborted', error: expect.objectContaining({ code }) as unknown });
    expect(w.mailboxes.rows.size).toBe(before);
    expect(w.reader.opened).toHaveLength(0);
  });

  it('refuses with MAIL_SMTP_AUTH_FAILED / MAIL_IMAP_AUTH_FAILED when a server rejects the credentials', async () => {
    const w = mailWorld();
    w.prober.auth = { state: 'down', latencyMs: 30, code: 'AUTH_FAILED', detail: '535 5.7.8' };
    expect(await new ConnectMailboxUseCase(w).execute(business(), owner)).toMatchObject({ kind: 'aborted', error: { code: 'MAIL_SMTP_AUTH_FAILED' } });
    w.prober.auth = { state: 'up', latencyMs: 30, code: null, detail: null };
    w.reader.openFails.push({ kind: 'auth', reached: 'connecting', message: 'AUTHENTICATIONFAILED', code: 'AUTHENTICATIONFAILED' });
    expect(await new ConnectMailboxUseCase(w).execute(business(), owner)).toMatchObject({ kind: 'aborted', error: { code: 'MAIL_IMAP_AUTH_FAILED' } });
    expect([...w.mailboxes.rows.values()].filter((m) => m.address === 'support@example.com')).toEqual([]);
  });

  it('replaces the PROBE mailbox of a business mailbox (old one REMOVED, mailbox-removed + two mailbox-registered)', async () => {
    const w = mailWorld();
    const out = await new ConnectMailboxUseCase(w).execute({ role: 'PROBE', address: 'probe2@example.org', displayName: 'Probe 2', probesMailboxId: BUSINESS_ID }, owner);
    expect(out.kind === 'ran' && out.value.replacedMailboxId).toBe(PROBE_ID);
    expect(w.mailboxes.rows.get(PROBE_ID)?.status).toBe('REMOVED');
    expect(w.events.ofType('mail.mailbox-removed')).toHaveLength(1);
    expect(w.events.ofType('mail.mailbox-registered')).toHaveLength(2);
    expect(w.reader.opened).toHaveLength(0);
  });
});

describe('VerifyMailboxUseCase (spec §7.2 "verify", 1/min cache, 12 IMAP logins/h)', () => {
  it('answers from the cache inside one minute and does not log in twice', async () => {
    const w = mailWorld();
    const verify = new VerifyMailboxUseCase(w);
    const first = await verify.execute(BUSINESS_ID, owner);
    const second = await verify.execute(BUSINESS_ID, owner);
    expect(first.kind === 'ran' && first.value.cached).toBe(false);
    expect(second.kind === 'ran' && second.value.cached).toBe(true);
    expect(w.reader.opened).toHaveLength(1);
  });

  it('reports IMAP LOGIN_CAP without logging in once 12 IMAP logins happened in the last hour', async () => {
    const w = mailWorld();
    for (let i = 0; i < 12; i++) await w.health.recordLogin(TENANT, BUSINESS_ID, 'imap', new Date(w.clock.wallNow().getTime() - 60_000 * (12 - i)));
    const out = await new VerifyMailboxUseCase(w).execute(BUSINESS_ID, owner);
    expect(out.kind === 'ran' && out.value.imap).toMatchObject({ state: 'unknown', code: 'LOGIN_CAP' });
    expect(w.reader.opened).toHaveLength(0);
  });
});
```

`v2/services/mail/src/application/use-cases/pause-mailbox.use-case.spec.ts`:

```ts
import { ctx, mailWorld, runDispatchJobs } from '../../../test/support/mail-world';
import { BUSINESS_ID, sendCommand, TENANT } from '../../../test/support/fixtures';
import { CheckSmtpUseCase } from './check-smtp.use-case';
import { MailboxQueriesUseCase } from './mailbox-queries.use-case';
import { PauseMailboxUseCase } from './pause-mailbox.use-case';
import { RecoverMailboxUseCase } from './recover-mailbox.use-case';

const operator = ctx({ actor: { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: 1_790_000_000 } });

describe('PauseMailboxUseCase', () => {
  it('pauses the send lane (audit, mailbox-state-changed, SMTP session closed) and a queued send is then refused', async () => {
    const w = mailWorld();
    const out = await new PauseMailboxUseCase(w).pause(BUSINESS_ID, 'holiday', operator);
    expect(out.kind === 'ran' && out.value.paused).toMatchObject({ reason: 'OPERATOR', note: 'holiday' });
    expect(w.transport.closed).toEqual([BUSINESS_ID]);
    expect(w.events.ofType('mail.mailbox-state-changed').at(-1)?.data).toMatchObject({ change: 'PAUSED', reason: 'OPERATOR' });
    const sent = await w.send.execute(sendCommand({ replyToExternalMessageId: 'x@example.net' }), ctx());
    expect(sent.kind === 'ran' && sent.value.phase).toBe('SETTLED');
    await runDispatchJobs(w);
    expect(w.transport.sent).toHaveLength(0);
  });

  it('is a no-op when the state already matches, and resume clears the pause', async () => {
    const w = mailWorld();
    const p = new PauseMailboxUseCase(w);
    await p.pause(BUSINESS_ID, null, operator);
    await p.pause(BUSINESS_ID, null, operator);
    expect(w.audit.entries()).toHaveLength(1);
    const r = await p.resume(BUSINESS_ID, operator);
    expect(r.kind === 'ran' && r.value.paused).toBeNull();
  });
});

describe('RecoverMailboxUseCase (3 restarts per hour, never inside the login back-off)', () => {
  it('restarts the watcher at most three times an hour', async () => {
    const w = mailWorld();
    w.watchers.states.set(BUSINESS_ID, { state: 'idling', since: w.clock.wallNow(), lastServerActivityAt: null, lastNoopOkAt: null,
      lastNoopFailedAt: null, lastDrainAt: null, lastInboundAt: null, lastSyncMode: null });
    const rec = new RecoverMailboxUseCase(w);
    const results = [];
    for (let i = 0; i < 4; i++) { const r = await rec.execute(BUSINESS_ID, operator); results.push(r.kind === 'ran' ? r.value.skippedReason ?? r.value.result : r.kind); }
    expect(results).toEqual(['RESTARTED', 'RESTARTED', 'RESTARTED', 'RATE_LIMITED']);
    expect(w.watchers.restarted).toHaveLength(3);
  });

  it('skips inside the IMAP login back-off', async () => {
    const w = mailWorld();
    await w.health.recordImapBackoff(TENANT, BUSINESS_ID, 3, new Date(w.clock.wallNow().getTime() + 600_000));
    const r = await new RecoverMailboxUseCase(w).execute(BUSINESS_ID, operator);
    expect(r.kind === 'ran' && r.value.skippedReason).toBe('IN_LOGIN_BACKOFF');
  });
});

describe('CheckSmtpUseCase and MailboxQueriesUseCase', () => {
  it('records the K2 checks on the board (auth at most once per interval) and the health view reads them without IO', async () => {
    const w = mailWorld();
    w.prober.auth = { state: 'down', latencyMs: 12, code: 'AUTH_FAILED', detail: '535' };
    const check = new CheckSmtpUseCase(w);
    const m = w.mailboxes.rows.get(BUSINESS_ID);
    if (!m) throw new Error('no mailbox');
    await check.reachability(m);
    expect(await check.authIfDue(m)).toMatchObject({ state: 'down' });
    expect(await check.authIfDue(m)).toBe('not-due');
    expect(w.board.latest(BUSINESS_ID, 'smtp-reachable')).toMatchObject({ state: 'up' });
    expect(w.board.latest(BUSINESS_ID, 'smtp-auth')).toMatchObject({ state: 'down', code: 'AUTH_FAILED' });
    const view = await new MailboxQueriesUseCase(w).health(TENANT, BUSINESS_ID);
    expect(view.ok && view.value).toMatchObject({ smtp: { reachable: { state: 'up' }, auth: { state: 'down' }, sessionOpen: false, loginsLastHour: 1 } });
    expect(w.prober.calls).toEqual(['reachable', 'auth']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases/connect-mailbox src/application/use-cases/pause-mailbox`   Expected: FAIL, 2 suites, `Cannot find module './connect-mailbox.use-case'` and `Cannot find module './check-smtp.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-cases/connect-mailbox.use-case.ts`:

```ts
import { domainError, err, normalizeAddress, ok, type DomainError, type Result } from '@jeeta/kernel';
import type { EventEnvelope, EventType, MailboxVerificationView, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import { checkHostShape, checkResolved } from '../../domain/mailbox/mail-host-guard';
import type { MailDeps } from '../mail-deps';
import type { MailboxRecord, ServerConfig } from '../ports/mailbox-repository.port';
import { eventFor } from '../support/events';
import { mailboxView } from '../support/mailbox-view';
import { checkView, verifyServers, type VerificationOutcome } from '../support/server-verification';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export type ConnectMailboxDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'settings' | 'dns' | 'prober' | 'reader' | 'mailboxes' | 'secrets' | 'health' | 'events' | 'audit' | 'board'>;
type ConnectRequest = RpcRequest<'v2.mail.cmd.connect-mailbox'>;
type MailConnectMailboxResponse = RpcResponse<'v2.mail.cmd.connect-mailbox'>;
type ServerWithPassword = ServerConfig & { password: string };

/** The SSRF guard around the DnsResolver port (contracts §6.2 "ConnectMailbox", v1 M-33). */
export async function guardHost(d: Pick<MailDeps, 'dns' | 'settings'>, host: string, field: string): Promise<DomainError | null> {
  const shape = checkHostShape(host, d.settings.allowPrivateHosts);
  if (!shape.ok) return domainError('MAIL_HOST_FORBIDDEN', `${field}: ${shape.reason}`, { details: { field, reason: shape.reason } });
  const addresses = await d.dns.resolveHost(shape.host).catch(() => [] as string[]);
  const resolved = checkResolved(addresses, d.settings.allowPrivateHosts);
  return resolved.ok ? null : domainError('MAIL_HOST_FORBIDDEN', `${field}: ${resolved.reason}`, { details: { field, reason: resolved.reason } });
}

/** A failed save-time proof as the command's error (nothing is saved unless both logins succeed). */
export function verificationError(v: VerificationOutcome): DomainError | null {
  if (v.smtp.state !== 'up') {
    return v.smtp.code === 'AUTH_FAILED' || v.smtp.code === '535' || v.smtp.code === '534' || v.smtp.code === '530'
      ? domainError('MAIL_SMTP_AUTH_FAILED', 'SMTP rejected the credentials', { details: { code: v.smtp.code } })
      : domainError('MAIL_SMTP_CONNECT_FAILED', 'SMTP server unreachable', { retriable: true, details: { code: v.smtp.code } });
  }
  if (v.imap.code === 'LOGIN_CAP') return domainError('MAIL_LOGIN_CAP_REACHED', 'IMAP login budget spent', { retriable: true });
  if (v.imap.state !== 'up') {
    return v.imap.code === 'AUTH_FAILED'
      ? domainError('MAIL_IMAP_AUTH_FAILED', 'IMAP rejected the credentials', { details: { code: v.imap.code } })
      : domainError('MAIL_IMAP_CONNECT_FAILED', 'IMAP server unreachable', { retriable: true, details: { code: v.imap.code } });
  }
  return null;
}

export function verificationView(mailboxId: string, v: VerificationOutcome, at: Date, cached: boolean): MailboxVerificationView {
  return { mailboxId, smtp: checkView(v.smtp, at), imap: checkView(v.imap, at), authResultsPresent: v.authResultsPresent, cached, at: at.toISOString() };
}

/** v2.mail.cmd.connect-mailbox (spec §7.2 "Posta kutusu türü", "v1 ile aynı kutuyu paylaşma yasağı"; contracts §6.2(c)). */
export class ConnectMailboxUseCase {
  constructor(private readonly d: ConnectMailboxDeps) {}

  async execute(req: ConnectRequest, ctx: UseCaseContext): Promise<UowOutcome<MailConnectMailboxResponse>> {
    const address = normalizeAddress(req.address);
    if (address === null) return { kind: 'aborted', error: domainError('MAIL_INVALID_ADDRESS', 'not a single address') };
    if (req.role === 'PROBE') return inUnitOfWork(this.d.uow, ctx, (tx) => this.probe(tx, req, address, ctx));
    if (!req.v1ExclusivityConfirmed) return { kind: 'aborted', error: domainError('MAIL_V1_EXCLUSIVITY_NOT_CONFIRMED', 'the mailbox must not be connected to v1') };
    const hostError = (await guardHost(this.d, req.smtp.host, 'smtp.host')) ?? (await guardHost(this.d, req.imap.host, 'imap.host'));
    if (hostError) return { kind: 'aborted', error: hostError };
    if ((await this.d.mailboxes.findActiveByAddress(ctx.tenantId, address)) !== null) {
      return { kind: 'aborted', error: domainError('MAIL_MAILBOX_EXISTS', 'an ACTIVE mailbox has this address') };
    }
    const v = await verifyServers(this.d, this.endpoint(req.smtp), this.endpoint(req.imap), []);
    const failure = verificationError(v);
    if (failure) return { kind: 'aborted', error: failure };
    const out = await inUnitOfWork(this.d.uow, ctx, (tx) => this.business(tx, req, address, v, ctx));
    if (out.kind === 'ran') {
      const now = this.d.clock.wallNow();
      await this.d.health.recordLogin(ctx.tenantId, out.value.mailbox.id, 'smtp', now);
      await this.d.health.recordLogin(ctx.tenantId, out.value.mailbox.id, 'imap', now);
    }
    return out;
  }

  private endpoint(s: ServerWithPassword): { host: string; port: number; secure: boolean; user: string; password: string; tlsRejectUnauthorized: boolean; extraCaPem: string | null } {
    return { host: s.host, port: s.port, secure: s.secure, user: s.user, password: s.password,
      tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized, extraCaPem: this.d.settings.extraCaPem };
  }

  private async business(tx: TxHandle, req: Extract<ConnectRequest, { role: 'BUSINESS' }>, address: string, v: VerificationOutcome, ctx: UseCaseContext):
    Promise<Result<MailConnectMailboxResponse>> {
    const now = this.d.clock.wallNow();
    const strip = (s: ServerWithPassword): ServerConfig => ({ host: s.host, port: s.port, secure: s.secure, user: s.user });
    const m: MailboxRecord = {
      id: this.d.ids.next(), tenantId: ctx.tenantId, role: 'BUSINESS', address, displayName: req.displayName, status: 'ACTIVE',
      probesMailboxId: null, smtp: strip(req.smtp), imap: strip(req.imap), inboundPolicy: req.inboundPolicy,
      pausedAt: null, pausedBy: null, pauseReason: null, pauseNote: null, verifiedAt: now, authResultsPresent: v.authResultsPresent,
      authResultsCheckedAt: now, v1ExclusivityConfirmedAt: now, removedAt: null, createdAt: now, updatedAt: now,
    };
    await this.d.mailboxes.insert(tx, m);
    await this.d.secrets.put(tx, ctx.tenantId, m.id, { smtpPassword: req.smtp.password, imapPassword: req.imap.password });
    await this.audit(tx, ctx, 'MAILBOX_CONNECTED', m.id, now);
    await this.d.events.emit(tx, [this.registered(ctx, m, null)]);
    this.d.board.record(m.id, 'smtp-auth', v.smtp, now);
    this.d.board.record(m.id, 'imap-verify', v.imap, now);
    return ok({ mailbox: mailboxView(m, null, true), verification: verificationView(m.id, v, now, false), replacedMailboxId: null });
  }

  private async probe(tx: TxHandle, req: Extract<ConnectRequest, { role: 'PROBE' }>, address: string, ctx: UseCaseContext): Promise<Result<MailConnectMailboxResponse>> {
    const now = this.d.clock.wallNow();
    const business = await this.d.mailboxes.findById(tx, ctx.tenantId, req.probesMailboxId);
    if (business === null || business.role !== 'BUSINESS' || business.status !== 'ACTIVE') {
      return err(domainError('MAIL_PROBE_TARGET_INVALID', 'probesMailboxId is not an ACTIVE BUSINESS mailbox'));
    }
    const sameAddress = await this.d.mailboxes.findActiveByAddress(ctx.tenantId, address);
    const old = await this.d.mailboxes.findActiveProbeFor(ctx.tenantId, business.id);
    if (sameAddress !== null && sameAddress.id !== old?.id) return err(domainError('MAIL_MAILBOX_EXISTS', 'an ACTIVE mailbox has this address'));
    const events: EventEnvelope<EventType>[] = [];
    if (old !== null) {
      await this.d.mailboxes.update(tx, ctx.tenantId, old.id, { status: 'REMOVED', removedAt: now });
      await this.audit(tx, ctx, 'MAILBOX_REMOVED', old.id, now);
      events.push(eventFor(this.d, ctx, 'mail.mailbox-removed', { account: { id: old.id, kind: 'EMAIL', transport: 'smtp-imap', role: 'PROBE' } }));
    }
    const m: MailboxRecord = {
      id: this.d.ids.next(), tenantId: ctx.tenantId, role: 'PROBE', address, displayName: req.displayName, status: 'ACTIVE',
      probesMailboxId: business.id, smtp: null, imap: null, inboundPolicy: 'ALL_SENDERS', pausedAt: null, pausedBy: null,
      pauseReason: null, pauseNote: null, verifiedAt: null, authResultsPresent: null, authResultsCheckedAt: null,
      v1ExclusivityConfirmedAt: null, removedAt: null, createdAt: now, updatedAt: now,
    };
    await this.d.mailboxes.insert(tx, m);
    await this.audit(tx, ctx, 'MAILBOX_CONNECTED', m.id, now);
    events.push(this.registered(ctx, m, business.address), this.registered(ctx, business, address));
    await this.d.events.emit(tx, events);
    return ok({ mailbox: mailboxView(m, business.address, false), verification: null, replacedMailboxId: old?.id ?? null });
  }

  private registered(ctx: UseCaseContext, m: MailboxRecord, counterpart: string | null): EventEnvelope<EventType> {
    return eventFor(this.d, ctx, 'mail.mailbox-registered', {
      account: { id: m.id, kind: 'EMAIL', transport: 'smtp-imap', role: m.role },
      address: { kind: 'EMAIL', value: m.address }, displayName: m.displayName,
      probeCounterpart: counterpart === null ? null : { kind: 'EMAIL', value: counterpart },
    });
  }

  private audit(tx: TxHandle, ctx: UseCaseContext, action: 'MAILBOX_CONNECTED' | 'MAILBOX_REMOVED', id: string, at: Date): Promise<void> {
    return this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at, actor: ctx.actor, action, targetKind: 'mailbox',
      targetId: id, correlationId: ctx.correlationId, detail: ctx.stepUpAt == null ? null : { stepUpAt: ctx.stepUpAt } });
  }
}
```

`v2/services/mail/src/application/use-cases/update-mailbox.use-case.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { EventEnvelope, EventType, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import type { MailboxRecord, ServerConfig } from '../ports/mailbox-repository.port';
import type { MailboxSecrets } from '../ports/mailbox-secret-store.port';
import { eventFor } from '../support/events';
import { accountOf } from '../support/ledger-wire';
import { mailboxView } from '../support/mailbox-view';
import { verifyServers, type VerificationOutcome } from '../support/server-verification';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';
import { guardHost, verificationError, verificationView } from './connect-mailbox.use-case';

type UpdateRequest = RpcRequest<'v2.mail.cmd.update-mailbox'>;
type UpdateResponse = RpcResponse<'v2.mail.cmd.update-mailbox'>;
export type UpdateMailboxDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'settings' | 'dns' | 'prober' | 'reader' | 'mailboxes' | 'secrets' |
  'health' | 'events' | 'audit' | 'transport' | 'board'>;

/** v2.mail.cmd.update-mailbox (contracts §6.2(c) "UpdateMailbox"): re-verifies when a connection field changes; nothing is
 *  saved unless verification passes; a passing re-verification clears an SMTP_AUTH_FAILED pause. PROBE: displayName only. */
export class UpdateMailboxUseCase {
  constructor(private readonly d: UpdateMailboxDeps) {}

  async execute(req: UpdateRequest, ctx: UseCaseContext): Promise<UowOutcome<UpdateResponse>> {
    const m = await this.d.mailboxes.findById(null, ctx.tenantId, req.mailboxId);
    if (m === null || m.status !== 'ACTIVE') return { kind: 'aborted', error: domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox') };
    const connectionChanged = m.role === 'BUSINESS' && (req.smtp !== undefined || req.imap !== undefined);
    let v: VerificationOutcome | null = null;
    let next: { smtp: ServerConfig | null; imap: ServerConfig | null; secrets: MailboxSecrets | null } = { smtp: m.smtp, imap: m.imap, secrets: null };
    if (connectionChanged && m.smtp && m.imap) {
      const current = await this.d.secrets.get(ctx.tenantId, m.id);
      if (!current.ok) return { kind: 'aborted', error: domainError('MAIL_SECRET_UNREADABLE', 'sealed credentials cannot be opened') };
      const smtp = { ...m.smtp, ...stripPassword(req.smtp) };
      const imap = { ...m.imap, ...stripPassword(req.imap) };
      const secrets = { smtpPassword: req.smtp?.password ?? current.value.smtpPassword, imapPassword: req.imap?.password ?? current.value.imapPassword };
      const hostError = (await guardHost(this.d, smtp.host, 'smtp.host')) ?? (await guardHost(this.d, imap.host, 'imap.host'));
      if (hostError) return { kind: 'aborted', error: hostError };
      const logins = (await this.d.health.get(ctx.tenantId, m.id))?.imapLoginsAt ?? [];
      const ep = (s: ServerConfig, password: string) => ({ ...s, password, tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized, extraCaPem: this.d.settings.extraCaPem });
      v = await verifyServers(this.d, ep(smtp, secrets.smtpPassword), ep(imap, secrets.imapPassword), logins);
      const now = this.d.clock.wallNow();
      if (v.smtpLoggedIn) await this.d.health.recordLogin(ctx.tenantId, m.id, 'smtp', now);
      if (v.imapLoggedIn) await this.d.health.recordLogin(ctx.tenantId, m.id, 'imap', now);
      const failure = verificationError(v);
      if (failure) return { kind: 'aborted', error: failure };
      next = { smtp, imap, secrets };
    }
    const verified = v;
    const out = await inUnitOfWork(this.d.uow, ctx, (tx) => this.inTx(tx, m, req, next, verified, ctx));
    if (connectionChanged) await this.d.transport.close(m.id);
    return out;
  }

  private async inTx(tx: TxHandle, m: MailboxRecord, req: UpdateRequest, next: { smtp: ServerConfig | null; imap: ServerConfig | null; secrets: MailboxSecrets | null },
    v: VerificationOutcome | null, ctx: UseCaseContext): Promise<Result<UpdateResponse>> {
    const now = this.d.clock.wallNow();
    if (m.role === 'PROBE' && (req.smtp || req.imap || req.inboundPolicy)) return err(domainError('MAIL_ROLE_NOT_SENDABLE', 'a PROBE row holds the address only'));
    const patch: Partial<MailboxRecord> = { displayName: req.displayName ?? m.displayName, updatedAt: now };
    if (m.role === 'BUSINESS') {
      patch.smtp = next.smtp; patch.imap = next.imap; patch.inboundPolicy = req.inboundPolicy ?? m.inboundPolicy;
      if (v !== null) {
        patch.verifiedAt = now; patch.authResultsPresent = v.authResultsPresent; patch.authResultsCheckedAt = now;
        if (m.pauseReason === 'SMTP_AUTH_FAILED') { patch.pausedAt = null; patch.pausedBy = null; patch.pauseReason = null; patch.pauseNote = null; }
      }
    }
    await this.d.mailboxes.update(tx, ctx.tenantId, m.id, patch);
    if (next.secrets) await this.d.secrets.put(tx, ctx.tenantId, m.id, next.secrets);
    const updated: MailboxRecord = { ...m, ...patch };
    const counterpart = m.role === 'BUSINESS'
      ? (await this.d.mailboxes.findActiveProbeFor(ctx.tenantId, m.id))?.address ?? null
      : m.probesMailboxId === null ? null : (await this.d.mailboxes.findById(tx, ctx.tenantId, m.probesMailboxId))?.address ?? null;
    const events: EventEnvelope<EventType>[] = [eventFor(this.d, ctx, 'mail.mailbox-registered', {
      account: { id: m.id, kind: 'EMAIL', transport: 'smtp-imap', role: m.role }, address: { kind: 'EMAIL', value: m.address },
      displayName: updated.displayName, probeCounterpart: counterpart === null ? null : { kind: 'EMAIL', value: counterpart } })];
    if (v !== null) {
      events.push(eventFor(this.d, ctx, 'mail.mailbox-state-changed', { account: accountOf(m.id), status: updated.pausedAt ? 'PAUSED' : 'ACTIVE',
        change: 'VERIFIED', lane: null, reason: null, at: now.toISOString() }));
      this.d.board.record(m.id, 'smtp-auth', v.smtp, now);
      this.d.board.record(m.id, 'imap-verify', v.imap, now);
    }
    await this.d.events.emit(tx, events);
    await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'MAILBOX_UPDATED',
      targetKind: 'mailbox', targetId: m.id, correlationId: ctx.correlationId,
      detail: { reverified: v !== null, ...(ctx.stepUpAt == null ? {} : { stepUpAt: ctx.stepUpAt }) } });
    return ok({ mailbox: mailboxView(updated, counterpart, m.role === 'BUSINESS'), verification: v === null ? null : verificationView(m.id, v, now, false) });
  }
}

function stripPassword(s: { host?: string | undefined; port?: number | undefined; secure?: boolean | undefined; user?: string | undefined; password?: string | undefined } | undefined): Partial<ServerConfig> {
  if (s === undefined) return {};
  const out: Partial<ServerConfig> = {};
  if (s.host !== undefined) out.host = s.host;
  if (s.port !== undefined) out.port = s.port;
  if (s.secure !== undefined) out.secure = s.secure;
  if (s.user !== undefined) out.user = s.user;
  return out;
}
```

`v2/services/mail/src/application/use-cases/verify-mailbox.use-case.ts`:

```ts
import { domainError, ok, type Result } from '@jeeta/kernel';
import type { MailboxVerificationView } from '@jeeta/contracts';
import type { UowOutcome } from '@jeeta/persistence';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import { checkView, verifyServers, type VerificationOutcome } from '../support/server-verification';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export type VerifyMailboxDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'settings' | 'prober' | 'reader' | 'mailboxes' | 'secrets' | 'health' | 'watchers' | 'audit' | 'board'>;

/** v2.mail.cmd.verify-mailbox (spec §7.2: verify forces the SMTP login; contracts §6.2(c) "VerifyMailbox", D148): one real
 *  SMTP AUTH; IMAP = the held session when selected/idling, else LOGIN + EXAMINE; at most once a minute per mailbox; a
 *  credential rejection clears verifiedAt, unreachability does not (v1 M-13). */
export class VerifyMailboxUseCase {
  private readonly cache = new Map<string, { atMono: number; view: MailboxVerificationView }>();

  constructor(private readonly d: VerifyMailboxDeps) {}

  async execute(mailboxId: string, ctx: UseCaseContext): Promise<UowOutcome<MailboxVerificationView>> {
    const m = await this.d.mailboxes.findById(null, ctx.tenantId, mailboxId);
    if (m === null || m.status !== 'ACTIVE') return { kind: 'aborted', error: domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox') };
    if (m.role !== 'BUSINESS' || m.smtp === null || m.imap === null) return { kind: 'aborted', error: domainError('MAIL_ROLE_NOT_SENDABLE', 'a PROBE mailbox is never verified') };
    const hit = this.cache.get(m.id);
    if (hit && this.d.clock.monotonicMs() - hit.atMono < MAIL_LIMITS.verifyMinIntervalMs) {
      const cached = { ...hit.view, cached: true };
      return inUnitOfWork(this.d.uow, ctx, () => Promise.resolve(ok(cached)));
    }
    const secrets = await this.d.secrets.get(ctx.tenantId, m.id);
    if (!secrets.ok) return { kind: 'aborted', error: domainError('MAIL_SECRET_UNREADABLE', 'sealed credentials cannot be opened') };
    const ep = { tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized, extraCaPem: this.d.settings.extraCaPem };
    const held = this.d.watchers.telemetry(m.id);
    let v: VerificationOutcome;
    const now = this.d.clock.wallNow();
    if (held !== null && (held.state === 'selected' || held.state === 'idling')) {
      const smtp = await this.d.prober.smtpAuth({ ...m.smtp, password: secrets.value.smtpPassword, ...ep }, MAIL_LIMITS.smtpAuthCheckTimeoutMs);
      v = { smtp, imap: { state: 'up', latencyMs: null, code: null, detail: 'HELD_SESSION' }, authResultsPresent: m.authResultsPresent, smtpLoggedIn: true, imapLoggedIn: false };
    } else {
      const logins = (await this.d.health.get(ctx.tenantId, m.id))?.imapLoginsAt ?? [];
      v = await verifyServers(this.d, { ...m.smtp, password: secrets.value.smtpPassword, ...ep }, { ...m.imap, password: secrets.value.imapPassword, ...ep }, logins);
    }
    if (v.smtpLoggedIn) await this.d.health.recordLogin(ctx.tenantId, m.id, 'smtp', now);
    if (v.imapLoggedIn) await this.d.health.recordLogin(ctx.tenantId, m.id, 'imap', now);
    await this.d.health.recordSmtpAuth(ctx.tenantId, m.id, v.smtp.state, now);
    this.d.board.record(m.id, 'smtp-auth', v.smtp, now);
    this.d.board.record(m.id, 'imap-verify', v.imap, now);
    const view: MailboxVerificationView = { mailboxId: m.id, smtp: checkView(v.smtp, now), imap: checkView(v.imap, now),
      authResultsPresent: v.authResultsPresent, cached: false, at: now.toISOString() };
    this.cache.set(m.id, { atMono: this.d.clock.monotonicMs(), view });
    const rejected = v.smtp.code === 'AUTH_FAILED' || v.imap.code === 'AUTH_FAILED';
    const passed = v.smtp.state === 'up' && v.imap.state === 'up';
    return inUnitOfWork(this.d.uow, ctx, async (tx): Promise<Result<MailboxVerificationView>> => {
      if (rejected) await this.d.mailboxes.update(tx, ctx.tenantId, m.id, { verifiedAt: null });
      else if (passed) await this.d.mailboxes.update(tx, ctx.tenantId, m.id, { verifiedAt: now, authResultsPresent: v.authResultsPresent ?? m.authResultsPresent, authResultsCheckedAt: now });
      await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'MAILBOX_VERIFIED',
        targetKind: 'mailbox', targetId: m.id, correlationId: ctx.correlationId, detail: { smtp: v.smtp.state, imap: v.imap.state } });
      return ok(view);
    });
  }
}
```

`v2/services/mail/src/application/use-cases/pause-mailbox.use-case.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { MailboxView } from '@jeeta/contracts';
import type { TxHandle, UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import type { MailboxRecord } from '../ports/mailbox-repository.port';
import { eventFor } from '../support/events';
import { accountOf } from '../support/ledger-wire';
import { mailboxView } from '../support/mailbox-view';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

export type PauseMailboxDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'mailboxes' | 'events' | 'audit' | 'transport'>;

/** v2.mail.cmd.pause-mailbox / resume-mailbox (contracts §6.2(c), D130): pausing stops SENDING only — the watcher keeps
 *  receiving; pausing a paused mailbox keeps the first pause; resume clears either pause reason. */
export class PauseMailboxUseCase {
  constructor(private readonly d: PauseMailboxDeps) {}

  async pause(mailboxId: string, note: string | null, ctx: UseCaseContext): Promise<UowOutcome<MailboxView>> {
    const out = await inUnitOfWork(this.d.uow, ctx, (tx) => this.set(tx, mailboxId, ctx, { pause: true, note }));
    if (out.kind === 'ran') await this.d.transport.close(mailboxId);
    return out;
  }

  resume(mailboxId: string, ctx: UseCaseContext): Promise<UowOutcome<MailboxView>> {
    return inUnitOfWork(this.d.uow, ctx, (tx) => this.set(tx, mailboxId, ctx, { pause: false, note: null }));
  }

  private async set(tx: TxHandle, mailboxId: string, ctx: UseCaseContext, want: { pause: boolean; note: string | null }): Promise<Result<MailboxView>> {
    const m = await this.d.mailboxes.findById(tx, ctx.tenantId, mailboxId);
    if (m === null || m.status !== 'ACTIVE') return err(domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox'));
    if (m.role !== 'BUSINESS') return err(domainError('MAIL_ROLE_NOT_SENDABLE', 'a PROBE mailbox is never paused'));
    const now = this.d.clock.wallNow();
    if (want.pause === (m.pausedAt !== null)) return ok(mailboxView(m, null, true));
    const patch: Partial<MailboxRecord> = want.pause
      ? { pausedAt: now, pausedBy: ctx.actor, pauseReason: 'OPERATOR', pauseNote: want.note }
      : { pausedAt: null, pausedBy: null, pauseReason: null, pauseNote: null };
    await this.d.mailboxes.update(tx, ctx.tenantId, m.id, patch);
    await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor,
      action: want.pause ? 'MAILBOX_PAUSED' : 'MAILBOX_RESUMED', targetKind: 'mailbox', targetId: m.id, correlationId: ctx.correlationId, detail: null });
    await this.d.events.emit(tx, [eventFor(this.d, ctx, 'mail.mailbox-state-changed', { account: accountOf(m.id),
      status: want.pause ? 'PAUSED' : 'ACTIVE', change: want.pause ? 'PAUSED' : 'RESUMED', lane: 'send',
      reason: want.pause ? 'OPERATOR' : null, at: now.toISOString() })]);
    return ok(mailboxView({ ...m, ...patch }, null, true));
  }
}
```

`v2/services/mail/src/application/use-cases/recover-mailbox.use-case.ts`:

```ts
import { domainError, ok, type Result } from '@jeeta/kernel';
import type { RpcResponse } from '@jeeta/contracts';
import type { UowOutcome } from '@jeeta/persistence';
import { loginBudgetWaitMs } from '../../domain/mailbox/ladders';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

type RecoverResponse = RpcResponse<'v2.mail.cmd.recover-mailbox'>;
export type RecoverMailboxDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'mailboxes' | 'health' | 'watchers' | 'audit'>;

/** v2.mail.cmd.recover-mailbox RESTART_WATCHER (spec §9.5 L1; contracts §6.2(c), D149): at most 3 per hour per mailbox;
 *  skipped while a login-ladder wait runs or the 12/h login budget is spent. */
export class RecoverMailboxUseCase {
  private readonly runs = new Map<string, number[]>();

  constructor(private readonly d: RecoverMailboxDeps) {}

  async execute(mailboxId: string, ctx: UseCaseContext): Promise<UowOutcome<RecoverResponse>> {
    const m = await this.d.mailboxes.findById(null, ctx.tenantId, mailboxId);
    if (m === null) return { kind: 'aborted', error: domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox') };
    const now = this.d.clock.wallNow();
    const mono = this.d.clock.monotonicMs();
    const reply = (result: 'RESTARTED' | 'SKIPPED', skippedReason: RecoverResponse['skippedReason']): RecoverResponse =>
      ({ mailboxId, action: 'RESTART_WATCHER', result, skippedReason, at: now.toISOString() });
    const recent = (this.runs.get(mailboxId) ?? []).filter((t) => mono - t < 3_600_000);
    const health = await this.d.health.get(ctx.tenantId, mailboxId);
    let out: RecoverResponse;
    if (m.role !== 'BUSINESS' || m.status !== 'ACTIVE') out = reply('SKIPPED', 'NOT_WATCHED');
    else if (health?.imapBackoffUntil && health.imapBackoffUntil.getTime() > now.getTime()) out = reply('SKIPPED', 'IN_LOGIN_BACKOFF');
    else if (loginBudgetWaitMs(health?.imapLoginsAt ?? [], now) > 0) out = reply('SKIPPED', 'LOGIN_CAP');
    else if (recent.length >= MAIL_LIMITS.recoverPerHour) out = reply('SKIPPED', 'RATE_LIMITED');
    else if (this.d.watchers.restart(mailboxId) === 'NOT_WATCHED') out = reply('SKIPPED', 'NOT_WATCHED');
    else {
      this.runs.set(mailboxId, [...recent, mono]);
      out = reply('RESTARTED', null);
    }
    return inUnitOfWork(this.d.uow, ctx, async (tx): Promise<Result<RecoverResponse>> => {
      if (out.result === 'RESTARTED') {
        await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'WATCHER_RESTARTED',
          targetKind: 'mailbox', targetId: mailboxId, correlationId: ctx.correlationId, detail: null });
      }
      return ok(out);
    });
  }
}
```

`v2/services/mail/src/application/use-cases/set-probe-marker-keys.use-case.ts`:

```ts
import { ok } from '@jeeta/kernel';
import type { RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { UowOutcome } from '@jeeta/persistence';
import type { MailDeps } from '../mail-deps';
import { inUnitOfWork } from '../support/unit-of-work';
import type { UseCaseContext } from '../use-case-context';

/** v2.mail.cmd.set-probe-marker-keys (monitor only; D6, D154, D207): replaces the stored ring; the same ring again is a no-op. */
export class SetProbeMarkerKeysUseCase {
  constructor(private readonly d: Pick<MailDeps, 'uow' | 'clock' | 'probeKeys'>) {}

  execute(req: RpcRequest<'v2.mail.cmd.set-probe-marker-keys'>, ctx: UseCaseContext): Promise<UowOutcome<RpcResponse<'v2.mail.cmd.set-probe-marker-keys'>>> {
    return inUnitOfWork(this.d.uow, ctx, async (tx) => ok(await this.d.probeKeys.replaceRing(tx, ctx.tenantId, req.ring, this.d.clock.wallNow())));
  }
}
```

`v2/services/mail/src/application/use-cases/mailbox-queries.use-case.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { MailboxHealthView, MailboxView, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { MailDeps } from '../mail-deps';
import { inboundView } from './retry-inbound-item.use-case';
import { checkView } from '../support/server-verification';
import { mailboxView } from '../support/mailbox-view';
import type { OutboundMailRecord } from '../ports/outbound-ledger.port';

export type MailboxQueriesDeps = Pick<MailDeps, 'clock' | 'mailboxes' | 'health' | 'watchers' | 'outbound' | 'inbound' | 'board' | 'transport'>;
const iso = (d: Date | null | undefined): string | null => (d ? d.toISOString() : null);

/** v2.mail.q.mailboxes, q.mailbox-health and q.ledger (contracts §6.2(c)): memory + tables, no provider IO. */
export class MailboxQueriesUseCase {
  constructor(private readonly d: MailboxQueriesDeps) {}

  async mailboxes(tenantId: string, q: RpcRequest<'v2.mail.q.mailboxes'>): Promise<RpcResponse<'v2.mail.q.mailboxes'>> {
    const rows = await this.d.mailboxes.list(tenantId, { role: q.role, includeRemoved: q.includeRemoved });
    const views: MailboxView[] = [];
    for (const m of rows) {
      const counterpart = m.role === 'BUSINESS'
        ? (await this.d.mailboxes.findActiveProbeFor(tenantId, m.id))?.address ?? null
        : m.probesMailboxId === null ? null : (await this.d.mailboxes.findById(null, tenantId, m.probesMailboxId))?.address ?? null;
      views.push(mailboxView(m, counterpart, m.role === 'BUSINESS'));
    }
    return { mailboxes: views };
  }

  async health(tenantId: string, mailboxId: string): Promise<Result<MailboxHealthView>> {
    const m = await this.d.mailboxes.findById(null, tenantId, mailboxId);
    if (m === null) return err(domainError('MAIL_MAILBOX_NOT_FOUND', 'no such mailbox'));
    const now = this.d.clock.wallNow();
    const h = await this.d.health.get(tenantId, mailboxId);
    const t = this.d.watchers.telemetry(mailboxId);
    const stats = await this.d.outbound.stats(tenantId, mailboxId, now);
    const counts = await this.d.inbound.counts(tenantId, mailboxId);
    const hourAgo = now.getTime() - 3_600_000;
    const inHour = (xs: readonly Date[] | undefined): number => (xs ?? []).filter((x) => x.getTime() > hourAgo).length;
    const reach = this.d.board.latest(mailboxId, 'smtp-reachable');
    const auth = this.d.board.latest(mailboxId, 'smtp-auth');
    return ok({
      mailboxId,
      watcher: {
        state: t?.state ?? 'disconnected', since: (t?.since ?? m.updatedAt).toISOString(), lastServerActivityAt: iso(t?.lastServerActivityAt),
        lastNoopOkAt: iso(t?.lastNoopOkAt), lastDrainAt: iso(t?.lastDrainAt), lastInboundAt: iso(t?.lastInboundAt ?? h?.lastInboundAt),
        lastSyncMode: t?.lastSyncMode ?? null, lastUidValidityResetAt: null, loginsLastHour: inHour(h?.imapLoginsAt), backoffUntil: iso(h?.imapBackoffUntil),
      },
      smtp: { reachable: checkView(reach, reach?.checkedAt ?? null), auth: checkView(auth, auth?.checkedAt ?? null),
        loginsLastHour: inHour(h?.smtpLoginsAt), sessionOpen: this.d.transport.sessionOpen(mailboxId) },
      lanes: {
        send: { ok: h?.sendOk ?? null, since: iso(h?.sendSince), lastOkAt: iso(h?.sendLastOkAt), lastErrorAt: iso(h?.sendLastErrorAt), lastError: h?.sendLastError ?? null, reason: h?.sendReason ?? null },
        receive: { ok: h?.receiveOk ?? null, since: iso(h?.receiveSince), lastOkAt: iso(h?.receiveLastOkAt), lastErrorAt: iso(h?.receiveLastErrorAt), lastError: h?.receiveLastError ?? null, reason: h?.receiveReason ?? null },
      },
      outbound: { pending: stats.pending, oldestPendingAgeMs: stats.oldestPendingAgeMs, unconfirmed: stats.unconfirmed, lastSentAt: iso(stats.lastSentAt),
        failureStreak: stats.failureStreak, queuedLastMinute: stats.queuedLastMinute, queuedLastHour: stats.queuedLastHour },
      inbound: { awaitingAck: counts.awaitingAck, forwardFailed: counts.forwardFailed, quarantined: counts.quarantined },
      paused: m.pausedAt !== null,
      authResultsPresent: m.authResultsPresent,
      at: now.toISOString(),
    });
  }

  async ledger(tenantId: string, q: RpcRequest<'v2.mail.q.ledger'>): Promise<RpcResponse<'v2.mail.q.ledger'>> {
    if (q.direction === 'outbound') {
      const state = q.state === null || ['QUEUED', 'DISPATCHING', 'SETTLED', 'SENT', 'UNCONFIRMED', 'FAILED', 'REFUSED', 'CANCELLED'].includes(q.state)
        ? (q.state as Parameters<MailDeps['outbound']['list']>[0]['state']) : null;
      const r = await this.d.outbound.list({ tenantId, mailboxId: q.mailboxId, turnId: q.turnId, conversationId: q.conversationId,
        probeRunId: q.probeRunId, state, cursor: q.cursor, limit: q.limit });
      return { items: r.rows.map(outboundView), nextCursor: r.nextCursor };
    }
    const inState = q.state !== null && ['NEW', 'FORWARDED', 'INGESTED', 'FORWARD_FAILED', 'SKIPPED', 'FAILED', 'QUARANTINED'].includes(q.state)
      ? (q.state as Parameters<MailDeps['inbound']['list']>[0]['state']) : null;
    const r = await this.d.inbound.list({ tenantId, mailboxId: q.mailboxId, conversationId: q.conversationId, probeRunId: q.probeRunId,
      state: inState, cursor: q.cursor, limit: q.limit });
    return { items: r.rows.map(inboundView), nextCursor: r.nextCursor };
  }
}

export function outboundView(r: OutboundMailRecord): RpcResponse<'v2.mail.q.ledger'>['items'][number] {
  return {
    direction: 'outbound', id: r.id, turnId: r.turnId, mailboxId: r.mailboxId, conversationId: r.conversationId, attemptNo: r.attemptNo,
    author: r.author, mailClass: r.mailClass, toAddress: r.toAddress, subject: r.subject, messageId: r.messageId, inReplyTo: r.inReplyTo,
    phase: r.phase, status: r.status, code: r.code, retriable: r.retriable, retryAfterMs: r.retryAfterMs, transportResult: r.transportResult,
    smtpPhase: r.smtpPhase, smtpCode: r.smtpCode, smtpEnhanced: r.smtpEnhanced, probeRunId: r.probeRunId, probeTurn: r.probeTurn,
    tombstoned: r.tombstonedAt !== null, queuedAt: iso(r.queuedAt), dispatchingAt: iso(r.dispatchingAt), sentAt: iso(r.sentAt),
    settledAt: iso(r.settledAt), promotedAt: iso(r.promotedAt), createdAt: r.createdAt.toISOString(),
  };
}
```

`v2/services/mail/src/application/use-cases/check-smtp.use-case.ts`:

```ts
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';
import type { MailboxRecord } from '../ports/mailbox-repository.port';
import type { ServerCheck } from '../ports/mail-server-prober.port';

export type CheckSmtpDeps = Pick<MailDeps, 'clock' | 'settings' | 'prober' | 'secrets' | 'health' | 'board' | 'mailboxes'>;

/**
 * The two SMTP K2 checks (spec §9.1 K2; contracts §6.2(c) tickers `mail.smtp-reachability` / `mail.smtp-auth-check`):
 * reachability = EHLO + STARTTLS + QUIT every 60 s, NEVER a login (R6); auth = one AUTH every 15 min and only when no real
 * send succeeded in that window. Results go to the in-memory board the heartbeat reads (spec §9.2).
 */
export class CheckSmtpUseCase {
  constructor(private readonly d: CheckSmtpDeps) {}

  async reachability(m: MailboxRecord): Promise<ServerCheck | null> {
    if (m.role !== 'BUSINESS' || m.status !== 'ACTIVE' || m.smtp === null) return null;
    const check = await this.d.prober.smtpReachable({ host: m.smtp.host, port: m.smtp.port, secure: m.smtp.secure,
      tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized, extraCaPem: this.d.settings.extraCaPem }, MAIL_LIMITS.smtpReachabilityTimeoutMs);
    this.d.board.record(m.id, 'smtp-reachable', check, this.d.clock.wallNow());
    return check;
  }

  async authIfDue(m: MailboxRecord): Promise<ServerCheck | 'not-due' | null> {
    if (m.role !== 'BUSINESS' || m.status !== 'ACTIVE' || m.smtp === null || m.pausedAt !== null) return null;
    const now = this.d.clock.wallNow();
    const h = await this.d.health.get(m.tenantId, m.id);
    const window = MAIL_LIMITS.smtpAuthCheckIntervalMs;
    const checkedRecently = h?.smtpAuthCheckedAt != null && now.getTime() - h.smtpAuthCheckedAt.getTime() < window;
    const sentRecently = h?.sendLastOkAt != null && now.getTime() - h.sendLastOkAt.getTime() < window;
    if (checkedRecently || sentRecently) return 'not-due';
    const secrets = await this.d.secrets.get(m.tenantId, m.id);
    if (!secrets.ok) return null;
    const check = await this.d.prober.smtpAuth({ ...m.smtp, password: secrets.value.smtpPassword,
      tlsRejectUnauthorized: this.d.settings.tlsRejectUnauthorized, extraCaPem: this.d.settings.extraCaPem }, MAIL_LIMITS.smtpAuthCheckTimeoutMs);
    await this.d.health.recordLogin(m.tenantId, m.id, 'smtp', now);
    await this.d.health.recordSmtpAuth(m.tenantId, m.id, check.state, now);
    this.d.board.record(m.id, 'smtp-auth', check, now);
    return check;
  }
}
```

Apply A9 to `docs/v2/contracts.md`.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 7 suites, 68 tests.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application/use-cases ../docs/v2/contracts.md
git commit -m "feat(v2-mail): mailbox connect, verify, pause, recover, queries and K2 checks"
```

---

### Task 11: Erasure and retention — EraseContactMail, PruneMail

Spec §10.4 (erasure: rows deleted, HMAC tombstones so a re-drain never brings the mail back, `mail.erasure-completed`), §11.3 (retention: 180 days for the ledgers, 7 days for `probe_runs_seen`, the shared tables' periods), §11.1 (one replica prunes: `ExclusiveLock mail.retention`); contracts §6.2(c) "EraseContactMail", `PruneMail`, the `mail--conversation` consumer.

**Files:**
- Create: `v2/services/mail/src/application/use-cases/erase-contact-mail.use-case.ts`, `prune-mail.use-case.ts`
- Test: `v2/services/mail/src/application/use-cases/erase-contact-mail.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 6 (`ErasureTombstones`, `MailHasher.dedupKeyHashes`, the ledgers' `findForErasure` / `deleteByIds` / `prune`); `CONSUMED_EVENTS_RETENTION_MS`, `PROCESSED_COMMANDS_RETENTION_MS`, `AUDIT_LOG_RETENTION_MS` (plan 01a `@jeeta/persistence`); `ContactErasedSchema` data (`@jeeta/contracts`).
- Produces: `class EraseContactMailUseCase { execute(event: EventEnvelope<'conversation.contact-erased'>, consumer: string): Promise<UowOutcome<{ inbound: number; outbound: number; tombstones: number }>> }`; `class PruneMailUseCase { execute(): Promise<{ ran: boolean; outbound: number; inbound: number; probeRunsSeen: number }> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/mail/src/application/use-cases/erase-contact-mail.use-case.spec.ts`:

```ts
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import { ctx, mailWorld, runDispatchJobs, type MailWorld } from '../../../test/support/mail-world';
import { BUSINESS_ID, CONTACT_ADDRESS, mailboxRecord, PROBE_ADDRESS, rawMessage, sendCommand, TENANT } from '../../../test/support/fixtures';
import { EraseContactMailUseCase } from './erase-contact-mail.use-case';
import { PruneMailUseCase } from './prune-mail.use-case';

const ERASURE_ID = '0190a000-0000-7000-8000-0000000000e9';
const drain = (w: MailWorld) => w.sync.execute({ mailbox: mailboxRecord(), probeAddress: PROBE_ADDRESS, folder: 'INBOX', source: 'imap-sweep',
  session: w.reader.bareSession(), discoveredAt: w.clock.wallNow() });

function erased(inboundIds: string[], eventId = '0190a000-0000-7000-8000-0000000000e8'): EventEnvelope<'conversation.contact-erased', EventData<'conversation.contact-erased'>> {
  return { id: eventId, type: 'conversation.contact-erased', version: 1, occurredAt: '2026-10-02T00:10:00.000Z', tenantId: TENANT, correlationId: 'c-erase',
    causationId: null, actor: { kind: 'operator', id: '0190a000-0000-7000-8000-0000000000a6', stepUpAt: 1_790_000_000 },
    data: { erasureId: ERASURE_ID, contactId: '0190a000-0000-7000-8000-0000000000a8', channelAccountId: BUSINESS_ID, channel: 'EMAIL', mergedContactIds: [],
      conversationIds: [], inboundLedgerRefs: inboundIds.map((id) => ({ kind: 'inbound_item' as const, id })), requestedAt: '2026-10-02T00:10:00.000Z', reapplied: false } };
}

describe('EraseContactMailUseCase (spec §10.4)', () => {
  it('deletes the contact\'s inbound and outbound rows, writes tombstones, and the same mail is never forwarded again', async () => {
    const w = mailWorld();
    await drain(w);
    w.reader.inbox().add(rawMessage(), new Date('2026-10-01T23:59:00.000Z'));
    await drain(w);
    await w.send.execute(sendCommand(), ctx());
    await runDispatchJobs(w);
    const item = [...w.inbound.rows.values()][0];
    const erase = new EraseContactMailUseCase(w);
    const out = await erase.execute(erased([item?.id ?? '']), 'mail.conversation');
    expect(out).toEqual({ kind: 'ran', value: { inbound: 1, outbound: 1, tombstones: 1 } });
    expect(w.inbound.rows.size).toBe(0);
    expect(w.outbound.rows.size).toBe(0);
    expect(w.events.ofType('mail.erasure-completed').at(-1)?.data).toMatchObject({ erasureId: ERASURE_ID, inboundItemsDeleted: 1, outboundMailDeleted: 1 });
    expect(JSON.stringify(w.audit.entries())).not.toContain(CONTACT_ADDRESS);
    // a UIDVALIDITY reset re-examines the folder: the erased mail stays out
    w.reader.inbox().resetUidValidity(9);
    const before = w.events.ofType('mail.inbound-received').length;
    await drain(w);
    expect(w.events.ofType('mail.inbound-received')).toHaveLength(before);
    expect(w.inbound.rows.size).toBe(0);
  });

  it('applies an erasure event once (consumed_events dedupe)', async () => {
    const w = mailWorld();
    const erase = new EraseContactMailUseCase(w);
    await erase.execute(erased([]), 'mail.conversation');
    expect(await erase.execute(erased([]), 'mail.conversation')).toEqual({ kind: 'duplicate-event' });
  });
});

describe('PruneMailUseCase (spec §11.3 retention)', () => {
  it('deletes ledger rows older than the retention and keeps newer ones', async () => {
    const w = mailWorld();
    await drain(w);
    w.reader.inbox().add(rawMessage(), new Date('2026-10-01T23:59:00.000Z'));
    await drain(w);
    await w.send.execute(sendCommand(), ctx());
    const prune = new PruneMailUseCase(w);
    expect(await prune.execute()).toMatchObject({ ran: true, outbound: 0, inbound: 0 });
    await w.clock.advance(400 * 24 * 3_600_000);
    expect(await prune.execute()).toMatchObject({ ran: true, outbound: 1, inbound: 1 });
  });

  it('runs on one replica at a time (ExclusiveLock mail.retention)', async () => {
    const w = mailWorld();
    let inner: unknown;
    await w.lock.runExclusive('mail.retention', async () => { inner = await new PruneMailUseCase(w).execute(); });
    expect(inner).toMatchObject({ ran: false });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application/use-cases/erase-contact-mail`   Expected: FAIL with `Cannot find module './erase-contact-mail.use-case' from 'src/application/use-cases/erase-contact-mail.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/mail/src/application/use-cases/erase-contact-mail.use-case.ts`:

```ts
import type { UowOutcome } from '@jeeta/persistence';
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { MailDeps } from '../mail-deps';
import { eventFor } from '../support/events';

export type EraseContactMailDeps = Pick<MailDeps, 'uow' | 'clock' | 'ids' | 'inbound' | 'outbound' | 'tombstones' | 'hasher' | 'events' | 'audit'>;

/**
 * conversation.contact-erased (spec §10.4; contracts §6.2(c) "EraseContactMail", D144): one transaction with the inbox
 * claim. Seed rows = the event's inbound_item ledger refs + rows of its conversations; addresses = their From / To;
 * every inbound row from and outbound row to those addresses is deleted; one content-free tombstone per deleted inbound
 * item (HMAC of the dedup key) keeps the mailbox from bringing the mail back; suppressions stay (HMAC only).
 */
export class EraseContactMailUseCase {
  constructor(private readonly d: EraseContactMailDeps) {}

  execute(event: EventEnvelope<'conversation.contact-erased', EventData<'conversation.contact-erased'>>, consumer: string): Promise<UowOutcome<{ inbound: number; outbound: number; tombstones: number }>> {
    const data = event.data;
    const tenantId = event.tenantId;
    return this.d.uow.run(async (tx) => {
      const ids = data.inboundLedgerRefs.filter((r) => r.kind === 'inbound_item').map((r) => r.id);
      const seedIn = await this.d.inbound.findForErasure(tx, tenantId, { ids, conversationIds: data.conversationIds, addressNorms: [] });
      const seedOut = await this.d.outbound.findForErasure(tx, tenantId, { conversationIds: data.conversationIds, addressNorms: [] });
      const addresses = [...new Set([...seedIn.map((r) => r.fromAddressNorm), ...seedOut.map((r) => r.toAddressNorm)]
        .filter((a): a is string => a !== null && a.length > 0))];
      const allIn = new Map([...seedIn, ...(addresses.length ? await this.d.inbound.findForErasure(tx, tenantId, { ids: [], conversationIds: [], addressNorms: addresses }) : [])].map((r) => [r.id, r]));
      const allOut = new Map([...seedOut, ...(addresses.length ? await this.d.outbound.findForErasure(tx, tenantId, { conversationIds: [], addressNorms: addresses }) : [])].map((r) => [r.id, r]));
      const now = this.d.clock.wallNow();
      const tombstones = [...allIn.values()].map((r) => ({ tenantId, mailboxId: r.mailboxId,
        dedupKeyHash: this.d.hasher.dedupKeyHashes(r.dedupKey).current, erasureId: data.erasureId, at: now }));
      const written = tombstones.length ? await this.d.tombstones.write(tx, tombstones) : 0;
      const inbound = await this.d.inbound.deleteByIds(tx, tenantId, [...allIn.keys()]);
      const outbound = await this.d.outbound.deleteByIds(tx, tenantId, [...allOut.keys()]);
      await this.d.audit.append(tx, { id: this.d.ids.next(), tenantId, at: now, actor: event.actor, action: 'ERASURE_APPLIED',
        targetKind: 'erasure', targetId: data.erasureId, correlationId: event.correlationId,
        detail: { inboundItemsDeleted: inbound, outboundMailDeleted: outbound, tombstonesWritten: written } });
      await this.d.events.emit(tx, [eventFor(this.d, { tenantId, actor: { kind: 'service', id: 'mail' }, correlationId: event.correlationId,
        causationId: event.id }, 'mail.erasure-completed', { erasureId: data.erasureId, contactId: data.contactId,
        inboundItemsDeleted: inbound, outboundMailDeleted: outbound, tombstonesWritten: written })]);
      return { inbound, outbound, tombstones: written };
    }, { dedupe: { tenantId, consumer, eventId: event.id, eventType: event.type } });
  }
}
```

`v2/services/mail/src/application/use-cases/prune-mail.use-case.ts`:

```ts
import { AUDIT_LOG_RETENTION_MS, CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS } from '@jeeta/persistence';
import { MAIL_LIMITS } from '../../domain/mail-limits';
import type { MailDeps } from '../mail-deps';

/** Ticker `mail.retention`, hourly under ExclusiveLock `mail.retention` (spec §11.3; contracts §6.2(b) "Retention"). */
export class PruneMailUseCase {
  constructor(private readonly d: Pick<MailDeps, 'clock' | 'lock' | 'inbound' | 'outbound' | 'probeRunsSeen' | 'audit' | 'consumed' | 'processed' | 'settings'>) {}

  async execute(): Promise<{ ran: boolean; outbound: number; inbound: number; probeRunsSeen: number }> {
    const counts = { outbound: 0, inbound: 0, probeRunsSeen: 0 };
    const r = await this.d.lock.runExclusive('mail.retention', async () => {
      const now = this.d.clock.wallNow().getTime();
      const tenantId = this.d.settings.tenantId;
      counts.outbound = await this.d.outbound.prune(new Date(now - MAIL_LIMITS.ledgerRetentionMs));
      counts.inbound = await this.d.inbound.prune(new Date(now - MAIL_LIMITS.ledgerRetentionMs));
      counts.probeRunsSeen = await this.d.probeRunsSeen.prune(new Date(now - MAIL_LIMITS.probeRunsSeenRetentionMs));
      await this.d.consumed.prune(tenantId, new Date(now - CONSUMED_EVENTS_RETENTION_MS));
      await this.d.processed.prune(tenantId, new Date(now - PROCESSED_COMMANDS_RETENTION_MS));
      await this.d.audit.prune(tenantId, new Date(now - AUDIT_LOG_RETENTION_MS));
    });
    return { ran: r === 'ran', ...counts };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/application && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json && pnpm exec eslint services/mail/src services/mail/test`   Expected: PASS, 8 suites, 72 tests; `tsc` and `eslint` print nothing.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/application/use-cases
git commit -m "feat(v2-mail): contact erasure with tombstones and the retention job"
```

---
