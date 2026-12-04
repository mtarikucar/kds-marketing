# Jeeta v2 Mail Service (06, part 1 of 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `mail` service — mailbox connect/verify/pause/recover, the inbound line (one held IMAP connection per business mailbox, watcher state machine, NOOP proof, 60 s sweep, `SyncFolder`, `ExamineMessage`, dedup, identity and probe-marker rules, bounce handling, quarantine) and the outbound line (`SendMail` gates, ledger before dispatch, deterministic Message-ID, thread headers, two-step SMTP transport behind the send-permit fence, typed results, `cancel-send`, `send-status`) — with its heartbeat, health endpoints, retention, erasure consumer, and the channel-gateway contract suite passing against the real service.

**Architecture:** Hexagonal: `domain/` (pure rules, partly lifted from v1 as copies), `application/` (use cases over ports, tested with in-memory fakes), `adapters/` (Prisma 7 on PostgreSQL 16, nodemailer `SMTPConnection`, imapflow, mailparser, NATS through `@jeeta/bus`), and one composition root (`configureMailApp`). Every write goes through the transactional outbox; every command is idempotent through `processed_commands`; the conversation service decides, mail only carries (spec §7.2, §7.3).

**Tech Stack:** Node 24.21.0, TypeScript 6.0.3, pnpm 12.8.1 (catalog), NestJS 11.2.7 (HTTP edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, PostgreSQL 16.15, zod 4.6.5, Jest 30.5.2 + `@swc/jest`, ESLint 10.11.0 + typescript-eslint 8.71.0, nodemailer 8.0.11 + `@types/nodemailer` 7.0.11 and imapflow 2.0.0 (catalog pins of plan 01c), mailparser 3.9.23 + `@types/mailparser` 3.4.6 (new pins of this plan), GreenMail (the image digest pinned by plan 01b in `TEST_IMAGES.greenmail`).

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §6.1–§6.4, §7.2, §7.3 "Kanal sözleşmesi" and "Gönderim çiti", §8.1, §8.4 (mail's part), §9.1 (mail rows), §9.2, §9.5, §10.2, §10.4, §11.2, §11.3, §12.1, §13.1, §13.2, Ek A rows "mail (giden)" and "mail (gelen)") and
`docs/v2/contracts.md`

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (all three finished: the workspace and every `@jeeta/*` library, `v2/deploy/compose/compose.yaml` with `postgres`, `nats`, `nats-provision`, the database and role `v2_mail`, the `jeeta-migrate-down` / `jeeta-migration-roundtrip` CLIs, the test kit with its GreenMail rig and `describeChannelGatewayContract`, the CI lanes). Plan 02 (`2026-10-02-jeeta-v2-02-auth-service.md`) is not needed; this plan copies its package, Dockerfile and compose shapes.

> **This plan is split in three files** (PLAN-RULES 18; one file would be about 12,400 lines): this file (part 1) holds the global sections and Tasks 1–5; `2026-10-02-jeeta-v2-06-mail-service-part-2.md` holds Tasks 6–11; `2026-10-02-jeeta-v2-06-mail-service-part-3.md` holds Tasks 12–23. Execute them in that order.


## Global Constraints

- Branch `feat/v2-06-mail-service`; commits are plain conventional commits with scope `v2-mail`; no AI/Claude trailer, marker or co-author line in any commit, PR or branch name; never commit on `main`.
- Every command below runs from `v2/` unless the step says "from the repository root". `pnpm --filter @jeeta/mail exec <command>` runs `<command>` inside `v2/services/mail`.
- Versions only from the catalog of `v2/pnpm-workspace.yaml` (`catalog:` / `workspace:*` in `package.json`); new pins of this plan: `mailparser` 3.9.23 and `@types/mailparser` 3.4.6 (`nodemailer`, `@types/nodemailer` and `imapflow` are plan 01c's catalog pins).
- `domain/` and `application/` import nothing but `@jeeta/kernel`, `@jeeta/contracts` (root entry), the port packages `@jeeta/bus` / `@jeeta/persistence` (types), and their own files: no NestJS, Prisma, nodemailer, imapflow, mailparser, `node:*`, `Buffer`, `process`, `setTimeout`, `Date.now()`, `new Date()` (contracts §3.9; Task 20 enforces it).
- One held IMAP connection per ACTIVE BUSINESS mailbox; a PROBE row never gets an IMAP connection (spec §13.2 rule 12). EXAMINE (read-only) and `BODY.PEEK` only: `\Seen` never changes.
- NOOP every 30 s with a 10 s timeout; a failed NOOP closes the session at once; sweep every 60 s; login ladder 1 min → 60 min with a 6 h ceiling after a credential rejection; network ladder 1 s → 5 min; at most 12 IMAP logins per mailbox per hour, whatever the cause (spec §7.2; `MAIL_LIMITS` of contracts §6.2(a)).
- Send gate: one recipient, no CR/LF/NUL, text ≤ 20,000 code points, mailbox not paused, suppression rules of the `CONVERSATIONAL` class, rate 10 per minute and 120 per hour per mailbox as sliding windows; the rate gate delays (`FAILED{retriable:true, RATE_LIMITED, retryAfterMs}`), it never refuses.
- The ledger row is opened before anything is dispatched; one row per `turnId`; a new attempt reuses the row and its Message-ID `<outbound_mail.id>@<from-domain>`; `References` = root + the last 19 (≤ 20); the reply is `text/plain; charset=UTF-8`; an AI turn carries `Auto-Submitted: auto-replied`.
- The fence before every transmission: `SendsHaltedPort` (direct KV get), then `SendPermitPort` (`v2.conversation.q.send-permit`, 2 s budget); a permit is good for 5 s, older → ask again; deny / timeout / halted / unreadable → nothing is sent. One attempt has a 45 s deadline (`MAIL_LIMITS.attemptDeadlineMs`).
- Outcomes are typed by the SMTP phase reached; an attempt whose envelope was accepted and whose body may have gone out is `UNCONFIRMED` and is never retried by mail; it becomes `SENT` only when a later inbound mail cites its Message-ID (spec §7.2 step 8).
- Every mutation writes its events through the transactional outbox in the same transaction; every command is idempotent through `processed_commands`; every consumer dedupes through `consumed_events` (spec §6.3).
- Migrations are reversible pairs `prisma/migrations/<ts>_<name>/{migration.sql,down.sql}`, idempotent both ways, proven up → down → down → up on PostgreSQL 16 (owner's rule; spec §11.2).
- Retention: `outbound_mail` and `inbound_items` 180 days, `probe_runs_seen` 7 days, plus the shared tables' periods of contracts §3.4 (spec §11.3).
- Heartbeat every second from memory only (spec §9.2); health endpoints `GET /health/live`, `/health/ready`, `/metrics` on `127.0.0.1:4120`; container uid 10120, `stop_grace_period` 55 s (contracts §9.5).
- The repository is public: test data uses `example.com` / `example.org` / `example.net` addresses only, no real phone number, customer text or screenshot.

## Review Focus

1. **A mail that may have reached the customer is never sent twice** — `outcome-unknown` (no reply after the body) settles `UNCONFIRMED`, a duplicate job and a new attempt of that turn transmit nothing (Task 7 `dispatch-mail.use-case.spec.ts` "settles UNCONFIRMED … never transmits that turn again"; Task 14 `smtp-transport.contract.spec.ts` "no answer after the body → outcome-unknown").
2. **No transmission without a fresh permit** — permit deny, permit timeout, halted sends, an unreadable halt flag, a cancel landing during the permit question, and a permit older than 5 s that is then denied all give zero SMTP transmissions (Task 7 `dispatch-mail.use-case.spec.ts`, the `it.each` "transmits nothing when …" and the two cases after it).
3. **One customer mail becomes one turn** — the same message seen again by IDLE, sweep, reconnect, a second copy under another uid, a UIDVALIDITY reset, or a mail without Message-ID is forwarded exactly once (Task 8 `examine-message.use-case.spec.ts` "records the same Message-ID under a second uid as a duplicate", "dedups a mail without Message-ID"; Task 9 `sync-folder.use-case.spec.ts` "CONTINUE: a re-drain …" and "UIDVALIDITY_RESET …"; Task 12 `inbound-ledger.pg.contract.spec.ts` "… a third copy as duplicates" against Postgres).
4. **A forged bounce cannot silence a customer** — a delivery report suppresses an address only when it cites a Message-ID we sent to that same address (or we mailed the address within 30 days); a report naming a stranger, or citing an unknown id, suppresses nobody (Task 8 `examine-message.use-case.spec.ts` "suppresses nobody for a bounce naming an address we never mailed").
5. **A rejected password does not lock the account** — a credential rejection climbs the login ladder to the 6 h ceiling, clears `verifiedAt`, and no mailbox is ever logged into more than 12 times an hour; a dropped session reconnects on the network ladder, never at once (Task 16 `watcher.spec.ts` "a credential rejection climbs the login ladder …", "never logs in more than 12 times an hour …", "a connection the server closes during IDLE …").

## Contract additions

The following go into `docs/v2/contracts.md` in this exact form (Task 1 Step 1 applies A7 and A8; every other addition is applied by the task named in brackets, in the same commit as the code that needs it). A1–A12 were merged into `docs/v2/contracts.md` on 2026-10-03 (A7 as D82 and §9.2's `createPrismaClient(connectionString, { max, schema? })`, the 512 → 998 cap as D291); a step that applies an addition the document already carries changes nothing there. A13 is new. The spec wins where spec and contracts disagree; the disagreements are listed at the end.

**A1 — §6.2(e) `OutboundLedger`: `rateWindow` replaces `countQueuedSince`, and the gate's own delays are not counted** [Task 6]. Replace the line `countQueuedSince(tx: TxHandle, tenantId: string, mailboxId: string, since: Date, exceptId: string): Promise<number>;` with:

```ts
  /** The send rate gate (spec §7.2 step 2, sliding windows): rows of this mailbox queued at or after `since`, REFUSED and
   *  CANCELLED rows, rows settled FAILED / RATE_LIMITED (the gate's own delays: nothing was spent) and `exceptId`
   *  excluded, and the oldest counted queuedAt (retryAfterMs = oldest + window − now). */
  rateWindow(tx: TxHandle, tenantId: string, mailboxId: string, since: Date, exceptId: string): Promise<{ count: number; oldestQueuedAt: Date | null }>;
```

and in §6.2(c) "SendMail" step 5.4 replace "the row being queued not counted, `REFUSED`/`CANCELLED` rows not counted" with "the row being queued not counted, `REFUSED`/`CANCELLED` rows and rows settled `FAILED`/`RATE_LIMITED` not counted (a held-back reply counted as a send would keep the window full for as long as replies keep arriving: none would ever leave)"; in §6.2(c) `MailboxHealthView.outbound.failureStreak` and `queuedLastMinute` / `queuedLastHour` follow the same rule (a gate delay is neither a send nor a failure).

**A2 — §6.2(e) new port `probe-marker-key-store.port.ts`** [Task 6] (the writer of `probe_marker_keys`, D154):

```ts
export interface ProbeMarkerKeyStore {
  /** Replaces the stored ring: kids not in `keys` are deleted, `activeKid` becomes the only active row; each key is
   *  sealed with SecretAad { service: 'mail', table: 'probe_marker_keys', column: 'sealed', rowId: kid }. */
  replaceRing(tx: TxHandle, tenantId: string, ring: { activeKid: string; keys: ReadonlyArray<{ kid: string; keyBase64: string }> }, at: Date):
    Promise<{ activeKid: string; storedKids: string[] }>;
}
```

**A3 — §6.2(e) `MailTransport.sessionOpen`** [Task 6]: append to the interface `sessionOpen(mailboxId: string): boolean;   // an authenticated session is held (MailboxHealthView.smtp.sessionOpen); memory only`.

**A4 — §6.2(e) new port `server-check-board.port.ts`** [Task 6] (the last K2 results per mailbox, read by the heartbeat and `v2.mail.q.mailbox-health` without IO, spec §9.2):

```ts
export type BoardKind = 'smtp-reachable' | 'smtp-auth' | 'imap-verify';
export interface BoardEntry extends ServerCheck { checkedAt: Date }
export interface ServerCheckBoard {
  record(mailboxId: string, kind: BoardKind, check: ServerCheck, at: Date): void;
  latest(mailboxId: string, kind: BoardKind): BoardEntry | null;
  forget(mailboxId: string): void;
}
```

**A5 — §9.3 "Use-case context type"** [Task 6]: the interface becomes `export interface UseCaseContext { tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey; command?: CommandKey; stepUpAt?: number | null }` — `command` is the `processed_commands` key the handler got from `RpcCall.command` (recorded in the same transaction as the effect, spec §6.3), `stepUpAt` the checked step-up time written into the audit row.

**A6 — §6.2(e) `InboundLedger.findByReplayKey`** [Task 6]: append `findByReplayKey(tenantId: string, mailboxId: string, folder: string, uidValidity: number, uid: number): Promise<InboundItemRecord | null>;   // a re-drain passes a terminal item without fetching it again`.

**A7 — §11 b.6 / §3.8 `createPrismaClient` takes the schema** [Task 1]: every service's `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` passes `{ schema }` as the second argument of `new PrismaPg({ connectionString, max }, options)` when given (the shape of plan 02 and of contracts §9.2, D82; tests call `createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema })`). Prisma 7 qualifies every generated query with a schema name (`"public"` unless the adapter's `schema` option says otherwise), so `TestSchema.runtimeUrl`'s `search_path` does not move Prisma's queries (proven while writing this plan: without the option every query hit `public.<table>`); the contract lane passes `TestSchema.schema`. Production leaves it unset (one database per service, schema `public`).

**A8 — §11.2 (a) toolchain rows and §11.6 "Pinning"** [Task 1]: insert after the line that starts with `| typescript-eslint | **8.71.0** |`:

```markdown
| mailparser | **3.9.23** | mail `MailparserParser` (the only importer, `adapters/outbound/parser/`) | the version v1 runs |
| @types/mailparser | 3.4.6 | mail dev | |
```

(`@types/nodemailer` 7.0.11 is not a row of this plan: plan 01c pins it with `nodemailer` and `imapflow`, contracts §11 (a).)

and in §11.6 "Pinning" replace `plan **06** `mailparser`` with `plan **06** `mailparser` 3.9.23 — done`.

**A9 — §6.2(c) use-case list and tickers** [Tasks 10, 17, 18]: the list reads `check-smtp` (one class, `CheckSmtpUseCase` with `reachability()` and `authIfDue()`, instead of `check-smtp-reachability` + `check-smtp-auth`), `pause-mailbox` (with `pause()` and `resume()`, instead of a separate `resume-mailbox`), plus `set-probe-marker-keys`, `mailbox-queries` (`v2.mail.q.mailboxes` / `mailbox-health` / `ledger`), `inbound-retry` (the `mail.inbound-retry` job); `redrive-dead-letter` is served by `MessageBus.serveDlqRedrive()` of plan 01b and has no mail use case. Two tickers are added to the table: `mail.health-sample` (1 s: refreshes the per-mailbox snapshot the memory checks read) and `mail.smtp-idle` (60 s: closes SMTP sessions idle ≥ `smtpIdleCloseMs`).

**A10 — §6.2(e) `MailTransport.prepare` doc** [Task 6]: "or a NOOP liveness check of the reusable session" becomes "or an RSET liveness check of the reusable session" — nodemailer's `SMTPConnection` has no NOOP call; RSET is its only side-effect-free command (proven in Task 14 against GreenMail).

**A11 — §9.3 file layout, mail rows** [Tasks 3, 12, 14, 18]: the RFC 822 builder lives in `adapters/outbound/smtp/rfc822.ts` (base64 needs `Buffer`, which `domain/` may not use); the mailparser adapter in `adapters/outbound/parser/`; all `v2.mail.cmd.*` / `v2.mail.q.*` responders in one file `adapters/inbound/bus/mail-rpc.handlers.ts`; the Postgres adapters `PgOutboundLedger`, `PgInboundLedger`, `PgProbeRunsSeen` take `(prisma, tenantId)` so their tenant-less `prune(before)` stays tenant-scoped (fitness rule 6).

**A12 — §6.2(c) `SyncFolder` batches** [Task 9]: only `CONTINUE` drains in batches of 50; `FIRST_CONNECT` and `UIDVALIDITY_RESET` take their whole `SINCE` window in one drain (no cursor exists yet; a stopped drain is simply redone).

**A13 — §6.2(e) new port `mailbox-state-sink.port.ts`, and the watcher's transitions in §6.2(c) "IMAP watcher"** [Task 16] (spec §7.2 bus surface: `mailbox-state-changed`; contracts `MAILBOX_STATE_CHANGES` `LANE_DOWN`, `LANE_UP`, `VERIFY_FAILED` had no writer). Append to the §6.2(e) port block, after `server-check-board.port.ts`:

```ts
// ── mailbox-state-sink.port.ts — the IMAP watcher's receive-lane transitions, written as mail.mailbox-state-changed
//    memory first (spec §6.4, §7.2; plan 06 A13) ──
export interface MailboxStateTransition {
  tenantId: string; mailboxId: string; change: 'LANE_DOWN' | 'LANE_UP' | 'VERIFY_FAILED';
  reason: MailboxLaneReason | null; paused: boolean; verified: boolean; at: Date;
}
export interface MailboxStateSink {
  /** Returns at once, never throws; each transition is written in order in one unit of work with its outbox event
   *  (VERIFY_FAILED also clears mailboxes.verifiedAt there); unwritten ones wait in memory (at most 50, oldest dropped). */
  record(t: MailboxStateTransition): void;
  flush(): Promise<void>;   // called by the 1 s mail.watchers reconciliation
  pending(): number;
}
```

and in §6.2(c) "IMAP watcher" add: "The watcher reports a change of the receive lane — `LANE_DOWN` when it is recorded down (any `MailboxLaneReason`, `LOGIN_CAP` included) after being up or never recorded, `LANE_UP` when it is recorded up after being down — and `VERIFY_FAILED` when a credential rejection clears `verifiedAt`, each through `MailboxStateSink` as `mail.mailbox-state-changed` with `lane: 'receive'`; a lane that stays down through the ladder is reported once; `status` follows the rule of `MailboxStateChangedSchema` (a down send lane makes `LANE_UP` `DEGRADED`)."

Disagreements recorded (the spec wins, and the plan follows it):
- Spec §7.2 says the reply carries "the last 20" message ids in `References`; v1 (and this plan) keep the root plus the last 19, which is ≤ 20 and keeps the thread root (contracts `MAIL_LIMITS.referencesMax: 20`).
- Contracts Ek A says `smtp-autodiscover.ts` is lifted; no v2 use case calls it (connect-mailbox takes explicit hosts), so it is not lifted here.
- v1 invariant M-36 caps inbound text at 8,000 characters; contracts `ChannelInboundEnvelope.text` allows 100,000 (`MAIL_LIMITS.maxForwardTextChars`). This plan follows the contracts value.
- Probe acceptance condition 5 (DKIM/DMARC `pass`): contracts §6.2(c) "ExamineMessage" step 7 still sets `dkimOrDmarcPass` to `false` while `mailboxes.authResultsPresent` is not `true`; the spec (§7.2 "Prob işareti", 2026-10-03) reads the verdict from the probe mail's **own** topmost `Authentication-Results` line, and the flag "bu başlıktan güncellenir; prob kabulü bayrağın eski değerine bağlı değildir". This plan follows the spec (Task 8 `probeCheck`): the flag is refreshed from the probe mail as a side effect (`AUTH_RESULTS_CHANGED` on a flip, D139) and feeds only the identity rule of step 11 — read as the transaction leaves it — and the console warning. The contracts patch that brings §6.2(c) step 7 and D139 to this wording is applied in parallel; until it lands, this bullet is the record.
- Resolved by D291 (contracts §4.3 now allows 998 characters for every `externalMessageId`, the length of a header line, so D35's dedup key always fits). The plan keeps one guard: a mail whose envelope the schema still refuses (a Message-ID longer than 998 characters from a server that does not enforce the line limit) is a deterministic item error — counted, quarantined at the 4th drain, `lastErrorCode: 'ENVELOPE_INVALID'` (Task 8) — so one such mail can never stop every later drain at its uid.

---

## File map

All paths are under `v2/services/mail/` unless they start with `v2/` or `docs/`.

| File | Responsibility |
|---|---|
| `package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs` | the package, its type-check/build pair, the unit lane and the contract lane (Postgres + GreenMail) |
| `v2/pnpm-workspace.yaml`, `v2/pnpm-lock.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `docs/v2/contracts.md` | the new pins (A8), the project references, the contract additions A1–A13 |
| `prisma.config.ts`, `prisma/schema.prisma`, `prisma/migrations/migration_lock.toml`, `prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}` | Prisma 7 config (URL from `DATABASE_URL` or `DATABASE_URL_FILE`), the §6.2(b) models + §3.4.1 shared models, the reversible baseline |
| `src/domain/mail-limits.ts` (+ `.spec.ts`) | every mail number of contracts §6.2(a), copied verbatim |
| `src/domain/outbound/email-message-id.ts`, `smtp-error.ts` (+ specs) | lifted from v1: Message-ID mint/normalise, SMTP error classification |
| `src/domain/outbound/threading.ts`, `send-gates.ts`, `probe-echo.ts` (+ specs) | reply subject and References cap; the send gates of spec §7.2 step 2 incl. the sliding rate windows; the `X-Jeeta-Probe-Echo` header |
| `src/domain/inbound/inbound-mail.types.ts`, `mail-classify.ts`, `mail-auth.ts`, `email-reply-text.ts`, `delivery-report.ts`, `dsn-provenance.ts` (+ lifted specs) | lifted from v1: RawMail, classification, Authentication-Results, quote stripping, DSN/ARF parsing, bounce corroboration behind `ProvenanceLookup` |
| `src/domain/inbound/dedup-key.ts`, `identity.ts`, `sync-plan.ts` (+ specs) | the dedup key (Message-ID or `syn:` SHA-256), the automation code of the identity rule, the three `SyncFolder` modes |
| `src/domain/mailbox/imap-target.ts` (lifted), `mail-host-guard.ts`, `ladders.ts` (+ specs) | IMAP connect options and error classes; the SSRF host guard; login/network ladders, 12 logins/h budget, imap-session state |
| `src/application/use-case-context.ts`, `mail-deps.ts` | `UseCaseContext` (A5); `MailSettings` and the `MailDeps` port bag |
| `src/application/ports/*.port.ts` (22 files) | the ports of contracts §6.2(e) plus A1–A4, A6, A13 |
| `src/application/support/{unit-of-work,keyed-mutex,ledger-wire,events,settlement,mailbox-view,server-verification,mailbox-state-writer}.ts` | `inUnitOfWork`, the per-mailbox mutex, row → wire mapping, event building, transport result → settlement, mailbox view, the save-time SMTP AUTH + IMAP LOGIN proof, the memory-first writer of the watcher's `mail.mailbox-state-changed` (A13) |
| `src/application/use-cases/send-mail`, `cancel-send`, `get-send-status`, `dispatch-mail`, `recover-dispatching` `.use-case.ts` (+ 2 specs) | the outbound line (spec §7.2 steps 1–9) |
| `src/application/use-cases/examine-message`, `promote-unconfirmed`, `record-delivery-report` `.use-case.ts` (+ spec) | one inbound item to exactly one ledger state |
| `src/application/use-cases/sync-folder`, `reconcile-forwarding`, `ack-ingested-turn`, `retry-inbound-item`, `inbound-retry` `.use-case.ts` (+ 2 specs) | drains, the source-ledger reconciler, the turn-ingested ack, operator and job retries |
| `src/application/use-cases/connect-mailbox`, `update-mailbox`, `verify-mailbox`, `pause-mailbox`, `recover-mailbox`, `set-probe-marker-keys`, `mailbox-queries`, `check-smtp` `.use-case.ts` (+ 2 specs) | mailbox administration, queries and K2 checks |
| `src/application/use-cases/erase-contact-mail`, `prune-mail` `.use-case.ts` (+ spec) | erasure with tombstones (spec §10.4); retention (spec §11.3) |
| `src/adapters/outbound/persistence/{prisma-client,tx}.ts`, `*.pg.ts` (10 files) | the Prisma client (A7), transaction helpers, one Postgres adapter per repository port |
| `src/adapters/outbound/crypto/*.adapter.ts`, `bus/*.adapter.ts`, `dns/*.adapter.ts`, `memory/*.adapter.ts` (+ specs) | HMAC ring, probe-marker verifier, send fence over the bus, hop marks, node:dns, the in-memory check board |
| `src/adapters/outbound/smtp/{address-list,rfc822,smtp-transport.adapter,smtp-prober.adapter}.ts` (+ `rfc822.spec.ts`) | nodemailer's `addressparser` behind `parseAddressList` (nodemailer's one import site, contracts §3.9); the text/plain RFC 822 builder; the two-step SMTP transport; the K2 prober |
| `src/adapters/outbound/imap/imap-session.adapter.ts` | the only `new ImapFlow(` |
| `src/adapters/outbound/parser/mailparser.adapter.ts` (+ lifted `raw-mail.spec.ts`) | mailparser → `RawMail` (address headers through `../smtp/address-list.ts`) |
| `src/adapters/inbound/imap/watcher.ts` (+ spec) | the watcher state machine and its supervisor (the `WatcherRegistry`); its receive-lane transitions go to `MailboxStateSink` (A13) |
| `src/adapters/inbound/health/mail-checks.ts`, `schedule/mail-tickers.ts` (+ specs) | the heartbeat checks of contracts §6.2(f); the tickers of §6.2(c) |
| `src/adapters/inbound/bus/{reply,mail-rpc.handlers,conversation--mail.consumer}.ts`, `jobs/mail-jobs.ts` (+ specs) | RPC responders, the `mail--conversation` consumer, the job handlers |
| `src/composition/{config,wiring,app.module,main}.ts` | env schema (contracts §6.2(a) verbatim), the composition root, the NestJS edge, the process entry |
| `test/fakes/*.fake.ts` (19 files) | one in-memory fake or scripted double per port |
| `test/support/{fixtures,mail-world,pg-lane,scripted-smtp-server,mail-app-rig,controllable-transport,greenmail-mailbox}.ts` | fixtures, the application-test world, the Postgres lane, the scripted TLS SMTP server, the in-process service rig, the gateway harness transport, the BUSINESS mailbox on GreenMail |
| `test/contracts/harness.ts`, `*.contract.ts` (3), `*.memory.spec.ts` (10), `*.pg.contract.spec.ts` (10) | one repository contract suite per port, run in memory and on Postgres |
| `test/contracts/smtp-transport.contract.spec.ts`, `imap-session.contract.spec.ts`, `channel-gateway.contract.spec.ts` | adapters against GreenMail and the scripted server; the laws of contracts §4.5 against the composed service |
| `test/component/mail.component.spec.ts`, `test/arch/mail-architecture.spec.ts` | the whole service in one process; the fitness rules |
| `test/component/mail-loop.component.spec.ts`, `test/component/probe-mailbox-no-imap.component.spec.ts` | the plan's goal end to end against GreenMail (in → forward once → reply in the same thread, twice); spec §13.2 rule 12 at run time (contracts §3.9 row 12) |
| `Dockerfile`, `v2/deploy/compose/compose.yaml`, `v2/deploy/env/mail.env.example` | `runtime` and `migrate` images; the `mail` and `mail-migrate` services (§9.5); the env template (fitness rule 10) |
### Task 1: The mail package, its pins, the schema and the reversible baseline

Spec §6.2 (one database per service), §11.2 (reversible pairs, three gates), §12.1; contracts §6.2(a) (env, limits), §6.2(b) (tables), §3.4.1 (shared tables), §9.2, D46.

**Files:**
- Modify: `v2/pnpm-workspace.yaml`, `docs/v2/contracts.md` (A7, A8), `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Create: `v2/services/mail/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs`, `prisma.config.ts`
- Create: `v2/services/mail/prisma/schema.prisma`, `prisma/migrations/migration_lock.toml`, `prisma/migrations/20261002000000_baseline/migration.sql`, `prisma/migrations/20261002000000_baseline/down.sql`
- Create: `v2/services/mail/src/domain/mail-limits.ts` (copied block), `src/adapters/outbound/persistence/prisma-client.ts`, `src/composition/config.ts` (copied block), `v2/deploy/env/mail.env.example`
- Test: `v2/services/mail/src/domain/mail-limits.spec.ts`

**Interfaces:**
- Consumes: the catalog entries `nodemailer` (8.0.11), `@types/nodemailer` (7.0.11) and `imapflow` (2.0.0) from plan 01c; the `jeeta-migrate-down` / `jeeta-migration-roundtrip` bins from plan 01b; `BaseEnvSchema`, `DatabaseEnvSchema` from plan 01b `v2/libs/platform/src/index.ts`; `../../jest.base.cjs` and `../../tsconfig.base.json` from plan 01a.
- Produces: package `@jeeta/mail`; `MAIL_LIMITS` (`src/domain/mail-limits.ts`); `MailEnvSchema`, `type MailEnv` (`src/composition/config.ts`); `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (`src/adapters/outbound/persistence/prisma-client.ts`); the generated client in `src/adapters/outbound/persistence/generated` (git-ignored by plan 01a's `**/generated/` rule).

- [ ] **Step 1: Branch, pins, package and the failing test**

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-06-mail-service
```

In `v2/pnpm-workspace.yaml`, append to the end of the `catalog:` map (directly above the `allowBuilds:` key, two-space indent like the other entries); `nodemailer`, `@types/nodemailer` and `imapflow` are already there (plan 01c):

```yaml
  # mail service (plan 06): the versions v1 runs
  mailparser: 3.9.23
  '@types/mailparser': 3.4.6
```

Apply A8 and A7 of "Contract additions" to `docs/v2/contracts.md` exactly as written there.

`v2/services/mail/package.json`:

```json
{
  "name": "@jeeta/mail",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/composition/main.js",
  "files": ["dist", "prisma", "prisma.config.ts"],
  "scripts": {
    "start": "node dist/composition/main.js",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand",
    "prisma:generate": "prisma generate --config prisma.config.ts",
    "migrate:up": "prisma migrate deploy --config prisma.config.ts",
    "migrate:down": "jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL"
  },
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/crypto": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "imapflow": "catalog:",
    "mailparser": "catalog:",
    "nodemailer": "catalog:",
    "pg": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@types/mailparser": "catalog:",
    "@types/nodemailer": "catalog:",
    "@types/pg": "catalog:",
    "prisma": "catalog:"
  }
}
```

`v2/services/mail/tsconfig.json` (type-check: sources, tests, `prisma.config.ts`):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/mail.tsbuildinfo",
    "types": ["node", "jest"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/crypto/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/mail/tsconfig.build.json` (emit; tests excluded):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/crypto/tsconfig.build.json" }
  ]
}
```

`v2/services/mail/jest.config.cjs`:

```js
/** Unit lane (domain, application with in-memory fakes, pure adapters, the watcher on fakes, the architecture test): no
 *  infrastructure. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'mail:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.memory.spec.ts', '<rootDir>/test/arch/**/*.spec.ts'],
};
```

`v2/services/mail/jest.contract.config.cjs`:

```js
/** Contract lane: real PostgreSQL and GreenMail through @jeeta/test-kit (the scripted SMTP server needs the openssl CLI).
 *  Fails (never skips) when they are missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'mail:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts', '<rootDir>/test/component/**/*.component.spec.ts'],
  testTimeout: 120_000,
};
```

In `v2/tsconfig.json` add `{ "path": "services/mail" }` to `references`; in `v2/tsconfig.build.json` add `{ "path": "services/mail/tsconfig.build.json" }`. Then `pnpm install` (exit 0; the lock file gains `mailparser@3.9.23` and `@types/mailparser@3.4.6`) and `pnpm check:catalog` (`catalog check OK`).

`v2/services/mail/src/domain/mail-limits.spec.ts`:

```ts
import { MAIL_LIMITS } from './mail-limits';

// Exercises the block copied verbatim from contracts §6.2(a): the numbers the spec states in words (spec §7.2, §9.1, §11.3).
describe('MAIL_LIMITS (contracts §6.2(a))', () => {
  it('holds the send-line numbers of spec §7.2', () => {
    expect(MAIL_LIMITS).toMatchObject({ sendsPerMinute: 10, sendsPerHour: 120, attemptDeadlineMs: 45_000, referencesMax: 20, smtpIdleCloseMs: 600_000 });
  });

  it('holds the receive-line numbers: NOOP 30 s / 10 s, sweep 60 s, batches of 50, 12 IMAP logins an hour', () => {
    expect(MAIL_LIMITS).toMatchObject({ noopIntervalMs: 30_000, noopTimeoutMs: 10_000, sweepIntervalMs: 60_000, drainBatch: 50, maxLoginsPerHour: 12,
      itemMaxDeterministicFailures: 4, firstConnectLookbackMs: 86_400_000 });
  });

  it('holds the ladders (1 min → 60 min, 6 h after a credential rejection; 1 s → 5 min) and the retention periods', () => {
    expect(MAIL_LIMITS.loginLadder).toEqual({ baseMs: 60_000, ceilingMs: 3_600_000, authCeilingMs: 21_600_000 });
    expect(MAIL_LIMITS.networkLadder).toEqual({ baseMs: 1_000, ceilingMs: 300_000 });
    expect(MAIL_LIMITS.ledgerRetentionMs).toBe(180 * 86_400_000);
    expect(MAIL_LIMITS.forwardRepublishDelaysMs).toEqual([120_000, 600_000, 1_800_000, 3_600_000, 7_200_000]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/mail-limits.spec.ts`   Expected: FAIL with `Cannot find module './mail-limits' from 'src/domain/mail-limits.spec.ts'`.

- [ ] **Step 3: Implement**

Copy the `ts` block of `docs/v2/contracts.md` §6.2(a) whose first line is `// v2/services/mail/src/domain/mail-limits.ts` verbatim into `v2/services/mail/src/domain/mail-limits.ts`, and the `ts` block whose first line is `// v2/services/mail/src/composition/config.ts` verbatim into `v2/services/mail/src/composition/config.ts`.

`v2/services/mail/prisma.config.ts`:

```ts
import { readFileSync } from 'node:fs';
import { defineConfig } from 'prisma/config';

// Prisma 7 does not load .env files. DATABASE_URL, or the file named by DATABASE_URL_FILE (secrets are files,
// contracts D61, §9.2), is needed by migrate deploy / migrate diff; SHADOW_DATABASE_URL only for authoring and the
// parity gate. Both optional here so `prisma generate` runs without a database (§11 e.9). Same shape as plan 02's.
const fromFile = (name: string): string | undefined => {
  const file = process.env[`${name}_FILE`];
  return file ? readFileSync(file, 'utf8').trim() : undefined;
};
const url = process.env['DATABASE_URL'] ?? fromFile('DATABASE_URL');
const shadowDatabaseUrl = process.env['SHADOW_DATABASE_URL'];

export default defineConfig({
  schema: 'prisma/schema.prisma',
  // PRISMA_MIGRATIONS_PATH lets jeeta-migration-roundtrip deploy one migration at a time from a staging dir.
  migrations: { path: process.env['PRISMA_MIGRATIONS_PATH'] ?? 'prisma/migrations' },
  ...(url ? { datasource: { url, ...(shadowDatabaseUrl ? { shadowDatabaseUrl } : {}) } } : {}),
});
```

`v2/services/mail/prisma/schema.prisma` — the generator and datasource of contracts §9.2, the service models of §6.2(b), then the five shared models of §3.4.1 (mail has all five):

```prisma
generator client {
  provider               = "prisma-client"
  output                 = "../src/adapters/outbound/persistence/generated"
  moduleFormat           = "cjs"
  runtime                = "nodejs"
  generatedFileExtension = "ts"
  importFileExtension    = ""
}

datasource db {
  provider = "postgresql"
}

model Mailbox {
  id                       String    @id
  tenantId                 String
  /// enum: ACCOUNT_ROLES (BUSINESS | PROBE)
  role                     String
  /// normalizeAddress(); one ACTIVE row per (tenantId, address) — raw partial index
  address                  String
  displayName              String
  /// enum: MAILBOX_STATUSES
  status                   String    @default("ACTIVE")
  /// PROBE only: the BUSINESS mailbox this probe address writes to (one ACTIVE PROBE per BUSINESS)
  probesMailboxId          String?
  /// BUSINESS only (CHECK mailboxes_role_shape_check); PROBE rows hold no server and no credential
  smtpHost                 String?
  smtpPort                 Int?
  /// true = implicit TLS (465); false = STARTTLS required
  smtpSecure               Boolean?
  smtpUser                 String?
  imapHost                 String?
  imapPort                 Int?
  imapSecure               Boolean?
  imapUser                 String?
  /// enum: INBOUND_POLICIES
  inboundPolicy            String    @default("ALL_SENDERS")
  pausedAt                 DateTime? @db.Timestamptz(3)
  /// Actor JSON (§2.1)
  pausedBy                 Json?
  /// enum: MAILBOX_PAUSE_REASONS
  pauseReason              String?
  pauseNote                String?
  /// set by a successful SMTP AUTH + IMAP LOGIN; cleared ONLY by a credential rejection (spec §7.2)
  verifiedAt               DateTime? @db.Timestamptz(3)
  /// does this mailbox's server stamp Authentication-Results? null = not determined (treated as false)
  authResultsPresent       Boolean?
  authResultsCheckedAt     DateTime? @db.Timestamptz(3)
  v1ExclusivityConfirmedAt DateTime? @db.Timestamptz(3)
  removedAt                DateTime? @db.Timestamptz(3)
  createdAt                DateTime  @default(now()) @db.Timestamptz(3)
  updatedAt                DateTime  @updatedAt @db.Timestamptz(3)

  probesMailbox Mailbox?           @relation("MailboxProbe", fields: [probesMailboxId], references: [id], onDelete: Restrict)
  probedBy      Mailbox[]          @relation("MailboxProbe")
  secret        MailboxSecret?
  cursors       MailboxCursor[]
  health        MailboxHealth?
  outbound      OutboundMail[]
  inbound       InboundItem[]
  probeRunsSeen ProbeRunSeen[]
  tombstones    ErasureTombstone[]

  @@index([tenantId, role, status])
  @@index([tenantId, address])
  @@map("mailboxes")
}

model MailboxSecret {
  mailboxId String   @id
  tenantId  String
  /// SecretBox "s1.<kid>.<iv>.<tag>.<ct>" of JSON { smtpPassword, imapPassword };
  /// AAD "<tenantId>|mail|mailbox_secrets|sealed|<mailboxId>|<kid>" (D40, spec §10.2)
  sealed    String
  keyId     String
  updatedAt DateTime @updatedAt @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Cascade)

  @@index([tenantId])
  @@map("mailbox_secrets")
}

/// The ONLY place an IMAP cursor lives (spec §7.2). No row for (mailbox, folder) = FIRST_CONNECT.
model MailboxCursor {
  tenantId       String
  mailboxId      String
  folder         String
  uidValidity    BigInt
  lastUid        BigInt
  /// end of the last drain that reached the end of the UID list; UIDVALIDITY_RESET re-reads from here − 1 h
  lastDrainAt    DateTime? @db.Timestamptz(3)
  firstConnectAt DateTime  @db.Timestamptz(3)
  /// the last UIDVALIDITY_RESET drain (mail.folder-sync:<id>)
  lastResetAt    DateTime? @db.Timestamptz(3)
  updatedAt      DateTime  @updatedAt @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Cascade)

  @@id([tenantId, mailboxId, folder])
  @@index([mailboxId])
  @@map("mailbox_cursors")
}

/// Typed lane health + login accounting (v1 MailboxHealth, mailbox-health.service.ts:51-95, flattened).
model MailboxHealth {
  mailboxId          String     @id
  tenantId           String
  sendOk             Boolean?
  sendSince          DateTime?  @db.Timestamptz(3)
  sendLastOkAt       DateTime?  @db.Timestamptz(3)
  sendLastErrorAt    DateTime?  @db.Timestamptz(3)
  /// provider's own words, ≤ 300 chars
  sendLastError      String?
  /// enum: MAILBOX_LANE_REASONS
  sendReason         String?
  receiveOk          Boolean?
  receiveSince       DateTime?  @db.Timestamptz(3)
  receiveLastOkAt    DateTime?  @db.Timestamptz(3)
  receiveLastErrorAt DateTime?  @db.Timestamptz(3)
  receiveLastError   String?
  /// enum: MAILBOX_LANE_REASONS
  receiveReason      String?
  /// consecutive IMAP failures before SELECTED (login ladder input); reset on SELECTED
  imapLoginFailures  Int        @default(0)
  imapBackoffUntil   DateTime?  @db.Timestamptz(3)
  /// login attempts of the last hour, oldest first (survives restarts); IMAP at most maxLoginsPerHour (the cap), SMTP
  /// every login (bounded by the send gate, not capped; counted for the heartbeat)
  imapLoginsAt       DateTime[] @db.Timestamptz(3)
  smtpLoginsAt       DateTime[] @db.Timestamptz(3)
  smtpAuthCheckedAt  DateTime?  @db.Timestamptz(3)
  /// enum: CHECK_STATES — result of the last 15-min AUTH check or of the last real send
  smtpAuthState      String?
  lastInboundAt      DateTime?  @db.Timestamptz(3)
  updatedAt          DateTime   @updatedAt @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Cascade)

  @@index([tenantId])
  @@map("mailbox_health")
}

/// The single conversational send ledger (spec §7.2). One row per turnId; every attempt reuses it.
/// id = the Message-ID's local part. A tombstone row (cancel-send for an unseen turn) has only id, tenantId,
/// turnId, phase SETTLED, status CANCELLED, code CANCELLED and tombstonedAt.
model OutboundMail {
  id                      String    @id
  tenantId                String
  turnId                  String
  mailboxId               String?
  conversationId          String?
  /// attemptNo of the last attempt accepted on this row (spec §6.3: key = "<turnId>:<attemptNo>"); 0 = tombstone
  attemptNo               Int       @default(0)
  /// enum: MAIL_CLASSES
  mailClass               String?
  /// enum: SEND_AUTHORS (AI | OPERATOR | SYSTEM)
  author                  String?
  probeRunId              String?
  probeTurn               Int?
  /// enum: PROBE_DEPTHS — passed back on send-settled
  probeDepth              String?
  correlationId           String?
  /// inbound_items.id the threading headers were built from
  replyToInboundItemId    String?
  toAddress               String?
  toAddressNorm           String?
  fromAddress             String?
  fromName                String?
  subject                 String?
  /// stored once at the first attempt: a retry never regenerates the body (spec §7.2 step 8)
  textBody                String?
  /// "<id>@<from-domain>" without angle brackets (v1 email-message-id.ts)
  messageId               String?
  inReplyTo               String?
  references              String[]  @default([])
  autoSubmitted           Boolean   @default(false)
  /// enum: OUTBOUND_PHASES
  phase                   String    @default("QUEUED")
  /// enum: OUTBOUND_MAIL_STATUSES; non-null iff phase = SETTLED
  status                  String?
  /// enum: MAIL_OUTCOME_CODES (null when SENT)
  code                    String?
  retriable               Boolean?
  retryAfterMs            Int?
  /// ≤ 300 chars: SMTP code + enhanced status or a sub-code (never message text or an address)
  detail                  String?
  /// enum: TRANSPORT_RESULT_KINDS
  transportResult         String?
  /// enum: SMTP_PHASES — the phase the last attempt reached
  smtpPhase               String?
  smtpCode                Int?
  smtpEnhanced            String?
  /// notAfter of the last attempt (§4.1 notAfterMs: request + 2 min, recomputed per attempt)
  notAfter                DateTime? @db.Timestamptz(3)
  /// when the last attempt was queued — the rate gate counts this
  queuedAt                DateTime? @db.Timestamptz(3)
  permitAt                DateTime? @db.Timestamptz(3)
  dispatchingAt           DateTime? @db.Timestamptz(3)
  sentAt                  DateTime? @db.Timestamptz(3)
  settledAt               DateTime? @db.Timestamptz(3)
  /// UNCONFIRMED → SENT by a later inbound that cites this Message-ID (spec §7.2 step 8)
  promotedAt              DateTime? @db.Timestamptz(3)
  promotedByInboundItemId String?
  bouncedAt               DateTime? @db.Timestamptz(3)
  complainedAt            DateTime? @db.Timestamptz(3)
  tombstonedAt            DateTime? @db.Timestamptz(3)
  createdAt               DateTime  @default(now()) @db.Timestamptz(3)
  updatedAt               DateTime  @updatedAt @db.Timestamptz(3)

  mailbox Mailbox? @relation(fields: [mailboxId], references: [id], onDelete: Restrict)

  @@unique([tenantId, turnId])
  @@unique([tenantId, messageId])
  @@index([tenantId, mailboxId, queuedAt])
  @@index([tenantId, mailboxId, toAddressNorm, status])
  @@index([tenantId, phase])
  @@index([tenantId, conversationId])
  @@index([tenantId, probeRunId])
  @@index([createdAt])
  @@map("outbound_mail")
}

/// The inbound examination ledger (spec §7.2) + typed thread headers + the forwarding state of the
/// source-ledger reconciler (spec §6.3).
model InboundItem {
  id                String    @id
  tenantId          String
  mailboxId         String
  folder            String
  /// uidValidity + uid = the replay key (spec §7.2: "yalnız defterin yeniden oynatma anahtarı")
  uidValidity       BigInt
  uid               BigInt
  /// the dedup key = externalMessageId: normalised Message-ID, else "syn:<sha256 hex>" (D35)
  dedupKey          String
  messageId         String?
  /// enum: SYNC_FOLDER_MODES — the drain that opened the row
  syncMode          String
  /// enum: MAIL_INBOUND_SOURCES
  source            String
  /// enum: INBOUND_ITEM_STATES
  state             String    @default("NEW")
  /// enum: INBOUND_SKIP_REASONS; non-null iff state = SKIPPED
  reason            String?
  /// probe-marker-missing: the PROBE_MARKER_REJECTIONS value
  reasonDetail      String?
  duplicateOfItemId String?
  duplicateOfTurnId String?
  /// enum: MAIL_KINDS
  kind              String?
  /// enum: AUTH_VERDICTS — the EFFECTIVE verdict (unknown whenever mailboxes.authResultsPresent is not true)
  authVerdict       String?
  /// enum: CHANNEL_SUPPRESSION_CODES (mail's five); null = automation allowed
  automationCode    String?
  firstContact      Boolean?
  /// deterministic item errors only (MIME parse, classification); infrastructure errors never count
  errorCount        Int       @default(0)
  lastError         String?
  fromAddress       String?
  fromAddressNorm   String?
  fromName          String?
  replyToAddress    String?
  /// unfolded, CR/LF/NUL replaced by spaces at storage (a reply subject is built from it)
  subject           String?
  inReplyTo         String?
  references        String[]  @default([])
  /// IMAP INTERNALDATE
  receivedAt        DateTime  @db.Timestamptz(3)
  probeRunId        String?
  probeTurn         Int?
  /// enum: PROBE_DEPTHS
  probeDepth        String?
  correlationId     String
  /// envelope id of mail.inbound-received; every republish reuses it
  eventId           String?
  forwardedAt       DateTime? @db.Timestamptz(3)
  republishCount    Int       @default(0)
  lastPublishedAt   DateTime? @db.Timestamptz(3)
  ingestedAt        DateTime? @db.Timestamptz(3)
  turnId            String?
  conversationId    String?
  createdAt         DateTime  @default(now()) @db.Timestamptz(3)
  updatedAt         DateTime  @updatedAt @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Restrict)

  @@unique([tenantId, mailboxId, folder, uidValidity, uid])
  @@index([tenantId, mailboxId, dedupKey])
  @@index([tenantId, state, lastPublishedAt])
  @@index([tenantId, mailboxId, fromAddressNorm, receivedAt])
  @@index([tenantId, conversationId])
  @@index([tenantId, probeRunId])
  @@index([createdAt])
  @@map("inbound_items")
}

/// Address-level suppression, hashed (v1 contact_suppressions). Survives erasure: it holds no address.
model Suppression {
  id          String   @id
  tenantId    String
  /// hmacSha256Hex(current MAIL_SECRET_KEYS key, "EMAIL:" + normalizeAddress(address)) — v1 hash input form
  addressHash String
  /// enum: SUPPRESSION_REASONS
  reason      String
  /// "dsn:<inboundItemId>" | "arf:<inboundItemId>" | "smtp:<outboundMailId>"
  source      String
  createdAt   DateTime @default(now()) @db.Timestamptz(3)

  @@unique([tenantId, addressHash, reason])
  @@map("suppressions")
}

/// A probe (run, turn) is honoured once (spec §7.2 "Prob işareti").
model ProbeRunSeen {
  tenantId      String
  runId         String
  turn          Int
  mailboxId     String
  inboundItemId String
  seenAt        DateTime @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Cascade)

  @@id([tenantId, runId, turn])
  @@index([seenAt])
  @@map("probe_runs_seen")
}

/// The probe-marker key ring delivered by the monitor (v2.mail.cmd.set-probe-marker-keys, D6, D154): one row per kid.
model ProbeMarkerKey {
  tenantId   String
  kid        String
  /// SecretAad { service: 'mail', table: 'probe_marker_keys', column: 'sealed', rowId: kid }; plaintext = base64 key
  sealed     String
  active     Boolean
  receivedAt DateTime @db.Timestamptz(3)

  @@id([tenantId, kid])
  @@map("probe_marker_keys")
}

/// Erased items must not come back from the mailbox (spec §10.4). Content-free; kept forever (§11.3).
model ErasureTombstone {
  tenantId     String
  mailboxId    String
  /// hmacSha256Hex(current MAIL_SECRET_KEYS key, "DEDUP:" + dedupKey)
  dedupKeyHash String
  erasureId    String
  createdAt    DateTime @default(now()) @db.Timestamptz(3)

  mailbox Mailbox @relation(fields: [mailboxId], references: [id], onDelete: Restrict)

  @@id([tenantId, mailboxId, dedupKeyHash])
  @@index([tenantId, erasureId])
  @@map("erasure_tombstones")
}

model OutboxEvent {
  id             String    @id
  tenantId       String
  type           String
  version        Int
  subject        String
  envelope       Json
  idempotencyKey String
  correlationId  String
  /// enum: queued | dispatched
  status         String    @default("queued")
  attempts       Int       @default(0)
  lastError      String?
  nextAttemptAt  DateTime  @default(now()) @db.Timestamptz(3)
  dispatchedAt   DateTime? @db.Timestamptz(3)
  streamSeq      BigInt?
  /// source-ledger republish counter: Nats-Msg-Id = id (0) or "<id>:r<n>"
  republishNo    Int       @default(0)
  createdAt      DateTime  @default(now()) @db.Timestamptz(3)

  @@unique([tenantId, idempotencyKey])
  @@index([status, nextAttemptAt])
  @@index([dispatchedAt])
  @@map("outbox")
}

model ConsumedEvent {
  tenantId   String
  consumer   String
  eventId    String
  eventType  String
  consumedAt DateTime @default(now()) @db.Timestamptz(3)

  @@id([tenantId, consumer, eventId])
  @@index([tenantId, consumedAt])
  @@map("consumed_events")
}

model ProcessedCommand {
  tenantId       String
  subject        String
  idempotencyKey String
  requestHash    String
  response       Json
  createdAt      DateTime @default(now()) @db.Timestamptz(3)

  @@id([tenantId, subject, idempotencyKey])
  @@index([tenantId, createdAt])
  @@map("processed_commands")
}

model Job {
  id            String    @id
  tenantId      String
  kind          String
  runAt         DateTime  @db.Timestamptz(3)
  payload       Json
  dedupKey      String?
  /// enum: PENDING | RUNNING | DONE | FAILED | CANCELLED
  status        String    @default("PENDING")
  attempts      Int       @default(0)
  maxAttempts   Int       @default(5)
  lastError     String?
  lockedAt      DateTime? @db.Timestamptz(3)
  lockedBy      String?
  completedAt   DateTime? @db.Timestamptz(3)
  correlationId String?
  createdAt     DateTime  @default(now()) @db.Timestamptz(3)
  updatedAt     DateTime  @updatedAt @db.Timestamptz(3)

  @@index([status, runAt])
  @@index([tenantId, kind])
  @@index([completedAt])
  @@map("jobs")
}

model AuditLog {
  id            String   @id
  tenantId      String
  at            DateTime @db.Timestamptz(3)
  /// enum: operator | service | system | probe
  actorKind     String
  actorId       String
  /// AUDIT_ACTIONS of the owning service (§8)
  action        String
  targetKind    String
  targetId      String?
  correlationId String?
  /// ids, codes, counts, booleans only — never message text or addresses
  detail        Json?

  @@index([tenantId, at])
  @@index([tenantId, targetKind, targetId])
  @@map("audit_log")
}
```

`v2/services/mail/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

`v2/services/mail/prisma/migrations/20261002000000_baseline/migration.sql` — the §3.4.1 shared blocks first, then the §6.2(b) tables, the partial unique indexes Prisma cannot express, the foreign keys and the audit-action CHECK; idempotent (`IF NOT EXISTS`, guarded `DO` blocks):

```sql
-- shared table outbox (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "outbox" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "type" TEXT NOT NULL,
    "version" INTEGER NOT NULL,
    "subject" TEXT NOT NULL,
    "envelope" JSONB NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "correlationId" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'queued',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "lastError" TEXT,
    "nextAttemptAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "dispatchedAt" TIMESTAMPTZ(3),
    "streamSeq" BIGINT,
    "republishNo" INTEGER NOT NULL DEFAULT 0,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "outbox_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "outbox_status_check" CHECK ("status" IN ('queued', 'dispatched'))
);
CREATE UNIQUE INDEX IF NOT EXISTS "outbox_tenantId_idempotencyKey_key" ON "outbox"("tenantId", "idempotencyKey");
CREATE INDEX IF NOT EXISTS "outbox_status_nextAttemptAt_idx" ON "outbox"("status", "nextAttemptAt");
CREATE INDEX IF NOT EXISTS "outbox_dispatchedAt_idx" ON "outbox"("dispatchedAt");
-- shared table consumed_events (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "consumed_events" (
    "tenantId" TEXT NOT NULL,
    "consumer" TEXT NOT NULL,
    "eventId" TEXT NOT NULL,
    "eventType" TEXT NOT NULL,
    "consumedAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "consumed_events_pkey" PRIMARY KEY ("tenantId", "consumer", "eventId")
);
CREATE INDEX IF NOT EXISTS "consumed_events_tenantId_consumedAt_idx" ON "consumed_events"("tenantId", "consumedAt");
-- shared table processed_commands (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "processed_commands" (
    "tenantId" TEXT NOT NULL,
    "subject" TEXT NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "requestHash" TEXT NOT NULL,
    "response" JSONB NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "processed_commands_pkey" PRIMARY KEY ("tenantId", "subject", "idempotencyKey")
);
CREATE INDEX IF NOT EXISTS "processed_commands_tenantId_createdAt_idx" ON "processed_commands"("tenantId", "createdAt");
-- shared table jobs (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "jobs" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "runAt" TIMESTAMPTZ(3) NOT NULL,
    "payload" JSONB NOT NULL,
    "dedupKey" TEXT,
    "status" TEXT NOT NULL DEFAULT 'PENDING',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "maxAttempts" INTEGER NOT NULL DEFAULT 5,
    "lastError" TEXT,
    "lockedAt" TIMESTAMPTZ(3),
    "lockedBy" TEXT,
    "completedAt" TIMESTAMPTZ(3),
    "correlationId" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "jobs_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "jobs_status_check" CHECK ("status" IN ('PENDING', 'RUNNING', 'DONE', 'FAILED', 'CANCELLED'))
);
CREATE INDEX IF NOT EXISTS "jobs_status_runAt_idx" ON "jobs"("status", "runAt");
CREATE INDEX IF NOT EXISTS "jobs_tenantId_kind_idx" ON "jobs"("tenantId", "kind");
CREATE INDEX IF NOT EXISTS "jobs_completedAt_idx" ON "jobs"("completedAt");
-- Rescheduling collapses onto the same PENDING row (raw: Prisma cannot express WHERE).
CREATE UNIQUE INDEX IF NOT EXISTS "jobs_pending_dedup" ON "jobs"("tenantId", "kind", "dedupKey")
    WHERE "status" = 'PENDING' AND "dedupKey" IS NOT NULL;
-- shared table audit_log (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "audit_log" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,
    "actorKind" TEXT NOT NULL,
    "actorId" TEXT NOT NULL,
    "action" TEXT NOT NULL,
    "targetKind" TEXT NOT NULL,
    "targetId" TEXT,
    "correlationId" TEXT,
    "detail" JSONB,
    CONSTRAINT "audit_log_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "audit_log_actorKind_check" CHECK ("actorKind" IN ('operator', 'service', 'system', 'probe'))
);
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_at_idx" ON "audit_log"("tenantId", "at");
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_targetKind_targetId_idx" ON "audit_log"("tenantId", "targetKind", "targetId");
-- Append-only (spec §10.1): no UPDATE; DELETE only by the retention job (AuditLog.prune, rows older than 3 years).
CREATE OR REPLACE FUNCTION "audit_log_no_update"() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'audit_log is append-only'; END $$;
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
CREATE TRIGGER "audit_log_no_update" BEFORE UPDATE ON "audit_log" FOR EACH ROW EXECUTE FUNCTION "audit_log_no_update"();
-- mail service tables — contracts §6.2(b)
CREATE TABLE IF NOT EXISTS "mailboxes" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "role" TEXT NOT NULL,
    "address" TEXT NOT NULL,
    "displayName" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'ACTIVE',
    "probesMailboxId" TEXT,
    "smtpHost" TEXT,
    "smtpPort" INTEGER,
    "smtpSecure" BOOLEAN,
    "smtpUser" TEXT,
    "imapHost" TEXT,
    "imapPort" INTEGER,
    "imapSecure" BOOLEAN,
    "imapUser" TEXT,
    "inboundPolicy" TEXT NOT NULL DEFAULT 'ALL_SENDERS',
    "pausedAt" TIMESTAMPTZ(3),
    "pausedBy" JSONB,
    "pauseReason" TEXT,
    "pauseNote" TEXT,
    "verifiedAt" TIMESTAMPTZ(3),
    "authResultsPresent" BOOLEAN,
    "authResultsCheckedAt" TIMESTAMPTZ(3),
    "v1ExclusivityConfirmedAt" TIMESTAMPTZ(3),
    "removedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "mailboxes_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "mailboxes_role_check" CHECK ("role" IN ('BUSINESS', 'PROBE')),
    CONSTRAINT "mailboxes_status_check" CHECK ("status" IN ('ACTIVE', 'REMOVED')),
    CONSTRAINT "mailboxes_inboundPolicy_check" CHECK ("inboundPolicy" IN ('ALL_SENDERS', 'REPLIES_AND_KNOWN')),
    CONSTRAINT "mailboxes_pauseReason_check" CHECK ("pauseReason" IN ('OPERATOR', 'SMTP_AUTH_FAILED')),
    CONSTRAINT "mailboxes_pause_shape_check" CHECK (("pausedAt" IS NULL) = ("pauseReason" IS NULL)),
    CONSTRAINT "mailboxes_removed_shape_check" CHECK (("status" = 'REMOVED') = ("removedAt" IS NOT NULL)),
    -- PROBE: no server, no credential, always bound to a BUSINESS mailbox (spec §7.2, §13.2 rule 12)
    CONSTRAINT "mailboxes_role_shape_check" CHECK (
      ("role" = 'PROBE' AND "probesMailboxId" IS NOT NULL
         AND "smtpHost" IS NULL AND "smtpPort" IS NULL AND "smtpSecure" IS NULL AND "smtpUser" IS NULL
         AND "imapHost" IS NULL AND "imapPort" IS NULL AND "imapSecure" IS NULL AND "imapUser" IS NULL)
      OR
      ("role" = 'BUSINESS' AND "probesMailboxId" IS NULL
         AND "smtpHost" IS NOT NULL AND "smtpPort" IS NOT NULL AND "smtpSecure" IS NOT NULL AND "smtpUser" IS NOT NULL
         AND "imapHost" IS NOT NULL AND "imapPort" IS NOT NULL AND "imapSecure" IS NOT NULL AND "imapUser" IS NOT NULL))
);
CREATE INDEX IF NOT EXISTS "mailboxes_tenantId_role_status_idx" ON "mailboxes"("tenantId", "role", "status");
CREATE INDEX IF NOT EXISTS "mailboxes_tenantId_address_idx" ON "mailboxes"("tenantId", "address");
CREATE UNIQUE INDEX IF NOT EXISTS "mailboxes_active_address" ON "mailboxes"("tenantId", "address")
    WHERE "status" = 'ACTIVE';
CREATE UNIQUE INDEX IF NOT EXISTS "mailboxes_active_probe_per_business" ON "mailboxes"("tenantId", "probesMailboxId")
    WHERE "status" = 'ACTIVE' AND "role" = 'PROBE';

CREATE TABLE IF NOT EXISTS "mailbox_secrets" (
    "mailboxId" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "sealed" TEXT NOT NULL,
    "keyId" TEXT NOT NULL,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "mailbox_secrets_pkey" PRIMARY KEY ("mailboxId")
);
CREATE INDEX IF NOT EXISTS "mailbox_secrets_tenantId_idx" ON "mailbox_secrets"("tenantId");

CREATE TABLE IF NOT EXISTS "mailbox_cursors" (
    "tenantId" TEXT NOT NULL,
    "mailboxId" TEXT NOT NULL,
    "folder" TEXT NOT NULL,
    "uidValidity" BIGINT NOT NULL,
    "lastUid" BIGINT NOT NULL,
    "lastDrainAt" TIMESTAMPTZ(3),
    "firstConnectAt" TIMESTAMPTZ(3) NOT NULL,
    "lastResetAt" TIMESTAMPTZ(3),
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "mailbox_cursors_pkey" PRIMARY KEY ("tenantId", "mailboxId", "folder")
);
CREATE INDEX IF NOT EXISTS "mailbox_cursors_mailboxId_idx" ON "mailbox_cursors"("mailboxId");

CREATE TABLE IF NOT EXISTS "mailbox_health" (
    "mailboxId" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "sendOk" BOOLEAN,
    "sendSince" TIMESTAMPTZ(3),
    "sendLastOkAt" TIMESTAMPTZ(3),
    "sendLastErrorAt" TIMESTAMPTZ(3),
    "sendLastError" TEXT,
    "sendReason" TEXT,
    "receiveOk" BOOLEAN,
    "receiveSince" TIMESTAMPTZ(3),
    "receiveLastOkAt" TIMESTAMPTZ(3),
    "receiveLastErrorAt" TIMESTAMPTZ(3),
    "receiveLastError" TEXT,
    "receiveReason" TEXT,
    "imapLoginFailures" INTEGER NOT NULL DEFAULT 0,
    "imapBackoffUntil" TIMESTAMPTZ(3),
    "imapLoginsAt" TIMESTAMPTZ(3)[],
    "smtpLoginsAt" TIMESTAMPTZ(3)[],
    "smtpAuthCheckedAt" TIMESTAMPTZ(3),
    "smtpAuthState" TEXT,
    "lastInboundAt" TIMESTAMPTZ(3),
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "mailbox_health_pkey" PRIMARY KEY ("mailboxId"),
    CONSTRAINT "mailbox_health_sendReason_check" CHECK ("sendReason" IN ('AUTH_FAILED', 'CONNECT_FAILED', 'TLS_FAILED', 'TIMEOUT', 'PROTOCOL', 'INBOX_UNAVAILABLE', 'LOGIN_CAP', 'UNKNOWN')),
    CONSTRAINT "mailbox_health_receiveReason_check" CHECK ("receiveReason" IN ('AUTH_FAILED', 'CONNECT_FAILED', 'TLS_FAILED', 'TIMEOUT', 'PROTOCOL', 'INBOX_UNAVAILABLE', 'LOGIN_CAP', 'UNKNOWN')),
    CONSTRAINT "mailbox_health_smtpAuthState_check" CHECK ("smtpAuthState" IN ('up', 'down', 'unknown'))
);
CREATE INDEX IF NOT EXISTS "mailbox_health_tenantId_idx" ON "mailbox_health"("tenantId");

CREATE TABLE IF NOT EXISTS "outbound_mail" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "turnId" TEXT NOT NULL,
    "mailboxId" TEXT,
    "conversationId" TEXT,
    "attemptNo" INTEGER NOT NULL DEFAULT 0,
    "mailClass" TEXT,
    "author" TEXT,
    "probeRunId" TEXT,
    "probeTurn" INTEGER,
    "probeDepth" TEXT,
    "correlationId" TEXT,
    "replyToInboundItemId" TEXT,
    "toAddress" TEXT,
    "toAddressNorm" TEXT,
    "fromAddress" TEXT,
    "fromName" TEXT,
    "subject" TEXT,
    "textBody" TEXT,
    "messageId" TEXT,
    "inReplyTo" TEXT,
    "references" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "autoSubmitted" BOOLEAN NOT NULL DEFAULT false,
    "phase" TEXT NOT NULL DEFAULT 'QUEUED',
    "status" TEXT,
    "code" TEXT,
    "retriable" BOOLEAN,
    "retryAfterMs" INTEGER,
    "detail" TEXT,
    "transportResult" TEXT,
    "smtpPhase" TEXT,
    "smtpCode" INTEGER,
    "smtpEnhanced" TEXT,
    "notAfter" TIMESTAMPTZ(3),
    "queuedAt" TIMESTAMPTZ(3),
    "permitAt" TIMESTAMPTZ(3),
    "dispatchingAt" TIMESTAMPTZ(3),
    "sentAt" TIMESTAMPTZ(3),
    "settledAt" TIMESTAMPTZ(3),
    "promotedAt" TIMESTAMPTZ(3),
    "promotedByInboundItemId" TEXT,
    "bouncedAt" TIMESTAMPTZ(3),
    "complainedAt" TIMESTAMPTZ(3),
    "tombstonedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "outbound_mail_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "outbound_mail_mailClass_check" CHECK ("mailClass" IN ('CONVERSATIONAL', 'SYSTEM')),
    CONSTRAINT "outbound_mail_author_check" CHECK ("author" IN ('AI', 'OPERATOR', 'SYSTEM')),
    CONSTRAINT "outbound_mail_probeDepth_check" CHECK ("probeDepth" IN ('transport', 'full')),
    CONSTRAINT "outbound_mail_phase_check" CHECK ("phase" IN ('QUEUED', 'DISPATCHING', 'SETTLED')),
    CONSTRAINT "outbound_mail_status_check" CHECK ("status" IN ('SENT', 'UNCONFIRMED', 'FAILED', 'REFUSED', 'CANCELLED')),
    CONSTRAINT "outbound_mail_code_check" CHECK ("code" IN ('INVALID_RECIPIENT', 'ACCOUNT_PAUSED', 'SUPPRESSED', 'RATE_LIMITED', 'REPLY_TARGET_UNKNOWN', 'TEXT_TOO_LONG', 'CANCELLED', 'PAUSED', 'STALE', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'CLOSED', 'NOT_PENDING', 'RECIPIENT_UNKNOWN', 'REJECTED', 'SYSTEMIC', 'TRANSIENT', 'EXPIRED', 'PERMIT_TIMEOUT', 'OUTCOME_UNKNOWN', 'PROCESS_RESTARTED')),
    CONSTRAINT "outbound_mail_transportResult_check" CHECK ("transportResult" IN ('sent', 'rejected', 'not-sent', 'systemic', 'outcome-unknown')),
    CONSTRAINT "outbound_mail_smtpPhase_check" CHECK ("smtpPhase" IN ('connect', 'greeting', 'ehlo', 'starttls', 'auth', 'mail-from', 'rcpt-to', 'data', 'data-end', 'quit')),
    CONSTRAINT "outbound_mail_status_phase_check" CHECK (("phase" = 'SETTLED') = ("status" IS NOT NULL)),
    CONSTRAINT "outbound_mail_probe_shape_check" CHECK (("probeRunId" IS NULL) = ("probeTurn" IS NULL) AND ("probeRunId" IS NULL) = ("probeDepth" IS NULL)),
    CONSTRAINT "outbound_mail_shape_check" CHECK (
      ("tombstonedAt" IS NOT NULL AND "phase" = 'SETTLED' AND "status" = 'CANCELLED' AND "mailboxId" IS NULL)
      OR
      ("tombstonedAt" IS NULL AND "mailboxId" IS NOT NULL AND "attemptNo" >= 1 AND "mailClass" IS NOT NULL
         AND "author" IS NOT NULL AND "correlationId" IS NOT NULL AND "toAddress" IS NOT NULL
         AND "toAddressNorm" IS NOT NULL AND "fromAddress" IS NOT NULL AND "fromName" IS NOT NULL
         AND "subject" IS NOT NULL AND "textBody" IS NOT NULL AND "messageId" IS NOT NULL
         AND "notAfter" IS NOT NULL AND "queuedAt" IS NOT NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS "outbound_mail_tenantId_turnId_key" ON "outbound_mail"("tenantId", "turnId");
CREATE UNIQUE INDEX IF NOT EXISTS "outbound_mail_tenantId_messageId_key" ON "outbound_mail"("tenantId", "messageId");
CREATE INDEX IF NOT EXISTS "outbound_mail_tenantId_mailboxId_queuedAt_idx" ON "outbound_mail"("tenantId", "mailboxId", "queuedAt");
CREATE INDEX IF NOT EXISTS "outbound_mail_tenantId_mailboxId_toAddressNorm_status_idx" ON "outbound_mail"("tenantId", "mailboxId", "toAddressNorm", "status");
CREATE INDEX IF NOT EXISTS "outbound_mail_tenantId_phase_idx" ON "outbound_mail"("tenantId", "phase");
CREATE INDEX IF NOT EXISTS "outbound_mail_tenantId_conversationId_idx" ON "outbound_mail"("tenantId", "conversationId");
CREATE INDEX IF NOT EXISTS "outbound_mail_tenantId_probeRunId_idx" ON "outbound_mail"("tenantId", "probeRunId");
CREATE INDEX IF NOT EXISTS "outbound_mail_createdAt_idx" ON "outbound_mail"("createdAt");

CREATE TABLE IF NOT EXISTS "inbound_items" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "mailboxId" TEXT NOT NULL,
    "folder" TEXT NOT NULL,
    "uidValidity" BIGINT NOT NULL,
    "uid" BIGINT NOT NULL,
    "dedupKey" TEXT NOT NULL,
    "messageId" TEXT,
    "syncMode" TEXT NOT NULL,
    "source" TEXT NOT NULL,
    "state" TEXT NOT NULL DEFAULT 'NEW',
    "reason" TEXT,
    "reasonDetail" TEXT,
    "duplicateOfItemId" TEXT,
    "duplicateOfTurnId" TEXT,
    "kind" TEXT,
    "authVerdict" TEXT,
    "automationCode" TEXT,
    "firstContact" BOOLEAN,
    "errorCount" INTEGER NOT NULL DEFAULT 0,
    "lastError" TEXT,
    "fromAddress" TEXT,
    "fromAddressNorm" TEXT,
    "fromName" TEXT,
    "replyToAddress" TEXT,
    "subject" TEXT,
    "inReplyTo" TEXT,
    "references" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "receivedAt" TIMESTAMPTZ(3) NOT NULL,
    "probeRunId" TEXT,
    "probeTurn" INTEGER,
    "probeDepth" TEXT,
    "correlationId" TEXT NOT NULL,
    "eventId" TEXT,
    "forwardedAt" TIMESTAMPTZ(3),
    "republishCount" INTEGER NOT NULL DEFAULT 0,
    "lastPublishedAt" TIMESTAMPTZ(3),
    "ingestedAt" TIMESTAMPTZ(3),
    "turnId" TEXT,
    "conversationId" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "inbound_items_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "inbound_items_syncMode_check" CHECK ("syncMode" IN ('FIRST_CONNECT', 'CONTINUE', 'UIDVALIDITY_RESET')),
    CONSTRAINT "inbound_items_source_check" CHECK ("source" IN ('imap-idle', 'imap-sweep', 'imap-reconnect', 'imap-replay')),
    CONSTRAINT "inbound_items_state_check" CHECK ("state" IN ('NEW', 'FORWARDED', 'INGESTED', 'FORWARD_FAILED', 'SKIPPED', 'FAILED', 'QUARANTINED')),
    CONSTRAINT "inbound_items_reason_check" CHECK ("reason" IN ('auto-reply', 'dsn', 'mdn', 'mailing-list', 'own-echo', 'daemon', 'no-sender', 'too-old', 'policy-unknown-sender', 'own-address', 'duplicate', 'probe-marker-missing')),
    CONSTRAINT "inbound_items_reasonDetail_check" CHECK ("reasonDetail" IN ('ABSENT', 'MALFORMED', 'UNKNOWN_KID', 'BAD_SIGNATURE', 'TOO_OLD', 'AUTH_NOT_PASS', 'REPLAYED')),
    CONSTRAINT "inbound_items_kind_check" CHECK ("kind" IN ('HUMAN', 'AUTO_REPLY', 'BOUNCE_DSN', 'MDN', 'LIST', 'OWN_ECHO', 'DAEMON')),
    CONSTRAINT "inbound_items_authVerdict_check" CHECK ("authVerdict" IN ('pass', 'fail', 'unknown')),
    CONSTRAINT "inbound_items_automationCode_check" CHECK ("automationCode" IN ('UNAUTHENTICATED_SENDER', 'REPLY_TO_UNVERIFIED', 'FIRST_CONTACT_UNAUTHENTICATED', 'FIRST_CONNECT', 'UIDVALIDITY_RESET')),
    CONSTRAINT "inbound_items_probeDepth_check" CHECK ("probeDepth" IN ('transport', 'full')),
    CONSTRAINT "inbound_items_reason_state_check" CHECK (("state" = 'SKIPPED') = ("reason" IS NOT NULL)),
    CONSTRAINT "inbound_items_probe_shape_check" CHECK (("probeRunId" IS NULL) = ("probeTurn" IS NULL) AND ("probeRunId" IS NULL) = ("probeDepth" IS NULL)),
    CONSTRAINT "inbound_items_dedupKey_check" CHECK ("dedupKey" <> '')
);
CREATE UNIQUE INDEX IF NOT EXISTS "inbound_items_tenantId_mailboxId_folder_uidValidity_uid_key" ON "inbound_items"("tenantId", "mailboxId", "folder", "uidValidity", "uid");
CREATE INDEX IF NOT EXISTS "inbound_items_tenantId_mailboxId_dedupKey_idx" ON "inbound_items"("tenantId", "mailboxId", "dedupKey");
CREATE INDEX IF NOT EXISTS "inbound_items_tenantId_state_lastPublishedAt_idx" ON "inbound_items"("tenantId", "state", "lastPublishedAt");
CREATE INDEX IF NOT EXISTS "inbound_items_tenantId_mailboxId_fromAddressNorm_receivedAt_idx" ON "inbound_items"("tenantId", "mailboxId", "fromAddressNorm", "receivedAt");
CREATE INDEX IF NOT EXISTS "inbound_items_tenantId_conversationId_idx" ON "inbound_items"("tenantId", "conversationId");
CREATE INDEX IF NOT EXISTS "inbound_items_tenantId_probeRunId_idx" ON "inbound_items"("tenantId", "probeRunId");
CREATE INDEX IF NOT EXISTS "inbound_items_createdAt_idx" ON "inbound_items"("createdAt");
-- spec §7.2: the dedup key is unique per (tenant, mailbox) — among the rows that are not themselves the
-- recorded duplicate (a duplicate gets its own SKIPPED{duplicate} row: "sessiz kayıp olmaz")
CREATE UNIQUE INDEX IF NOT EXISTS "inbound_items_dedup" ON "inbound_items"("tenantId", "mailboxId", "dedupKey")
    WHERE "reason" IS DISTINCT FROM 'duplicate';

CREATE TABLE IF NOT EXISTS "suppressions" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "addressHash" TEXT NOT NULL,
    "reason" TEXT NOT NULL,
    "source" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "suppressions_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "suppressions_reason_check" CHECK ("reason" IN ('HARD_BOUNCE', 'COMPLAINT', 'RECIPIENT_UNKNOWN'))
);
CREATE UNIQUE INDEX IF NOT EXISTS "suppressions_tenantId_addressHash_reason_key" ON "suppressions"("tenantId", "addressHash", "reason");

CREATE TABLE IF NOT EXISTS "probe_runs_seen" (
    "tenantId" TEXT NOT NULL,
    "runId" TEXT NOT NULL,
    "turn" INTEGER NOT NULL,
    "mailboxId" TEXT NOT NULL,
    "inboundItemId" TEXT NOT NULL,
    "seenAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "probe_runs_seen_pkey" PRIMARY KEY ("tenantId", "runId", "turn"),
    CONSTRAINT "probe_runs_seen_turn_check" CHECK ("turn" BETWEEN 1 AND 3)
);
CREATE INDEX IF NOT EXISTS "probe_runs_seen_seenAt_idx" ON "probe_runs_seen"("seenAt");

CREATE TABLE IF NOT EXISTS "probe_marker_keys" (
    "tenantId" TEXT NOT NULL,
    "kid" TEXT NOT NULL,
    "sealed" TEXT NOT NULL,
    "active" BOOLEAN NOT NULL,
    "receivedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "probe_marker_keys_pkey" PRIMARY KEY ("tenantId", "kid")
);
-- At most one active key (the one new headers are signed with).
CREATE UNIQUE INDEX IF NOT EXISTS "probe_marker_keys_one_active" ON "probe_marker_keys"("tenantId") WHERE "active";

CREATE TABLE IF NOT EXISTS "erasure_tombstones" (
    "tenantId" TEXT NOT NULL,
    "mailboxId" TEXT NOT NULL,
    "dedupKeyHash" TEXT NOT NULL,
    "erasureId" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "erasure_tombstones_pkey" PRIMARY KEY ("tenantId", "mailboxId", "dedupKeyHash")
);
CREATE INDEX IF NOT EXISTS "erasure_tombstones_tenantId_erasureId_idx" ON "erasure_tombstones"("tenantId", "erasureId");

-- foreign keys (inside the service only, spec §11.1)
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'mailboxes_probesMailboxId_fkey') THEN
    ALTER TABLE "mailboxes" ADD CONSTRAINT "mailboxes_probesMailboxId_fkey" FOREIGN KEY ("probesMailboxId") REFERENCES "mailboxes"("id") ON DELETE RESTRICT ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'mailbox_secrets_mailboxId_fkey') THEN
    ALTER TABLE "mailbox_secrets" ADD CONSTRAINT "mailbox_secrets_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'mailbox_cursors_mailboxId_fkey') THEN
    ALTER TABLE "mailbox_cursors" ADD CONSTRAINT "mailbox_cursors_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'mailbox_health_mailboxId_fkey') THEN
    ALTER TABLE "mailbox_health" ADD CONSTRAINT "mailbox_health_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'outbound_mail_mailboxId_fkey') THEN
    ALTER TABLE "outbound_mail" ADD CONSTRAINT "outbound_mail_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE RESTRICT ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'inbound_items_mailboxId_fkey') THEN
    ALTER TABLE "inbound_items" ADD CONSTRAINT "inbound_items_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE RESTRICT ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'probe_runs_seen_mailboxId_fkey') THEN
    ALTER TABLE "probe_runs_seen" ADD CONSTRAINT "probe_runs_seen_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'erasure_tombstones_mailboxId_fkey') THEN
    ALTER TABLE "erasure_tombstones" ADD CONSTRAINT "erasure_tombstones_mailboxId_fkey" FOREIGN KEY ("mailboxId") REFERENCES "mailboxes"("id") ON DELETE RESTRICT ON UPDATE CASCADE;
  END IF;
END
$$;

-- audit_log.action → MAIL_AUDIT_ACTIONS (D2; the shared audit_log of §3.4.1 is created before this block)
ALTER TABLE "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
ALTER TABLE "audit_log" ADD CONSTRAINT "audit_log_action_check" CHECK ("action" IN (
  'MAILBOX_CONNECTED', 'MAILBOX_UPDATED', 'MAILBOX_VERIFIED', 'MAILBOX_PAUSED', 'MAILBOX_RESUMED', 'MAILBOX_REMOVED',
  'SEND_LANE_HALTED', 'WATCHER_RESTARTED', 'INBOUND_ITEM_RETRIED', 'SEND_CANCELLED', 'SEND_TOMBSTONED',
  'SUPPRESSION_WRITTEN', 'ERASURE_APPLIED', 'DLQ_REDRIVEN', 'SECRETS_REWRAPPED'));
```

`v2/services/mail/prisma/migrations/20261002000000_baseline/down.sql` — removes exactly what the up added, children before parents, a no-op when already reverted:

```sql
-- mail service tables — contracts §6.2(b). Reverts the baseline exactly; idempotent.
-- Dropping a table drops its indexes, CHECKs and the foreign keys it owns; children before parents.
ALTER TABLE IF EXISTS "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
DROP TABLE IF EXISTS "erasure_tombstones";
DROP TABLE IF EXISTS "probe_marker_keys";
DROP TABLE IF EXISTS "probe_runs_seen";
DROP TABLE IF EXISTS "suppressions";
DROP TABLE IF EXISTS "inbound_items";
DROP TABLE IF EXISTS "outbound_mail";
DROP TABLE IF EXISTS "mailbox_health";
DROP TABLE IF EXISTS "mailbox_cursors";
DROP TABLE IF EXISTS "mailbox_secrets";
DROP TABLE IF EXISTS "mailboxes";
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "jobs";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
DROP TABLE IF EXISTS "outbox";
```

`v2/services/mail/src/adapters/outbound/persistence/prisma-client.ts` (A7):

```ts
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';

/** Prisma 7: the driver adapter is mandatory; the URL is passed in, never read from env here (contracts §11 b.6, §9.2).
 *  `schema` binds the model queries to one schema: Prisma qualifies every model query with the adapter's schema
 *  ("public" unless told otherwise), and the search_path of TestSchema.runtimeUrl reaches raw SQL only (D82, A7).
 *  Tests pass the suite's schema; production passes none. Never parsed from the URL. */
export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  const adapter = new PrismaPg({ connectionString, max: opts.max }, opts.schema === undefined ? {} : { schema: opts.schema });
  return new PrismaClient({ adapter });
}
```

`v2/deploy/env/mail.env.example` (fitness rule 10: the `MailEnvSchema` keys minus the three `*_FILE` keys compose sets, Task 19):

```dotenv
# v2/deploy/env/mail.env.example — the keys of MailEnvSchema (contracts §6.2(a)) minus the three *_FILE keys compose sets
# in `environment:` (NATS_NKEY_SEED_FILE, DATABASE_URL_FILE, MAIL_SECRET_KEYS_FILE; contracts §9.5).
# Copy to deploy/env/mail.env on the machine. No secret ever goes in this file (spec T18). Every key has a value:
# compose passes an empty `KEY=` as an empty string, which the schema refuses.
# MAIL_INTERNAL_ADDRESSES: the operator's login e-mail and any internal addresses, comma-separated (set on the machine).
# Optional, only when a private CA signs the mail servers (mount the PEM read-only and add the key):
# MAIL_EXTRA_CA_FILE=/etc/jeeta/mail/extra-ca.pem
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=mail-1
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
HTTP_PORT=4120
NATS_URL=nats://nats:4222
DB_POOL_MAX=5
MAIL_INTERNAL_ADDRESSES=operator@example.com
MAIL_ALLOW_PRIVATE_HOSTS=false
MAIL_TLS_REJECT_UNAUTHORIZED=true
```

Generate the client: `pnpm --filter @jeeta/mail run prisma:generate`   Expected: `Generated Prisma Client (7.10.0) to ./src/adapters/outbound/persistence/generated`.

- [ ] **Step 4: Run it and see it pass, then prove the round trip and the parity gate**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/mail-limits.spec.ts`   Expected: PASS, 3 tests.

Spec §11.2 gates 1 and 2 and the owner's up → down → up rule, on a throw-away PostgreSQL 16 (the same image digest as `TEST_IMAGES.postgres`):

```bash
docker run -d --name jeeta-v2-mail-rt --label jeeta-v2-test=1 -e POSTGRES_PASSWORD=rt -p 127.0.0.1::5432 \
  --health-cmd 'pg_isready -U postgres -d postgres' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-mail-rt)" = healthy ]; do sleep 1; done
PGPORT=$(docker port jeeta-v2-mail-rt 5432/tcp | cut -d: -f2)
export ADMIN_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/postgres"
pnpm --filter @jeeta/mail exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
```

Expected (the last line is the contract):

```text
up      20261002000000_baseline
down x2 20261002000000_baseline
down    whole chain again: no-op
up      whole chain again (1 migrations): identical
round trip OK for mail
```

```bash
docker exec jeeta-v2-mail-rt psql -U postgres -c 'CREATE DATABASE mail_dev' -c 'CREATE DATABASE mail_shadow'
cd services/mail
export DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/mail_dev" SHADOW_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/mail_shadow"
pnpm run migrate:up && pnpm run migrate:down --all && pnpm run migrate:up
docker exec jeeta-v2-mail-rt psql -U postgres -d mail_dev -Atc "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'"
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
cd ../.. && docker rm -f jeeta-v2-mail-rt && unset DATABASE_URL SHADOW_DATABASE_URL ADMIN_DATABASE_URL
```

Expected: both `migrate:up` runs end with `All migrations have been successfully applied.`; `migrate:down --all` reverts `20261002000000_baseline`; the count prints `16` (15 tables + `_prisma_migrations`); the parity gate prints `No difference detected.` and exits 0 (exit 2 = drift: fix `schema.prisma` or the baseline, never the gate). This plan's author ran the same `migration.sql`, `down.sql`, `down.sql`, `migration.sql`, `migration.sql` sequence with `psql -v ON_ERROR_STOP=1` against PostgreSQL 16: every step succeeded and 15 tables remained.

- [ ] **Step 5: Commit**

```bash
git add pnpm-workspace.yaml pnpm-lock.yaml tsconfig.json tsconfig.build.json services/mail deploy/env/mail.env.example ../docs/v2/contracts.md
git commit -m "feat(v2-mail): mail package, pins and the v2_mail baseline as a reversible pair"
```

---

### Task 2: Domain — the outbound rules

Spec §7.2 steps 1–5 and 8 ("Giden hat"), Ek A "mail (giden)"; contracts §6.2(a) `MAIL_LIMITS`, §4.6 (`encodeMailProbeEchoHeader`). v1 lifts (copies) of `email-message-id.ts` and `outbound/smtp-error.ts`; the threading helpers, the `CONVERSATIONAL` gate column and the echo header are new files (their v1 sources are services with Prisma and Nest dependencies, so the rules are restated, not copied).

**Files:**
- Copy: `backend/src/modules/marketing/channels/email-message-id.ts` → `v2/services/mail/src/domain/outbound/email-message-id.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/outbound/smtp-error.ts` → `v2/services/mail/src/domain/outbound/smtp-error.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/email-message-id.spec.ts` → `v2/services/mail/src/domain/outbound/email-message-id.spec.ts` (then edit — Step 1)
- Copy: `backend/src/modules/marketing/channels/outbound/smtp-error.spec.ts` → `v2/services/mail/src/domain/outbound/smtp-error.spec.ts` (then edit — Step 1)
- Create: `v2/services/mail/src/domain/outbound/threading.ts`, `send-gates.ts`, `probe-echo.ts`
- Test: `threading.spec.ts`, `send-gates.spec.ts`, `probe-echo.spec.ts` in `v2/services/mail/src/domain/outbound/`

**Interfaces:**
- Consumes: `normalizeAddress`, `isSingleAddress`, `hasHeaderInjection` (plan 01a `@jeeta/kernel` email-address); `MailClass`, `SuppressionReason`, `ProbeMarker`, `PROBE_ECHO_HEADER` (`@jeeta/contracts`); `MAIL_LIMITS` (Task 1).
- Produces: `newMessageId(id: string, fromAddress: string): string | null`, `toHeaderMessageId(id: string | null): string | null` (lifted); `classifySmtpError(e: unknown): SmtpClassification` with `SmtpClassification { kind: 'transient' | 'systemic' | 'permanent-recipient' | 'unknown'; retriable: boolean; code?: number; enhanced?: string }` (lifted); `replySubject(subject: string | null): string`, `capReferences(refs: readonly string[]): string[]`, `replyThreadFor(target: { messageId: string | null; references: readonly string[]; subject: string | null }): { subject: string; inReplyTo: string | null; references: string[] }`; `evaluateSendGates(input: GateInput): GateVerdict`, `suppressionBlocks(...)`, `RATE_MINUTE_MS`, `RATE_HOUR_MS`, `interface RateWindow`; `probeEchoHeaders(marker: ProbeMarker | null): Record<string, string>`.

The lifted files are copied from commit `a08d21a9` (the commit this plan was written against), so the SHA-256 checks of the edit scripts hold even after v1 changes. Each script names every edited v1 line range and the exact replacement lines, refuses to run on any other input, and checks its output. Run them from the repository root.

- [ ] **Step 1: Write the failing tests**

From the repository root, copy the two v1 specs and apply their edits (the imports move to the v2 layout, the real-looking domains become `example.*`, and `strict` + `noUncheckedIndexedAccess` fixes are made without changing what is asserted):

```bash
mkdir -p v2/services/mail/src/domain/outbound
git show a08d21a9:backend/src/modules/marketing/channels/email-message-id.spec.ts > v2/services/mail/src/domain/outbound/email-message-id.spec.ts
git show a08d21a9:backend/src/modules/marketing/channels/outbound/smtp-error.spec.ts > v2/services/mail/src/domain/outbound/smtp-error.spec.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/outbound/email-message-id.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/outbound/email-message-id.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '4c62d4316737641e70c44e464186aec840bc9d75ee3f65797ce76a8a459e9e61', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (89, 91, ["      expect(toHeaderMessageId('a@x.example.com')).toBe('<a@x.example.com>');", "      expect(toHeaderMessageId('<a@x.example.com>')).toBe('<a@x.example.com>');"]),  # replace v1 90-91
  (58, 60, ["      expect(newMessageId('log-1', 'Jeeta <no-reply@jeeta.example.com>')).toBe('log-1@jeeta.example.com');", "      expect(newMessageId('log-1', 'no-reply@jeeta.example.com')).toBe('log-1@jeeta.example.com');"]),  # replace v1 59-60
  (54, 55, ["      expect(a).toBe('7b1f0c2e-1111-2222-3333-444455556666@jeeta.example.com');"]),  # replace v1 55-55
  (51, 53, ["      const a = newMessageId('7b1f0c2e-1111-2222-3333-444455556666', 'jeeta.example.com');", "      const b = newMessageId('7b1f0c2e-1111-2222-3333-444455556666', 'jeeta.example.com');"]),  # replace v1 52-53
  (25, 27, ["      expect(normalizeMessageId('<a@x.example.com> (added by postmaster)')).toBe('a@x.example.com');", "      expect(normalizeMessageId('  <a@x.example.com>\\r\\n')).toBe('a@x.example.com');"]),  # replace v1 26-27
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '50d894ba0edcdf74a488a12a4b71a12ecb259ff5c240e86297c3d608ed3df90f', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/outbound/smtp-error.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/outbound/smtp-error.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '2d141b46716a211d3f9a8549c29e315738f454da785f3b5d2ef4b0c217ed70e4', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '2d141b46716a211d3f9a8549c29e315738f454da785f3b5d2ef4b0c217ed70e4', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

Expected: `lifted v2/services/mail/src/domain/outbound/email-message-id.spec.ts`, `lifted v2/services/mail/src/domain/outbound/smtp-error.spec.ts`.

`v2/services/mail/src/domain/outbound/threading.spec.ts`:

```ts
import { capReferences, NO_SUBJECT, replySubject, replyThreadFor } from './threading';

describe('reply threading (spec §7.2 step 5; v1 message-sender.service.ts:60-71, 526-576)', () => {
  it('adds "Re: " once and never rewrites an existing prefix (Re / YNT / AW)', () => {
    expect(replySubject('Fiyat teklifi')).toBe('Re: Fiyat teklifi');
    expect(replySubject('Re: Fiyat teklifi')).toBe('Re: Fiyat teklifi');
    expect(replySubject('YNT: Fiyat teklifi')).toBe('YNT: Fiyat teklifi');
    expect(replySubject('AW[2]: Angebot')).toBe('AW[2]: Angebot');
  });

  it('answers a mail without a subject with the v1 placeholder and caps the subject at 200 characters', () => {
    expect(replySubject(null)).toBe(NO_SUBJECT);
    expect(replySubject('   ')).toBe(NO_SUBJECT);
    expect(replySubject('x'.repeat(300))).toHaveLength(200);
  });

  it('keeps the root and the newest 19 ids when the chain is longer than 20', () => {
    const ids = Array.from({ length: 30 }, (_, i) => `m${i}@example.com`);
    const capped = capReferences(ids);
    expect(capped).toHaveLength(20);
    expect(capped[0]).toBe('m0@example.com');
    expect(capped[19]).toBe('m29@example.com');
    expect(capped[1]).toBe('m11@example.com');
  });

  it('builds In-Reply-To and References (parent last) from the stored inbound row', () => {
    const t = replyThreadFor({ messageId: '<Parent@Example.COM>', references: ['<root@example.com>', 'root@example.com'], subject: 'Soru' });
    expect(t).toEqual({ inReplyTo: 'Parent@example.com', references: ['root@example.com', 'Parent@example.com'], subject: 'Re: Soru' });
  });

  it('gives a mail without a Message-ID no threading headers, only the subject', () => {
    expect(replyThreadFor({ messageId: null, references: ['x@example.com'], subject: 'Soru' })).toEqual({ inReplyTo: null, references: [], subject: 'Re: Soru' });
  });
});
```

`v2/services/mail/src/domain/outbound/send-gates.spec.ts`:

```ts
import { evaluateSendGates, suppressionBlocks, type GateInput } from './send-gates';

const now = new Date('2026-10-02T12:00:00.000Z');
const base = (over: Partial<GateInput> = {}): GateInput => ({
  recipient: { kind: 'EMAIL', value: 'musteri@example.com' }, textLength: 10, paused: false, mailClass: 'CONVERSATIONAL',
  suppressions: [], replyTargetFromRecipient: true, latestInboundFromRecipientAt: null,
  minute: { count: 0, oldestQueuedAt: null }, hour: { count: 0, oldestQueuedAt: null }, now, ...over,
});

describe('send gates (spec §7.2 step 2, contracts §6.2(c) SendMail step 5)', () => {
  it('passes an ordinary reply', () => {
    expect(evaluateSendGates(base())).toEqual({ kind: 'pass' });
  });

  it.each([
    ['two addresses', 'a@example.com, b@example.com'],
    ['a CR/LF header writer', 'a@example.com\r\nBcc: b@example.com'],
    ['a NUL byte', 'a@example.com\u0000'],
    ['a display-name form', 'Ali <a@example.com>'],
  ])('refuses %s as INVALID_RECIPIENT before anything else', (_label, value) => {
    expect(evaluateSendGates(base({ recipient: { kind: 'EMAIL', value }, paused: true }))).toEqual({ kind: 'refuse', code: 'INVALID_RECIPIENT', detail: null });
  });

  it('refuses a recipient of another kind and a text over 20 000 code points', () => {
    expect(evaluateSendGates(base({ recipient: { kind: 'PHONE_E164', value: '+905000000001' } })).kind).toBe('refuse');
    expect(evaluateSendGates(base({ textLength: 20_001 }))).toEqual({ kind: 'refuse', code: 'TEXT_TOO_LONG', detail: null });
  });

  it('refuses a paused mailbox (either pause reason)', () => {
    expect(evaluateSendGates(base({ paused: true }))).toEqual({ kind: 'refuse', code: 'ACCOUNT_PAUSED', detail: null });
  });

  it('lets a reply through a hard bounce only when the reply target was written by this recipient (v1 reply exemption)', () => {
    const rows = [{ reason: 'HARD_BOUNCE' as const, createdAt: new Date('2026-09-01T00:00:00Z') }];
    expect(suppressionBlocks(rows, true, null)).toBeNull();
    expect(suppressionBlocks(rows, false, null)).toBe('HARD_BOUNCE');
    expect(evaluateSendGates(base({ suppressions: rows, replyTargetFromRecipient: false }))).toEqual({ kind: 'refuse', code: 'SUPPRESSED', detail: 'HARD_BOUNCE' });
  });

  it('lifts a complaint only for mail the recipient wrote AFTER complaining', () => {
    const rows = [{ reason: 'COMPLAINT' as const, createdAt: new Date('2026-10-01T00:00:00Z') }];
    expect(suppressionBlocks(rows, true, new Date('2026-09-30T00:00:00Z'))).toBe('COMPLAINT');
    expect(suppressionBlocks(rows, true, new Date('2026-10-01T10:00:00Z'))).toBeNull();
  });

  it('never suppresses the SYSTEM class (the opt-out acknowledgement)', () => {
    const rows = [{ reason: 'RECIPIENT_UNKNOWN' as const, createdAt: now }];
    expect(evaluateSendGates(base({ mailClass: 'SYSTEM', suppressions: rows, replyTargetFromRecipient: false }))).toEqual({ kind: 'pass' });
  });

  it('delays instead of refusing at 10 per minute, until the oldest counted send leaves the window', () => {
    const oldest = new Date(now.getTime() - 45_000);
    expect(evaluateSendGates(base({ minute: { count: 10, oldestQueuedAt: oldest } }))).toEqual({ kind: 'rate-limited', retryAfterMs: 15_000 });
    expect(evaluateSendGates(base({ minute: { count: 9, oldestQueuedAt: oldest } }))).toEqual({ kind: 'pass' });
  });

  it('delays at 120 per hour', () => {
    const oldest = new Date(now.getTime() - 3_000_000);
    expect(evaluateSendGates(base({ hour: { count: 120, oldestQueuedAt: oldest } }))).toEqual({ kind: 'rate-limited', retryAfterMs: 600_000 });
  });
});
```

`v2/services/mail/src/domain/outbound/probe-echo.spec.ts` (pins the domain helper to the contracts codec, which the domain may not import):

```ts
import { encodeMailProbeEchoHeader } from '@jeeta/contracts/probe-marker';
import { probeEchoHeaders } from './probe-echo';

describe('X-Jeeta-Probe-Echo (contracts §4.6)', () => {
  it('is byte-identical to the Node codec, and absent without a probe', () => {
    const m = { runId: '01900000-0000-7000-8000-0000000000b1', turn: 2, depth: 'transport' as const };
    expect(probeEchoHeaders(m)).toEqual({ 'X-Jeeta-Probe-Echo': encodeMailProbeEchoHeader(m) });
    expect(probeEchoHeaders(null)).toEqual({});
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/outbound`   Expected: FAIL, 5 suites, each with `Cannot find module './<name>' from 'src/domain/outbound/<name>.spec.ts'`.

- [ ] **Step 3: Implement**

From the repository root, copy the two v1 sources and apply their edits (imports to `@jeeta/kernel`; `any` replaced by the structural `SmtpErrorLike`; `code !== undefined` guards for `noUncheckedIndexedAccess`):

```bash
git show a08d21a9:backend/src/modules/marketing/channels/email-message-id.ts > v2/services/mail/src/domain/outbound/email-message-id.ts
git show a08d21a9:backend/src/modules/marketing/channels/outbound/smtp-error.ts > v2/services/mail/src/domain/outbound/smtp-error.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/outbound/email-message-id.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/outbound/email-message-id.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '8325ad897f8a56e3fd1ef5474fdcb0207ef21a8311297cba71fec812b02ba556', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (34, 35, ["  if (bracketed) v = bracketed[1] ?? '';"]),  # replace v1 35-35
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'dd3390f617a3d0d3578295a4736930a2011f3afeff156ed43d26caaa47367e7f', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/outbound/smtp-error.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/outbound/smtp-error.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '16abbd56ad2f28c2d93193fd4f063cf27495370ede8b84f5794f263147aa0e31', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (130, 131, ["  if (code !== undefined && code >= 500 && code < 600) {"]),  # replace v1 131-131
  (128, 129, ["  if (code !== undefined && code >= 400 && code < 500) return result('transient', true, code, enhanced);"]),  # replace v1 129-129
  (110, 111, ["  if (errCode === 'EAUTH' || (code !== undefined && AUTH_CODES.has(code))) return result('systemic', false, code, enhanced);"]),  # replace v1 111-111
  (102, 104, ["    typeof err.responseCode === 'number' && Number.isFinite(err.responseCode) && err.responseCode >= 100 && err.responseCode <= 599", "      ? err.responseCode"]),  # replace v1 103-104
  (94, 96, ["  const errCode = scalar(err.code ?? (response ? response.code : ''));", "  const command = scalar(err.command);"]),  # replace v1 95-96
  (89, 90, ["    response && typeof response.message === 'string' ? response.message : '',"]),  # replace v1 90-90
  (84, 86, ["  // v2: a structural view instead of `any` (typescript-eslint recommendedTypeChecked); same fields read.", "  const err: SmtpErrorLike = typeof e === 'string' ? { message: e } : e;", "  const response = err.response && typeof err.response === 'object' ? (err.response as SmtpErrorLike) : null;"]),  # replace v1 85-86
  (81, 81, ["/** The fields a nodemailer error, a Nest exception or a plain Error may carry. */", "interface SmtpErrorLike {", "  message?: unknown;", "  response?: unknown;", "  code?: unknown;", "  command?: unknown;", "  responseCode?: unknown;", "}", "", "function scalar(v: unknown): string {", "  return typeof v === 'string' || typeof v === 'number' ? String(v) : '';", "}", ""]),  # insert v1 82-81
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '69709e992c1a81c4028aafe556af3844da8aafc46d66cba4507c6b545d41a2f4', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

Expected: `lifted v2/services/mail/src/domain/outbound/email-message-id.ts`, `lifted v2/services/mail/src/domain/outbound/smtp-error.ts`.

`v2/services/mail/src/domain/outbound/threading.ts`:

```ts
import { MAIL_LIMITS } from '../mail-limits';
import { normalizeMessageId } from './email-message-id';

/**
 * Reply threading, lifted from v1 `backend/src/modules/marketing/channels/message-sender.service.ts`
 * (`REPLY_PREFIX_RE` :60, `MAX_REFERENCES` :65, `replySubject` :526-536, `capReferences` :571-576).
 * v1 read the parent from a provider body (`meta.raw`); v2 reads it from mail's own `inbound_items`
 * row (spec §7.2 step 5), so the helpers take the stored fields instead of a raw object.
 */

/** DETECT, never rewrite (v1 `reply-subject-prefix`): Re / AW / SV / VS / VB / YNT / Yanıt / RIF / RES / ODP / Antw. */
export const REPLY_PREFIX_RE = /^\s*(re|aw|sv|vs|vb|ynt|yan[ıi]t|rif|res|odp|antw)\s*(\[\d+\])?\s*:/i;

/** v1 `NO_SUBJECT` (adapters/email.adapter.ts:34): the subject when the parent had none. */
export const NO_SUBJECT = '(no subject)';

/** The subject to reply WITH: an already-prefixed subject is kept, otherwise "Re: " is added; ≤ 200 chars. */
export function replySubject(parentSubject: string | null): string {
  const subject = typeof parentSubject === 'string' ? parentSubject.trim() : '';
  if (!subject) return NO_SUBJECT;
  return (REPLY_PREFIX_RE.test(subject) ? subject : `Re: ${subject}`).slice(0, 200);
}

/** The root anchors the thread and the recent ids are what clients match on, so the middle is dropped. */
export function capReferences(ids: readonly string[]): string[] {
  const unique: string[] = [];
  for (const id of ids) if (!unique.includes(id)) unique.push(id);
  if (unique.length <= MAIL_LIMITS.referencesMax) return unique;
  const root = unique[0];
  const tail = unique.slice(-(MAIL_LIMITS.referencesMax - 1));
  return root === undefined ? tail : [root, ...tail];
}

export interface ReplyThread {
  /** Normalised parent Message-ID (no brackets), or null when the parent had none (a `syn:` item). */
  inReplyTo: string | null;
  /** Normalised ids: the parent's References, then the parent itself (RFC 5322 §3.6.4), ≤ 20. */
  references: string[];
  subject: string;
}

/** Spec §7.2 step 5: a mail without a Message-ID gets a reply with no threading headers, only the subject. */
export function replyThreadFor(parent: { messageId: string | null; references: readonly string[]; subject: string | null }): ReplyThread {
  const subject = replySubject(parent.subject);
  const parentId = normalizeMessageId(parent.messageId);
  if (!parentId) return { inReplyTo: null, references: [], subject };
  const chain: string[] = [];
  for (const r of parent.references) {
    const id = normalizeMessageId(r);
    if (id) chain.push(id);
  }
  chain.push(parentId);
  return { inReplyTo: parentId, references: capReferences(chain), subject };
}
```

`v2/services/mail/src/domain/outbound/send-gates.ts`:

```ts
import { hasHeaderInjection, isSingleAddress, normalizeAddress } from '@jeeta/kernel';
import type { MailClass, SuppressionReason } from '@jeeta/contracts';
import { MAIL_LIMITS } from '../mail-limits';

/**
 * The send gates of spec §7.2 step 2, in order. They are v1 `outbound/mail-class.ts`'s
 * `CONVERSATIONAL` column (`GATE_MATRIX.CONVERSATIONAL`, :199-231: singleRecipient always, the
 * suppression reasons only when we reach out first, sendingPaused always) plus the `SYSTEM` class
 * (the opt-out acknowledgement, which no suppression stops). Bulk, İYS, quota, daily cap, quiet hours
 * and the unsubscribe headers are out of scope in v2 (spec §7.2 "Kapsam dışı").
 *
 * Pure: the caller reads the rows (suppressions, the reply target, the rate windows) and passes them.
 */
export interface RateWindow {
  /** Rows of this mailbox queued in the window (REFUSED / CANCELLED and the row being queued excluded). */
  count: number;
  /** The oldest counted `queuedAt` in the window; null when count = 0. */
  oldestQueuedAt: Date | null;
}

export interface GateInput {
  recipient: { kind: string; value: string };
  /** outboundTextLength(text) of contracts §4.1: Unicode code points. */
  textLength: number;
  paused: boolean;
  mailClass: MailClass;
  /** Suppression rows matching the recipient's address hashes (any key of the ring). */
  suppressions: ReadonlyArray<{ reason: SuppressionReason; createdAt: Date }>;
  /** The reply target `inbound_items` row was written by this recipient (normalised From = recipient). */
  replyTargetFromRecipient: boolean;
  /** Newest `receivedAt` of an inbound item of this mailbox from this recipient, or null. */
  latestInboundFromRecipientAt: Date | null;
  minute: RateWindow;
  hour: RateWindow;
  now: Date;
}

export type GateVerdict =
  | { kind: 'pass' }
  | { kind: 'refuse'; code: 'INVALID_RECIPIENT' | 'TEXT_TOO_LONG' | 'ACCOUNT_PAUSED' | 'SUPPRESSED'; detail: string | null }
  | { kind: 'rate-limited'; retryAfterMs: number };

const MINUTE_MS = 60_000;
const HOUR_MS = 3_600_000;
const MAX_TEXT = 20_000;

/** v1 suppression.service.ts:333-352, the two questions: deliverability reasons are lifted by a reply to
 *  the recipient's own mail; a complaint only by a mail they wrote AFTER complaining. */
export function suppressionBlocks(
  rows: GateInput['suppressions'],
  replyTargetFromRecipient: boolean,
  latestInboundFromRecipientAt: Date | null,
): SuppressionReason | null {
  for (const row of rows) {
    if (row.reason === 'HARD_BOUNCE' || row.reason === 'RECIPIENT_UNKNOWN') {
      if (!replyTargetFromRecipient) return row.reason;
      continue;
    }
    // COMPLAINT
    const wroteSince = latestInboundFromRecipientAt !== null && latestInboundFromRecipientAt.getTime() > row.createdAt.getTime();
    if (!wroteSince) return row.reason;
  }
  return null;
}

function retryAfter(w: RateWindow, windowMs: number, now: Date): number {
  const oldest = w.oldestQueuedAt ? w.oldestQueuedAt.getTime() : now.getTime();
  return Math.max(0, oldest + windowMs - now.getTime());
}

export function evaluateSendGates(g: GateInput): GateVerdict {
  // 1. recipient (and the text length the capability descriptor promises, §4.1)
  const value = g.recipient.value;
  if (g.recipient.kind !== 'EMAIL' || hasHeaderInjection(value) || !isSingleAddress(value) || normalizeAddress(value) === null) {
    return { kind: 'refuse', code: 'INVALID_RECIPIENT', detail: null };
  }
  if (g.textLength > MAX_TEXT) return { kind: 'refuse', code: 'TEXT_TOO_LONG', detail: null };
  // 2. mailbox paused (operator or the systemic SMTP auth stop)
  if (g.paused) return { kind: 'refuse', code: 'ACCOUNT_PAUSED', detail: null };
  // 3. suppression (SYSTEM skips it)
  if (g.mailClass !== 'SYSTEM') {
    const reason = suppressionBlocks(g.suppressions, g.replyTargetFromRecipient, g.latestInboundFromRecipientAt);
    if (reason) return { kind: 'refuse', code: 'SUPPRESSED', detail: reason };
  }
  // 4. rate (D58 sliding windows, D131): delays, never refuses
  if (g.minute.count >= MAIL_LIMITS.sendsPerMinute) return { kind: 'rate-limited', retryAfterMs: retryAfter(g.minute, MINUTE_MS, g.now) };
  if (g.hour.count >= MAIL_LIMITS.sendsPerHour) return { kind: 'rate-limited', retryAfterMs: retryAfter(g.hour, HOUR_MS, g.now) };
  return { kind: 'pass' };
}

export const RATE_MINUTE_MS = MINUTE_MS;
export const RATE_HOUR_MS = HOUR_MS;
```

`v2/services/mail/src/domain/outbound/probe-echo.ts`:

```ts
import { PROBE_ECHO_HEADER } from '@jeeta/contracts';

/**
 * The business reply to a probe turn carries `X-Jeeta-Probe-Echo: run=<uuidv7>; turn=<n>` (contracts §4.6). The codec
 * `encodeMailProbeEchoHeader` lives in the Node-only entry `@jeeta/contracts/probe-marker`, which domain code may not
 * import (contracts §3.9 rule 1); this is the same format, and probe-echo.spec.ts pins it to the codec.
 */
export function probeEchoHeaders(probe: { runId: string; turn: number } | null): Record<string, string> {
  return probe === null ? {} : { [PROBE_ECHO_HEADER]: `run=${probe.runId}; turn=${probe.turn}` };
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/outbound && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 5 suites; `tsc` prints nothing and exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/domain/outbound
git commit -m "feat(v2-mail): outbound domain rules (Message-ID, SMTP classes, threading, send gates)"
```

---

### Task 3: Domain — RawMail, classification, authentication, quote stripping; the mailparser adapter

Spec §7.2 "Öğe başına ExamineMessage" steps 3, 8–10, Ek A "mail (gelen)". Lifts (copies) of `inbound/inbound-mail.types.ts`, `inbound/mail-classify.ts`, `inbound/mail-auth.ts`, `email-reply-text.ts` and their specs. The v1 parse functions of `inbound-mail.types.ts` call nodemailer's `addressparser`, which the domain may not import, so they move to the adapters — `parseAddressList` to `adapters/outbound/smtp/address-list.ts` (nodemailer has one import site in this service, `adapters/outbound/smtp/`: contracts §3.9, spec §13.2 rule 5, checked by plan 01c's `single-import-sites.arch.spec.ts` and Task 20), `toAddressList` and `rawMailFromParsed` to the new mailparser adapter, which re-exports `parseAddressList` — and `RawMail` gains `returnedTo` (the parsed addresses of a returned message).

**Files:**
- Copy: `backend/src/modules/marketing/channels/inbound/inbound-mail.types.ts` → `v2/services/mail/src/domain/inbound/inbound-mail.types.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/inbound/mail-classify.ts` → `v2/services/mail/src/domain/inbound/mail-classify.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/inbound/mail-auth.ts` → `v2/services/mail/src/domain/inbound/mail-auth.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/email-reply-text.ts` → `v2/services/mail/src/domain/inbound/email-reply-text.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/inbound/mail-classify.spec.ts`, `inbound/mail-auth.spec.ts`, `email-reply-text.spec.ts` → the same names in `v2/services/mail/src/domain/inbound/`; `backend/src/modules/marketing/channels/inbound/inbound-mail.types.spec.ts` → `v2/services/mail/src/adapters/outbound/parser/raw-mail.spec.ts` (then edit — Step 1)
- Create: `v2/services/mail/src/adapters/outbound/smtp/address-list.ts`, `v2/services/mail/src/adapters/outbound/parser/mailparser.adapter.ts`

**Interfaces:**
- Consumes: `normalizeAddress` and the address helpers of `@jeeta/kernel`; the default export of `nodemailer/lib/addressparser` (nodemailer 8.0.11, typed by `@types/nodemailer` 7.0.11); `Result`, `ok`, `err`; `MailKind`, `InboundSkipReason`, `AuthVerdict` (`@jeeta/contracts`).
- Produces: `interface RawMail` (lifted, plus `returnedTo: MailAddress[]`), `interface MailAddress`, `isTooOldToIngest(internalDate: Date, opts: { resuming: boolean; now: number }): boolean`, `primaryAddress(list: readonly MailAddress[]): string`, `primaryName(list: readonly MailAddress[]): string`, `headerLineValue(raw: RawMail, name: string): string | null`, `synthesizeAttachmentBody(attachments): string | null` (all in `inbound-mail.types.ts`); `classifyMail(raw: RawMail, opts: { ownAddresses: readonly string[] }): { kind: MailKind; reason: InboundSkipReason | null }`; `assessAuth(mail: RawMail): AuthAssessment` with `AuthAssessment { verdict: AuthVerdict; spf: string | null; dkim: string | null; dmarc: string | null; source: 'headers' | 'provider' | 'none' }`; `stripQuotedReply(text: string): string`; `parseAddressList(raw: string | null | undefined): MailAddress[]` (`adapters/outbound/smtp/address-list.ts`, re-exported by `mailparser.adapter.ts`); `class MailparserParser implements MailParser` with `parse(source: Uint8Array, meta: { uid: number; internalDate: Date; sizeBytes: number; truncated: boolean }): Promise<Result<RawMail, { deterministic: true; reason: string }>>`.

- [ ] **Step 1: Write the failing tests**

From the repository root:

```bash
mkdir -p v2/services/mail/src/domain/inbound v2/services/mail/src/adapters/outbound/parser v2/services/mail/src/adapters/outbound/smtp
git show a08d21a9:backend/src/modules/marketing/channels/inbound/mail-classify.spec.ts > v2/services/mail/src/domain/inbound/mail-classify.spec.ts
git show a08d21a9:backend/src/modules/marketing/channels/inbound/mail-auth.spec.ts > v2/services/mail/src/domain/inbound/mail-auth.spec.ts
git show a08d21a9:backend/src/modules/marketing/channels/email-reply-text.spec.ts > v2/services/mail/src/domain/inbound/email-reply-text.spec.ts
git show a08d21a9:backend/src/modules/marketing/channels/inbound/inbound-mail.types.spec.ts > v2/services/mail/src/adapters/outbound/parser/raw-mail.spec.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/mail-classify.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/mail-classify.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'c16d2030bd4817da8efefa1d8298ab23c164566685bd1f59c96cb1ce680ba741', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (165, 166, ["    const c = classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Auto-Submitted', 'auto-replied']) }));"]),  # replace v1 166-166
  (158, 159, ["    const c = classifyMail(mailFrom('no-reply@acme.example.com'), { ownAddresses: ['no-reply@acme.example.com'] });"]),  # replace v1 159-159
  (152, 153, ["    const c = classifyMail(mailFrom('info@acme.example.com'), { ownAddresses: ['Info@acme.example.com'] });"]),  # replace v1 153-153
  (142, 149, ["    expect(classifyMail(mailFrom('bouncer@acme.example.com')).kind).toBe('HUMAN');"]),  # replace v1 143-149
  (135, 136, ["      classifyMail(mailFrom('MicrosoftExchange329e71ec88ae4615bbc36ab6ce41109e@acme.example.net')).kind,"]),  # replace v1 136-136
  (131, 133, ["    expect(classifyMail(mailFrom('bounces+abc123@mg.acme.example.com')).kind).toBe('DAEMON');", "    expect(classifyMail(mailFrom('bounce-42-user=acme.example.com@sender.example.net')).kind).toBe('DAEMON');"]),  # replace v1 132-133
  (126, 128, ["    expect(classifyMail(mailFrom('notification-team@acme.example.com')).kind).toBe('HUMAN');", "    expect(classifyMail(mailFrom('no-reply-service@acme.example.com')).kind).toBe('HUMAN');"]),  # replace v1 127-128
  (122, 124, ["    expect(classifyMail(mailFrom('notifications@acme.example.com')).kind).toBe('DAEMON');", "    expect(classifyMail(mailFrom('no-reply@acme.example.com')).kind).toBe('DAEMON');"]),  # replace v1 123-124
  (115, 117, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['X-Autoreply', 'yes']) })).kind).toBe('AUTO_REPLY');", "    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['X-Autorespond', 'on']) })).kind).toBe('AUTO_REPLY');"]),  # replace v1 116-117
  (111, 112, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['X-Listing', 'yes']) })).kind).toBe('HUMAN');"]),  # replace v1 112-112
  (107, 108, ["    expect(classifyMail(mailFrom('news@list.example.org', { headerLines: lines(['List-Id', '<x.y>']) })).kind).toBe('LIST');"]),  # replace v1 108-108
  (105, 106, ["      classifyMail(mailFrom('news@list.example.org', { headerLines: lines(['List-Unsubscribe', '<mailto:x@y.example.org>']) })).kind,"]),  # replace v1 106-106
  (103, 104, ["    expect(classifyMail(mailFrom('news@list.example.org', { hasListHeaders: true })).kind).toBe('LIST');"]),  # replace v1 104-104
  (95, 96, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Precedence', 'bulking'])})).kind).toBe('HUMAN');"]),  # replace v1 96-96
  (90, 92, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Precedence', 'bulk']) })).kind).toBe('LIST');", "    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Precedence', 'auto_reply']) })).kind).toBe("]),  # replace v1 91-92
  (86, 87, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Auto-Submitted', 'no']) })).kind).toBe('HUMAN');"]),  # replace v1 87-87
  (83, 84, ["    expect(classifyMail(mailFrom('a@b.example.com', { headerLines: lines(['Auto-Submitted', 'auto-replied']) })).kind).toBe("]),  # replace v1 84-84
  (74, 75, ["        headerLines: lines(['X-Failed-Recipients', 'yok@musteri.example.org']),"]),  # replace v1 75-75
  (54, 55, ["      mailFrom('fbl@ispmail.example.org', {"]),  # replace v1 55-55
  (44, 45, ["      mailFrom('patron@musteri.example.org', {"]),  # replace v1 45-45
  (21, 22, ["    expect(classifyMail(mailFrom('someone@musteri.example.org')).kind).toBe('HUMAN');"]),  # replace v1 22-22
  (12, 13, ["    const c = classifyMail(mailFrom('Tarık <tarik@musteri.example.org>'));"]),  # replace v1 13-13
  (0, 1, ["import { rawMail, parseContentType } from './inbound-mail.types';", "import { parseAddressList } from '../../adapters/outbound/parser/mailparser.adapter';"]),  # replace v1 1-1
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'c2e66960651e415a85a37d96c74b89d34b2cf182315fc5f027377ff3385c2bab', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/mail-auth.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/mail-auth.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'dbad9da97a944317f60fa860c1c717e5ebed85188e65d53f84acf6f17bb721ca', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (108, 109, ["    const a = assessAuth(mail(ar('mx.jeeta; dkim=pass header.d=acme.example.com header.i=@acme.example.com')));"]),  # replace v1 109-109
  (102, 103, ["    const a = assessAuth(mail(ar('mx.jeeta; spf=pass smtp.mailfrom=acme.example.com; dkim=fail; dmarc=fail')));"]),  # replace v1 103-103
  (96, 97, ["    expect(authVerdict(mail([], { providerAuth: { dkim: '{@acme.example.com : pass}' } }))).toBe('pass');"]),  # replace v1 97-97
  (75, 76, ["        ...ar('mx.jeeta; dmarc=fail header.from=musteri.example.org'),"]),  # replace v1 76-76
  (66, 67, ["      mail(ar('mx.jeeta; dmarc=pass header.from=musteri.example.org', 'mx.jeeta; dmarc=fail header.from=musteri.example.org')),"]),  # replace v1 67-67
  (59, 60, ["      mail(ar('mx.jeeta; dmarc=fail header.from=musteri.example.org', 'mx.jeeta; dmarc=pass header.from=musteri.example.org')),"]),  # replace v1 60-60
  (47, 48, ["    expect(authVerdict(mail(ar('mx.jeeta; dkim=fail header.d=list.example.org; dkim=pass header.d=acme.example.com; spf=fail')))).toBe("]),  # replace v1 48-48
  (43, 44, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=fail; dkim=pass header.d=acme.example.com')))).toBe('pass');"]),  # replace v1 44-44
  (41, 42, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=fail smtp.mailfrom=acme.example.com')))).toBe('unknown');"]),  # replace v1 42-42
  (35, 37, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=softfail smtp.mailfrom=acme.example.com')))).toBe('unknown');", "    expect(authVerdict(mail(ar('mx.jeeta; spf=softfail; dkim=pass header.d=acme.example.com')))).toBe('pass');"]),  # replace v1 36-37
  (29, 30, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=fail smtp.mailfrom=evil.example.net; dkim=fail header.d=evil.example.net')))).toBe('fail');"]),  # replace v1 30-30
  (23, 24, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=fail smtp.mailfrom=evil.example.net; dmarc=fail header.from=musteri.example.org')))).toBe("]),  # replace v1 24-24
  (19, 20, ["    expect(authVerdict(mail(ar('mx.jeeta; spf=pass smtp.mailfrom=acme.example.com; dkim=pass header.d=acme.example.com; dmarc=pass header.from=acme.example.com')))).toBe('pass');"]),  # replace v1 20-20
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'f50fc3ff517cb1dae5d16823b732c4fecf3970c391505d8d3d5041722a4f005e', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/email-reply-text.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/email-reply-text.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '61adab7fd22cecfc47d9c76ca252796fed652744c8f1f6aea2f37244e9b25da2', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (161, 162, ["        'From: Hummy Tummy <admin@tenant.example.com>',"]),  # replace v1 162-162
  (149, 150, ["        'Kime: Tarık <tarik@musteri.example.org>',"]),  # replace v1 150-150
  (147, 148, ["        'Kimden: Hummy Tummy <admin@tenant.example.com>',"]),  # replace v1 148-148
  (122, 123, ["        '<admin@tenant.example.com> şunu yazdı:',"]),  # replace v1 123-123
  (110, 111, ["        '<admin@tenant.example.com> wrote:',"]),  # replace v1 111-111
  (31, 32, ["      '8 Eyl 2026 Sal, saat 14:02 tarihinde Hummy Tummy <admin@tenant.example.com> şunu yazdı:',"]),  # replace v1 32-32
  (18, 19, ["      'On Mon, 8 Sep 2026 at 14:02, Hummy Tummy <admin@tenant.example.com> wrote:',"]),  # replace v1 19-19
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '0470369e92567ad26e62cfd385e71d744268686b5d841e522ea10bcc72920b9e', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/adapters/outbound/parser/raw-mail.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/adapters/outbound/parser/raw-mail.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '775118901d5d8c16b605dcaea55aa2d76ec87169558a9552ac482b666a60e055', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (325, 326, ["    expect(mail.references).toEqual(['a@x.example.com', 'b@x.example.com']);"]),  # replace v1 326-326
  (321, 324, ["    expect(mail.from).toEqual([{ address: 'attacker@evil.example.net', name: '<ceo@victim.example.net>' }]);", "    expect(mail.replyTo[0]?.address).toBe('forms@relay.example.org');", "    expect(mail.to[0]?.address).toBe('info@acme.example.com');"]),  # replace v1 322-324
  (313, 317, ["        from: { value: [{ address: 'attacker@evil.example.net', name: '<ceo@victim.example.net>' }] },", "        replyTo: { value: [{ address: 'forms@relay.example.org', name: 'Web Formu' }] },", "        to: { value: [{ address: 'info@acme.example.com', name: '' }] },", "        references: '<a@x.example.com> <b@x.example.com>',"]),  # replace v1 314-317
  (246, 246, ["      returnedTo: [],"]),  # insert v1 247-246
  (162, 163, ["    expect(preferredRecipients(mail)).toEqual(['mailbox@tenanta.example.com', 'cc@tenanta.example.com']);"]),  # replace v1 163-163
  (159, 161, ["      to: [{ address: 'mailbox@tenanta.example.com', name: '' }],", "      cc: [{ address: 'cc@tenanta.example.com', name: '' }],"]),  # replace v1 160-161
  (152, 153, ["    expect(preferredRecipients(mail)).toEqual(['mailbox@tenantb.example.com']);"]),  # replace v1 153-153
  (149, 151, ["      envelopeTo: ['Mailbox@tenantb.example.com'],", "      to: [{ address: 'mailbox@tenanta.example.com', name: '' }],"]),  # replace v1 150-151
  (90, 91, ["    expect(toAddressList('Ali <ali@acme.example.com>')).toEqual([{ address: 'ali@acme.example.com', name: 'Ali' }]);"]),  # replace v1 91-91
  (86, 87, ["    expect(toAddressList(parsed).map((a) => a.address)).toEqual(['a@x.example.com', 'b@x.example.com']);"]),  # replace v1 87-87
  (83, 85, ["      { value: [{ address: 'a@x.example.com', name: '' }] },", "      { value: [{ address: 'b@x.example.com', name: 'B' }] },"]),  # replace v1 84-85
  (77, 79, ["    const parsed = { value: [{ address: 'Ali@acme.example.com', name: 'Ali' }], text: 'Ali <Ali@acme.example.com>' };", "    expect(toAddressList(parsed)).toEqual([{ address: 'ali@acme.example.com', name: 'Ali' }]);"]),  # replace v1 78-79
  (69, 71, ["    expect(parseAddressList('Hummy Tummy\\r\\n <admin@tenant.example.com>')).toEqual([", "      { address: 'admin@tenant.example.com', name: 'Hummy Tummy' },"]),  # replace v1 70-71
  (63, 64, ["    expect(parseAddressList('a@b.example.com\\r\\nBcc: victim@c.example.com')).toEqual([]);"]),  # replace v1 64-64
  (52, 54, ["    const list = parseAddressList('Tarık <Tarik@acme.example.com>');", "    expect(list[0]).toEqual({ address: 'tarik@acme.example.com', name: 'Tarık' });"]),  # replace v1 53-54
  (45, 48, ["    expect(parseAddressList('Team:ali@acme.example.com,ayse@acme.example.com;').map((a) => a.address)).toEqual([", "      'ali@acme.example.com',", "      'ayse@acme.example.com',"]),  # replace v1 46-48
  (38, 41, ["    const list = parseAddressList('Ali <ali@acme.example.com>, Ayse <ayse@acme.example.com>');", "    expect(list.map((a) => a.address)).toEqual(['ali@acme.example.com', 'ayse@acme.example.com']);", "    expect(primaryAddress(list)).toBe('ali@acme.example.com');"]),  # replace v1 39-41
  (30, 32, ["    const list = parseAddressList('Hummy Tummy <admin@tenant.example.com>');", "    expect(primaryAddress(list)).toBe('admin@tenant.example.com');"]),  # replace v1 31-32
  (23, 26, ["    const list = parseAddressList('\"<ceo@victim.example.net>\" <attacker@evil.example.net>');", "    expect(list).toEqual([{ address: 'attacker@evil.example.net', name: '<ceo@victim.example.net>' }]);", "    expect(primaryAddress(list)).toBe('attacker@evil.example.net');"]),  # replace v1 24-26
  (21, 22, ["    // ceo@victim.example.net here, which attributed the attacker's mail to the"]),  # replace v1 22-22
  (15, 17, ["} from '../../../domain/inbound/inbound-mail.types';", "import { parseAddressList, rawMailFromParsed, toAddressList } from './mailparser.adapter';"]),  # replace v1 16-17
  (13, 14, []),  # delete v1 14-14
  (7, 8, []),  # delete v1 8-8
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '99138f38fd4789fa77548f498ca013ae29c3e21068b4332a62f7d2d783d7f13c', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

Expected: four `lifted …` lines.

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/inbound src/adapters/outbound/parser`   Expected: FAIL, 4 suites: `mail-classify.spec.ts` and `mail-auth.spec.ts` with `Cannot find module './inbound-mail.types'`, `raw-mail.spec.ts` with `Cannot find module '../../../domain/inbound/inbound-mail.types'`, `email-reply-text.spec.ts` with `Cannot find module './email-reply-text'`.

- [ ] **Step 3: Implement**

From the repository root:

```bash
git show a08d21a9:backend/src/modules/marketing/channels/inbound/inbound-mail.types.ts > v2/services/mail/src/domain/inbound/inbound-mail.types.ts
git show a08d21a9:backend/src/modules/marketing/channels/inbound/mail-classify.ts > v2/services/mail/src/domain/inbound/mail-classify.ts
git show a08d21a9:backend/src/modules/marketing/channels/inbound/mail-auth.ts > v2/services/mail/src/domain/inbound/mail-auth.ts
git show a08d21a9:backend/src/modules/marketing/channels/email-reply-text.ts > v2/services/mail/src/domain/inbound/email-reply-text.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/inbound-mail.types.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/inbound-mail.types.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '84c2ce1dfbc5219d50aa4aec9c319b498227262bc5d29d076867cdeeba71f691', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (441, 587, []),  # delete v1 442-587
  (440, 440, ["    returnedTo: partial.returnedTo ?? [],"]),  # insert v1 441-440
  (386, 387, ["  return opts.now - ms > MAX_INGEST_AGE_MS;"]),  # replace v1 387-387
  (380, 381, ["  opts: { resuming: boolean; now: number },"]),  # replace v1 381-381
  (203, 266, []),  # delete v1 204-266
  (128, 182, ["  /** v2: the `To` of a returned message inside a report part, parsed by the parser adapter", "   *  (delivery-report.ts reads it; the domain cannot import nodemailer's addressparser). */", "  returnedTo: MailAddress[];"]),  # replace v1 129-182
  (11, 12, [" * `\"<ceo@target.example.com>\" <attacker@example.net>` attribute a mail to any address, and"]),  # replace v1 12-12
  (0, 3, ["import { isSingleAddress, normalizeAddress } from '@jeeta/kernel';", "import type { AuthVerdict, InboundSkipReason, MailKind } from '@jeeta/contracts';", "import { normalizeMessageId } from '../outbound/email-message-id';", "", "// v2: the item states, skip reasons, mail kinds and verdicts are the contract vocabularies (contracts §6.2(b), §4.3).", "export type { AuthVerdict, InboundSkipReason, MailKind };"]),  # replace v1 1-3
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'ffa8e1f321979cabf10449def20cd8a17b925160d064d74d595373a374475c1e', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/mail-classify.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/mail-classify.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '1dc7e7f9505b58cc57c4a143675bda29b6125265bdead90e8edc413271876dd5', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (153, 166, []),  # delete v1 154-166
  (87, 88, [" * cover: `bounces+abc123@`, `bounce-42-user=example.org@`, `mailer-daemon-xyz@`"]),  # replace v1 88-88
  (70, 71, [" * `notification-team@example.org`, which may well be a person."]),  # replace v1 71-71
  (52, 55, ["  /** The mailbox's own addresses — v2: the mailbox address and its SMTP and IMAP users. */"]),  # replace v1 53-55
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'b6aadf9fb63e087e9d6885b39be4735116ca3f5936c43b77223fe563755a4b3f', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/mail-auth.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/mail-auth.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '6905e4cca9809ff8654c605ede7aac35b7468d3840971316a4cac950d67fa449', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (121, 122, ["  return other ? (other[1] ?? v) : v;"]),  # replace v1 122-122
  (110, 111, [" * per-domain map (`{@example.org : pass}`). Pull the result word out of whichever"]),  # replace v1 111-111
  (105, 106, ["  return { spf: out['spf'] ?? null, dkim: out['dkim'] ?? null, dmarc: out['dmarc'] ?? null };"]),  # replace v1 106-106
  (99, 101, ["    const method = (m[1] ?? '').toLowerCase();", "    const result = (m[2] ?? '').toLowerCase();"]),  # replace v1 100-101
  (8, 9, [" * `owner@customer.example.org` (any `p=none` domain will do, which is most Turkish"]),  # replace v1 9-9
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'f6f2d6767d39ba22c0afea35ff287b55dce32717497a7e22dac094a9f12a9df4', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/email-reply-text.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/email-reply-text.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'c95f7aedc07eb2fc11b2120499b79c62dc96b2232a5966cb5bdc8a114120c9be', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (271, 272, ["    while ((label = HTML_HEADER_LABEL.exec(window)) !== null) labels.add((label[1] ?? '').toLowerCase());"]),  # replace v1 272-272
  (194, 195, ["    const previous = (lines[start - 1] ?? '').trim();"]),  # replace v1 195-195
  (189, 191, ["  while (i >= 0 && !(lines[i] ?? '').trim()) i--;", "  if (i < 0 || !QUOTED_LINE.test((lines[i] ?? '').trim())) return -1;"]),  # replace v1 190-191
  (175, 176, ["    if (SIGNATURE_DELIMITER.test((lines[i] ?? '').trim())) return i;"]),  # replace v1 176-176
  (166, 167, ["  const previous = (lines[at - 1] ?? '').trim();"]),  # replace v1 167-167
  (154, 155, ["    if (OUTLOOK_HEADER_LINE.test((lines[i] ?? '').trim())) {"]),  # replace v1 155-155
  (134, 135, ["      const next = (lines[i + span] ?? '').trim();"]),  # replace v1 135-135
  (126, 127, ["    const line = (lines[i] ?? '').trim();"]),  # replace v1 127-127
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'fba9db28bab5cba2d9373d3015c45dfd9fe558bcd2089c57f13a95d7626a4d04', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

What the four scripts change, in words (the scripts are the exact edits): imports move to `@jeeta/kernel` and `@jeeta/contracts` types; the v1 parse functions that call nodemailer's `addressparser` are removed from `inbound-mail.types.ts` (they live in the two adapter files below) and `RawMail` gains `returnedTo`; `isTooOldToIngest` takes `now` as a required argument (no wall clock in the domain); the v1 classification `PLATFORM_OWN` is removed from `mail-classify.ts` (v2 has no platform sender); `noUncheckedIndexedAccess` fixes (`?? ''`, `?? null`); the comment examples use `example.*` domains.

`v2/services/mail/src/adapters/outbound/smtp/address-list.ts` (nodemailer's `addressparser` is imported here and nowhere else outside `smtp/`):

```ts
import addressparser from 'nodemailer/lib/addressparser';
import { hasHeaderInjection, isSingleAddress, normalizeAddress } from '@jeeta/kernel';
import type { MailAddress } from '../../../domain/inbound/inbound-mail.types';

/**
 * An address header → MailAddress[] (v1 `backend/src/modules/marketing/channels/inbound/inbound-mail.types.ts:205-266`,
 * moved here unchanged). It lives beside the SMTP adapter because nodemailer has ONE import site in this service,
 * `adapters/outbound/smtp/` (contracts §3.9 single import sites, spec §13.2 rule 5); the mailparser adapter imports it
 * from here, and domain code may not import nodemailer's addressparser at all.
 */
export function parseAddressList(raw: string | null | undefined): MailAddress[] {
  if (typeof raw !== 'string' || !raw.trim()) return [];
  const unfolded = raw.replace(/\r?\n[ \t]+/g, ' ');
  if (hasHeaderInjection(unfolded)) return [];
  let entries: { address?: string; name?: string }[];
  try {
    entries = addressparser(unfolded, { flatten: true });
  } catch {
    return [];
  }
  const out: MailAddress[] = [];
  for (const entry of entries ?? []) {
    const address = normalizeAddress(entry?.address);
    if (!address || !isSingleAddress(address)) continue;
    out.push({ address, name: String(entry?.name ?? '').trim() });
  }
  return out;
}
```

`v2/services/mail/src/adapters/outbound/parser/mailparser.adapter.ts`:

```ts
import { simpleParser } from 'mailparser';
import { err, isSingleAddress, normalizeAddress, ok, type Result } from '@jeeta/kernel';
import { headerFromReturnedMessage } from '../../../domain/inbound/delivery-report';
import {
  parseContentType, rawMail, type InboundSource, type MailAddress, type MailContentType, type MailPart, type RawAttachment, type RawMail, type RawMailHeaderLine,
} from '../../../domain/inbound/inbound-mail.types';
import type { MailParser } from '../../../application/ports/mail-parser.port';
import { parseAddressList } from '../smtp/address-list';

/** Re-exported so the lifted specs keep importing it from the parser adapter; the function itself lives in
 *  `../smtp/address-list.ts`, beside nodemailer's one import site (contracts §3.9, spec §13.2 rule 5). */
export { parseAddressList };

/**
 * mailparser → the lifted RawMail. `toAddressList` and `rawMailFromParsed` are v1
 * `backend/src/modules/marketing/channels/inbound/inbound-mail.types.ts:444-588`, moved here unchanged except that the
 * result carries `returnedTo` (v2): domain code may not import nodemailer's addressparser (contracts §3.9).
 */
export function toAddressList(value: unknown): MailAddress[] {
  if (value == null) return [];
  if (typeof value === 'string') return parseAddressList(value);
  if (Array.isArray(value)) return value.flatMap((v) => toAddressList(v));
  const obj = value as { value?: unknown; text?: unknown; address?: unknown; name?: unknown };
  if (Array.isArray(obj.value)) {
    const out: MailAddress[] = [];
    for (const entry of obj.value as { address?: string; name?: string; group?: unknown }[]) {
      if (Array.isArray(entry?.group)) {
        out.push(...toAddressList(entry.group));
        continue;
      }
      const address = normalizeAddress(entry?.address);
      if (!address || !isSingleAddress(address)) continue;
      out.push({ address, name: String(entry?.name ?? '').trim() });
    }
    return out;
  }
  if (typeof obj.address === 'string') {
    const address = normalizeAddress(obj.address);
    return address && isSingleAddress(address) ? [{ address, name: typeof obj.name === 'string' ? obj.name.trim() : '' }] : [];
  }
  if (typeof obj.text === 'string') return parseAddressList(obj.text);
  return [];
}

const REPORT_PART_RE = /^(?:message\/(?:delivery-status|feedback-report|disposition-notification|rfc822(?:-headers)?)|text\/rfc822-headers)/i;
const RETURNED_MESSAGE_RE = /^(?:text|message)\/rfc822(?:-headers)?/i;
const RETURNED_HEAD_BYTES = 16 * 1024;

interface ParsedLike {
  from?: unknown; to?: unknown; cc?: unknown; replyTo?: unknown; subject?: string; messageId?: string; inReplyTo?: string;
  references?: string | string[]; headerLines?: readonly { key?: string; line?: string }[];
  headers?: { get?(name: string): unknown; has?(name: string): boolean }; text?: string; html?: string | false;
  attachments?: readonly { filename?: string; contentType?: string; size?: number; content?: unknown }[];
}

function contentOf(content: unknown): string {
  if (typeof content === 'string') return content;
  if (content instanceof Uint8Array) return Buffer.from(content).toString('utf8');
  return '';
}

function contentTypeOf(parsed: ParsedLike): MailContentType | null {
  const raw = parsed?.headers?.get?.('content-type');
  if (!raw) return null;
  if (typeof raw === 'string') return parseContentType(raw);
  const structured = raw as { value?: unknown; params?: Record<string, unknown> };
  if (typeof structured.value !== 'string') return null;
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(structured.params ?? {})) params[String(key).toLowerCase()] = typeof value === 'string' ? value : String(value);
  return { value: structured.value.toLowerCase(), params };
}

/** v1's envelope shape (inbound-mail.types.ts:468-478): what the SERVER knows that the message cannot tell us. */
export interface ParsedMailEnvelope {
  source: InboundSource; itemKey: string; internalDate?: Date | null; sizeBytes?: number | null; envelopeTo?: string[]; bodyTruncated?: boolean;
}

export function rawMailFromParsed(p: ParsedLike, envelope: ParsedMailEnvelope): RawMail {
  const headerLines: RawMailHeaderLine[] = (p.headerLines ?? [])
    .filter((h) => h && typeof h.line === 'string')
    .map((h) => ({ key: String(h.key ?? '').toLowerCase(), line: String(h.line) }));
  const reportParts: MailPart[] = [];
  const attachments: RawAttachment[] = [];
  for (const a of p.attachments ?? []) {
    const contentType = String(a?.contentType ?? '');
    if (REPORT_PART_RE.test(contentType)) {
      const text = contentOf(a?.content);
      reportParts.push({ contentType, text: RETURNED_MESSAGE_RE.test(contentType) ? text.slice(0, RETURNED_HEAD_BYTES) : text });
      continue;
    }
    attachments.push({ filename: a?.filename ? String(a.filename) : null, contentType: contentType || null, sizeBytes: typeof a?.size === 'number' ? a.size : null });
  }
  return rawMail({
    source: envelope.source, itemKey: envelope.itemKey, from: toAddressList(p.from), replyTo: toAddressList(p.replyTo), to: toAddressList(p.to),
    cc: toAddressList(p.cc), envelopeTo: envelope.envelopeTo ?? [], subject: typeof p.subject === 'string' ? p.subject : null, messageId: p.messageId ?? null,
    inReplyTo: p.inReplyTo ?? null, references: Array.isArray(p.references) ? p.references : p.references ? [p.references] : [],
    headerLines, contentType: contentTypeOf(p), hasListHeaders: Boolean(p.headers?.has?.('list') || p.headers?.has?.('list-unsubscribe')),
    internalDate: envelope.internalDate ?? null, sizeBytes: envelope.sizeBytes ?? null, text: typeof p.text === 'string' ? p.text : null,
    html: typeof p.html === 'string' ? p.html : null, attachments, reportParts, bodyTruncated: envelope.bodyTruncated ?? false,
    returnedTo: parseAddressList(headerFromReturnedMessage(reportParts, 'to')),
  });
}

/** MailParser port over mailparser's simpleParser (v1 adapters/email.adapter.ts:395-461 used the same parser). A parse
 *  failure is deterministic (the same bytes fail again): the drain counts it toward quarantine (D145). */
export class MailparserParser implements MailParser {
  async parse(source: Uint8Array, meta: { uid: number; internalDate: Date; sizeBytes: number; truncated: boolean }): Promise<Result<RawMail, { deterministic: true; reason: string }>> {
    try {
      const parsed = await simpleParser(Buffer.from(source.buffer, source.byteOffset, source.byteLength), { skipImageLinks: true, skipTextToHtml: true });
      return ok(rawMailFromParsed(parsed as ParsedLike, { source: 'imap', itemKey: `uid:${meta.uid}`, internalDate: meta.internalDate,
        sizeBytes: meta.sizeBytes, bodyTruncated: meta.truncated }));
    } catch (e) {
      return err({ deterministic: true, reason: e instanceof Error ? e.message.slice(0, 200) : 'PARSE_FAILED' });
    }
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/inbound src/adapters/outbound/parser && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 4 suites; `tsc` exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/domain/inbound services/mail/src/adapters/outbound/parser services/mail/src/adapters/outbound/smtp/address-list.ts
git commit -m "feat(v2-mail): inbound classification, sender authentication, quote stripping and the mailparser adapter"
```

---

### Task 4: Domain — delivery reports, bounce provenance, dedup key, identity, sync plan

Spec §7.2 "Gelen hat" (dedup key D35, the authenticated-address rule D140, `FIRST_CONNECT` / `CONTINUE` / `UIDVALIDITY_RESET`, bounce provenance); Ek A "mail (gelen)". Lifts of `inbound/delivery-report.ts` (+ spec) and `inbound/dsn-provenance.ts`; `dsn-provenance.ts` loses its Prisma client and takes the `ProvenanceLookup` port shape instead.

**Files:**
- Copy: `backend/src/modules/marketing/channels/inbound/delivery-report.ts` → `v2/services/mail/src/domain/inbound/delivery-report.ts` (then edit — Step 3)
- Copy: `backend/src/modules/marketing/channels/inbound/delivery-report.spec.ts` → `v2/services/mail/src/domain/inbound/delivery-report.spec.ts` (then edit — Step 1)
- Copy: `backend/src/modules/marketing/channels/inbound/dsn-provenance.ts` → `v2/services/mail/src/domain/inbound/dsn-provenance.ts` (then edit — Step 3)
- Create: `v2/services/mail/src/domain/inbound/dedup-key.ts`, `identity.ts`, `sync-plan.ts`
- Test: `dedup-key.spec.ts`, `identity.spec.ts`, `sync-plan.spec.ts` in `v2/services/mail/src/domain/inbound/` (and the lifted `delivery-report.spec.ts`)

**Interfaces:**
- Consumes: `RawMail`, `MailAddress` (Task 3); `MAIL_LIMITS` (Task 1); `SyncFolderMode`, `ChannelSuppressionCode`, `AuthVerdict` (`@jeeta/contracts`).
- Produces: `parseDeliveryReport(input: { headerLines; contentType; reportParts; text; returnedTo }): DeliveryReport`, `suppressibleRecipients(report: DeliveryReport): SuppressibleRecipient[]`; `interface ProvenanceLookup { sentToWithin(tenantId: string, addressNorm: string, since: Date): Promise<boolean>; findSentByMessageId(tenantId: string, messageId: string): Promise<{ toAddressNorm: string | null } | null> }`, `corroborateReport(db: ProvenanceLookup, tenantId: string, report: DeliveryReport, targets: readonly SuppressibleRecipient[], now: Date): Promise<CorroboratedReport>`; `dedupKeyOf(messageId: string | null, facts: { mailboxId: string; folder: string; internalDate: Date; fromNorm: string; subject: string | null; source: Uint8Array }): Promise<string>` (WebCrypto SHA-256 → `syn:<64 hex>`); `automationCodeFor(facts): ChannelSuppressionCode | null`, `domainOfAddress(a: string): string | null`; `planSync(cursor: CursorView | null, serverUidValidity: number, now: Date): SyncPlan`, `selectUids(plan: SyncPlan, uids: readonly number[]): number[]`, `withinWindow(plan: SyncPlan, internalDate: Date): boolean`, `isSyncMode(v: string): v is SyncFolderMode`.

- [ ] **Step 1: Write the failing tests**

From the repository root:

```bash
git show a08d21a9:backend/src/modules/marketing/channels/inbound/delivery-report.spec.ts > v2/services/mail/src/domain/inbound/delivery-report.spec.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/delivery-report.spec.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/delivery-report.spec.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'c5a6b56bfe46868783b3277e7e71c0c6962928bfe944b6d6d9f0adead1e9773a', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (413, 414, ["          'Final-Recipient: rfc822; Yok@musteri.example.org',"]),  # replace v1 414-414
  (410, 411, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 411-411
  (386, 388, ["    expect(report.recipients[0]).toMatchObject({ recipient: 'patron@musteri.example.org', outcome: 'READ_RECEIPT' });", "    expect(report.originalMessageId).toBe('camp-1.rcpt-9@jeeta.example.com');"]),  # replace v1 387-388
  (376, 379, ["              'Reporting-UA: outlook.office.example.com; Microsoft Outlook',", "              'Final-Recipient: rfc822; patron@musteri.example.org',", "              'Original-Message-ID: <camp-1.rcpt-9@jeeta.example.com>',"]),  # replace v1 377-379
  (356, 357, ["            text: 'Feedback-Type: not-spam\\nOriginal-Rcpt-To: kisi@musteri.example.org',"]),  # replace v1 357-357
  (343, 344, ["      { address: 'sikayetci@musteri.example.org', reason: 'COMPLAINT', status: null, diagnostic: null },"]),  # replace v1 344-344
  (341, 342, ["    expect(report.recipients[0]).toMatchObject({ recipient: 'sikayetci@musteri.example.org', outcome: 'COMPLAINT' });"]),  # replace v1 342-342
  (333, 335, ["              'Original-Mail-From: admin@jeeta.example.com',", "              'Original-Rcpt-To: sikayetci@musteri.example.org',"]),  # replace v1 334-335
  (313, 314, ["    expect(suppressibleRecipients(report).map((t) => t.address)).toEqual(['yok@musteri.example.org']);"]),  # replace v1 314-314
  (309, 311, ["        ['From: destek@acme.example.com', 'To: baska@musteri.example.org', 'Message-ID: <x@acme.example.com>'],", "        'rfc822; yok@musteri.example.org',"]),  # replace v1 310-311
  (300, 301, ["      withReturned('5.1.1', ['From: destek@acme.example.com', 'To: a@musteri.example.org, b@musteri.example.org', 'Message-ID: <x@acme.example.com>']),"]),  # replace v1 301-301
  (292, 293, ["      withReturned('4.2.2', ['From: destek@acme.example.com', 'To: dolu@musteri.example.org', 'Message-ID: <9f1c-uuid@acme.example.com>']),"]),  # replace v1 293-293
  (286, 287, ["      { address: 'yok@musteri.example.org', reason: 'HARD_BOUNCE', status: '5.1.1', diagnostic: null },"]),  # replace v1 287-287
  (284, 285, ["    expect(report.originalMessageId).toBe('9f1c-uuid@acme.example.com');"]),  # replace v1 285-285
  (282, 283, ["      withReturned('5.1.1', ['From: destek@acme.example.com', 'To: \"Yok Bey\" <Yok@musteri.example.org>', 'Message-ID: <9f1c-uuid@acme.example.com>']),"]),  # replace v1 283-283
  (270, 271, ["            text: ['From: destek@acme.example.com', 'Subject: Teklif', '', 'Message-ID: <typed-in-the-body@acme.example.com>'].join('\\r\\n'),"]),  # replace v1 271-271
  (267, 268, ["          { contentType: 'message/delivery-status', text: 'Final-Recipient: rfc822; yok@musteri.example.org\\nStatus: 5.1.1' },"]),  # replace v1 268-268
  (265, 266, ["      dsn('Final-Recipient: rfc822; yok@musteri.example.org\\nStatus: 5.1.1', {"]),  # replace v1 266-266
  (260, 261, ["    expect(report.originalMessageId).toBe('9f1c-uuid@acme.example.com');"]),  # replace v1 261-261
  (256, 258, ["        ['From: destek@acme.example.com', 'To: yok@musteri.example.org', 'Message-ID:', ' <9f1c-uuid@acme.example.com>', 'Subject: Teklif'],", "        'rfc822; yok@musteri.example.org',"]),  # replace v1 257-258
  (242, 243, ["          text: ['Reporting-MTA: dns; mx.acme.example.com', '', `Final-Recipient: ${finalRecipient}`, 'Action: failed', `Status: ${status}`].join("]),  # replace v1 243-243
  (231, 232, ["    const report = parseDeliveryReport(dsn('Final-Recipient: rfc822; yok@musteri.example.org\\nStatus: 5.1.1'));"]),  # replace v1 232-232
  (227, 228, ["    expect(report.originalMessageId).toBe('camp-1.rcpt-9@jeeta.example.com');"]),  # replace v1 228-228
  (220, 221, ["            text: ['From: admin@jeeta.example.com', 'Message-ID: <camp-1.rcpt-9@jeeta.example.com>', 'Subject: Teklif'].join("]),  # replace v1 221-221
  (217, 218, ["          { contentType: 'message/delivery-status', text: 'Final-Recipient: rfc822; yok@musteri.example.org\\nStatus: 5.1.1' },"]),  # replace v1 218-218
  (215, 216, ["      dsn(['Final-Recipient: rfc822; yok@musteri.example.org', 'Status: 5.1.1'].join('\\n'), {"]),  # replace v1 216-216
  (210, 211, ["    expect(report.originalMessageId).toBe('camp-1.rcpt-9@jeeta.example.com');"]),  # replace v1 211-211
  (205, 206, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 206-206
  (202, 204, ["          'Reporting-MTA: dns; mx.acme.example.com',", "          'Original-Message-ID: <camp-1.rcpt-9@jeeta.example.com>',"]),  # replace v1 203-204
  (192, 193, ["    expect(report.recipients.map((r) => r.recipient)).toEqual(['yok@musteri.example.org', 'dolu@musteri.example.org']);"]),  # replace v1 193-193
  (188, 189, ["        text: 'The following message to <yok@musteri.example.org> was undeliverable.\\n550 5.1.1 unknown',"]),  # replace v1 189-189
  (186, 187, ["          { key: 'x-failed-recipients', line: 'X-Failed-Recipients: yok@musteri.example.org, dolu@musteri.example.org' },"]),  # replace v1 187-187
  (177, 178, ["    expect(report.recipients.map((r) => r.recipient)).toEqual(['yok@musteri.example.org']);"]),  # replace v1 178-178
  (170, 171, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 171-171
  (168, 169, ["          'This is the mail system at host mx.acme.example.com.',"]),  # replace v1 169-169
  (155, 156, ["    expect(report.recipients[0]?.outcome).toBe('UNKNOWN');"]),  # replace v1 156-156
  (153, 154, ["      dsn(['Final-Recipient: rfc822; belirsiz@musteri.example.org', 'Action: failed'].join('\\n')),"]),  # replace v1 154-154
  (147, 148, ["    expect(report.recipients[0]?.outcome).toBe('UNKNOWN');"]),  # replace v1 148-148
  (141, 142, ["          'Final-Recipient: rfc822; dolu@musteri.example.org',"]),  # replace v1 142-142
  (126, 127, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 127-127
  (118, 120, ["    expect(report.recipients[0]?.outcome).toBe('HARD_BOUNCE');", "    expect(report.recipients[0]?.status).toBe('5.1.1');"]),  # replace v1 119-120
  (112, 113, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 113-113
  (103, 104, ["    expect(report.recipients[0]?.diagnostic).toBe("]),  # replace v1 104-104
  (96, 97, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 97-97
  (89, 90, ["    expect(report.recipients[0]?.recipient).toBe('musteri@acme.example.com');"]),  # replace v1 90-90
  (82, 84, ["          'Original-Recipient: rfc822;musteri@acme.example.com',", "          'Final-Recipient: rfc822; forwarded@mailbox.example.org',"]),  # replace v1 83-84
  (74, 75, ["      { address: 'yok@musteri.example.org', reason: 'HARD_BOUNCE', status: '5.1.1', diagnostic: null },"]),  # replace v1 75-75
  (69, 72, ["      ['dolu@musteri.example.org', 'SOFT_BOUNCE'],", "      ['yok@musteri.example.org', 'HARD_BOUNCE'],", "      ['tamam@musteri.example.org', 'DELIVERED'],"]),  # replace v1 70-72
  (61, 62, ["          'Final-Recipient: rfc822; tamam@musteri.example.org',"]),  # replace v1 62-62
  (57, 58, ["          'Final-Recipient: rfc822; yok@musteri.example.org',"]),  # replace v1 58-58
  (53, 54, ["          'Final-Recipient: rfc822; dolu@musteri.example.org',"]),  # replace v1 54-54
  (51, 52, ["          'Reporting-MTA: dns; mx.acme.example.com',"]),  # replace v1 52-52
  (43, 44, ["    expect(report.recipients[0]?.outcome).toBe('SOFT_BOUNCE');"]),  # replace v1 44-44
  (41, 42, ["      dsn(['Final-Recipient: rfc822; dolu@musteri.example.org', 'Action: delayed', 'Status: 4.2.2'].join('\\n')),"]),  # replace v1 42-42
  (34, 35, ["        diagnostic: 'smtp; 550 5.1.1 <yok@musteri.example.org>: Recipient address rejected',"]),  # replace v1 35-35
  (30, 31, ["        recipient: 'yok@musteri.example.org',"]),  # replace v1 31-31
  (22, 23, ["          'Diagnostic-Code: smtp; 550 5.1.1 <yok@musteri.example.org>: Recipient address rejected',"]),  # replace v1 23-23
  (19, 20, ["          'Final-Recipient: rfc822; Yok@musteri.example.org',"]),  # replace v1 20-20
  (17, 18, ["          'Reporting-MTA: dns; mx.acme.example.com',"]),  # replace v1 18-18
  (10, 11, ["  }));"]),  # replace v1 11-11
  (4, 5, ["  withReturnedTo(rawMail({"]),  # replace v1 5-5
  (0, 2, ["import { parseContentType, rawMail, type RawMail } from './inbound-mail.types';", "import { headerFromReturnedMessage, parseDeliveryReport, suppressibleRecipients } from './delivery-report';", "import { parseAddressList } from '../../adapters/outbound/parser/mailparser.adapter';", "", "/** v2: the parser adapter computes RawMail.returnedTo (domain code cannot use nodemailer's addressparser). */", "const withReturnedTo = (m: RawMail): RawMail => ({ ...m, returnedTo: parseAddressList(headerFromReturnedMessage(m.reportParts, 'to')) });"]),  # replace v1 1-2
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '8a48db9bac8419a879f3f214ef558da1e0f0266ef6526c82306ffd5f7ba9bd2b', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

Expected: `lifted v2/services/mail/src/domain/inbound/delivery-report.spec.ts`.

`v2/services/mail/src/domain/inbound/dedup-key.spec.ts`:

```ts
import { bodyStart, dedupKeyOf, synDedupKey } from './dedup-key';

const enc = (s: string): Uint8Array => new TextEncoder().encode(s);
const input = (body: string, over: Partial<Parameters<typeof synDedupKey>[0]> = {}) => ({
  mailboxId: '01900000-0000-7000-8000-0000000000c1', folder: 'INBOX', internalDate: new Date('2026-10-02T09:00:00.000Z'),
  fromNorm: 'musteri@example.com', subject: 'Soru', source: enc(`Subject: Soru\r\nFrom: musteri@example.com\r\n\r\n${body}`), ...over,
});

describe('dedup key (spec §7.2 "Tekilleştirme anahtarı", D35)', () => {
  it('is the normalised Message-ID when there is one', async () => {
    expect(await dedupKeyOf('<AbC@Example.COM>', input('x'))).toBe('AbC@example.com');
  });

  it('is "syn:" + 64 hex without one, and stable for the same mail', async () => {
    const a = await dedupKeyOf(null, input('Merhaba'));
    expect(a).toMatch(/^syn:[0-9a-f]{64}$/);
    expect(await dedupKeyOf(null, input('Merhaba'))).toBe(a);
  });

  it('changes with the body, the sender or the INTERNALDATE, but not with anything past the first 4 KiB of body', async () => {
    const base = await synDedupKey(input('a'.repeat(4096)));
    expect(await synDedupKey(input('b'))).not.toBe(base);
    expect(await synDedupKey(input('a'.repeat(4096), { fromNorm: 'baska@example.com' }))).not.toBe(base);
    expect(await synDedupKey(input('a'.repeat(4096), { internalDate: new Date('2026-10-02T09:00:01.000Z') }))).not.toBe(base);
    expect(await synDedupKey(input('a'.repeat(4096) + 'TAIL'))).toBe(base);
  });

  it('finds the body after CRLF CRLF and after LF LF', () => {
    expect(bodyStart(enc('A: b\r\n\r\nbody'))).toBe(8);
    expect(bodyStart(enc('A: b\n\nbody'))).toBe(6);
    expect(bodyStart(enc('A: b'))).toBe(4);
  });
});
```

`v2/services/mail/src/domain/inbound/identity.spec.ts`:

```ts
import { automationCodeFor, type IdentityFacts } from './identity';

const f = (over: Partial<IdentityFacts> = {}): IdentityFacts => ({
  verdict: 'pass', from: 'musteri@example.com', replyTo: null, firstContact: false, syncMode: 'CONTINUE',
  internalDate: new Date('2026-10-02T10:00:00Z'), lastDrainAt: new Date('2026-10-02T09:00:00Z'), ...over,
});

describe('identity rule (spec §7.2 "Yanıtın gideceği adres kanıtlanmış olmalıdır", D140)', () => {
  it('allows a pass without Reply-To, or with Reply-To on the sender domain (case-insensitive)', () => {
    expect(automationCodeFor(f())).toBeNull();
    expect(automationCodeFor(f({ replyTo: 'destek@EXAMPLE.com' }))).toBeNull();
  });

  it('suppresses a fail — even for a known contact', () => {
    expect(automationCodeFor(f({ verdict: 'fail', firstContact: false }))).toBe('UNAUTHENTICATED_SENDER');
  });

  it('suppresses a Reply-To on another domain', () => {
    expect(automationCodeFor(f({ replyTo: 'saldirgan@example.net' }))).toBe('REPLY_TO_UNVERIFIED');
  });

  it('suppresses an unknown verdict on first contact only', () => {
    expect(automationCodeFor(f({ verdict: 'unknown', firstContact: true }))).toBe('FIRST_CONTACT_UNAUTHENTICATED');
    expect(automationCodeFor(f({ verdict: 'unknown', firstContact: false }))).toBeNull();
  });

  it('applies the precedence UNAUTHENTICATED_SENDER > REPLY_TO_UNVERIFIED > FIRST_CONTACT_UNAUTHENTICATED > FIRST_CONNECT > UIDVALIDITY_RESET', () => {
    expect(automationCodeFor(f({ verdict: 'fail', replyTo: 'x@example.net', syncMode: 'FIRST_CONNECT' }))).toBe('UNAUTHENTICATED_SENDER');
    expect(automationCodeFor(f({ verdict: 'unknown', firstContact: true, replyTo: 'x@example.net' }))).toBe('REPLY_TO_UNVERIFIED');
    expect(automationCodeFor(f({ verdict: 'unknown', firstContact: true, syncMode: 'FIRST_CONNECT' }))).toBe('FIRST_CONTACT_UNAUTHENTICATED');
    expect(automationCodeFor(f({ syncMode: 'FIRST_CONNECT' }))).toBe('FIRST_CONNECT');
  });

  it('suppresses a re-read item older than the last drain after a UIDVALIDITY reset, but not newer mail', () => {
    expect(automationCodeFor(f({ syncMode: 'UIDVALIDITY_RESET', internalDate: new Date('2026-10-02T08:59:00Z') }))).toBe('UIDVALIDITY_RESET');
    expect(automationCodeFor(f({ syncMode: 'UIDVALIDITY_RESET', internalDate: new Date('2026-10-02T09:01:00Z') }))).toBeNull();
  });
});
```

`v2/services/mail/src/domain/inbound/sync-plan.spec.ts`:

```ts
import { planSync, selectUids, withinWindow } from './sync-plan';

const now = new Date('2026-10-02T12:00:00.000Z');

describe('SyncFolder modes (spec §7.2, contracts §6.2(c))', () => {
  it('FIRST_CONNECT without a cursor reads the last 24 h', () => {
    const p = planSync(null, 7, now);
    expect(p.mode).toBe('FIRST_CONNECT');
    expect(p.notBefore?.toISOString()).toBe('2026-10-01T12:00:00.000Z');
    expect(withinWindow(p, new Date('2026-10-01T11:59:59.000Z'))).toBe(false);
    expect(withinWindow(p, new Date('2026-10-01T12:00:00.000Z'))).toBe(true);
  });

  it('CONTINUE reads uid lastUid+1:* and drops the highest uid IMAP answers when nothing is newer', () => {
    const p = planSync({ uidValidity: 7, lastUid: 40, lastDrainAt: now, firstConnectAt: now }, 7, now);
    expect(p).toEqual({ mode: 'CONTINUE', search: { fromUid: 41 }, notBefore: null });
    expect(selectUids(p, [40])).toEqual([]);
    expect(selectUids(p, [43, 41, 41, 42])).toEqual([41, 42, 43]);
  });

  it('CONTINUE drains batches of 50; the SINCE modes take the whole window', () => {
    const cont = planSync({ uidValidity: 7, lastUid: 0, lastDrainAt: now, firstConnectAt: now }, 7, now);
    const many = Array.from({ length: 120 }, (_, i) => i + 1);
    expect(selectUids(cont, many)).toHaveLength(50);
    expect(selectUids(planSync(null, 7, now), many)).toHaveLength(120);
  });

  it('UIDVALIDITY_RESET re-reads from lastDrainAt − 1 h (firstConnectAt − 1 h when never drained)', () => {
    const drained = planSync({ uidValidity: 7, lastUid: 40, lastDrainAt: new Date('2026-10-02T10:00:00Z'), firstConnectAt: new Date('2026-09-01T00:00:00Z') }, 8, now);
    expect(drained.mode).toBe('UIDVALIDITY_RESET');
    expect(drained.notBefore?.toISOString()).toBe('2026-10-02T09:00:00.000Z');
    const never = planSync({ uidValidity: 7, lastUid: 40, lastDrainAt: null, firstConnectAt: new Date('2026-10-02T06:00:00Z') }, 8, now);
    expect(never.notBefore?.toISOString()).toBe('2026-10-02T05:00:00.000Z');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/inbound/delivery-report src/domain/inbound/dedup-key src/domain/inbound/identity src/domain/inbound/sync-plan`   Expected: FAIL, 4 suites, `Cannot find module` for `./delivery-report`, `./dedup-key`, `./identity`, `./sync-plan`.

- [ ] **Step 3: Implement**

From the repository root:

```bash
git show a08d21a9:backend/src/modules/marketing/channels/inbound/delivery-report.ts > v2/services/mail/src/domain/inbound/delivery-report.ts
git show a08d21a9:backend/src/modules/marketing/channels/inbound/dsn-provenance.ts > v2/services/mail/src/domain/inbound/dsn-provenance.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/delivery-report.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/delivery-report.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'ce4ef0832cafa5365477fffec23db43e1f2bdddcbd4d51bbc20b35e8a5dc59ea', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (371, 372, ["  const value = m ? (m[1] ?? '').trim() : '';"]),  # replace v1 372-372
  (364, 365, ["export function headerFromReturnedMessage(parts: readonly MailPart[], name: string): string | null {"]),  # replace v1 365-365
  (191, 193, ["    const only = returnedTo[0];", "    const block = unnamed[0];", "    if (returnedTo.length === 1 && only && block) recipients.push(recipientOf(only.address, block));"]),  # replace v1 192-193
  (160, 161, ["function parseDsn(text: string | null, parts: readonly MailPart[], returnedTo: readonly MailAddress[]): DeliveryReport {"]),  # replace v1 161-161
  (136, 137, ["        outcome: 'HARD_BOUNCE',"]),  # replace v1 137-137
  (121, 122, ["    const fromText = parseDsn(source.text, parts, source.returnedTo ?? []);"]),  # replace v1 122-122
  (114, 115, ["  if (dsn) return parseDsn(dsn, parts, source.returnedTo ?? []);"]),  # replace v1 115-115
  (88, 88, ["  /** v2: the returned message's `To`, parsed by the parser adapter (RawMail.returnedTo). */", "  returnedTo?: readonly MailAddress[];"]),  # insert v1 89-88
  (7, 8, []),  # delete v1 8-8
  (3, 3, ["  MailAddress,"]),  # insert v1 4-3
  (0, 2, ["import { isSingleAddress, normalizeAddress } from '@jeeta/kernel';", "import { normalizeMessageId } from '../outbound/email-message-id';"]),  # replace v1 1-2
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == 'bcf9babef7a37af100e65cf197963f441a6dc652cf32305eb907dd9a00167dd6', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
python3 - <<'EOF'
# edits v2/services/mail/src/domain/inbound/dsn-provenance.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/inbound/dsn-provenance.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == 'fdd631c1a0d4d73a639e49ef16f4bd120a0f36552dbe04c32a382346a8e6ac4a', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (222, 288, []),  # delete v1 223-288
  (217, 218, []),  # delete v1 218-218
  (215, 216, ["      // \"We could not check\" falls on the side of not suppressing a customer.", "      proved = false;"]),  # replace v1 216-216
  (201, 214, ["      // The mail we are told this is about, addressed to the person the report names. Both halves,", "      // or a known id suppresses strangers.", "      if (originalMessageId) {", "        const row = await db.findSentByMessageId(tenantId, originalMessageId);", "        proved = row !== null && row.toAddressNorm === norm;", "      }", "      // No id (or not ours): did we send this person anything recently?", "      if (!proved) proved = await db.sentToWithin(tenantId, norm, since);"]),  # replace v1 202-214
  (199, 200, ["    let proved = false;"]),  # replace v1 200-200
  (181, 182, ["  if (!tenantId) {"]),  # replace v1 182-182
  (178, 179, ["  now: Date,"]),  # replace v1 179-179
  (174, 176, ["  db: ProvenanceLookup,", "  tenantId: string,"]),  # replace v1 175-176
  (151, 158, []),  # delete v1 152-158
  (145, 150, ["export interface ProvenanceLookup {", "  /** A SENT `outbound_mail` row to this address whose `sentAt` is at or after `since`. */", "  sentToWithin(tenantId: string, addressNorm: string, since: Date): Promise<boolean>;", "  /** The SENT or UNCONFIRMED `outbound_mail` row carrying this (normalised) Message-ID, or null. */", "  findSentByMessageId(tenantId: string, messageId: string): Promise<{ toAddressNorm: string | null } | null>;"]),  # replace v1 146-150
  (139, 144, [" * v2: the two ledger questions corroboration asks (contracts §6.2(e) `SentMailProof` satisfies this", " * structurally). v1's Prisma-shaped `MailLogLookup` and its conversation-lane lookup are gone: v2 has", " * one send lane, the `outbound_mail` ledger."]),  # replace v1 140-144
  (0, 1, ["import { normalizeAddress } from '@jeeta/kernel';"]),  # replace v1 1-1
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '1115d2268d3a0d1ce576f81f64a4c4ecc69fac4dc1bba7e4225e104919c479e9', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

In words: `delivery-report.ts` takes `returnedTo` from `RawMail` instead of parsing addresses itself and exports `headerFromReturnedMessage`; `dsn-provenance.ts` replaces its Prisma calls by the two `ProvenanceLookup` questions (`sentByMailbox` is removed: v2 asks per tenant, the rows carry the mailbox), and `corroborateReport` takes `now`.

`v2/services/mail/src/domain/inbound/dedup-key.ts`:

```ts
import { MAIL_LIMITS } from '../mail-limits';
import { normalizeMessageId } from '../outbound/email-message-id';

/**
 * The dedup key of spec §7.2 "Tekilleştirme anahtarı" with the encoding of contracts D35: the normalised
 * Message-ID (no angle brackets, domain lower-cased, local part kept); without one, "syn:" + lower-case hex
 * SHA-256 of the UTF-8 bytes of "<mailboxId>|<folder>|<INTERNALDATE ISO>|<normalised from>|<subject>|"
 * followed by the first 4 096 raw bytes of the body after the header block. Stable across a UIDVALIDITY change
 * (no uid in it). WebCrypto (`globalThis.crypto.subtle`, as `requestHash` of @jeeta/contracts uses) keeps
 * this module free of `node:*` imports.
 */
export interface SynKeyInput {
  mailboxId: string;
  folder: string;
  internalDate: Date;
  fromNorm: string;
  subject: string | null;
  /** The raw source bytes; the body is what follows the first blank line (CRLF CRLF or LF LF). */
  source: Uint8Array;
}

export function bodyStart(source: Uint8Array): number {
  for (let i = 0; i + 1 < source.length; i++) {
    if (source[i] === 0x0a && source[i + 1] === 0x0a) return i + 2;
    if (source[i] === 0x0d && source[i + 1] === 0x0a && source[i + 2] === 0x0d && source[i + 3] === 0x0a) return i + 4;
  }
  return source.length;
}

function toHex(buf: ArrayBuffer): string {
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');
}

export async function synDedupKey(input: SynKeyInput): Promise<string> {
  const prefix = new TextEncoder().encode(
    `${input.mailboxId}|${input.folder}|${input.internalDate.toISOString()}|${input.fromNorm}|${input.subject ?? ''}|`,
  );
  const start = bodyStart(input.source);
  const body = input.source.subarray(start, start + MAIL_LIMITS.synDigestBodyBytes);
  const all = new Uint8Array(prefix.length + body.length);
  all.set(prefix, 0);
  all.set(body, prefix.length);
  return `syn:${toHex(await globalThis.crypto.subtle.digest('SHA-256', all))}`;
}

export async function dedupKeyOf(messageId: string | null, syn: SynKeyInput): Promise<string> {
  return normalizeMessageId(messageId) ?? (await synDedupKey(syn));
}
```

`v2/services/mail/src/domain/inbound/identity.ts`:

```ts
import type { AuthVerdict, ChannelSuppressionCode, SyncFolderMode } from '@jeeta/contracts';

/**
 * Spec §7.2 "Yanıtın gideceği adres kanıtlanmış olmalıdır — her turda" and the backlog modes of SyncFolder,
 * as one pure decision (contracts §6.2(c) ExamineMessage step 11, D140 precedence). The counterparty is
 * always the authenticated From; Reply-To is never the identity nor the reply target.
 */
export interface IdentityFacts {
  /** lifted assessAuth() verdict, already forced to 'unknown' when the server stamps no Authentication-Results. */
  verdict: AuthVerdict;
  /** normalised From address of the first From mailbox */
  from: string;
  /** normalised first Reply-To address, or null */
  replyTo: string | null;
  /** no SENT outbound_mail row of this mailbox to `from` (mail-local, spec §7.2 "ilk temas") */
  firstContact: boolean;
  syncMode: SyncFolderMode;
  internalDate: Date;
  /** cursor.lastDrainAt before this drain (UIDVALIDITY_RESET only) */
  lastDrainAt: Date | null;
}

export function domainOfAddress(address: string): string {
  const at = address.lastIndexOf('@');
  return at < 0 ? '' : address.slice(at + 1).toLowerCase().replace(/\.$/, '');
}

/** First match wins: UNAUTHENTICATED_SENDER > REPLY_TO_UNVERIFIED > FIRST_CONTACT_UNAUTHENTICATED > FIRST_CONNECT
 *  > UIDVALIDITY_RESET (D140). null = automation allowed. */
export function automationCodeFor(f: IdentityFacts): ChannelSuppressionCode | null {
  if (f.verdict === 'fail') return 'UNAUTHENTICATED_SENDER';
  if (f.replyTo !== null && domainOfAddress(f.replyTo) !== domainOfAddress(f.from)) return 'REPLY_TO_UNVERIFIED';
  if (f.verdict === 'unknown' && f.firstContact) return 'FIRST_CONTACT_UNAUTHENTICATED';
  if (f.syncMode === 'FIRST_CONNECT') return 'FIRST_CONNECT';
  if (f.syncMode === 'UIDVALIDITY_RESET' && f.lastDrainAt !== null && f.internalDate.getTime() <= f.lastDrainAt.getTime()) {
    return 'UIDVALIDITY_RESET';
  }
  return null;
}
```

`v2/services/mail/src/domain/inbound/sync-plan.ts`:

```ts
import type { SyncFolderMode } from '@jeeta/contracts';
import { MAIL_LIMITS } from '../mail-limits';

/** The cursor as SyncFolder sees it (mailbox_cursors, contracts §6.2(b)). */
export interface CursorView {
  uidValidity: number;
  lastUid: number;
  lastDrainAt: Date | null;
  firstConnectAt: Date;
}

export type SyncPlan =
  | { mode: 'FIRST_CONNECT'; search: { sinceDate: Date }; notBefore: Date }
  | { mode: 'CONTINUE'; search: { fromUid: number }; notBefore: null }
  | { mode: 'UIDVALIDITY_RESET'; search: { sinceDate: Date }; notBefore: Date };

/** contracts §6.2(c) "SyncFolder" mode table (v1 email-imap-poll.service.ts:559-579 + the v2 reset rule). */
export function planSync(cursor: CursorView | null, serverUidValidity: number, now: Date): SyncPlan {
  if (cursor === null) {
    const notBefore = new Date(now.getTime() - MAIL_LIMITS.firstConnectLookbackMs);
    return { mode: 'FIRST_CONNECT', search: { sinceDate: notBefore }, notBefore };
  }
  if (cursor.uidValidity === serverUidValidity) {
    return { mode: 'CONTINUE', search: { fromUid: cursor.lastUid + 1 }, notBefore: null };
  }
  const anchor = (cursor.lastDrainAt ?? cursor.firstConnectAt).getTime();
  const notBefore = new Date(anchor - MAIL_LIMITS.uidValidityResetLookbackMs);
  return { mode: 'UIDVALIDITY_RESET', search: { sinceDate: notBefore }, notBefore };
}

/** `n:*` always answers the highest uid even when nothing is newer (v1 email-imap-poll.service.ts:572-574): the
 *  candidate list is filtered, sorted and de-duplicated here. CONTINUE drains batches of 50 (spec §7.2); the two
 *  SINCE modes take their whole window in one drain, so a stopped backlog drain is simply redone (no cursor yet). */
export function selectUids(plan: SyncPlan, uids: readonly number[]): number[] {
  const out = plan.mode === 'CONTINUE' ? uids.filter((u) => u >= plan.search.fromUid) : [...uids];
  out.sort((a, b) => a - b);
  const unique = [...new Set(out)];
  return plan.mode === 'CONTINUE' ? unique.slice(0, MAIL_LIMITS.drainBatch) : unique;
}

/** INTERNALDATE filter of the two SINCE modes (client side, spec §7.2). */
export function withinWindow(plan: SyncPlan, internalDate: Date): boolean {
  return plan.notBefore === null || internalDate.getTime() >= plan.notBefore.getTime();
}

export function isSyncMode(v: string): v is SyncFolderMode {
  return v === 'FIRST_CONNECT' || v === 'CONTINUE' || v === 'UIDVALIDITY_RESET';
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/inbound && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json`   Expected: PASS, 7 suites; `tsc` exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/domain/inbound
git commit -m "feat(v2-mail): delivery reports, bounce provenance, dedup key, identity rule and sync plan"
```

---

### Task 5: Domain — IMAP target, the host guard, the ladders

Spec §7.2 "Geri çekilme" (login ladder 1 min → 60 min with a 6 h ceiling; network ladder 1 s → 5 min; 12 logins an hour), the imap-session state of §9.1; v1 M-31 (implicit TLS on 993/994, STARTTLS otherwise) and M-33 (no bare IP, no private network). Lift of `imap-target.ts`; the guard restates the rules of v1 `email-config.util.ts` without `node:dns` (the resolver is a port).

**Files:**
- Copy: `backend/src/modules/marketing/channels/imap-target.ts` → `v2/services/mail/src/domain/mailbox/imap-target.ts` (then edit — Step 3)
- Create: `v2/services/mail/src/domain/mailbox/mail-host-guard.ts`, `ladders.ts`
- Test: `imap-target.spec.ts`, `mail-host-guard.spec.ts`, `ladders.spec.ts` in `v2/services/mail/src/domain/mailbox/`

**Interfaces:**
- Consumes: `ImapWatcherState` (`@jeeta/contracts`); `MAIL_LIMITS` (Task 1).
- Produces: `imapConnectOptions(t: { host: string; port: number; secure: boolean; user: string; pass: string }, o: { timeoutMs: number; socketTimeoutMs: number }): Record<string, unknown>`, `isImplicitTlsImapPort(port: number): boolean`, `classifyImapError(e: unknown): { error: string; authFailure: boolean }`; `checkHostShape(host: string, allowPrivate: boolean): { ok: true; host: string } | { ok: false; reason: string }`, `checkResolved(addresses: readonly string[], allowPrivate: boolean): { ok: true } | { ok: false; reason: string }`, `isBlockedIp(ip: string): boolean`; `nextBackoffMs(failCount: number, authFailure?: boolean): number`, `networkBackoffMs(drops: number): number`, `ladderFor(reached: ImapWatcherState, kind: ImapError['kind']): 'login' | 'network'`, `loginBudgetWaitMs(loginsAt: readonly Date[], now: Date): number`, `imapSessionState(t): 'up' | 'down' | 'unknown'`.

- [ ] **Step 1: Write the failing tests**

`v2/services/mail/src/domain/mailbox/imap-target.spec.ts`:

```ts
import { classifyImapError, imapConnectOptions, isImplicitTlsImapPort } from './imap-target';

describe('imap-target (lifted v1 imap-target.ts, pruned)', () => {
  it('treats 993/994 as implicit TLS and demands STARTTLS on any other port', () => {
    expect(isImplicitTlsImapPort(993)).toBe(true);
    expect(isImplicitTlsImapPort(143)).toBe(false);
    expect(imapConnectOptions({ host: 'imap.example.com', port: 143, secure: false, user: 'u', pass: 'p' })['doSTARTTLS']).toBe(true);
    expect(imapConnectOptions({ host: 'imap.example.com', port: 993, secure: true, user: 'u', pass: 'p' })['doSTARTTLS']).toBeUndefined();
  });

  it('calls a refused socket a connect failure even with "login" in the text, and AUTHENTICATIONFAILED an auth failure', () => {
    expect(classifyImapError({ code: 'ECONNREFUSED', message: 'connect ECONNREFUSED login.example.com' }).authFailure).toBe(false);
    expect(classifyImapError({ message: 'AUTHENTICATIONFAILED Invalid credentials' })).toMatchObject({ reason: 'AUTH_FAILED', authFailure: true });
    expect(classifyImapError({ authenticationFailed: true, message: 'x' }).authFailure).toBe(true);
  });
});
```

`v2/services/mail/src/domain/mailbox/mail-host-guard.spec.ts`:

```ts
import { checkHostShape, checkResolved, ipFamily, isBlockedIp } from './mail-host-guard';

describe('mail host SSRF guard (v1 M-33; email-config.util.ts + safe-fetch.ts)', () => {
  it('refuses IP literals, header writers and non-hostnames; admits a host name', () => {
    expect(checkHostShape('203.0.113.7', false)).toEqual({ ok: false, reason: 'IP_LITERAL' });
    expect(checkHostShape('[::1]', false)).toEqual({ ok: false, reason: 'IP_LITERAL' });
    expect(checkHostShape('mail.example.com\r\nX: y', false)).toEqual({ ok: false, reason: 'HEADER_INJECTION' });
    expect(checkHostShape('mail.example.com:587', false)).toEqual({ ok: false, reason: 'NOT_A_HOSTNAME' });
    expect(checkHostShape('mail.example.com', false)).toEqual({ ok: true, host: 'mail.example.com' });
  });

  it('admits loopback only with MAIL_ALLOW_PRIVATE_HOSTS (tests)', () => {
    expect(checkHostShape('127.0.0.1', true)).toEqual({ ok: true, host: '127.0.0.1' });
    expect(checkResolved(['127.0.0.1'], true)).toEqual({ ok: true });
  });

  it('refuses a name when ANY resolved address is private, link-local or reserved', () => {
    expect(checkResolved(['198.51.100.2'], false)).toEqual({ ok: false, reason: 'PRIVATE_ADDRESS' });
    expect(checkResolved(['93.184.216.34', '10.0.0.5'], false)).toEqual({ ok: false, reason: 'PRIVATE_ADDRESS' });
    expect(checkResolved([], false)).toEqual({ ok: false, reason: 'UNRESOLVABLE' });
    expect(checkResolved(['93.184.216.34'], false)).toEqual({ ok: true });
  });

  it('classifies the IPv4/IPv6 ranges of v1 isBlockedIp, mapped forms included', () => {
    for (const ip of ['127.0.0.1', '169.254.169.254', '172.16.0.1', '192.168.1.1', '100.64.0.1', '::1', 'fe80::1', 'fd00::1',
      '::ffff:169.254.169.254', '::ffff:a9fe:a9fe', '64:ff9b::1', '2001:db8::1']) expect(isBlockedIp(ip)).toBe(true);
    for (const ip of ['93.184.216.34', '2606:4700::1111']) expect(isBlockedIp(ip)).toBe(false);
    expect(ipFamily('999.1.1.1')).toBe(0);
  });
});
```

`v2/services/mail/src/domain/mailbox/ladders.spec.ts`:

```ts
import { imapSessionState, ladderFor, loginBudgetWaitMs, networkBackoffMs, nextBackoffMs } from './ladders';

describe('ladders and the login budget (spec §7.2 "Geri çekilme", R6, D137)', () => {
  it('climbs the login ladder 1, 2, 4, 8, 16, 32 minutes to 60 min, 6 h after a credential rejection (v1 nextBackoffMs)', () => {
    expect([1, 2, 3, 6, 7, 30].map((n) => nextBackoffMs(n))).toEqual([60_000, 120_000, 240_000, 1_920_000, 3_600_000, 3_600_000]);
    expect(nextBackoffMs(30, true)).toBe(21_600_000);
  });

  it('climbs the network ladder 1 s doubling to 5 min', () => {
    expect([1, 2, 9, 10, 50].map(networkBackoffMs)).toEqual([1_000, 2_000, 256_000, 300_000, 300_000]);
  });

  it('chooses login before SELECTED and network after it, or when TCP never connected', () => {
    expect(ladderFor('authenticated', 'auth')).toBe('login');
    expect(ladderFor('connecting', 'tls')).toBe('login');
    expect(ladderFor('connecting', 'connect')).toBe('network');
    expect(ladderFor('idling', 'timeout')).toBe('network');
  });

  it('waits once 12 logins fell inside the last hour, until the oldest of them leaves', () => {
    const now = new Date('2026-10-02T12:00:00Z');
    const logins = Array.from({ length: 12 }, (_, i) => new Date(now.getTime() - 3_500_000 + i * 1_000));
    expect(loginBudgetWaitMs(logins.slice(0, 11), now)).toBe(0);
    expect(loginBudgetWaitMs(logins, now)).toBe(100_000);
  });

  it('marks the held session down at once on a failed NOOP, after 45 s without proof, or 10 s outside selected/idling', () => {
    const t = { attempted: true, lastNoopFailed: false, state: 'idling' as const, stateAgeMs: 1_000, proofAgeMs: 5_000 };
    expect(imapSessionState(t)).toBe('up');
    expect(imapSessionState({ ...t, lastNoopFailed: true })).toBe('down');
    expect(imapSessionState({ ...t, proofAgeMs: 45_001 })).toBe('down');
    expect(imapSessionState({ ...t, state: 'connecting', stateAgeMs: 10_001 })).toBe('down');
    expect(imapSessionState({ ...t, state: 'connecting', stateAgeMs: 9_000 })).toBe('up');
    expect(imapSessionState({ ...t, attempted: false, state: 'connecting' })).toBe('unknown');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain/mailbox`   Expected: FAIL, 3 suites, `Cannot find module` for `./imap-target`, `./mail-host-guard`, `./ladders`.

- [ ] **Step 3: Implement**

From the repository root:

```bash
mkdir -p v2/services/mail/src/domain/mailbox
git show a08d21a9:backend/src/modules/marketing/channels/imap-target.ts > v2/services/mail/src/domain/mailbox/imap-target.ts
python3 - <<'EOF'
# edits v2/services/mail/src/domain/mailbox/imap-target.ts: v1 lines -> v2 lines (applied bottom-up); input and output pinned by SHA-256
import hashlib, sys
p = 'v2/services/mail/src/domain/mailbox/imap-target.ts'
src = open(p, encoding='utf-8').read()
assert hashlib.sha256(src.encode()).hexdigest() == '9603568e2767faa31195adad2fec5bf157c08c4881fb2d1ea161ea47c58e3bb9', 'not the a08d21a9 file'
L = src.split('\n')
EDITS = [
  (200, 201, ["  const code = typeof err.code === 'string' || typeof err.code === 'number' ? String(err.code) : '';"]),  # replace v1 201-201
  (197, 198, ["    .filter((v): v is string => typeof v === 'string' && v.length > 0)"]),  # replace v1 198-198
  (195, 196, ["  // v2: a structural view instead of `any` (typescript-eslint recommendedTypeChecked); same fields read.", "  const err = (typeof e === 'string' ? { message: e } : (e ?? {})) as {", "    message?: unknown; response?: unknown; responseText?: unknown; serverResponseCode?: unknown;", "    code?: unknown; authenticationFailed?: unknown;", "  };"]),  # replace v1 196-196
  (71, 116, ["/** v2: the mailbox row names host, port and `secure` explicitly (contracts §6.2(b)); a port of IMAPS", " *  is implicit TLS whatever `secure` says (v1 imapTarget's rule, kept). */", "export function isImplicitTlsImapPort(port: number): boolean {", "  return IMPLICIT_TLS_PORTS.has(port);"]),  # replace v1 72-116
  (43, 58, []),  # delete v1 44-58
  (0, 1, []),  # delete v1 1-1
]
for i1, i2, new in EDITS:
    L[i1:i2] = new
dst = '\n'.join(L)
assert hashlib.sha256(dst.encode()).hexdigest() == '6882ef0b9c86dd11062fac2e9692640d885175391120c5c01508af742ddf6357', 'edit result differs from the plan'
open(p, 'w', encoding='utf-8').write(dst)
print('lifted', p)
EOF
```

In words: the Prisma-shaped `imapTarget(mailbox)` is removed (the watcher builds the endpoint from `MailboxRecord`); `isImplicitTlsImapPort` is added; `classifyImapError` reads the error structurally instead of through `any`.

`v2/services/mail/src/domain/mailbox/mail-host-guard.ts`:

```ts
import { hasHeaderInjection } from '@jeeta/kernel';

/**
 * The SSRF guard for mailbox hosts (contracts §6.2 "SSRF guard behind DnsResolver", v1 invariant M-33).
 * Assembled from v1 `backend/src/modules/marketing/channels/email-config.util.ts` (HOST_SHAPE_RE :45 and the
 * rules of `assertMailHostSafe` :91-126) and `backend/src/common/util/safe-fetch.ts:44-110` (`isBlockedIp`).
 * v2 edits: `node:net` `isIP` is replaced by the pure `ipFamily` below (domain code imports no `node:*`);
 * the DNS lookup moved behind the `DnsResolver` port, so the guard is two pure halves around it; refusals are
 * reason codes instead of NestJS exceptions.
 */
export type HostRefusal = 'EMPTY' | 'HEADER_INJECTION' | 'IP_LITERAL' | 'NOT_A_HOSTNAME' | 'UNRESOLVABLE' | 'PRIVATE_ADDRESS';

const HOST_SHAPE_RE = /^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+\.?$/i;
const IPV4_RE = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/;

export function ipFamily(value: string): 0 | 4 | 6 {
  const v4 = IPV4_RE.exec(value);
  if (v4) return v4.slice(1).every((p) => Number(p) <= 255) ? 4 : 0;
  return /^[0-9a-f:.]+$/i.test(value) && value.includes(':') ? 6 : 0;
}

/** Stage 1, before DNS: the typed value must be a host NAME. `allowPrivate` (MAIL_ALLOW_PRIVATE_HOSTS, tests
 *  only) also admits loopback IP literals such as GreenMail's 127.0.0.1. */
export function checkHostShape(host: string, allowPrivate: boolean): { ok: true; host: string } | { ok: false; reason: HostRefusal } {
  const raw = String(host ?? '').trim().replace(/^\[|\]$/g, '');
  if (!raw) return { ok: false, reason: 'EMPTY' };
  if (hasHeaderInjection(raw)) return { ok: false, reason: 'HEADER_INJECTION' };
  if (ipFamily(raw) !== 0) return allowPrivate ? { ok: true, host: raw } : { ok: false, reason: 'IP_LITERAL' };
  if (!HOST_SHAPE_RE.test(raw) && !(allowPrivate && raw === 'localhost')) return { ok: false, reason: 'NOT_A_HOSTNAME' };
  return { ok: true, host: raw };
}

/** Stage 2, after DNS: every resolved address must be public (a split-horizon name is refused too). */
export function checkResolved(addresses: readonly string[], allowPrivate: boolean): { ok: true } | { ok: false; reason: HostRefusal } {
  if (addresses.length === 0) return { ok: false, reason: 'UNRESOLVABLE' };
  if (allowPrivate) return { ok: true };
  return addresses.some((a) => isBlockedIp(a)) ? { ok: false, reason: 'PRIVATE_ADDRESS' } : { ok: true };
}

/** True if the literal IP string is loopback / private / link-local / reserved (v1 safe-fetch.ts:44-49). */
export function isBlockedIp(ip: string): boolean {
  const fam = ipFamily(ip);
  if (fam === 4) return isBlockedIpv4(ip);
  if (fam === 6) return isBlockedIpv6(ip);
  return true;
}

function isBlockedIpv4(ip: string): boolean {
  const parts = ip.split('.').map((p) => Number(p));
  if (parts.length !== 4 || parts.some((p) => !Number.isInteger(p) || p < 0 || p > 255)) return true;
  const a = parts[0] ?? 0;
  const b = parts[1] ?? 0;
  if (a === 0) return true;
  if (a === 10) return true;
  if (a === 127) return true;
  if (a === 169 && b === 254) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  if (a === 192 && b === 168) return true;
  if (a === 100 && b >= 64 && b <= 127) return true;
  if (a === 192 && b === 0) return true;
  if (a === 198 && (b === 18 || b === 19)) return true;
  if (a === 198 && b === 51) return true;
  if (a === 203 && b === 0) return true;
  if (a >= 224) return true;
  return false;
}

function isBlockedIpv6(raw: string): boolean {
  const ip = (raw.toLowerCase().split('%')[0] ?? '');
  if (ip === '::1' || ip === '::') return true;
  const mapped = ip.match(/(?:::ffff:|::)(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})$/);
  if (mapped?.[1]) return isBlockedIpv4(mapped[1]);
  const mappedHex = ip.match(/^(?:::ffff:|0:0:0:0:0:ffff:|::)([0-9a-f]{1,4}):([0-9a-f]{1,4})$/);
  if (mappedHex?.[1] && mappedHex[2]) {
    const hi = parseInt(mappedHex[1], 16);
    const lo = parseInt(mappedHex[2], 16);
    return isBlockedIpv4(`${(hi >> 8) & 0xff}.${hi & 0xff}.${(lo >> 8) & 0xff}.${lo & 0xff}`);
  }
  if (ip.startsWith('64:ff9b:')) return true;
  if (ip.startsWith('fe80') || ip.startsWith('fe9') || ip.startsWith('fea') || ip.startsWith('feb')) return true;
  if (ip.startsWith('fc') || ip.startsWith('fd')) return true;
  if (ip.startsWith('ff')) return true;
  if (ip.startsWith('2001:db8')) return true;
  return false;
}
```

`v2/services/mail/src/domain/mailbox/ladders.ts`:

```ts
import type { ImapWatcherState } from '@jeeta/contracts';
import { MAIL_LIMITS } from '../mail-limits';

/** v1 `mailbox-health.service.ts:97-110` `nextBackoffMs`, lifted: 1, 2, 4, 8, 16, 32 minutes, flat at the ceiling;
 *  a credential failure waits longer (6 h) but still retries. */
export function nextBackoffMs(failCount: number, authFailure = false): number {
  const n = Math.max(1, Math.floor(failCount) || 1);
  const ceiling = authFailure ? MAIL_LIMITS.loginLadder.authCeilingMs : MAIL_LIMITS.loginLadder.ceilingMs;
  return Math.min(MAIL_LIMITS.loginLadder.baseMs * 2 ** Math.min(n - 1, 20), ceiling);
}

/** The network ladder (D137): 1 s doubling to 5 min. */
export function networkBackoffMs(consecutiveDrops: number): number {
  const n = Math.max(1, Math.floor(consecutiveDrops) || 1);
  return Math.min(MAIL_LIMITS.networkLadder.baseMs * 2 ** Math.min(n - 1, 20), MAIL_LIMITS.networkLadder.ceilingMs);
}

/** Which ladder a failure climbs (spec §7.2 "Geri çekilme", D137): after TCP and before SELECTED → login;
 *  a drop after SELECTED, or no TCP connection at all → network. */
export function ladderFor(reached: ImapWatcherState, kind: 'connect' | 'tls' | 'auth' | 'timeout' | 'protocol' | 'closed'): 'login' | 'network' {
  if (reached === 'selected' || reached === 'idling') return 'network';
  if (kind === 'connect' && reached === 'connecting') return 'network';
  if (reached === 'disconnected') return 'network';
  return 'login';
}

/** The 12-per-hour IMAP login cap (spec §7.2, R6): the wait until the oldest login of the hour leaves it, or 0. */
export function loginBudgetWaitMs(loginsAt: readonly Date[], now: Date): number {
  const hourAgo = now.getTime() - 3_600_000;
  const inHour = loginsAt.map((d) => d.getTime()).filter((t) => t > hourAgo).sort((a, b) => a - b);
  if (inHour.length < MAIL_LIMITS.maxLoginsPerHour) return 0;
  const leaveIndex = inHour.length - MAIL_LIMITS.maxLoginsPerHour;
  const leaving = inHour[leaveIndex] ?? now.getTime();
  return Math.max(1, leaving + 3_600_000 - now.getTime());
}

/** `mail.imap-session:<id>` state rule (contracts §6.2(f)). `proofAgeMs` is the monotonic age of the last
 *  proof of life of the held session: the last successful NOOP, or reaching `selected`, whichever is later. */
export function imapSessionState(t: {
  /** the first connection attempt of this process has ended (successfully or not) */
  attempted: boolean;
  /** the last NOOP of the current session failed (cleared when a new session reaches `selected`) */
  lastNoopFailed: boolean;
  state: ImapWatcherState;
  stateAgeMs: number;
  proofAgeMs: number | null;
}): 'up' | 'down' | 'unknown' {
  if (t.lastNoopFailed) return 'down';
  if (!t.attempted) return 'unknown';
  if (t.state === 'selected' || t.state === 'idling') {
    return t.proofAgeMs !== null && t.proofAgeMs > MAIL_LIMITS.imapProofMaxAgeMs ? 'down' : 'up';
  }
  return t.stateAgeMs > MAIL_LIMITS.watcherDownAfterMs ? 'down' : 'up';
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/mail exec jest --config jest.config.cjs src/domain && pnpm --filter @jeeta/mail exec tsc -p tsconfig.json && pnpm exec eslint services/mail/src/domain`   Expected: PASS, 16 suites, 180 tests; `tsc` and `eslint` print nothing.

- [ ] **Step 5: Commit**

```bash
git add services/mail/src/domain/mailbox
git commit -m "feat(v2-mail): IMAP target, SSRF host guard and the login/network ladders"
```

---
