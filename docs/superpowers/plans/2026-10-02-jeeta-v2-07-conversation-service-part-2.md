# Jeeta v2 — 07 Conversation Service Implementation Plan

> **Part 2 of 2** — Tasks 9–19. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-07-conversation-service.md` and `2026-10-02-jeeta-v2-07-conversation-service-part-N.md` in this directory.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `v2/services/conversation` — the single record of contacts, conversations and turns that ingests every channel's inbound turn, decides whether the AI may answer, owns `ReplyPolicy`, the send fence, the send retries, takeover and re-trigger, the AI mode, the global stop (with the host CLI `jeeta stop-all`), the notice appendix, operator attention and the erasure log, and reports all of it on a 1 Hz heartbeat.

**Architecture:** A hexagonal service: `domain/` holds pure rules (the opt-out detector lifted from v1, the automation-decision table, the re-trigger rule, the list cursor; the policy functions come from `@jeeta/contracts`), and `application/` holds use cases over ports, each inbound event or command running in one transaction that takes the row locks of contracts §6.3 S1–S13 and appends to the outbox. Adapters are raw SQL through Prisma 7 with `@prisma/adapter-pg`, bus-backed channel gateways, the `v2-control` KV, an HMAC address hasher and an append-only JSON-lines erasure file on the way out, and RPC handlers, three durable consumers, jobs and tickers on the way in. `composition/` is the only wiring (NestJS serves only `/health/*` and `/metrics` on port 4140), and the small host package `v2/deploy/jeeta` carries `jeeta stop-all`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict), zod 4.6.5, Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0 + `pg` 8.23.1, PostgreSQL 16.15 (`postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`), NestJS 11.2.7 (edge only), NATS JetStream through `@jeeta/bus-nats` (`@nats-io/*` 3.4.0), Jest 30.5.2 + `@swc/jest` 0.2.39 + `@swc/core` 1.16.13, ESLint 10.11.0 + typescript-eslint 8.71.0, image base `node:24.21.0-bookworm-slim`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §7.3, §8.1–§8.3, §8.5, §10.3, §10.4; also §3 B1/B5, §5.2, §6.1, §6.3, §6.4, §9.2, §9.4, §10.1, §10.2, §11.1–§11.3, §12.1, §12.6, §12.8, §13.1, §13.2, Ek A row "conversation") and
`docs/v2/contracts.md` (§6.3; also §0, §1, §2, §3, §4, §5.5, §9, §11 Toolchain)

**Depends on:**
- `docs/superpowers/plans/2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`: the workspace, `@jeeta/kernel`, `@jeeta/contracts`, `@jeeta/crypto` and `@jeeta/test-kit`'s pure part.
- `docs/superpowers/plans/2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`: `@jeeta/bus`, `@jeeta/bus-nats`, `@jeeta/persistence`, `@jeeta/persistence-pg`, `@jeeta/platform`, the compose file with `postgres`, `nats` and `nats-provision`, the database bootstrap `deploy/postgres/init/010-conversation.sql`, NATS provisioning and the `breakglass` user.
- `docs/superpowers/plans/2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`: `@jeeta/test-kit`'s `startNats`, the arch detectors and CI lanes.
- `docs/superpowers/plans/2026-10-02-jeeta-v2-06-mail-service.md` (contract only): the subjects `v2.mail.*` this service calls and consumes, all fixed in contracts §6.2. Nothing in this plan imports mail code; the tests use a fake mail service built here.

## Contract additions

Every addition below is a shape this plan needs that `docs/v2/contracts.md` does not have, or a place where it disagrees with the spec. Each is written in the exact form it takes in that document.

**C07-1 — `TurnRepository` (contracts §6.3(e), `turn.repository.port.ts`).** The block of §6.3(e) is extended as follows. The reasons:
- `unanswered` returns `UnansweredTurn[]`, because §6.3(c) `ConvUnansweredResponseSchema` already uses `UnansweredTurnSchema`, whose `channel`, `aiGeneration` and `isProbe` are conversation columns that `TurnView` lacks.
- S13 also locks the account row, so the send permit needs one method that runs the five S13 reads in lock order (`permitFacts`).
- `close` needs S7 for one conversation (`markUnansweredInConversation`).
- `erase-contact` cancels every `PENDING` outbound turn of the contact, operator turns included (`pendingOutboundOfContact`).
- `classifySettlement` needs the cancel reason the conversation wrote (`cancelReasonOf`).
- `decideNotice` needs four facts (`noticeFacts`).
- The reconciler re-enqueues overdue retries (`retryOverdue`).

```ts
// turn.repository.port.ts — additions
/** What decideNotice (contracts §6.3(c) rules.ts) reads. */
export interface NoticeFacts { priorOutbound: boolean; priorAiReply: boolean; previousTurnAtMs: number | null; triggerAtMs: number | null }
export interface TurnRepository {
  // Every other method of the §6.3(e) block stays exactly as written there. Changed:
  /** S10: returns the query's own rows (channel, aiGeneration and isProbe are conversation columns). */
  unanswered(tenantId: string, dbNow: Date, limit: number): Promise<UnansweredTurn[]>;
  /** Why the conversation sent cancel-send for this turn (classifySettlement's third argument). */
  cancelReasonOf(tx: TxHandle, tenantId: string, id: string): Promise<CancelReason | null>;
  /** decideNotice inputs for a new outbound turn answering `triggerTurnId` (FAILED outbound excluded). */
  noticeFacts(tx: TxHandle, tenantId: string, conversationId: string, triggerTurnId: string | null): Promise<NoticeFacts>;
  /** S13 in one call: SET LOCAL lock_timeout 1000 ms, the five reads in the S13 lock order; null = no such turn. */
  permitFacts(tx: TxHandle, tenantId: string, turnId: string): Promise<SendPermitInput | null>;
  /** PENDING outbound turns whose retryAt passed before `before` (the reconciler re-enqueues their retry job). */
  retryOverdue(tenantId: string, before: Date, limit: number): Promise<Array<{ turnId: string; retryAt: Date }>>;
  /** S7 for every unanswered, reason-less INBOUND turn of one conversation (close: CONVERSATION_CLOSED). */
  markUnansweredInConversation(tx: TxHandle, tenantId: string, conversationId: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<number>;
  /** Every PENDING outbound turn (any author) of the contact and the contacts merged into it (erase-contact). */
  pendingOutboundOfContact(tx: TxHandle | null, tenantId: string, contactId: string): Promise<TurnView[]>;
}
```

**C07-2 — `ConversationRepository` (contracts §6.3(e), `conversation.repository.port.ts`).** `view` takes the caller's transaction, so that a command's stored reply shows the state it has just written. `merge-contact` needs two statements that the port lacks:

```ts
// conversation.repository.port.ts — changes
export interface ConversationRepository {
  // Every other method of the §6.3(e) block stays exactly as written there. Changed (view) and added:
  view(tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationView | null>;
  /** merge-contact: the contact's OPEN conversation on the account, FOR UPDATE. */
  openOfContact(tx: TxHandle, tenantId: string, channelAccountId: string, contactId: string): Promise<ConversationRecord | null>;
  /** merge-contact: every conversation of fromContactId now belongs to toContactId. */
  repointContact(tx: TxHandle, tenantId: string, fromContactId: string, toContactId: string): Promise<number>;
}
```

**C07-3 — `UseCaseContext` (contracts §9.3 table, row "Use-case context type"; merged as D292).** The row is extended. Command handlers pass `RpcCall.command` plus the request's `tenantId` through as a `CommandKey` (`@jeeta/persistence`, contracts §3.4), so that `UnitOfWork.run` can apply `processed_commands` idempotency with exactly the key it records. Step-up commands pass `RpcCall.stepUpAt`, which their audit row records (spec §7.1).

```ts
export interface UseCaseContext {
  tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey;
  /** processed_commands key of the request (RpcCall.command + tenantId); absent for queries, events, jobs and tickers. */
  command?: CommandKey;
  /** The checked step-up time (RpcCall.stepUpAt) of a step-up command, written into its audit row (spec §7.1). */
  stepUpAt?: number | null;
}
```

**C07-4 — `ReplyPolicy` for an already answered trigger (contracts §6.3(c) *SendTurn*).** The spec says that "Operatörün kendi yanıtı varsa tur zaten yanıtlanmıştır ve AI onun üstüne yazmaz" (spec §7.3, re-trigger). `evaluateReplyPolicy` has no input for it. The added rule:
- An AI proposal whose trigger already has a later live answer (`conversations.lastAnswerTurnId > triggerTurnId`) is refused before `evaluateReplyPolicy` runs, with `{ allowed: false, code: 'STALE', detail: 'ALREADY_ANSWERED' }`.
- The verdict is `REJECTED{STALE}`. S7 does not write the trigger, because the trigger is answered.
- A retry of the same turn (`excludeTurnId` set) is exempt.

**C07-5 — the host CLI and the restore-hold actor (contracts §6.3(c) *AI mode*, D79).**
- The CLI lives in `v2/deploy/jeeta` (spec §5.2 puts the "`jeeta` komut satırı aracı" under `deploy/`). It is the workspace package `@jeeta/jeeta-cli` with bin `jeeta` and one command: `jeeta stop-all --reason <text> [--nats-url nats://127.0.0.1:4222] [--seed-file /etc/jeeta/breakglass.nk]`.
- Exit codes: 0 when the halt took effect (`COMMAND_ACCEPTED`, `KV_WRITTEN`, or both local stops succeeded after `BUS_DOWN`); 1 when a local stop failed or the CLI itself failed (for example an unreadable breakglass seed file); 2 on a usage error.
- The restore-hold CLI acts as `{ kind: 'system', id: 'conversation:cli' }`. The §6.3(c) text writes `system:conversation-cli`, but the §2.1 actor table requires the id `<service>:<component>`.
- Its exit codes are 0 (also when already held), 1 (database error) and 2 (usage).

**C07-6 — file grouping (contracts §6.3(e) use-case list, §9.3 table).** Use cases that share one lock order and one set of helpers are methods of one class:

| File | Methods = §6.3(e) use cases |
|---|---|
| `ai-mode.use-case.ts` | `AiModeUseCase.disable / enable / restoreHold / sweep` = `disable-ai`, `enable-ai`, `restore-hold`, `mode-sweep` |
| `global-stop.use-case.ts` | `GlobalStopUseCase.stop / resume / sync` = `global-stop`, `global-resume`, `control-sync` |
| `erasure.use-case.ts` | `ErasureUseCase.erase / confirm / reapply / syncFile` = `erase-contact`, `record-erasure-confirmation`, `reapply-erasures`, the `erasure-file-sync` ticker body |
| `queries.use-case.ts` | `QueriesUseCase.list / get / history / accounts / settings / unanswered` = the six queries |
| `collect-stats.use-case.ts` | `CollectStatsUseCase.control / outbound / inbound / consumerLag / erasure` = `collect-stats` (the samplers) |
| `project-channel-account.use-case.ts` | `ProjectChannelAccountUseCase.register / remove / applyMode / refreshFromChannels` (the projection) |

The inbound adapters are grouped too:
- `adapters/inbound/bus/handlers.ts` holds every RPC subject;
- `adapters/inbound/bus/consumers.ts` holds the three durable consumers;
- `adapters/inbound/jobs/job-handlers.ts` holds the five job kinds;
- `adapters/inbound/schedule/tickers.ts` holds the five tickers.

**C07-7 — service Dockerfile (contracts §11 b.10).** pnpm 12.8.1 refuses `pnpm install --frozen-lockfile` when the lockfile records an importer whose `package.json` is missing. This was proven in this plan's scratch run on the spike workspace, with the error "the lockfile records `importers["services/hello"]`, but that project's directory or package.json is missing". The b.10 Dockerfile copies only the package manifests the service needs, so it breaks as soon as the workspace has more packages. The conversation Dockerfile therefore:
- adds a `manifests` stage that copies every workspace `package.json`;
- generates and compiles only `services/conversation/tsconfig.build.json`, because the root build would need every service's generated Prisma client.

**C07-8 — `ControlKv` reads the revision and writes by compare-and-set (contracts §6.3(e), `control-kv.port.ts`; §5.5; D101).** Contracts §5.5 says the conversation "writes both at start-up and re-asserts them every 30 s". The same section says "Only `global-resume` (gateway, step-up) writes `halted: false`". Two cases need a `halted: false` write that must not land on a breakglass `halted: true` written between the service's read and its write:
- at start-up the key is missing, and an absent key fences every send, so the service writes `halted: false` into the missing key;
- a `global-resume` committed `sendsHalted = false` but its own KV write was lost (bus hiccup). The KV then still holds the `halted: true` the conversation itself wrote earlier, every channel fence keeps reading it, and every send fails `SENDS_HALTED`. Its `at` is not newer than `settings.sendsHaltedAt` (the resume's time), so it is the resume's lost write, not a breakglass halt: `control-sync` finishes that write.

Both writes are compare-and-set on the revision the service read; the adapter maps `previousRevision` to `kvPut(..., { previousRevision })`, which §3.3 defines ("0 = must not exist"). `getSendsHalted` therefore returns the entry's revision:

```ts
export interface ControlKv {
  /** previousRevision given → compare-and-set: 0 = the key must not exist, n = the key must still be at revision n. */
  putSendsHalted(v: SendsHaltedValue, opts?: { previousRevision?: number }): Promise<Result<{ revision: number }, AppError>>;
  /** The stored value and its KV revision; null when the key is absent (an invalid value reads as absent, §5.5). */
  getSendsHalted(): Promise<Result<{ value: SendsHaltedValue; revision: number } | null, AppError>>;
  putAiMode(v: AiModeValue): Promise<Result<{ revision: number }, AppError>>;
}
```

`control-sync` adopts a `halted: true` whose `at` is newer than `settings.sendsHaltedAt` (or when the database never halted): that is breakglass. It heals an older one with `halted: false` at `previousRevision = <the revision it read>`, and writes `halted: false` into a missing key with `previousRevision: 0`. When a compare-and-set fails, a writer came in between; the next poll (5 s) reads that value and decides again.

**C07-9 — S1 and S13 under fitness rule 6 (contracts §6.3(b), §3.8, §3.9 rule 6).** Plan 01c's rule-6 detector reads the literal of every `$queryRaw…` / `$executeRaw…` call, with or without a type argument (`$queryRawUnsafe<T>(`), and requires `tenantId` in every statement that names a table (`FROM|INTO|UPDATE|JOIN|TABLE <name>`; contracts §3.8 scopes rule 6 to statements "on a tenant table"). Two fixed statements of §6.3(b) have no `tenantId`:
- S13 opens with `SET LOCAL lock_timeout = '1000ms';`. This plan issues the same transaction-local setting inside S13's first read (checked on PostgreSQL 16.15: `SHOW lock_timeout` is `1s` in the transaction, `0` after it). The S13 line of §6.3(b) becomes:

```sql
SELECT set_config('lock_timeout', '1000ms', true) AS "lockTimeout", "conversationId"
FROM "turns" WHERE "tenantId" = $1 AND "id" = $2;                                   -- $2 turnId; no lock; replaces SET LOCAL
```

- S1 `SELECT now() AS "dbNow";` touches no table and stays as written. It names no table, so plan 01c's detector does not flag it (its own case: "a statement that names no table is not a tenant query") and the service's rule-6 test pins **no** exemption. An exemption for it would now be an error: `applyExemptions` requires every pinned exemption to silence exactly `count` sites, and this one would silence none. S1 is still issued from one place (`sql.ts` `dbNowOf`). D263's sentence "S1 (`SELECT now()`) is the conversation's single pinned exemption (count 1)" is superseded by this; contracts.md is being brought in line in parallel.

**C07-10 — the KVKK gate (spec §7.3 "AI kipi" → "KVKK kapısı", §10.4 (b); contracts §2, §4.3, §6.3(b), §6.3(c), §6.3(e)).** The spec (2026-10-03; the gate's place was moved by SPEC-DELTA-4 item 1) says: the AI answers a **customer** turn only while the privacy-notice link is recorded and the operator has recorded a dated statement that the KVKK transfer work (the model provider's standard contract, the Board notification) is done — `settings.kvkkTransferConfirmedAt`, entered through `set-notice-settings` and audited. Until then a customer's inbound turn is stored at ingest as `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` and falls to the operator's attention, and `ReplyPolicy` and the send fence check the same condition (code `KVKK_NOT_CONFIRMED`). Probe conversations (the counterparty is the account's configured probe address: `contacts.isProbe` / `conversations.isProbe`) are exempt everywhere, so the M1–M2 acceptance and the probes run before the legal work is finished, while real customer traffic is never answered before it. The gate is **not** on `set-account-ai`: switching an account's AI on needs no declaration, and operator and SYSTEM sends are never gated. contracts.md is being brought in line with the spec in parallel; these are the exact lines this plan builds on. Task 1 Step 3 checks the Prisma model, and Task 4 checks, before its Step 1, that `@jeeta/contracts` already exports the rest.

"The gate is open" is decided in one place, `kvkkGateOpen(settings)` of Task 4: `privacyNoticeUrl` is set and not blank after trimming, and `kvkkTransferConfirmedAt` is not null. The lines:

- §2 `ERROR_CODES`, conversation block, after `CONV_CONFIRMATION_REQUIRED` (kept in the catalogue; no conversation command returns it since the gate left `set-account-ai` — the refusals carry the code `KVKK_NOT_CONFIRMED` in their own vocabularies):

```ts
  CONV_KVKK_NOT_CONFIRMED: 409,      // reserved: the KVKK gate (spec §7.3, §10.4 (b)) refuses at ingest, in ReplyPolicy and in send-permit with KVKK_NOT_CONFIRMED; no command returns this code
```

- §6.3(b) `model Settings`, after `privacyNoticeUrl`:

```prisma
  kvkkTransferConfirmedAt DateTime? @db.Timestamptz(3)        // the operator's dated "aktarım işleri tamamlandı" statement (spec §10.4 (b))
  kvkkTransferConfirmedBy Json?     @db.JsonB                  // the Actor (ActorSchema) who recorded it; the console shows "operatör" from by.kind
```

  with the reversible pair `prisma/migrations/20261003000000_settings_kvkk/` (Task 2):

```sql
-- migration.sql
ALTER TABLE "settings" ADD COLUMN IF NOT EXISTS "kvkkTransferConfirmedAt" TIMESTAMPTZ(3),
                       ADD COLUMN IF NOT EXISTS "kvkkTransferConfirmedBy" JSONB;
-- down.sql (idempotent; a no-op once reverted or when the table is already gone)
ALTER TABLE IF EXISTS "settings" DROP COLUMN IF EXISTS "kvkkTransferConfirmedBy", DROP COLUMN IF EXISTS "kvkkTransferConfirmedAt";
```

- §6.3(b) S13: the conversation read also returns `"isProbe"` and the settings read also returns `"privacyNoticeUrl"` and `"kvkkTransferConfirmedAt"`:

```sql
SELECT "status", "aiPaused", "isProbe", "lastInboundTurnId", "contactId", "channelAccountId"
FROM "conversations" WHERE "tenantId" = $1 AND "id" = $2 FOR SHARE;                             -- $2 conversationId (status → CLOSED)
SELECT "aiMode", "sendsHalted", "privacyNoticeUrl", "kvkkTransferConfirmedAt" FROM "settings" WHERE "tenantId" = $1 FOR SHARE;
```

- §4.3 `channel/channel.ts`: `SEND_PERMIT_DENY_CODES` gains `'KVKK_NOT_CONFIRMED'`, and the "cancelled or fenced" line of `SEND_FAILURE_CODES` gains it too (a denied permit is `FAILED{retriable:false, KVKK_NOT_CONFIRMED}` on the channel side; the §2 "Codes that are not DomainErrors" table lists it with the other permit denials):

```ts
export const SEND_PERMIT_DENY_CODES = ['PAUSED', 'STALE', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'KVKK_NOT_CONFIRMED', 'CLOSED', 'NOT_PENDING'] as const;
// SEND_FAILURE_CODES, its "cancelled or fenced" line:
  // retriable:false — cancelled or fenced (cancel-send / tombstone; send-permit deny codes; sendsHalted KV key)
  'CANCELLED', 'PAUSED', 'STALE', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'KVKK_NOT_CONFIRMED', 'CLOSED', 'NOT_PENDING',
```

- §6.3(c) `conversation/vocabulary.ts`: `REPLY_POLICY_CODES` gains `'KVKK_NOT_CONFIRMED'` after `'TOO_LATE'` (rule order; `REJECT_CODES` follows), and its comment says that this one code is not written verbatim: the trigger gets `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}`, so `NO_REPLY_REASONS` is unchanged. The comment of `NO_REPLY_REASONS_WITH_CODE` reads `AUTOMATION_SUPPRESSED{CHANNEL_SUPPRESSION_CODES | 'FIRST_CONTACT_CAP' | 'KVKK_NOT_CONFIRMED'}` and `CANCELLED{CANCEL_REASONS | 'STALE' | 'KVKK_NOT_CONFIRMED'}`; the §2 sub-code row lists `KVKK_NOT_CONFIRMED` beside `FIRST_CONTACT_CAP` as the conversation's own:

```ts
/** ReplyPolicy refusal codes (spec §7.3 step 2), in rule order; also written verbatim as the trigger's noReplyReason,
 *  except KVKK_NOT_CONFIRMED, which the trigger gets as AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED} (spec §7.3 "KVKK kapısı"). */
export const REPLY_POLICY_CODES = [
  'SENDS_HALTED', 'CONVERSATION_CLOSED', 'AI_OFF', 'RESTORE_HOLD', 'ACCOUNT_AI_OFF', 'CHANNEL_HUMAN_ONLY', 'PAUSED',
  'STALE', 'TOO_LATE', 'KVKK_NOT_CONFIRMED', 'OPTED_OUT', 'REPLY_WINDOW_CLOSED', 'RATE_LIMITED', 'LOOP_SUSPECTED', 'EMPTY_TEXT', 'TEXT_TOO_LONG',
] as const;
```

  Because the baseline's D2 CHECK `reply_proposals_verdictCode_check` copies `REJECT_CODES` (Task 2, step 3 of the baseline order), it carries `'KVKK_NOT_CONFIRMED'` too; Task 2's migration test compares every CHECK with its vocabulary, so a library without C07-10 fails there.

- §6.3(c) `conversation/rules.ts`: `ReplyPolicyInput` and `SendPermitInput` gain `kvkkConfirmed: boolean` (= `kvkkGateOpen(settings)`), `SendPermitInput.conversation` gains `isProbe: boolean`, each function gains one rule in its AI block, and `classifySettlement` treats the new deny code like the others (`CANCELLED{KVKK_NOT_CONFIRMED}` on the trigger, attention `SEND_FAILED`). D245's order becomes `NOT_PENDING`, `SENDS_HALTED`, `CLOSED`, `OPTED_OUT`, then for an AI turn `AI_OFF`, `ACCOUNT_AI_OFF`, `PAUSED`, `STALE`, `KVKK_NOT_CONFIRMED`:

```ts
// ReplyPolicyInput, after `finalLength`:
  kvkkConfirmed: boolean;                                // privacy link set and kvkkTransferConfirmedAt recorded (spec §7.3 "KVKK kapısı")
// evaluateReplyPolicy, inside `if (ai) { … }`, after the TOO_LATE line:
    if (!i.conversation.isProbe && !i.kvkkConfirmed) return no('KVKK_NOT_CONFIRMED');
// SendPermitInput:
  conversation: { open: boolean; aiPaused: boolean; isProbe: boolean; lastInboundTurnId: string | null };
  kvkkConfirmed: boolean;                                // S13 reads privacyNoticeUrl and kvkkTransferConfirmedAt
// evaluateSendPermit, inside `if (i.turn.author === 'AI') { … }`, after the STALE line:
    if (!i.conversation.isProbe && !i.kvkkConfirmed) return { decision: 'deny', code: 'KVKK_NOT_CONFIRMED' };
// classifySettlement:
const PERMIT_DENY = new Set<string>(['PAUSED', 'STALE', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'KVKK_NOT_CONFIRMED', 'CLOSED']);
```

- §6.3(c) *IngestInboundTurn* step 10 gains a row before the first-contact cap, which becomes row 10:

  | # | Condition | noReplyReason | Attention |
  |---|---|---|---|
  | 9 | contact is not a probe, and `settings.privacyNoticeUrl` is empty or `settings.kvkkTransferConfirmedAt` is null | `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` | `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}` |

- §6.3(c) *SendTurn* step 1, appended: "An AI refusal `KVKK_NOT_CONFIRMED` writes S7 `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` (not the code verbatim) and raises attention `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`." Step 5 (retry) writes the same S7 for it. *Pause / resume / re-trigger*, appended: "A re-trigger whose remaining obstacle is the KVKK gate writes `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` and raises `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`. Recording the declaration re-triggers nothing (`RETRIGGER_CAUSES` is unchanged): the held turns stay with the operator, and the next customer message is answered."
- §6.3(c) `conversation/schemas.ts`: `ConvSetNoticeSettingsRequestSchema` gains `kvkkTransferConfirmed: z.boolean().optional()` (absent = unchanged; `true` = recorded now by the calling actor, kept as it is when already recorded; `false` = cleared), and `SettingsViewSchema` gains `kvkkTransferConfirmedAt: IsoTimeSchema.nullable(), kvkkTransferConfirmedBy: ActorSchema.nullable()` — the whole actor, not a bare id (plan 09's console shows "operatör" from `by.kind`, and its smoke asserts `kvkkTransferConfirmedBy: { kind: 'operator' }`).
- §6.3(c) "Commands and queries" table: the errors of `v2.conversation.cmd.set-account-ai` stay `CONV_ACCOUNT_NOT_FOUND`, `CONV_CONFIRMATION_REQUIRED`; `set-notice-settings` keeps no step-up, and its audit row `NOTICE_SETTINGS_CHANGED` records `kvkkTransferConfirmed`.
- §6.3(e) `settings.repository.port.ts`: `SettingsRecord` gains `kvkkTransferConfirmedAt: Date | null; kvkkTransferConfirmedBy: Actor | null`, and `SettingsRepository` gains

```ts
  /** set-notice-settings: record (at, by) or clear (null) the KVKK transfer confirmation; returns the row after it. */
  setKvkkTransferConfirmed(tx: TxHandle, tenantId: string, confirmed: { at: Date; by: Actor } | null): Promise<SettingsRecord>;
```

## Global Constraints

- Hexagonal rule (spec §6.1; contracts §3.9):
  - `src/domain/**` and `src/application/**` import only their own layers, `@jeeta/kernel`, `@jeeta/contracts` (root entry), `@jeeta/bus` and `@jeeta/persistence`;
  - no `process.env`, `Date.now()`, `new Date()` with no argument, `setTimeout` or `setInterval` there;
  - wiring happens only in `src/composition/`.
- Never redefine a schema, enum, subject, error code, job name, check id or constant that `@jeeta/contracts` exports (PLAN-RULES 15). Import it.
- TCP port 4140 (`HTTP_PORT`). Database `v2_conversation`, owned by role `v2_conversation`. Durable consumers `conversation--mail`, `conversation--phone`, `conversation--agent`. KV bucket `v2-control`, keys `sendsHalted` and `aiMode`.
- Maximum reply delay per channel:
  - EMAIL 14 400 000 ms (4 h); WHATSAPP and INSTAGRAM 3 600 000 ms (1 h);
  - adjustable between 300 000 and 86 400 000 ms (spec §7.3, contracts §6.3(a));
  - the same number drives `TOO_LATE`, the agent's handoff deadline and the re-trigger rule.
- First-contact cap: 10 new contacts per account per hour trigger the AI (`CONV_FIRST_CONTACT_CAP_PER_HOUR`, every channel). The rest are stored as `AUTOMATION_SUPPRESSED{FIRST_CONTACT_CAP}` with attention.
- Hard caps on AI sends (spec §7.3, §10.3):
  - 6 per hour and 30 per day per conversation; 40 per hour and 300 per day per account;
  - counted over sliding windows of `PENDING + SENT + UNCONFIRMED` AI turns, under the S2 locks;
  - no random delay, ever.
- One OPEN conversation per contact per account (partial unique index `conversations_one_open`). At most one live AI reply per trigger (`turns_one_ai_reply`). `externalMessageId` is unique per (tenant, account).
- Send retries are the conversation's:
  - at most 3 retries, delay `max(schedule step, retryAfterMs)` with the schedule 30 s, 2 min, 10 min;
  - every retry re-runs SendTurn step 1 (locks + policy);
  - `idempotencyKey = <turnId>:<attemptNo>`;
  - `notAfter` is 2 min (e-mail) or 5 min (phone) from each request;
  - `UNCONFIRMED` is never retried automatically.
- Reconciler:
  - it asks `send-status` only after the channel's `maxSettleMs` (mail 2 min, phone 7 min);
  - it fails a turn `NEVER_ARRIVED` only after `cancel-send`;
  - it never decides on its own.
- Send fence (S13):
  - `send-permit` runs under `SET LOCAL lock_timeout = 1000`;
  - when the channel gets no answer in 2 s, the outcome is `FAILED{retriable:true, PERMIT_TIMEOUT}`;
  - deny codes: `PAUSED | STALE | OPTED_OUT | SENDS_HALTED | AI_OFF | ACCOUNT_AI_OFF | KVKK_NOT_CONFIRMED | CLOSED | NOT_PENDING`.
- Global stop:
  - no new send starts later than 1 s after the command;
  - `v2-control.sendsHalted` is written before the reply;
  - `control-sync` adopts a breakglass halt every 5 s (`CONTROL_ADOPT_POLL_MS`) and re-asserts both keys every 30 s (`CONTROL_REASSERT_MS`);
  - it never writes `halted:false` over a breakglass `true`: `halted:false` goes only into a missing key, or over the service's own older `true` that a newer `global-resume` failed to overwrite, both by compare-and-set on the revision it read (C07-8);
  - only the step-up `global-resume` lifts the halt.
- B5:
  - every inbound turn older than 5 min is answered, or carries `noReplyReason`, or carries `pendingReason` and is younger than the max reply delay + 5 min;
  - `inboundWithoutReason` must be 0.
- LoopGuard:
  - on every channel, the last 3 inbound texts identical;
  - on e-mail only, 3 inbound turns each < 120 s after our previous outbound turn, or 4 AI replies without an inbound gap > 10 min, or a known auto-reply subject prefix;
  - a probe conversation skips LoopGuard.
- Text limits include the notice appendix: e-mail 20 000, WhatsApp 4 096, Instagram 1 000 (`CHANNEL_IMPLEMENTATIONS`). The body is normalised before it is written.
- AI notice text (seed): "Bu yanıtı yapay zekâ asistanımız yazdı; dilerseniz bir yetkiliye aktarabilirim." When it is appended:
  - on the first AI reply of a conversation;
  - on the first reply after more than 24 h of silence;
  - on the first AI reply after a human → AI hand-back;
  - when the conversation's first outbound message is the operator's, only the privacy link is appended (`decideNotice`).
- KVKK gate (spec §7.3 "KVKK kapısı", §10.4 (b); C07-10): while `settings.privacyNoticeUrl` is empty or `settings.kvkkTransferConfirmedAt` is null (the declaration is recorded through `set-notice-settings`, audited):
  - an inbound turn of a non-probe contact is stored at ingest as `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` with attention `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`;
  - `ReplyPolicy` refuses an AI turn to a non-probe contact with `KVKK_NOT_CONFIRMED` (the trigger gets `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}`), and `send-permit` denies it `KVKK_NOT_CONFIRMED`;
  - probe conversations are exempt everywhere; `set-account-ai` needs no declaration; operator and SYSTEM sends are never gated.
- Erasure:
  - erasing a contact that was merged into another erases the survivor and every contact merged into it (spec §10.4 with §7.3 "Kişi birleştirme");
  - `erasure_log` is never deleted (trigger);
  - the JSON-lines file is append-only (mode 0600, fsync);
  - a confirmation still open after 10 min turns `conversation.erasure` down (600 000 ms);
  - at start, every file record the database lost is re-applied before any event is consumed.
- Retention (spec §11.3):
  - `consumed_events` 7 d, `processed_commands` 30 d, `audit_log` 3 y;
  - turns, contacts and `erasure_log` are kept indefinitely;
  - `conversation.retention` turns down when the last successful prune is older than 172 800 000 ms.
- Hop marks (spec §6.3 "Hop işaretleri", §8.4): `conversation.turn-ingested`, `conversation.send-requested` and `conversation.turn-settled`, published after the commit; `turn-settled` exactly once per final settle on every path (event, dispatch reply, gateway rejection, refused retry, reconciler, `cancel-pending-ai`).
- Heartbeat at 1 Hz with the checks:
  - `conversation.db`, `.control`, `.outbound`, `.inbound`, `.consumers`, `.erasure`, `.retention`;
  - plus the standard `.outbox`, `.jobs`, `.clock-step` and `.bus`;
  - with exactly the metric keys of contracts §6.3(f).
- Migrations come in reversible pairs (`migration.sql` + `down.sql`) and are idempotent both ways. The round trip is up → down → down → up with identical catalog snapshots.
- Test data is synthetic only:
  - addresses under `example.com` / `example.org` / `example.net`;
  - phones in `+44 7700 900xxx` or `+90 500 000 00 0X`;
  - no real customer text (spec §10.6, PLAN-RULES 13).
- Commits: plain conventional commits, scope `v2-conversation` (`v2-deploy` for the CLI package). Branch `feat/v2-07-conversation-service`. No AI or Claude trailer or marker of any kind.

## Review Focus

1. **Takeover races.** These are a pause arriving while the AI decides, while the AI turn waits in the channel queue, and while it waits for a retry. Expected result: zero AI messages out in 100 runs of each. Pinned by:
   - `test/component/takeover-races.component.spec.ts` ("takeover: zero AI messages in the three race conditions", Task 17);
   - the unit cases in `takeover-and-fence.use-case.spec.ts` (Task 9).
2. **Duplicate and redelivered inbound.** Three cases:
   - the same `externalMessageId` from a second envelope → `turn-ingested{duplicate:true}`, no new turn;
   - the same event id redelivered (source-ledger republish), through the fast path and through the inbox claim when a concurrent delivery missed the fast path → a re-ack each time, no second turn;
   - a concurrent insert race → the unique index.

   Pinned by `ingest-inbound-turn.use-case.spec.ts` ("answers a duplicate externalMessageId with turn-ingested{duplicate:true} and stores nothing new", "re-acknowledges a redelivered envelope (same event id: the source-ledger republish) without a second turn", Task 7) and the repository contract case "deduplicates on (account, externalMessageId) and refuses a second live AI reply to one trigger" (Tasks 5 and 6).
3. **Opt-out on chat-style text.** Rules:
   - only the whole message counts (`dur`, `iptal`, `stop`);
   - "siparişimi iptal edin", "dur bi dakika" and similar must not opt out;
   - one fixed acknowledgement is sent and never a second;
   - no acknowledgement goes to an unauthenticated sender.

   Pinned by `optout-keywords.spec.ts` (Task 3), the ingest cases "opts out on the whole-message "DUR", sends one fixed acknowledgement and never a second one" and "never acknowledges an opt-out from an unauthenticated sender (D168) but still records it" (Task 7), and the component case "opt-out: one fixed acknowledgement, no AI turn, no second acknowledgement" (Task 17).
4. **Unknown and failed send outcomes.** Rules:
   - `UNCONFIRMED` is never retried;
   - a retriable failure stays `PENDING` and retries itself up to 3 times;
   - a takeover during the retry wait ends the turn `FAILED{PAUSED}`;
   - the reconciler cancels before it fails a turn `NEVER_ARRIVED`, and a cancel that gets no answer (timeout: outcome unknown) never fails the turn;
   - a hard bounce gives `DELIVERY_FAILED` without a second `turn-settled`.

   Pinned by `send-turn.use-case.spec.ts` (Task 8): "retries a retriable failure itself: PENDING, attempt 2 after max(30 s, retryAfterMs), same ledger row", "gives up after 3 retries with a final FAILED, SEND_FAILED on the trigger and attention", "re-evaluates the policy before a retry: a takeover during the wait ends it FAILED{PAUSED}", "the reconciler asks send-status after maxSettleMs, cancels a turn the channel never saw and fails it NEVER_ARRIVED", "the reconciler never fails a turn whose cancel-send got no answer: no tombstone, no NEVER_ARRIVED", "records a HARD bounce as DELIVERY_FAILED without a second turn-settled".
5. **Global stop, including the machine path.** Rules:
   - within 1 s every permit is denied `SENDS_HALTED`;
   - the KV key is written before the reply;
   - a breakglass KV-only halt is adopted and never overwritten by `halted:false`;
   - a `halted:true` left in the KV by a resume whose KV write was lost is healed, so the fences do not stay shut;
   - inbound turns keep arriving and are stored `SENDS_HALTED`.

   Pinned by `takeover-and-fence.use-case.spec.ts` ("adopts a breakglass halt from the KV, re-asserts it, and never lifts a halt", "never overwrites a breakglass halt that lands between its read and its write (D101)" and "heals a halted:true it left in the KV when global-resume could not write halted:false", Task 9), the component case "global-stop: within 1 s every permit is denied SENDS_HALTED and the KV key is written before the reply" (Task 17), the e2e case "jeeta stop-all as the breakglass user halts sends (KV written before the reply); inbound is still stored, SENDS_HALTED" (Task 18) and `stop-all.spec.ts` (Task 15).

---

## File map

All paths are relative to the repository root. `S` below stands for `v2/services/conversation`.

| File | Responsibility |
|---|---|
| `S/package.json`, `S/tsconfig.json`, `S/tsconfig.build.json`, `S/jest.config.cjs`, `S/jest.contract.config.cjs` | package `@jeeta/conversation`; type-check solution (tests included) and build; unit lane (`src/**/*.spec.ts`, `test/contracts/*.memory.spec.ts`, `test/arch/*.arch.spec.ts`) and contract lane (`*.contract.spec.ts`, `*.component.spec.ts`, `*.e2e.spec.ts`) |
| `S/prisma.config.ts`, `S/prisma/schema.prisma`, `S/prisma/migrations/migration_lock.toml` | Prisma 7.10.0 config (URL from `DATABASE_URL` or `DATABASE_URL_FILE`), the models of contracts §6.3(b) + the five shared models of §3.4.1 |
| `S/prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}` | baseline: shared tables, conversation tables, 28 CHECKs (D2), partial indexes, the `erasure_log` no-delete trigger; exact reverse |
| `S/prisma/migrations/20261002000100_seed_settings/{migration.sql,down.sql}` | the settings row of the default tenant (contracts §6.3(b)) and its idempotent removal |
| `S/prisma/migrations/20261003000000_settings_kvkk/{migration.sql,down.sql}` | the two nullable KVKK columns of `settings` (C07-10) and their exact removal |
| `S/src/composition/config.ts` | `ConversationEnvSchema` (contracts §6.3(a), verbatim) |
| `S/src/domain/optout/optout-keywords.ts` | `detectOptOut` (copied from v1, edited) |
| `S/src/domain/ingest/automation-decision.ts` | `decideAutomation`, `attentionForSuppression`: the automation table of IngestInboundTurn step 10; `kvkkGateOpen`: the one definition of the open KVKK gate (C07-10) |
| `S/src/domain/retrigger/retrigger-rule.ts` | `decideRetrigger`: the spec §7.3 re-trigger rule |
| `S/src/domain/views/list-cursor.ts` | keyset cursor of `v2.conversation.q.list` |
| `S/src/application/ports/*.port.ts`, `S/src/application/ports/index.ts` | the ports of contracts §6.3(e), one file each, with C07-1 and C07-2 |
| `S/src/application/{use-case-context,app-error,deps,uow,emit,conversation-ops,views}.ts` | the use-case context (C07-3), `AppError` helper, the dependency bundle, `UnitOfWork` → `Result` mapping, event/audit append, shared conversation operations (attention, pause, job enqueue, hop marks), view mappers |
| `S/src/application/use-cases/*.use-case.ts`, `S/src/application/use-cases/index.ts` | every use case of contracts §6.3(e) (grouping C07-6); `buildUseCases` |
| `S/src/adapters/outbound/persistence/{rows,sql,prisma-client}.ts` | row shapes + mappers shared by Postgres and the fakes; SQL helpers; the Prisma client factory |
| `S/src/adapters/outbound/persistence/*.pg.ts` | the seven Postgres repositories (raw SQL S1–S13, tenant-scoped) |
| `S/src/adapters/outbound/channel/bus-channel.gateway.ts` | `ChannelGateway` over `v2.mail.cmd.*` / `v2.phone.cmd.*`; the static registry keyed by kind |
| `S/src/adapters/outbound/bus/{control-kv,account-reader,consumer-lag}.adapter.ts` | `v2-control` keys; the start-up account queries; the consumer lag sum |
| `S/src/adapters/outbound/crypto/address-hasher.adapter.ts` | erasure address HMAC under the `CONV_SECRET_KEYS_FILE` key ring |
| `S/src/adapters/outbound/fs/erasure-file.adapter.ts` | append-only JSON-lines erasure file (0600, fsync, torn-tail tolerant) |
| `S/src/adapters/inbound/bus/{context,handlers,consumers}.ts` | context builders; every `v2.conversation.cmd.*` / `q.*` handler; the three durable consumers |
| `S/src/adapters/inbound/jobs/job-handlers.ts` | handlers of the five job kinds |
| `S/src/adapters/inbound/schedule/tickers.ts` | reconcile-sends, accounts-sync, control-sync, erasure-file-sync, prune |
| `S/src/composition/{rules,health-checks,wiring,app.module,main,cli}.ts` | env → rules; the heartbeat checks of §6.3(f); the composition root; NestJS edge module; process entry; the `restore-hold` CLI |
| `S/Dockerfile` | `runtime` and `migrate` images (C07-7) |
| `S/test/fakes/{memory-db,memory-repositories,world}.fake.ts` | in-memory store + unit of work + outbox/jobs/audit; the seven in-memory repositories; fakes of the other ports |
| `S/test/support/{memory-world,fake-mail-service}.ts` | the whole service over fakes; a scripted mail service over the bus |
| `S/test/contracts/{repositories.contract,memory-kit}.ts`, `repositories.memory.spec.ts`, `repositories.pg.contract.spec.ts`, `migration-checks.contract.spec.ts` | one repository contract suite run against memory and Postgres; migration CHECK/index/trigger/seed checks |
| `S/test/component/takeover-races.component.spec.ts` | spec §8.3 acceptance (3 races × 100), global stop ≤ 1 s, single opt-out ack, on Postgres |
| `S/test/e2e/conversation-loop.e2e.spec.ts` | the full loop on real NATS + Postgres, and `breakglassStop` |
| `S/test/arch/conversation.arch.spec.ts` | the service's fitness rules (1, 2, 6, 7, 9, 10, audit detail) |
| `v2/deploy/env/conversation.env.example` | env template (keys = schema minus compose's `*_FILE` keys) |
| `v2/deploy/compose/compose.yaml` (modify) | services `conversation` and `conversation-migrate` (contracts §9.5) |
| `v2/deploy/jeeta/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`, `v2/deploy/jeeta/src/{stop-all,cli}.ts` | host CLI `jeeta stop-all` (C07-5) |
| `v2/docs/runbooks/global-stop.md` | runbook "genel durdurma (konsoldan ve makineden)" + restore hold (spec §12.8) |
| `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs` (modify) | register the two new packages |

---

### Task 9: The send fence, takeover, re-trigger, AI mode and global stop

**Files:**
- Create: `v2/services/conversation/src/application/use-cases/{send-permit,cancel-pending-ai,pause-ai,resume-ai,retrigger,ai-mode,global-stop}.use-case.ts`
- Modify: `v2/services/conversation/src/application/use-cases/index.ts` (replace with the version below)
- Test: `v2/services/conversation/src/application/use-cases/takeover-and-fence.use-case.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/contracts`: `evaluateSendPermit(i: SendPermitInput): SendPermitResult`, `SendPermitDecision`, `RetriggerCause`, `CONTROL_REASSERT_MS` (30 000), `CONTROL_ADOPT_POLL_MS` (5 000), `SendsHaltedValue`, `AiModeValue`, `RpcRequest`, `RpcResponse` for `pause-ai`, `resume-ai`, `enable-ai`, `disable-ai`, `global-stop`, `global-resume`.
  - Task 4: `decideRetrigger`.
  - Tasks 7 and 8: `runCommand`, `conversation-ops`, `SettleOutboundTurnUseCase.applyInTx` inside `SettleOutboundTurnUseCase.uow.run(...)` (the hop mark of every cancelled turn), `localFailure`, the `ControlKv` port.
- Produces:
  - `SendPermitUseCase.execute(turnId, ctx): Promise<Result<SendPermitDecision, AppError>>`.
  - `CancelPendingAiUseCase.execute(scope: CancelScope, cause: CancelReason, ctx): Promise<CancelReport>`, with `CancelReport { cancelled: string[]; pastPointOfNoReturn: string[]; busFailed: boolean }`.
  - `PauseAiUseCase.execute(req, ctx)`.
  - `ResumeAiUseCase.execute(req, ctx)`.
  - `RetriggerUseCase.inTx(tx, ctx, conv, cause): Promise<boolean>` and `RetriggerUseCase.page(cause, afterConversationId, ctx): Promise<JobResult>`.
  - `AiModeUseCase.disable(req, ctx)`, `.enable(req, ctx)`, `.restoreHold(reason, ctx)`, `.sweep(reason, ctx): Promise<JobResult>`.
  - `GlobalStopUseCase.stop(req, ctx)`, `.resume(req, ctx)`, `.sync(ctx): Promise<'adopted' | 'healed' | 'reasserted' | 'idle'>`.
  - `buildUseCases` gains `cancel`, `retrigger`, `sendPermit`, `pauseAi`, `resumeAi`, `aiMode`, `globalStop`.

The rules (spec §7.3 "Gönderim çiti", "Devralma", "Yeniden tetikleme", "AI kipi", "Genel durdurma"; §8.3; §8.5; contracts §6.3(c)):

- **`send-permit`**:
  - one short transaction with S13 (`TurnRepository.permitFacts`, C07-1), then the pure `evaluateSendPermit`; with C07-10 S13 also reads the conversation's `isProbe` and the settings' KVKK gate, so an AI turn to a non-probe contact is denied `KVKK_NOT_CONFIRMED` while the declaration or the privacy link is missing (operator and SYSTEM turns are not fenced by it);
  - `allow` records `permitGrantedAt`; `deny{code}` writes only the audit row `SEND_PERMIT_DENIED`;
  - an unknown turn answers `CONV_TURN_NOT_FOUND`;
  - a lock wait over 1 s aborts the query with an error, so a permit is never granted late. The channel's own 2 s budget then applies (`PERMIT_TIMEOUT`).
- **`pause-ai`**: it is crash-safe in three steps.
  1. One transaction pauses the conversation (`pausedBy`, `pausedAt`, `pauseReason`, audit `AI_PAUSED`, event `ai-paused`) and enqueues `cancel-pending-ai {conversation, PAUSED}`.
  2. When this call did the pausing, it runs the same cancel inline: `cancel-send` for each `PENDING` AI turn; a turn waiting for a retry is failed here whatever the channel answers (D174).
  3. It answers with `cancelled` and `pastPointOfNoReturn` ("bu mesaj çıktı").

  An already paused conversation answers `cancelled: []`, and the stored reply is returned for a repeated key.
- **Re-trigger**: under the conversation lock it applies `decideRetrigger` to the newest inbound turn. `retrigger` clears the reason, does `aiGeneration + 1` and re-publishes `turn-received`; `replace` writes the obstacle that still blocks, and when that obstacle is the KVKK gate (`AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}`, C07-10) it also raises attention `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`, as the ingest would. `resume-ai` runs it inline and also sets `aiNoticeOwed` (the first AI reply after a human → AI hand-back carries the notice). `global-resume` and `enable-ai` run it through the paged job (100 conversations per page, re-enqueued).
- **AI mode**:
  - `disable-ai`: `OFF` at once, `ai-mode-changed`, jobs `cancel-pending-ai {all, AI_OFF}` and `mode-sweep {AI_OFF}` (S12);
  - `enable-ai` (step-up): `ON`, job `retrigger {AI_OFF}`;
  - `restoreHold`: `RESTORE_HOLD` plus S12 in the same transaction; its turns are never re-triggered;
  - the KV mirror `v2-control/aiMode` is written after the commit.
- **Global stop**:
  - `global-stop` locks settings alone and sets `sendsHalted`, emits `sends-halted`, enqueues `cancel-pending-ai {all, SENDS_HALTED}` and commits; then it writes `v2-control/sendsHalted` before it replies;
  - `global-resume` (step-up) is the reverse, plus `retrigger {SENDS_HALTED}`.
- **`control-sync`** (D101, D176), every 5 s:
  - a KV `halted:true` the database does not know, written after the database's last halt change (`settings.sendsHaltedAt`; breakglass, `jeeta stop-all` with the conversation down), is adopted, with the KV value's actor;
  - a KV `halted:true` that is not newer than that change is the service's own earlier halt whose overwrite by a `global-resume` was lost: it is healed to `halted:false` by compare-and-set on the revision just read (`previousRevision`, C07-8). Without this every channel fence keeps reading `true` and every send fails `SENDS_HALTED`;
  - every 30 s both keys are re-asserted from the database;
  - `halted:false` goes into a missing key only by compare-and-set (`previousRevision: 0`, C07-8), so a breakglass `true` that lands between the read and the write survives and is adopted on the next poll.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/application/use-cases/takeover-and-fence.use-case.spec.ts`:

```ts
import { ok } from '@jeeta/kernel';
import { EMAIL_ACCOUNT, PROBE_ADDRESS, T, agentCtx, dispatchAll, memoryWorld, proposal, runJobs, triggered, type MemoryWorld } from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
});
const outbound = () => [...w.db.s.turns.values()].filter((t) => t.direction === 'OUTBOUND');
const permit = (turnId: string) => w.uc.sendPermit.execute(turnId, w.ctx({ actor: { kind: 'service', id: 'mail' } }));
async function aiTurn(): Promise<{ turnId: string; conversationId: string; aiTurnId: string }> {
  const t = await triggered(w);
  await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
  return { ...t, aiTurnId: outbound().at(-1)!.id };
}

describe('send-permit (spec §7.3 "Gönderim çiti", S13)', () => {
  it('allows a PENDING AI turn and records permitGrantedAt', async () => {
    const t = await aiTurn();
    expect(await permit(t.aiTurnId)).toEqual(ok({ decision: 'allow' }));
    expect(w.db.s.turns.get(t.aiTurnId)!.permitGrantedAt).not.toBeNull();
  });
  it.each([
    ['PAUSED', (x: MemoryWorld, c: string) => { x.db.s.conversations.get(c)!.aiPaused = true; }],
    ['SENDS_HALTED', (x: MemoryWorld) => { x.db.s.settings.values().next().value!.sendsHalted = true; }],
    ['AI_OFF', (x: MemoryWorld) => { x.db.s.settings.values().next().value!.aiMode = 'OFF'; }],
    ['ACCOUNT_AI_OFF', (x: MemoryWorld) => { x.db.s.accounts.get(EMAIL_ACCOUNT)!.aiEnabled = false; }],
    ['CLOSED', (x: MemoryWorld, c: string) => { x.db.s.conversations.get(c)!.status = 'CLOSED'; }],
    ['OPTED_OUT', (x: MemoryWorld, c: string) => { x.db.s.contacts.get(x.db.s.conversations.get(c)!.contactId)!.optedOutAt = new Date(); }],
    ['KVKK_NOT_CONFIRMED', (x: MemoryWorld) => { x.db.s.settings.values().next().value!.kvkkTransferConfirmedAt = null; }],   // C07-10
  ] as const)('denies %s and audits the denial', async (code, mutate) => {
    const t = await aiTurn();
    mutate(w, t.conversationId);
    expect(await permit(t.aiTurnId)).toEqual(ok({ decision: 'deny', code }));
    expect(w.db.s.audit.at(-1)).toMatchObject({ action: 'SEND_PERMIT_DENIED', detail: { code } });
  });
  it('denies STALE when a newer inbound turn arrived after the AI decided', async () => {
    const t = await aiTurn();
    await w.uc.ingest.execute(w.emailIn('Bir sorum daha var'), w.eventCtx());
    expect(await permit(t.aiTurnId)).toEqual(ok({ decision: 'deny', code: 'STALE' }));
  });
  it('KVKK fence (spec §7.3 "KVKK kapısı", C07-10): a probe AI turn and an operator turn pass while the declaration is missing', async () => {
    w = memoryWorld();
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' }, PROBE_ADDRESS);
    const p = await triggered(w, 'PROBE', PROBE_ADDRESS.value);
    await w.uc.proposeReply.execute(proposal(w, p, 'PROBE yanıt'), agentCtx(w));
    const probeAi = outbound().at(-1)!.id;
    const c = await triggered(w, 'Merhaba', 'customer@example.com');
    const op = await w.uc.operatorSend.execute({ conversationId: c.conversationId, text: 'Ben yazıyorum' }, w.operator());
    if (!op.ok) throw new Error(op.error.code);
    Object.assign(w.db.s.settings.get(T)!, { kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
    expect(await permit(probeAi)).toEqual(ok({ decision: 'allow' }));
    expect(await permit(op.value.turn.id)).toEqual(ok({ decision: 'allow' }));
  });
  it('denies NOT_PENDING while the turn waits for a retry, and answers CONV_TURN_NOT_FOUND for an unknown turn', async () => {
    const t = await aiTurn();
    await w.uc.settle.execute({ turnId: t.aiTurnId, attemptNo: 1, outcome: { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null }, promotedFrom: null }, w.eventCtx());
    expect(await permit(t.aiTurnId)).toEqual(ok({ decision: 'deny', code: 'NOT_PENDING' }));
    expect(await permit(w.ids.next())).toMatchObject({ ok: false, error: { code: 'CONV_TURN_NOT_FOUND' } });
  });
});

describe('takeover — pause-ai (spec §8.3) and the three race conditions', () => {
  it('while the AI is still deciding: the later proposal is REJECTED{PAUSED}, nothing is sent', async () => {
    const t = await triggered(w);
    await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    expect(await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w))).toEqual(ok({ verdict: 'REJECTED', code: 'PAUSED' }));
    expect(outbound()).toHaveLength(0);
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'PAUSED' });
  });
  it('while the AI turn is queued in the channel: cancel-send drops it and the reply lists it as cancelled', async () => {
    const t = await aiTurn();
    await dispatchAll(w);
    const r = await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { cancelled: [t.aiTurnId], pastPointOfNoReturn: [] } });
    expect(w.gateways.email.cancels).toEqual([t.aiTurnId]);
    expect(w.db.s.turns.get(t.aiTurnId)).toMatchObject({ status: 'FAILED', outcomeCode: 'CANCELLED', cancelReason: 'PAUSED' });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'CANCELLED', noReplyCode: 'PAUSED' });
  });
  it('cancel-pending-ai publishes one conversation.turn-settled hop mark per cancelled turn, with its correlationId (spec §6.3, §8.4)', async () => {
    const queued = await aiTurn();
    await dispatchAll(w);                                         // cancelled from the channel's cancel-send answer
    const other = await triggered(w, 'Başka bir soru', 'other@example.com');
    await w.uc.proposeReply.execute(proposal(w, other, 'Yanıt'), agentCtx(w));
    const waiting = { aiTurnId: outbound().at(-1)!.id };
    await w.uc.settle.execute({ turnId: waiting.aiTurnId, attemptNo: 1, outcome: { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null }, promotedFrom: null }, w.eventCtx());
    const r = await w.uc.cancel.execute({ scope: 'all', id: null }, 'SENDS_HALTED', w.ctx());   // the waiting one is final inside the first transaction (D174)
    expect([...r.cancelled].sort()).toEqual([queued.aiTurnId, waiting.aiTurnId].sort());
    const marks = w.hops.marks.filter((m) => m.hop === 'conversation.turn-settled');
    expect(marks.map((m) => m.turnId).sort()).toEqual([queued.aiTurnId, waiting.aiTurnId].sort());
    for (const m of marks) expect(m.correlationId).toBe(w.db.s.turns.get(m.turnId!)!.correlationId);
  });
  it('while the AI turn waits for a retry: it is failed here, whatever the channel answers (D174)', async () => {
    const t = await aiTurn();
    await w.uc.settle.execute({ turnId: t.aiTurnId, attemptNo: 1, outcome: { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null }, promotedFrom: null }, w.eventCtx());
    w.gateways.email.failBus();
    const r = await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { cancelled: [t.aiTurnId] } });
    expect(w.db.pendingJobs('conversation.retry-send')).toHaveLength(0);
    await w.clock.advance(600_000);
    await runJobs(w, 'conversation.retry-send', (p) => w.uc.retry.execute(p['turnId'] as string, w.ctx()));
    expect(w.gateways.email.sends).toHaveLength(0);
  });
  it('past the point of no return: the reply says "bu mesaj çıktı" and the turn keeps its own settlement', async () => {
    const t = await aiTurn();
    w.gateways.email.nextCancel = (turnId) => ok({ cancelled: false, status: { turnId, attemptNo: 1, ledgerRef: { kind: 'outbound_mail', id: turnId }, phase: 'COMMITTED', tombstoned: false, outcome: null, externalMessageId: null } });
    const r = await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { cancelled: [], pastPointOfNoReturn: [t.aiTurnId] } });
    expect(w.db.s.turns.get(t.aiTurnId)).toMatchObject({ status: 'PENDING' });
  });
  it('an already paused conversation is unchanged and answers cancelled: []; a repeat returns the stored reply', async () => {
    const t = await triggered(w);
    const ctx = w.operator();
    const first = await w.uc.pauseAi.execute({ conversationId: t.conversationId }, ctx);
    expect(await w.uc.pauseAi.execute({ conversationId: t.conversationId }, ctx)).toEqual(first);
    expect(await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator())).toMatchObject({ ok: true, value: { cancelled: [] } });
    expect(w.db.ofType('conversation.ai-paused')).toHaveLength(1);
  });
  it('resume-ai re-triggers a young PAUSED trigger with aiGeneration + 1 and owes the AI notice', async () => {
    const t = await triggered(w);
    await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    await w.uc.ingest.execute(w.emailIn('Hâlâ bekliyorum'), w.eventCtx());
    const r = await w.uc.resumeAi.execute({ conversationId: t.conversationId }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { retriggered: true, conversation: { ai: { paused: false, aiGeneration: 1 } } } });
    expect(w.db.ofType('conversation.turn-received').at(-1)?.data).toMatchObject({ aiGeneration: 1, retrigger: 'PAUSED' });
    expect(w.db.s.conversations.get(t.conversationId)!.aiNoticeOwed).toBe(true);
  });
  it('resume-ai while the KVKK declaration is missing holds the turn as AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}, in front of the operator (C07-10)', async () => {
    const t = await triggered(w);
    await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    await w.uc.ingest.execute(w.emailIn('Hâlâ bekliyorum'), w.eventCtx());
    Object.assign(w.db.s.settings.get(T)!, { kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
    expect(await w.uc.resumeAi.execute({ conversationId: t.conversationId }, w.operator())).toMatchObject({ ok: true, value: { retriggered: false } });
    const newest = w.db.s.conversations.get(t.conversationId)!.lastInboundTurnId!;
    expect(w.db.s.turns.get(newest)).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'KVKK_NOT_CONFIRMED' });
    expect(w.db.s.conversations.get(t.conversationId)).toMatchObject({ attentionKind: 'SUPPRESSED_INBOUND', attentionCode: 'KVKK_NOT_CONFIRMED' });
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);              // only the first, pre-pause trigger
  });
  it('resume-ai does not re-trigger a turn older than the max reply delay', async () => {
    const t = await triggered(w);
    await w.uc.pauseAi.execute({ conversationId: t.conversationId }, w.operator());
    await w.uc.ingest.execute(w.emailIn('Hâlâ bekliyorum'), w.eventCtx());
    await w.clock.advance(14_400_000);
    expect(await w.uc.resumeAi.execute({ conversationId: t.conversationId }, w.operator())).toMatchObject({ ok: true, value: { retriggered: false } });
  });
});

describe('global stop (spec §8.5) and AI mode (spec §7.3)', () => {
  it('global-stop writes the KV key before replying, fences every send and cancels pending AI turns', async () => {
    const t = await aiTurn();
    const r = await w.uc.globalStop.stop({ reason: 'test' }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { sendsHalted: true, changed: true } });
    expect(w.control.sendsHalted).toMatchObject({ halted: true, reason: 'test' });
    expect(await permit(t.aiTurnId)).toEqual(ok({ decision: 'deny', code: 'SENDS_HALTED' }));
    expect(w.db.pendingJobs('conversation.cancel-pending-ai')[0]?.payload).toEqual({ scope: 'all', id: null, cause: 'SENDS_HALTED' });
    await w.uc.ingest.execute(w.emailIn('Merhaba?'), w.eventCtx());
    expect([...w.db.s.turns.values()].filter((x) => x.direction === 'INBOUND').at(-1)).toMatchObject({ noReplyReason: 'SENDS_HALTED' });
  });
  it('adopts a breakglass halt from the KV, re-asserts it, and never lifts a halt', async () => {
    w.control.sendsHalted = { halted: true, at: w.clock.wallNowIso(), by: { kind: 'system', id: 'breakglass' }, reason: 'stop-all' };
    expect(await w.uc.globalStop.sync(w.ctx({ actor: { kind: 'system', id: 'conversation:control-sync' } }))).toBe('adopted');
    expect(w.db.s.settings.values().next().value).toMatchObject({ sendsHalted: true, sendsHaltedBy: { kind: 'system', id: 'breakglass' } });
    expect(w.db.ofType('conversation.sends-halted')[0]?.data).toMatchObject({ adoptedFromKv: true });
    w.control.sendsHalted = null;
    expect(await w.uc.globalStop.sync(w.ctx())).toBe('reasserted');
    expect(w.control.sendsHalted).toMatchObject({ halted: true });
  });
  it('never overwrites a breakglass halt that lands between its read and its write (D101)', async () => {
    const breakglass = { halted: true, at: w.clock.wallNowIso(), by: { kind: 'system' as const, id: 'breakglass' }, reason: 'stop-all' };
    const read = w.control.getSendsHalted.bind(w.control);
    w.control.getSendsHalted = async () => { const r = await read(); w.control.sendsHalted = breakglass; return r; };   // read null, then breakglass writes
    expect(await w.uc.globalStop.sync(w.ctx())).toBe('reasserted');
    expect(w.control.sendsHalted).toEqual(breakglass);
    w.control.getSendsHalted = read;
    expect(await w.uc.globalStop.sync(w.ctx())).toBe('adopted');
    expect(w.db.s.settings.values().next().value).toMatchObject({ sendsHalted: true });
  });
  it('heals a halted:true it left in the KV when global-resume could not write halted:false', async () => {
    await w.uc.globalStop.stop({ reason: 'test' }, w.operator());
    await w.clock.advance(1_000);
    w.control.down = true;                                           // the resume commits, its KV write is lost
    expect(await w.uc.globalStop.resume({}, w.operator())).toMatchObject({ ok: true, value: { sendsHalted: false, changed: true } });
    w.control.down = false;
    expect(w.control.sendsHalted).toMatchObject({ halted: true });   // every channel fence would still read "halted"
    expect(await w.uc.globalStop.sync(w.ctx())).toBe('healed');
    expect(w.control.sendsHalted).toMatchObject({ halted: false });
    expect(w.db.s.settings.values().next().value).toMatchObject({ sendsHalted: false });
    expect(w.db.ofType('conversation.sends-halted')).toHaveLength(1);  // not adopted back
  });
  it('global-resume lifts the halt, writes halted:false and re-triggers SENDS_HALTED turns', async () => {
    await w.uc.globalStop.stop({ reason: null }, w.operator());
    await triggered(w);
    await w.uc.globalStop.resume({}, w.operator());
    expect(w.control.sendsHalted).toMatchObject({ halted: false });
    expect(w.db.pendingJobs('conversation.retrigger')[0]?.payload).toEqual({ cause: 'SENDS_HALTED', afterConversationId: '' });
    await runJobs(w, 'conversation.retrigger', (p) => w.uc.retrigger.page('SENDS_HALTED', p['afterConversationId'] as string, w.ctx()));
    expect(w.db.ofType('conversation.turn-received').at(-1)?.data).toMatchObject({ retrigger: 'SENDS_HALTED', aiGeneration: 1 });
  });
  it('disable-ai: OFF at once, cancel + mode-sweep jobs, KV mirror; enable-ai re-triggers AI_OFF turns', async () => {
    const t = await triggered(w);
    expect(await w.uc.aiMode.disable({ reason: null }, w.operator())).toEqual(ok({ aiMode: 'OFF', previous: 'ON', changed: true }));
    expect(w.control.aiMode).toMatchObject({ mode: 'OFF' });
    await runJobs(w, 'conversation.mode-sweep', () => w.uc.aiMode.sweep('AI_OFF', w.ctx()));
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'AI_OFF' });
    await w.uc.aiMode.enable({}, w.operator());
    await runJobs(w, 'conversation.retrigger', (p) => w.uc.retrigger.page('AI_OFF', p['afterConversationId'] as string, w.ctx()));
    expect(w.db.ofType('conversation.turn-received').at(-1)?.data).toMatchObject({ turnId: t.turnId, retrigger: 'AI_OFF' });
  });
  it('restore-hold sweeps reason-less turns to RESTORE_HOLD in the same transaction; they are never re-triggered', async () => {
    const t = await triggered(w);
    expect(await w.uc.aiMode.restoreHold('restore', w.ctx({ actor: { kind: 'system', id: 'conversation:conversation-cli' } }))).toEqual(ok({ aiMode: 'RESTORE_HOLD', previous: 'ON', changed: true }));
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'RESTORE_HOLD' });
    await w.uc.aiMode.enable({}, w.operator());
    await runJobs(w, 'conversation.retrigger', (p) => w.uc.retrigger.page('AI_OFF', p['afterConversationId'] as string, w.ctx()));
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application/use-cases/takeover-and-fence`
Expected: FAIL with `TypeError: Cannot read properties of undefined (reading 'execute')` (no `sendPermit` yet).

- [ ] **Step 3: Implement**

`v2/services/conversation/src/application/use-cases/send-permit.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import { evaluateSendPermit, type AppError, type SendPermitDecision } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import type { UseCaseContext } from '../use-case-context';

export type SendPermitDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'conversations' | 'audit' | 'ids'>;

/** v2.conversation.q.send-permit (S13 + evaluateSendPermit): asked by mail and phone right before the point of no
 *  return (spec §7.3 "Gönderim çiti"); allow records permitGrantedAt, deny writes only an audit row. */
export class SendPermitUseCase {
  constructor(private readonly deps: SendPermitDeps) {}

  async execute(turnId: string, ctx: UseCaseContext): Promise<Result<SendPermitDecision, AppError>> {
    const d = this.deps;
    const out = await d.uow.run(async (tx) => {
      const facts = await d.turns.permitFacts(tx, ctx.tenantId, turnId);
      if (facts === null) return null;
      const decision = evaluateSendPermit(facts);
      const at = await d.conversations.dbNow(tx);
      if (decision.decision === 'allow') await d.turns.markPermitGranted(tx, ctx.tenantId, turnId, at);
      else await audit(d, tx, ctx, at, 'SEND_PERMIT_DENIED', { kind: 'turn', id: turnId }, { code: decision.code });
      return decision;
    });
    if (out.kind !== 'ran') return err(appError('COMMON_INTERNAL', `send-permit: ${out.kind}`));
    return out.value === null ? err(appError('CONV_TURN_NOT_FOUND', 'send-permit for an unknown turn')) : ok(out.value);
  }
}
```


`v2/services/conversation/src/application/use-cases/cancel-pending-ai.use-case.ts`:

```ts
import type { CancelReason, TurnView } from '@jeeta/contracts';
import { JOB, type CancelScope } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { localFailure, type SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

export type CancelPendingAiDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'accounts' | 'jobs' | 'gateways' | 'conversations'>;
export interface CancelReport { cancelled: string[]; pastPointOfNoReturn: string[]; busFailed: boolean }

const scopeArg = (s: CancelScope): Parameters<ConversationDeps['turns']['pendingAi']>[2] =>
  s.scope === 'conversation' ? { conversationId: s.id } : s.scope === 'contact' ? { contactId: s.id }
    : s.scope === 'account' ? { channelAccountId: s.id } : 'all';

/** CancelPendingAiTurns(scope, cause) — spec §7.3 "Gönderim çiti": cancel-send for every PENDING AI turn in scope so a
 *  queued send drops at once; a turn already past the point of no return is reported, never hidden (spec §8.3). */
export class CancelPendingAiUseCase {
  constructor(private readonly deps: CancelPendingAiDeps, private readonly settle: SettleOutboundTurnUseCase) {}

  async execute(scope: CancelScope, cause: CancelReason, ctx: UseCaseContext): Promise<CancelReport> {
    const d = this.deps;
    const report: CancelReport = { cancelled: [], pastPointOfNoReturn: [], busFailed: false };
    const marked = await this.settle.uow.run(async (tx) => {       // may finalize retry-waiting turns (D174)
      const turns = await d.turns.pendingAi(tx, ctx.tenantId, scopeArg(scope), 200);
      if (turns.length === 0) return [] as TurnView[];
      await d.turns.setCancelReason(tx, ctx.tenantId, turns.map((t) => t.id), cause);
      for (const t of turns) {
        await d.jobs.cancel(tx, ctx.tenantId, JOB.dispatch, `dispatch:${t.id}:${t.attemptNo}`);
        await d.jobs.cancel(tx, ctx.tenantId, JOB.retry, `retry:${t.id}`);
        if (t.retryAt !== null) {                                   // D174: waiting for a retry → final here, whatever the answer
          await this.settle.applyInTx(tx, ctx, { turnId: t.id, attemptNo: t.attemptNo, outcome: localFailure('CANCELLED'), promotedFrom: null });
          report.cancelled.push(t.id);
        }
      }
      return turns;
    });
    if (marked.kind !== 'ran') { report.busFailed = true; return report; }
    for (const t of marked.value) {
      const account = await d.accounts.get(null, ctx.tenantId, t.channelAccountId);
      const gateway = account ? d.gateways.get(account.kind, account.transport) : null;
      if (gateway === null) { report.pastPointOfNoReturn.push(t.id); report.busFailed = true; continue; }
      const r = await gateway.cancel(t.id, { correlationId: t.correlationId, causationId: ctx.causationId });
      if (t.retryAt !== null) continue;                            // already final; the call only tombstones it
      if (!r.ok) { report.pastPointOfNoReturn.push(t.id); report.busFailed = true; continue; }
      const s = r.value.status;
      if (r.value.cancelled || s.tombstoned || (s.phase === 'SETTLED' && s.outcome?.status === 'FAILED')) {
        const outcome = r.value.cancelled || s.tombstoned || s.outcome === null ? localFailure('CANCELLED') : s.outcome;
        await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, { turnId: t.id, attemptNo: t.attemptNo, outcome, promotedFrom: null }));
        report.cancelled.push(t.id);
      } else {
        if (s.phase === 'SETTLED' && s.outcome !== null) {
          const outcome = s.outcome;
          await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, { turnId: t.id, attemptNo: t.attemptNo, outcome, promotedFrom: null }));
        }
        report.pastPointOfNoReturn.push(t.id);                     // RUNNING (the fence decides), COMMITTED or out
      }
    }
    return report;
  }
}
```


`v2/services/conversation/src/application/use-cases/pause-ai.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import { enqueueCancel, pauseConversation } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';
import type { CancelPendingAiUseCase, CancelReport } from './cancel-pending-ai.use-case';

export type PauseAiDeps = Pick<ConversationDeps, 'uow' | 'conversations' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'>;
type Res = RpcResponse<'v2.conversation.cmd.pause-ai'>;

/** v2.conversation.cmd.pause-ai ("Devral", reason MANUAL; spec §8.3), in three steps that are each safe to repeat:
 *  (1) pause under the S2 lock and enqueue conversation.cancel-pending-ai (crash-safe), (2) the same cancellation
 *  inline so the reply can say what will not go out and what already went (or may have), (3) record that reply.
 *  An already paused conversation is unchanged and answers `cancelled: []`; a repeat returns the stored reply. */
export class PauseAiUseCase {
  constructor(private readonly deps: PauseAiDeps, private readonly cancel: CancelPendingAiUseCase) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.pause-ai'>, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    const d = this.deps;
    const step1 = await d.uow.run(async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) return false;
      const at = await d.conversations.dbNow(tx);
      const now = await pauseConversation(d, tx, ctx, conv, 'MANUAL', at);
      if (now) await enqueueCancel(d, tx, ctx, { scope: 'conversation', id: conv.id }, 'PAUSED', at);
      return now;
    });
    const report: CancelReport = step1.kind === 'ran' && step1.value
      ? await this.cancel.execute({ scope: 'conversation', id: req.conversationId }, 'PAUSED', ctx)
      : { cancelled: [], pastPointOfNoReturn: [], busFailed: false };
    return runCommand(d.uow, ctx, async (tx) => {
      const view = await d.conversations.view(tx, ctx.tenantId, req.conversationId);
      if (view === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'pause-ai for an unknown conversation'));
      return { conversation: view, cancelled: report.cancelled, pastPointOfNoReturn: report.pastPointOfNoReturn };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/retrigger.use-case.ts`:

```ts
import type { RetriggerCause } from '@jeeta/contracts';
import type { JobResult, TxHandle } from '@jeeta/persistence';
import { kvkkGateOpen } from '../../domain/ingest/automation-decision';
import { decideRetrigger } from '../../domain/retrigger/retrigger-rule';
import { raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { emit } from '../emit';
import type { ConversationRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';

export type RetriggerDeps = Pick<ConversationDeps,
  'uow' | 'turns' | 'conversations' | 'contacts' | 'accounts' | 'settings' | 'events' | 'ids' | 'clock' | 'rules' | 'audit' | 'jobs'>;
const PAGE = 100;

/** Spec §7.3 "Yeniden tetikleme (aiGeneration)": when an obstacle is lifted, the newest inbound turn of a conversation
 *  is answered by the AI again iff its reason is that obstacle and it is younger than the max reply delay. */
export class RetriggerUseCase {
  constructor(private readonly deps: RetriggerDeps) {}

  /** Under the caller's S2 lock of `conv`. Returns true when turn-received was emitted with the new generation. */
  async inTx(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, cause: RetriggerCause): Promise<boolean> {
    const d = this.deps;
    if (conv.status !== 'OPEN' || conv.lastInboundTurnId === null) return false;
    const turn = await d.turns.get(tx, ctx.tenantId, conv.lastInboundTurnId);
    const account = await d.accounts.lockForUpdate(tx, ctx.tenantId, conv.channelAccountId);
    const contact = await d.contacts.get(tx, ctx.tenantId, conv.contactId);
    if (turn === null || account === null || contact === null || turn.hops.observedAt === null) return false;
    const settings = await d.settings.read(tx, ctx.tenantId, 'share');
    const dbNow = await d.conversations.dbNow(tx);
    const verdict = decideRetrigger(cause, {
      answered: turn.answered === true, noReplyReason: turn.noReply?.reason ?? null, noReplyCode: turn.noReply?.code ?? null,
      observedAtMs: Date.parse(turn.hops.observedAt),
    }, dbNow.getTime(), d.rules.maxReplyDelayMs[account.kind], {
      contactOptedOut: contact.optedOutAt !== null, accountAiEnabled: account.aiEnabled, accountAutomationMode: account.automationMode,
      isProbe: conv.isProbe, aiMode: settings.aiMode, conversationPaused: conv.aiPaused, sendsHalted: settings.sendsHalted,
      kvkkConfirmed: kvkkGateOpen(settings),
    });
    if (verdict.kind === 'skip') return false;
    await d.turns.clearNoReply(tx, ctx.tenantId, turn.id);
    if (verdict.kind === 'replace') {
      await d.turns.writeNoReply(tx, ctx.tenantId, turn.id, { reason: verdict.reason, code: verdict.code, at: dbNow });
      // C07-10: a customer turn the KVKK gate holds back is a human's job, exactly as when the ingest held it.
      if (verdict.reason === 'AUTOMATION_SUPPRESSED' && verdict.code === 'KVKK_NOT_CONFIRMED') {
        await raiseAttention(d, tx, ctx, conv, 'SUPPRESSED_INBOUND', 'KVKK_NOT_CONFIRMED', dbNow);
      }
      return false;
    }
    const generation = await d.conversations.bumpGeneration(tx, ctx.tenantId, conv.id);
    conv.aiGeneration = generation;
    await d.turns.markAiTriggered(tx, ctx.tenantId, turn.id, dbNow);
    await emit(d, tx, ctx, 'conversation.turn-received', {
      turnId: turn.id, conversationId: conv.id, channelAccountId: conv.channelAccountId, channel: conv.channel,
      aiGeneration: generation, isProbe: conv.isProbe, probe: turn.probe, observedAt: turn.hops.observedAt,
      replyDeadlineAt: new Date(Date.parse(turn.hops.observedAt) + d.rules.maxReplyDelayMs[account.kind]).toISOString(),
      retrigger: cause,
    });
    return true;
  }

  /** Job conversation.retrigger (global-resume: SENDS_HALTED, enable-ai: AI_OFF): pages of S11, each candidate
   *  locked and re-checked in its own transaction; re-enqueues itself per page of 100. */
  async page(cause: RetriggerCause, afterConversationId: string, ctx: UseCaseContext): Promise<JobResult> {
    const d = this.deps;
    const ids = await d.conversations.retriggerCandidates(ctx.tenantId, cause, afterConversationId, PAGE);
    for (const id of ids) {
      await d.uow.run(async (tx) => {
        const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, id);
        if (conv !== null) await this.inTx(tx, ctx, conv, cause);
      });
    }
    const last = ids[ids.length - 1];
    if (ids.length < PAGE || last === undefined) return { kind: 'done' };
    return { kind: 'reschedule', runAt: d.clock.wallNow(), payload: { cause, afterConversationId: last } };
  }
}
```


`v2/services/conversation/src/application/use-cases/resume-ai.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';
import type { RetriggerUseCase } from './retrigger.use-case';

export type ResumeAiDeps = Pick<ConversationDeps, 'uow' | 'conversations' | 'events' | 'audit' | 'ids' | 'clock'>;

/** v2.conversation.cmd.resume-ai ("Bırak"): the next AI reply carries the AI notice again (aiNoticeOwed), and the
 *  newest inbound turn is re-triggered when its reason is PAUSED and it is young enough (spec §7.3, §8.3). */
export class ResumeAiUseCase {
  constructor(private readonly deps: ResumeAiDeps, private readonly retrigger: RetriggerUseCase) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.resume-ai'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.cmd.resume-ai'>, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'resume-ai for an unknown conversation'));
      if (conv.status === 'CLOSED') throw new AbortUnitOfWork(appError('CONV_CONVERSATION_CLOSED', 'resume-ai on a closed conversation'));
      let retriggered = false;
      if (conv.aiPaused) {
        const at = await d.conversations.dbNow(tx);
        await d.conversations.setPause(tx, ctx.tenantId, conv.id, { paused: false, noticeOwed: true });
        Object.assign(conv, { aiPaused: false, pausedBy: null, pausedAt: null, pauseReason: null, aiNoticeOwed: true });
        await audit(d, tx, ctx, at, 'AI_RESUMED', { kind: 'conversation', id: conv.id });
        retriggered = await this.retrigger.inTx(tx, ctx, conv, 'PAUSED');
        await emit(d, tx, ctx, 'conversation.ai-resumed', {
          conversationId: conv.id, channelAccountId: conv.channelAccountId, by: ctx.actor, at: at.toISOString(), retriggered,
        });
      }
      const view = await d.conversations.view(tx, ctx.tenantId, conv.id);
      if (view === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'conversation vanished'));
      return { conversation: view, retriggered };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/ai-mode.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AiMode, AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { JOB, enqueueCancel, enqueueRetrigger } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { SettingsRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type AiModeDeps = Pick<ConversationDeps, 'uow' | 'settings' | 'conversations' | 'turns' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock' | 'control'>;
type ModeRes = RpcResponse<'v2.conversation.cmd.enable-ai'>;

/** AI mode ON | OFF | RESTORE_HOLD (spec §7.3 "AI kipi"): settings.aiMode is the truth, v2-control/aiMode its mirror. */
export class AiModeUseCase {
  constructor(private readonly deps: AiModeDeps) {}

  /** disable-ai: at once; PENDING AI turns cancelled, unanswered reason-less turns get AI_OFF (S12 via mode-sweep). */
  async disable(req: RpcRequest<'v2.conversation.cmd.disable-ai'>, ctx: UseCaseContext): Promise<Result<ModeRes, AppError>> {
    return this.change('OFF', req.reason, ctx);
  }

  /** enable-ai (step-up): ON from OFF or RESTORE_HOLD; AI_OFF turns young enough are re-triggered. */
  async enable(_req: RpcRequest<'v2.conversation.cmd.enable-ai'>, ctx: UseCaseContext): Promise<Result<ModeRes, AppError>> {
    return this.change('ON', null, ctx);
  }

  /** The restore-hold entry point (spec §12.6 step 2; D175): one transaction, idempotent; undone only by enable-ai. */
  async restoreHold(reason: string, ctx: UseCaseContext): Promise<Result<ModeRes, AppError>> {
    return this.change('RESTORE_HOLD', reason, ctx);
  }

  /** Job conversation.mode-sweep (S12). */
  async sweep(reason: 'AI_OFF' | 'RESTORE_HOLD', ctx: UseCaseContext): Promise<JobResult> {
    await this.deps.uow.run(async (tx) => this.deps.turns.sweepMode(tx, ctx.tenantId, reason, await this.deps.conversations.dbNow(tx)));
    return { kind: 'done' };
  }

  private async change(mode: AiMode, reason: string | null, ctx: UseCaseContext): Promise<Result<ModeRes, AppError>> {
    const d = this.deps;
    let after: SettingsRecord | null = null;
    const r = await runCommand(d.uow, ctx, async (tx) => {
      const before = await d.settings.read(tx, ctx.tenantId, 'update');
      const at = await d.conversations.dbNow(tx);
      if (before.aiMode === mode) { after = before; return { aiMode: mode, previous: before.aiMode, changed: false }; }
      const previous = await d.settings.setAiMode(tx, ctx.tenantId, mode, ctx.actor, at, reason);
      after = { ...before, aiMode: mode, aiModeChangedAt: at, aiModeChangedBy: ctx.actor, aiModeReason: reason };
      await emit(d, tx, ctx, 'conversation.ai-mode-changed', { mode, previous, by: ctx.actor, at: at.toISOString(), reason });
      await audit(d, tx, ctx, at, 'AI_MODE_CHANGED', { kind: 'settings', id: ctx.tenantId },
        { mode, previous, stepUpAt: mode === 'ON' ? (ctx.stepUpAt ?? null) : null });
      if (mode === 'ON') await enqueueRetrigger(d, tx, ctx, 'AI_OFF', at);
      else {
        await enqueueCancel(d, tx, ctx, { scope: 'all', id: null }, 'AI_OFF', at);
        if (mode === 'OFF') {
          await d.jobs.enqueue(tx, { tenantId: ctx.tenantId, kind: JOB.modeSweep, runAt: at, dedupKey: 'sweep:AI_OFF', payload: { reason: 'AI_OFF' } });
        } else {
          await d.turns.sweepMode(tx, ctx.tenantId, 'RESTORE_HOLD', at);   // same transaction (contracts §6.3(c))
        }
      }
      return { aiMode: mode, previous, changed: true };
    });
    const s = after as SettingsRecord | null;
    if (r.ok && s !== null) {                                       // best-effort mirror; control-sync re-asserts every 30 s
      await d.control.putAiMode({ mode: s.aiMode, at: s.aiModeChangedAt.toISOString(), by: s.aiModeChangedBy, reason: s.aiModeReason });
    }
    return r.ok ? ok(r.value) : r;
  }
}
```


`v2/services/conversation/src/application/use-cases/global-stop.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import { CONTROL_REASSERT_MS, type AppError, type RpcRequest, type RpcResponse, type SendsHaltedValue } from '@jeeta/contracts';
import { enqueueCancel, enqueueRetrigger } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { SettingsRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type GlobalStopDeps = Pick<ConversationDeps, 'uow' | 'settings' | 'conversations' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock' | 'control'>;
type Res = RpcResponse<'v2.conversation.cmd.global-stop'>;

const haltValue = (s: SettingsRecord, at: Date): SendsHaltedValue => ({
  halted: s.sendsHalted, at: (s.sendsHaltedAt ?? at).toISOString(),
  by: s.sendsHaltedBy ?? { kind: 'system', id: 'conversation:control-sync' }, reason: s.haltReason,
});

/** Global stop (spec §7.3 "Genel durdurma", §8.5): no new send starts within 1 s — the DB flag fences send-permit,
 *  v2-control.sendsHalted is written before the reply, PENDING AI turns are cancelled. Only global-resume lifts it. */
export class GlobalStopUseCase {
  private lastReassertMs = Number.NEGATIVE_INFINITY;
  constructor(private readonly deps: GlobalStopDeps) {}

  async stop(req: RpcRequest<'v2.conversation.cmd.global-stop'>, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    return this.set(true, req.reason, ctx, false);
  }

  async resume(_req: RpcRequest<'v2.conversation.cmd.global-resume'>, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    return this.set(false, null, ctx, false);
  }

  /** Ticker conversation.control-sync (every CONTROL_ADOPT_POLL_MS and at start, D101/D176). A KV halt:true the database
   *  does not know is adopted when it is newer than the database's last halt change (breakglass), and healed to
   *  halted:false when it is not (our own halt, whose overwrite by a newer global-resume was lost). Every
   *  CONTROL_REASSERT_MS both keys are re-asserted from the database. Every halted:false write is a compare-and-set on
   *  the revision just read, so a breakglass halt:true that lands in between survives (D101, C07-8). */
  async sync(ctx: UseCaseContext): Promise<'adopted' | 'healed' | 'reasserted' | 'idle'> {
    const d = this.deps;
    const kv = await d.control.getSendsHalted();
    const db = await d.settings.read(null, ctx.tenantId, 'none');
    const entry = kv.ok ? kv.value : null;
    if (entry !== null && entry.value.halted && !db.sendsHalted) {
      if (db.sendsHaltedAt === null || Date.parse(entry.value.at) > db.sendsHaltedAt.getTime()) {
        await this.set(true, entry.value.reason, { ...ctx, actor: entry.value.by }, true);
        return 'adopted';
      }
      const healed = await d.control.putSendsHalted(haltValue(db, d.clock.wallNow()), { previousRevision: entry.revision });
      if (healed.ok) return 'healed';                              // a failed compare-and-set: decided again in 5 s
    }
    const now = d.clock.monotonicMs();
    if (now - this.lastReassertMs < CONTROL_REASSERT_MS) return 'idle';
    this.lastReassertMs = now;
    const at = d.clock.wallNow();
    if (db.sendsHalted) await d.control.putSendsHalted(haltValue(db, at));
    else if (kv.ok && kv.value === null) await d.control.putSendsHalted(haltValue(db, at), { previousRevision: 0 });   // D101: never false over true
    await d.control.putAiMode({ mode: db.aiMode, at: db.aiModeChangedAt.toISOString(), by: db.aiModeChangedBy, reason: db.aiModeReason });
    return 'reasserted';
  }

  private async set(halted: boolean, reason: string | null, ctx: UseCaseContext, adopted: boolean): Promise<Result<Res, AppError>> {
    const d = this.deps;
    let current: SettingsRecord | null = null;
    const r = await runCommand(d.uow, ctx, async (tx) => {
      const before = await d.settings.read(tx, ctx.tenantId, 'update');          // global-stop locks settings alone (S2)
      const at = await d.conversations.dbNow(tx);
      if (before.sendsHalted === halted) {
        current = before;
        return { sendsHalted: halted, changed: false, at: (before.sendsHaltedAt ?? at).toISOString() };
      }
      await d.settings.setHalted(tx, ctx.tenantId, halted, ctx.actor, at, halted ? reason : null);
      current = { ...before, sendsHalted: halted, sendsHaltedAt: at, sendsHaltedBy: ctx.actor, haltReason: halted ? reason : null };
      if (halted) {
        await emit(d, tx, ctx, 'conversation.sends-halted', { by: ctx.actor, at: at.toISOString(), reason, adoptedFromKv: adopted });
        await audit(d, tx, ctx, at, 'SENDS_HALTED', { kind: 'settings', id: ctx.tenantId }, { adoptedFromKv: adopted });
        await enqueueCancel(d, tx, ctx, { scope: 'all', id: null }, 'SENDS_HALTED', at);
      } else {
        await emit(d, tx, ctx, 'conversation.sends-resumed', { by: ctx.actor, at: at.toISOString() });
        await audit(d, tx, ctx, at, 'SENDS_RESUMED', { kind: 'settings', id: ctx.tenantId }, { stepUpAt: ctx.stepUpAt ?? null });
        await enqueueRetrigger(d, tx, ctx, 'SENDS_HALTED', at);
      }
      return { sendsHalted: halted, changed: true, at: at.toISOString() };
    });
    const s = current as SettingsRecord | null;
    if (r.ok && s !== null && !adopted) await d.control.putSendsHalted(haltValue(s, d.clock.wallNow()));   // before replying
    return r.ok ? ok(r.value) : r;
  }
}
```


Replace `index.ts` with:

`v2/services/conversation/src/application/use-cases/index.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';
import { AiModeUseCase } from './ai-mode.use-case';
import { CancelPendingAiUseCase } from './cancel-pending-ai.use-case';
import { CollectStatsUseCase } from './collect-stats.use-case';
import { DispatchSendUseCase } from './dispatch-send.use-case';
import { GlobalStopUseCase } from './global-stop.use-case';
import { IngestInboundTurnUseCase } from './ingest-inbound-turn.use-case';
import { OperatorSendUseCase } from './operator-send.use-case';
import { PauseAiUseCase } from './pause-ai.use-case';
import { ProjectChannelAccountUseCase } from './project-channel-account.use-case';
import { ProposeReplyUseCase } from './propose-reply.use-case';
import { ReconcileSendsUseCase } from './reconcile-sends.use-case';
import { RecordDeliveryFailureUseCase } from './record-delivery-failure.use-case';
import { ResumeAiUseCase } from './resume-ai.use-case';
import { RetriggerUseCase } from './retrigger.use-case';
import { RetrySendUseCase } from './retry-send.use-case';
import { SendPermitUseCase } from './send-permit.use-case';
import { SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

/** Every use case of the service, built from one ConversationDeps (composition and tests share this). */
export function buildUseCases(deps: ConversationDeps, lag: ConsumerLag) {
  const project = new ProjectChannelAccountUseCase(deps);
  const settle = new SettleOutboundTurnUseCase(deps);
  const cancel = new CancelPendingAiUseCase(deps, settle);
  const retrigger = new RetriggerUseCase(deps);
  return {
    // Task 7: ingest, account projection, samplers
    project,
    ingest: new IngestInboundTurnUseCase(deps, project),
    stats: new CollectStatsUseCase(deps, lag),
    // Task 8: the send lane
    settle,
    proposeReply: new ProposeReplyUseCase(deps),
    operatorSend: new OperatorSendUseCase(deps),
    dispatch: new DispatchSendUseCase(deps, settle),
    retry: new RetrySendUseCase(deps, settle),
    deliveryFailure: new RecordDeliveryFailureUseCase(deps),
    reconcile: new ReconcileSendsUseCase(deps, settle),
    // Task 9: fence, takeover, re-trigger, AI mode, global stop
    cancel, retrigger,
    sendPermit: new SendPermitUseCase(deps),
    pauseAi: new PauseAiUseCase(deps, cancel),
    resumeAi: new ResumeAiUseCase(deps, retrigger),
    aiMode: new AiModeUseCase(deps),
    globalStop: new GlobalStopUseCase(deps),
  };
}
export type ConversationUseCases = ReturnType<typeof buildUseCases>;
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application`
Expected: PASS, 4 suites (takeover-and-fence 27, send-turn 24, ingest 15, stats 4 tests).

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/application/use-cases
git commit -m "feat(v2-conversation): send fence, takeover with re-trigger, AI mode and global stop"
```

### Task 10: The smaller commands, the six queries and the retention job

**Files:**
- Create: `v2/services/conversation/src/application/views.ts`
- Create: `v2/services/conversation/src/application/use-cases/{mark-waiting,close-conversation,dismiss-attention,set-account-ai,set-notice-settings,clear-opt-out,queries,prune-retention}.use-case.ts`
- Modify: `v2/services/conversation/src/application/use-cases/index.ts` (replace with the version below)
- Test: `v2/services/conversation/src/application/use-cases/commands-and-queries.use-case.spec.ts`, `v2/services/conversation/src/application/use-cases/prune-retention.use-case.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/contracts`: `maxReplyLength(maxTextLength, settings)` and `ChannelAccountView`, `ContactView`, `SettingsView`, `RpcRequest`/`RpcResponse` of the subjects below; with C07-10 `SettingsView.kvkkTransferConfirmedAt: string | null` / `kvkkTransferConfirmedBy: Actor | null` and the optional request field `kvkkTransferConfirmed?: boolean` of `set-notice-settings` (checked before Task 4's Step 1).
  - Task 5: `SettingsRepository.setKvkkTransferConfirmed(tx, tenantId, confirmed: { at: Date; by: Actor } | null)` and `SettingsRecord.kvkkTransferConfirmedAt: Date | null` / `kvkkTransferConfirmedBy: Actor | null` (C07-10).
  - from plan 01b, `@jeeta/persistence`: `ConsumedEvents.prune(tenantId, before)`, `ProcessedCommands.prune(tenantId, before)`, `AuditLog.prune(tenantId, before)`, `CONSUMED_EVENTS_RETENTION_MS` (604 800 000), `PROCESSED_COMMANDS_RETENTION_MS` (2 592 000 000), `AUDIT_LOG_RETENTION_MS` (94 608 000 000).
  - Task 4: `encodeListCursor` and `decodeListCursor`.
  - Tasks 7–9: `runCommand`, `conversation-ops`, `memoryWorld`.
- Produces:
  - `toAccountView(a)`, `toContactView(c)`, `toSettingsView(s, rules)` (with `kvkkTransferConfirmedAt` as ISO time or null and `kvkkTransferConfirmedBy` as the recording `Actor` or null, C07-10);
  - each of `MarkWaitingUseCase`, `CloseConversationUseCase`, `DismissAttentionUseCase`, `SetAccountAiUseCase`, `SetNoticeSettingsUseCase` and `ClearOptOutUseCase` has `.execute(req, ctx)`, typed by `RpcRequest<subject>` and `RpcResponse<subject>`;
  - `QueriesUseCase.list(q, ctx)`, `.get(q, ctx)`, `.history(q, ctx)`, `.accounts(ctx)`, `.settings(ctx)`, `.unanswered(q, ctx)`;
  - `PruneRetentionUseCase(deps: { consumed; processed; audit; clock })` with `.execute(tenantId): Promise<PruneReport>` and `.lastOkMs(): number | null`;
  - `buildUseCases` gains `markWaiting`, `close`, `dismissAttention`, `setAccountAi`, `setNotice`, `clearOptOut`, `queries`.

The rules (contracts §6.3(c) table "Commands and queries"):
- **`mark-waiting`** (agent only) writes `pendingReason` (S8) only on an unanswered, reason-less trigger.
- **`close`**:
  - it locks the conversation and sets `CLOSED`;
  - `CONVERSATION_CLOSED` goes to every unanswered turn (C07-1 `markUnansweredInConversation`);
  - it clears attention, enqueues `cancel-pending-ai {conversation, CLOSED}` and emits `conversation-closed`;
  - the next inbound opens a new conversation.
- **`dismiss-attention`** clears the slot.
- **`set-account-ai`**:
  - it needs no KVKK declaration (C07-10, SPEC-DELTA-4 item 1): the KVKK gate holds customer turns at ingest, in `ReplyPolicy` and in `send-permit` (Tasks 4, 7–9), so an account may be switched on before the legal work is done and the probe proves the loop meanwhile;
  - enabling a phone (`observe`) account without `confirm: true` is refused with `CONV_CONFIRMATION_REQUIRED` (spec §10.3);
  - disabling enqueues `cancel-pending-ai {account, ACCOUNT_AI_OFF}`.
- **`set-notice-settings`** changes the two texts. With `kvkkTransferConfirmed: true` it records the KVKK statement (now, by the calling actor — the whole `Actor`, so the console can say "operatör"; an existing statement keeps its date and its actor), with `false` it clears both, and without the field it leaves it alone. Recording it opens the KVKK gate for the next customer message; it re-triggers nothing. The audit row `NOTICE_SETTINGS_CHANGED` records `kvkkTransferConfirmed`. `history` returns `maxReplyLength` = the channel limit minus the appendix the next AI reply would carry.
- **`clear-opt-out`** (operator only) lifts `optedOutAt`.
- **Queries**:
  - `list` is newest first, with the opaque keyset cursor of Task 4; the attention list is oldest first;
  - `unanswered` serves the agent and returns `UnansweredTurn[]` (C07-1), `truncated` over the limit.
- **Retention** (spec §11.3): `consumed_events` older than 7 d, `processed_commands` older than 30 d, `audit_log` older than 3 y. A failed run keeps the last good stamp, so `conversation.retention` goes down after 2 days without a success (Task 14).

The C07-10 lines of `@jeeta/contracts` this task uses (the request field and the two `SettingsView` fields) were checked before Task 4's Step 1.

- [ ] **Step 1: Write the failing tests**

`v2/services/conversation/src/application/use-cases/commands-and-queries.use-case.spec.ts`:

```ts
import { ok } from '@jeeta/kernel';
import { EMAIL_ACCOUNT, T, WA_ACCOUNT, agentCtx, memoryWorld, proposal, triggered, type MemoryWorld } from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
});

describe('the smaller commands (contracts §6.3(c))', () => {
  it('close: CLOSED, CONVERSATION_CLOSED on the unanswered turn, cancel job; the next message opens a new conversation', async () => {
    const t = await triggered(w);
    expect(await w.uc.close.execute({ conversationId: t.conversationId }, w.operator())).toMatchObject({ ok: true, value: { conversation: { status: 'CLOSED' } } });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'CONVERSATION_CLOSED' });
    expect(w.db.pendingJobs('conversation.cancel-pending-ai')[0]?.payload).toMatchObject({ scope: 'conversation', cause: 'CLOSED' });
    await triggered(w, 'Yeni soru');
    expect([...w.db.s.conversations.values()].filter((c) => c.status === 'OPEN')).toHaveLength(1);
  });
  it('dismiss-attention clears the slot', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute({ ...proposal(w, t, 'x'), decision: { kind: 'HANDOFF', reason: 'KEYWORD_HANDOFF' } }, agentCtx(w));
    expect(await w.uc.dismissAttention.execute({ conversationId: t.conversationId }, w.operator())).toMatchObject({ ok: true, value: { conversation: { attention: null } } });
  });
  it('set-account-ai: a phone account needs confirm:true; disabling cancels its PENDING AI turns', async () => {
    await w.account(WA_ACCOUNT, 'WHATSAPP', 'phone', { kind: 'PHONE_E164', value: '+447700900999' });
    expect(await w.uc.setAccountAi.execute({ channelAccountId: WA_ACCOUNT, enabled: true, confirm: false }, w.operator()))
      .toMatchObject({ ok: false, error: { code: 'CONV_CONFIRMATION_REQUIRED' } });
    expect(await w.uc.setAccountAi.execute({ channelAccountId: WA_ACCOUNT, enabled: true, confirm: true }, w.operator())).toMatchObject({ ok: true, value: { aiEnabled: true } });
    await w.uc.setAccountAi.execute({ channelAccountId: EMAIL_ACCOUNT, enabled: false, confirm: false }, w.operator());
    expect(w.db.pendingJobs('conversation.cancel-pending-ai')[0]?.payload).toEqual({ scope: 'account', id: EMAIL_ACCOUNT, cause: 'ACCOUNT_AI_OFF' });
  });
  it('set-notice-settings changes the appendix of the next AI reply; history gives maxReplyLength minus the notice', async () => {
    await w.uc.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/kvkk' }, w.operator());
    const t = await triggered(w);
    const h = await w.uc.queries.history({ conversationId: t.conversationId, beforeTurnId: null, limit: 50, turnIds: null }, agentCtx(w));
    expect(h).toMatchObject({ ok: true, value: { maxReplyLength: 20_000 - '\n\nAI yazdı.\nhttps://example.com/kvkk'.length } });
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    expect([...w.db.s.turns.values()].find((x) => x.author === 'AI')!.text).toBe('Yanıt\n\nAI yazdı.\nhttps://example.com/kvkk');
  });
  it('clear-opt-out lifts the opt-out; mark-waiting records AWAITING_LLM only on an unanswered reason-less turn', async () => {
    const t = await triggered(w, 'DUR');
    const contact = [...w.db.s.contacts.values()][0]!;
    expect(await w.uc.clearOptOut.execute({ contactId: contact.id }, w.operator())).toMatchObject({ ok: true, value: { contact: { optedOutAt: null } } });
    const u = await triggered(w, 'Fiyat?', 'other@example.com');
    const mark = (turnId: string) => w.uc.markWaiting.execute({ triggerTurnId: turnId, attemptId: w.ids.next(), reason: 'AWAITING_LLM' },
      w.ctx({ actor: { kind: 'service', id: 'agent' }, command: { tenantId: T, subject: 'v2.conversation.cmd.mark-waiting', idempotencyKey: w.ids.next(), requestHash: 'h' } }));
    expect(await mark(u.turnId)).toEqual(ok({ recorded: true }));
    expect(await mark(t.turnId)).toEqual(ok({ recorded: false }));       // answered by the opt-out acknowledgement
  });
});

describe('the KVKK declaration (spec §7.3 "KVKK kapısı", §10.4 (b); C07-10)', () => {
  beforeEach(async () => {
    w = memoryWorld({ kvkk: false });                              // the settings row as the seed migration leaves it
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
  });
  it('set-account-ai needs no declaration: a BUSINESS account is switched on, and the gate holds its customer turns instead', async () => {
    await w.uc.setAccountAi.execute({ channelAccountId: EMAIL_ACCOUNT, enabled: false, confirm: false }, w.operator());
    expect(await w.uc.setAccountAi.execute({ channelAccountId: EMAIL_ACCOUNT, enabled: true, confirm: false }, w.operator()))
      .toMatchObject({ ok: true, value: { aiEnabled: true, role: 'BUSINESS' } });
    expect(w.db.s.audit.filter((a) => a.action === 'ACCOUNT_AI_ENABLED')).toHaveLength(1);
    const t = await triggered(w);
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'KVKK_NOT_CONFIRMED' });
  });
  it('set-notice-settings records who (the whole actor) and when, keeps the first date, false clears it; each change is audited and the gate follows', async () => {
    const op = w.operator();
    const at = w.clock.wallNowIso();
    const s = await w.uc.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmed: true }, op);
    expect(s).toMatchObject({ ok: true, value: { privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmedAt: at,
      kvkkTransferConfirmedBy: { kind: 'operator', id: op.actor.id, stepUpAt: 0 } } });
    expect(w.db.s.audit.at(-1)).toMatchObject({ action: 'NOTICE_SETTINGS_CHANGED', detail: { kvkkTransferConfirmed: true } });
    await triggered(w);
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);              // the gate is open now
    await w.clock.advance(60_000);
    await w.uc.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmed: true }, w.operator());
    expect(await w.uc.queries.settings(w.operator())).toMatchObject({ ok: true, value: { kvkkTransferConfirmedAt: at } });   // kept, not re-dated
    await w.uc.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma' }, w.operator());
    expect(await w.uc.queries.settings(w.operator())).toMatchObject({ ok: true, value: { kvkkTransferConfirmedAt: at } });   // absent = unchanged
    expect(await w.uc.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmed: false }, w.operator()))
      .toMatchObject({ ok: true, value: { kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null } });
    expect(w.db.s.audit.at(-1)).toMatchObject({ action: 'NOTICE_SETTINGS_CHANGED', detail: { kvkkTransferConfirmed: false } });
    await triggered(w, 'Yeni soru', 'other@example.com');
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);              // closed again: held for a human
  });
});

describe('queries', () => {
  it('list: newest first, the attention list oldest first, keyset cursor', async () => {
    for (let i = 0; i < 3; i++) { await triggered(w, 'Merhaba', `c${i}@example.com`); await w.clock.advance(1000); }
    const p1 = await w.uc.queries.list({ status: null, channelAccountId: null, awaitingReply: null, attention: null, aiPaused: null, includeProbe: false, cursor: null, limit: 2 }, w.operator());
    if (!p1.ok) throw new Error('list');
    expect(p1.value.conversations.map((c) => c.contact.address.value)).toEqual(['c2@example.com', 'c1@example.com']);
    const p2 = await w.uc.queries.list({ status: null, channelAccountId: null, awaitingReply: null, attention: null, aiPaused: null, includeProbe: false, cursor: p1.value.nextCursor, limit: 2 }, w.operator());
    expect(p2).toMatchObject({ ok: true, value: { nextCursor: null, conversations: [{ contact: { address: { value: 'c0@example.com' } } }] } });
  });
  it('unanswered returns AI-triggered reason-less turns for the agent, truncated over the limit', async () => {
    await triggered(w, 'a', 'a@example.com');
    await triggered(w, 'b', 'b@example.com');
    const r = await w.uc.queries.unanswered({ limit: 1 }, agentCtx(w));
    expect(r).toMatchObject({ ok: true, value: { truncated: true, turns: [{ channel: 'EMAIL', aiGeneration: 0, isProbe: false }] } });
  });
  it('the inbound stats count B5 violations after 5 minutes and none while a wait reason holds', async () => {
    const t = await triggered(w);
    await w.clock.advance(300_001);
    expect(await w.uc.stats.inbound(w.deps.rules.tenantId)).toMatchObject({ inboundWithoutReason: 1 });
    await w.uc.markWaiting.execute({ triggerTurnId: t.turnId, attemptId: w.ids.next(), reason: 'AGENT_BACKLOG' }, w.ctx({ command: { tenantId: T, subject: 'v2.conversation.cmd.mark-waiting', idempotencyKey: 'k', requestHash: 'h' } }));
    expect(await w.uc.stats.inbound(w.deps.rules.tenantId)).toMatchObject({ inboundWithoutReason: 0, inboundPendingCount: 1 });
    await w.clock.advance(14_400_000);
    expect(await w.uc.stats.inbound(w.deps.rules.tenantId)).toMatchObject({ inboundWithoutReason: 1 });
  });
});
```


`v2/services/conversation/src/application/use-cases/prune-retention.use-case.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { AUDIT_LOG_RETENTION_MS, CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS } from '@jeeta/persistence';
import { MemoryAuditLog, MemoryDb } from '../../../test/fakes/memory-db.fake';
import { PruneRetentionUseCase } from './prune-retention.use-case';

describe('PruneRetention (ticker conversation.prune, spec §11.3)', () => {
  it('prunes consumed_events > 7 d, processed_commands > 30 d, audit_log > 3 y with those exact cut-offs and stamps lastOk', async () => {
    const clock = new FakeClock('2026-10-02T09:00:00.000Z');
    const cutoffs: Record<string, number> = {};
    const prune = new PruneRetentionUseCase({
      consumed: { claim: () => Promise.resolve('new'), prune: (_t, before) => { cutoffs['consumed'] = before.getTime(); return Promise.resolve(2); } },
      processed: { find: () => Promise.resolve(null), record: () => Promise.resolve(), prune: (_t, before) => { cutoffs['processed'] = before.getTime(); return Promise.resolve(1); } },
      audit: new MemoryAuditLog(new MemoryDb(clock)), clock,
    });
    expect(prune.lastOkMs()).toBeNull();
    const report = await prune.execute('01900000-0000-7000-8000-000000000001');
    const now = clock.wallNow().getTime();
    expect(cutoffs).toEqual({ consumed: now - CONSUMED_EVENTS_RETENTION_MS, processed: now - PROCESSED_COMMANDS_RETENTION_MS });
    expect(report).toEqual({ consumedEvents: 2, processedCommands: 1, auditRows: 0 });
    expect(prune.lastOkMs()).toBe(clock.monotonicMs());
    expect(AUDIT_LOG_RETENTION_MS).toBe(94_608_000_000);
  });
  it('keeps the last good stamp when a run fails', async () => {
    const clock = new FakeClock('2026-10-02T09:00:00.000Z');
    let fail = false;
    const prune = new PruneRetentionUseCase({
      consumed: { claim: () => Promise.resolve('new'), prune: () => (fail ? Promise.reject(new Error('db down')) : Promise.resolve(0)) },
      processed: { find: () => Promise.resolve(null), record: () => Promise.resolve(), prune: () => Promise.resolve(0) },
      audit: new MemoryAuditLog(new MemoryDb(clock)), clock,
    });
    await prune.execute('01900000-0000-7000-8000-000000000001');
    const first = prune.lastOkMs();
    await clock.advance(1_000);
    fail = true;
    await expect(prune.execute('01900000-0000-7000-8000-000000000001')).rejects.toThrow('db down');
    expect(prune.lastOkMs()).toBe(first);
  });
});
```


- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application/use-cases/commands-and-queries src/application/use-cases/prune-retention`
Expected: FAIL. The commands suite fails with `TypeError: Cannot read properties of undefined (reading 'execute')`; the prune suite fails with `Cannot find module './prune-retention.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/application/views.ts`:

```ts
import type { ChannelAccountView, ContactView, SettingsView } from '@jeeta/contracts';
import type { ConversationRules } from './deps';
import type { ChannelAccountRecord, ContactRecord, SettingsRecord } from './ports';

const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());

export function toAccountView(a: ChannelAccountRecord): ChannelAccountView {
  return {
    id: a.id, kind: a.kind, transport: a.transport, role: a.role, address: a.address, displayName: a.displayName,
    probeCounterpart: a.probeCounterpart, status: a.status, automationMode: a.automationMode, capabilities: a.capabilities,
    aiEnabled: a.aiEnabled, aiEnabledAt: iso(a.aiEnabledAt), updatedAt: a.updatedAt.toISOString(),
  };
}

export function toContactView(c: ContactRecord): ContactView {
  return {
    id: c.id, channelAccountId: c.channelAccountId, address: c.address, isProbe: c.isProbe,
    optedOutAt: iso(c.optedOutAt), mergedInto: c.mergedInto, createdAt: c.createdAt.toISOString(),
  };
}

export function toSettingsView(s: SettingsRecord, rules: ConversationRules): SettingsView {
  return {
    aiMode: s.aiMode, aiModeChangedAt: s.aiModeChangedAt.toISOString(), aiModeChangedBy: s.aiModeChangedBy,
    aiModeReason: s.aiModeReason, sendsHalted: s.sendsHalted, sendsHaltedAt: iso(s.sendsHaltedAt),
    sendsHaltedBy: s.sendsHaltedBy, haltReason: s.haltReason, aiNoticeText: s.aiNoticeText,
    privacyNoticeUrl: s.privacyNoticeUrl,
    kvkkTransferConfirmedAt: iso(s.kvkkTransferConfirmedAt), kvkkTransferConfirmedBy: s.kvkkTransferConfirmedBy,
    maxReplyDelayMs: { EMAIL: rules.maxReplyDelayMs.EMAIL, WHATSAPP: rules.maxReplyDelayMs.WHATSAPP, INSTAGRAM: rules.maxReplyDelayMs.INSTAGRAM },
    firstContactCapPerHour: rules.firstContactCapPerHour,
  };
}
```


`v2/services/conversation/src/application/use-cases/mark-waiting.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type MarkWaitingDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'conversations'>;

/** v2.conversation.cmd.mark-waiting (S8): the agent says why the turn is not answered yet (spec §7.4 "Beklemenin de
 *  nedeni vardır"); recorded only while the turn is unanswered and reason-less. */
export class MarkWaitingUseCase {
  constructor(private readonly deps: MarkWaitingDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.mark-waiting'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.cmd.mark-waiting'>, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const turn = await d.turns.get(tx, ctx.tenantId, req.triggerTurnId);
      if (turn === null) throw new AbortUnitOfWork(appError('CONV_TURN_NOT_FOUND', 'mark-waiting for an unknown turn'));
      const at = await d.conversations.dbNow(tx);
      return { recorded: await d.turns.markWaiting(tx, ctx.tenantId, req.triggerTurnId, { reason: req.reason, attemptId: req.attemptId, at }) };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/close-conversation.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import { clearAttention, enqueueCancel } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type CloseConversationDeps = Pick<ConversationDeps, 'uow' | 'conversations' | 'turns' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'>;

/** v2.conversation.cmd.close: CLOSED, attention cleared, CONVERSATION_CLOSED on every unanswered reason-less inbound
 *  turn (D170), cancel-send for its PENDING AI turns (the fence denies them CLOSED meanwhile, D245). */
export class CloseConversationUseCase {
  constructor(private readonly deps: CloseConversationDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.close'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.cmd.close'>, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'close for an unknown conversation'));
      if (conv.status === 'OPEN') {
        const at = await d.conversations.dbNow(tx);
        await d.conversations.close(tx, ctx.tenantId, conv.id, ctx.actor, at);
        await clearAttention(d, tx, ctx, conv);
        await d.turns.markUnansweredInConversation(tx, ctx.tenantId, conv.id, { reason: 'CONVERSATION_CLOSED', code: null, at });
        await emit(d, tx, ctx, 'conversation.conversation-closed', {
          conversationId: conv.id, channelAccountId: conv.channelAccountId, by: ctx.actor, at: at.toISOString(),
        });
        await audit(d, tx, ctx, at, 'CONVERSATION_CLOSED', { kind: 'conversation', id: conv.id });
        await enqueueCancel(d, tx, ctx, { scope: 'conversation', id: conv.id }, 'CLOSED', at);
      }
      const view = await d.conversations.view(tx, ctx.tenantId, conv.id);
      if (view === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'conversation vanished'));
      return { conversation: view };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/dismiss-attention.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import { clearAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type DismissAttentionDeps = Pick<ConversationDeps, 'uow' | 'conversations' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'>;

/** v2.conversation.cmd.dismiss-attention ("gördüm"): the slot is cleared, the turn keeps its reason. */
export class DismissAttentionUseCase {
  constructor(private readonly deps: DismissAttentionDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.dismiss-attention'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.cmd.dismiss-attention'>, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'dismiss-attention for an unknown conversation'));
      if (conv.attention !== null) {
        await audit(d, tx, ctx, await d.conversations.dbNow(tx), 'ATTENTION_DISMISSED', { kind: 'conversation', id: conv.id }, { kind: conv.attention.kind });
        await clearAttention(d, tx, ctx, conv);
      }
      const view = await d.conversations.view(tx, ctx.tenantId, conv.id);
      if (view === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'conversation vanished'));
      return { conversation: view };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/set-account-ai.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, ChannelAccountView, RpcRequest } from '@jeeta/contracts';
import { appError } from '../app-error';
import { enqueueCancel } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import { toAccountView } from '../views';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type SetAccountAiDeps = Pick<ConversationDeps, 'uow' | 'accounts' | 'conversations' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'>;

/** v2.conversation.cmd.set-account-ai (step-up when enabling, D177): an observe-inbound (phone) account needs
 *  confirm:true (D36, spec §7.8); disabling cancels the account's PENDING AI turns (D245). It needs no KVKK declaration:
 *  the gate holds customer turns at ingest, in ReplyPolicy and in send-permit instead (C07-10, spec §7.3 "KVKK kapısı"). */
export class SetAccountAiUseCase {
  constructor(private readonly deps: SetAccountAiDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.set-account-ai'>, ctx: UseCaseContext): Promise<Result<ChannelAccountView, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const account = await d.accounts.lockForUpdate(tx, ctx.tenantId, req.channelAccountId);
      if (account === null) throw new AbortUnitOfWork(appError('CONV_ACCOUNT_NOT_FOUND', 'set-account-ai for an unknown account'));
      if (req.enabled && account.capabilities.inbound === 'observe' && !req.confirm) {
        throw new AbortUnitOfWork(appError('CONV_CONFIRMATION_REQUIRED', 'enabling AI on a phone channel needs confirm:true'));
      }
      const at = await d.conversations.dbNow(tx);
      const updated = await d.accounts.setAiEnabled(tx, ctx.tenantId, account.id, req.enabled, ctx.actor, at);
      if (updated === null) throw new AbortUnitOfWork(appError('CONV_ACCOUNT_NOT_FOUND', 'account vanished'));
      await audit(d, tx, ctx, at, req.enabled ? 'ACCOUNT_AI_ENABLED' : 'ACCOUNT_AI_DISABLED', { kind: 'channel_account', id: account.id },
        req.enabled ? { stepUpAt: ctx.stepUpAt ?? null } : null);
      if (!req.enabled && account.aiEnabled) await enqueueCancel(d, tx, ctx, { scope: 'account', id: account.id }, 'ACCOUNT_AI_OFF', at);
      return toAccountView(updated);
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/set-notice-settings.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, SettingsView } from '@jeeta/contracts';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import { toSettingsView } from '../views';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type SetNoticeSettingsDeps = Pick<ConversationDeps, 'uow' | 'settings' | 'conversations' | 'audit' | 'ids' | 'rules'>;

/** v2.conversation.cmd.set-notice-settings: the two texts of the AI notice appendix (spec §7.3; https only) and the
 *  operator's dated KVKK transfer statement (C07-10, spec §10.4 (b)): `kvkkTransferConfirmed` true records it (now, by
 *  the calling actor — the whole Actor; an existing statement keeps its date and actor), false clears it, absent leaves
 *  it alone. Audited. It opens or closes the KVKK gate for what comes next and re-triggers nothing. */
export class SetNoticeSettingsUseCase {
  constructor(private readonly deps: SetNoticeSettingsDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.set-notice-settings'>, ctx: UseCaseContext): Promise<Result<SettingsView, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const before = await d.settings.read(tx, ctx.tenantId, 'update');
      const at = await d.conversations.dbNow(tx);
      let s = await d.settings.setNotice(tx, ctx.tenantId, req.aiNoticeText, req.privacyNoticeUrl);
      if (req.kvkkTransferConfirmed === true && before.kvkkTransferConfirmedAt === null) {
        s = await d.settings.setKvkkTransferConfirmed(tx, ctx.tenantId, { at, by: ctx.actor });
      } else if (req.kvkkTransferConfirmed === false && before.kvkkTransferConfirmedAt !== null) {
        s = await d.settings.setKvkkTransferConfirmed(tx, ctx.tenantId, null);
      }
      await audit(d, tx, ctx, at, 'NOTICE_SETTINGS_CHANGED', { kind: 'settings', id: ctx.tenantId },
        { privacyNoticeUrlSet: req.privacyNoticeUrl !== null, kvkkTransferConfirmed: req.kvkkTransferConfirmed ?? null });
      return toSettingsView(s, d.rules);
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/clear-opt-out.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import { toContactView } from '../views';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type ClearOptOutDeps = Pick<ConversationDeps, 'uow' | 'contacts' | 'conversations' | 'audit' | 'ids'>;

/** v2.conversation.cmd.clear-opt-out: only the operator lifts an opt-out (spec §7.3 "Vazgeçme"). */
export class ClearOptOutUseCase {
  constructor(private readonly deps: ClearOptOutDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.clear-opt-out'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.cmd.clear-opt-out'>, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const contact = await d.contacts.clearOptOut(tx, ctx.tenantId, req.contactId);
      if (contact === null) throw new AbortUnitOfWork(appError('CONV_CONTACT_NOT_FOUND', 'clear-opt-out for an unknown contact'));
      await audit(d, tx, ctx, await d.conversations.dbNow(tx), 'OPT_OUT_CLEARED', { kind: 'contact', id: contact.id });
      return { contact: toContactView(contact) };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/queries.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import { maxReplyLength, type AppError, type RpcRequest, type RpcResponse, type SettingsView } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { toAccountView, toSettingsView } from '../views';
import type { UseCaseContext } from '../use-case-context';

export type QueriesDeps = Pick<ConversationDeps, 'conversations' | 'turns' | 'accounts' | 'settings' | 'clock' | 'rules'>;

/** The read side (contracts §6.3(c) queries): list, get, history (with maxReplyLength), accounts, settings, unanswered. */
export class QueriesUseCase {
  constructor(private readonly deps: QueriesDeps) {}

  async list(q: RpcRequest<'v2.conversation.q.list'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.q.list'>, AppError>> {
    const r = await this.deps.conversations.list({ tenantId: ctx.tenantId, ...q });
    return ok({ conversations: r.items, nextCursor: r.nextCursor });
  }

  async get(q: RpcRequest<'v2.conversation.q.get'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.q.get'>, AppError>> {
    const conversation = await this.deps.conversations.view(null, ctx.tenantId, q.conversationId);
    const account = conversation ? await this.deps.accounts.get(null, ctx.tenantId, conversation.channelAccountId) : null;
    if (conversation === null || account === null) return err(appError('CONV_CONVERSATION_NOT_FOUND', 'unknown conversation'));
    return ok({ conversation, account: toAccountView(account) });
  }

  /** The agent reads the text here (turn-received carries ids only); maxReplyLength = channel limit − AI notice. */
  async history(q: RpcRequest<'v2.conversation.q.history'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.q.history'>, AppError>> {
    const conversation = await this.deps.conversations.view(null, ctx.tenantId, q.conversationId);
    const account = conversation ? await this.deps.accounts.get(null, ctx.tenantId, conversation.channelAccountId) : null;
    if (conversation === null || account === null) return err(appError('CONV_CONVERSATION_NOT_FOUND', 'unknown conversation'));
    const settings = await this.deps.settings.read(null, ctx.tenantId, 'none');
    const h = await this.deps.turns.history(ctx.tenantId, q.conversationId, { beforeTurnId: q.beforeTurnId, limit: q.limit, turnIds: q.turnIds });
    return ok({ conversation, turns: h.turns, hasMore: h.hasMore, maxReplyLength: maxReplyLength(account.capabilities.maxTextLength, settings) });
  }

  async accounts(ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.q.accounts'>, AppError>> {
    return ok({ accounts: (await this.deps.accounts.list(ctx.tenantId)).map(toAccountView) });
  }

  async settings(ctx: UseCaseContext): Promise<Result<SettingsView, AppError>> {
    return ok(toSettingsView(await this.deps.settings.read(null, ctx.tenantId, 'none'), this.deps.rules));
  }

  /** S10 for the agent's reconciler: AI-triggered, unanswered, reason-less turns of OPEN conversations (7 days). */
  async unanswered(q: RpcRequest<'v2.conversation.q.unanswered'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.conversation.q.unanswered'>, AppError>> {
    const rows = await this.deps.turns.unanswered(ctx.tenantId, this.deps.clock.wallNow(), q.limit + 1);
    return ok({ turns: rows.slice(0, q.limit), truncated: rows.length > q.limit });
  }
}
```


`v2/services/conversation/src/application/use-cases/prune-retention.use-case.ts`:

```ts
import {
  AUDIT_LOG_RETENTION_MS, CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS, type AuditLog, type ConsumedEvents,
  type ProcessedCommands,
} from '@jeeta/persistence';
import type { Clock } from '@jeeta/kernel';

export interface PruneRetentionDeps { consumed: ConsumedEvents; processed: ProcessedCommands; audit: AuditLog; clock: Clock }
export interface PruneReport { consumedEvents: number; processedCommands: number; auditRows: number }

/** Ticker conversation.prune (daily; spec §11.3): consumed_events > 7 d, processed_commands > 30 d, audit_log > 3 y.
 *  Turns, contacts and erasure rows are kept (the outbox and finished jobs are pruned by OutboxRelay and JobRunner). */
export class PruneRetentionUseCase {
  private lastOk: number | null = null;
  constructor(private readonly deps: PruneRetentionDeps) {}

  async execute(tenantId: string): Promise<PruneReport> {
    const now = this.deps.clock.wallNow().getTime();
    const report = {
      consumedEvents: await this.deps.consumed.prune(tenantId, new Date(now - CONSUMED_EVENTS_RETENTION_MS)),
      processedCommands: await this.deps.processed.prune(tenantId, new Date(now - PROCESSED_COMMANDS_RETENTION_MS)),
      auditRows: await this.deps.audit.prune(tenantId, new Date(now - AUDIT_LOG_RETENTION_MS)),
    };
    this.lastOk = this.deps.clock.monotonicMs();
    return report;
  }

  /** Monotonic stamp of the last successful run (conversation.retention); null before the first. */
  lastOkMs(): number | null { return this.lastOk; }
}
```


Replace `index.ts` with:

`v2/services/conversation/src/application/use-cases/index.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';
import { AiModeUseCase } from './ai-mode.use-case';
import { CancelPendingAiUseCase } from './cancel-pending-ai.use-case';
import { ClearOptOutUseCase } from './clear-opt-out.use-case';
import { CloseConversationUseCase } from './close-conversation.use-case';
import { CollectStatsUseCase } from './collect-stats.use-case';
import { DismissAttentionUseCase } from './dismiss-attention.use-case';
import { DispatchSendUseCase } from './dispatch-send.use-case';
import { GlobalStopUseCase } from './global-stop.use-case';
import { IngestInboundTurnUseCase } from './ingest-inbound-turn.use-case';
import { MarkWaitingUseCase } from './mark-waiting.use-case';
import { OperatorSendUseCase } from './operator-send.use-case';
import { PauseAiUseCase } from './pause-ai.use-case';
import { ProjectChannelAccountUseCase } from './project-channel-account.use-case';
import { ProposeReplyUseCase } from './propose-reply.use-case';
import { QueriesUseCase } from './queries.use-case';
import { ReconcileSendsUseCase } from './reconcile-sends.use-case';
import { RecordDeliveryFailureUseCase } from './record-delivery-failure.use-case';
import { ResumeAiUseCase } from './resume-ai.use-case';
import { RetriggerUseCase } from './retrigger.use-case';
import { RetrySendUseCase } from './retry-send.use-case';
import { SendPermitUseCase } from './send-permit.use-case';
import { SetAccountAiUseCase } from './set-account-ai.use-case';
import { SetNoticeSettingsUseCase } from './set-notice-settings.use-case';
import { SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

/** Every use case of the service, built from one ConversationDeps (composition and tests share this). */
export function buildUseCases(deps: ConversationDeps, lag: ConsumerLag) {
  const project = new ProjectChannelAccountUseCase(deps);
  const settle = new SettleOutboundTurnUseCase(deps);
  const cancel = new CancelPendingAiUseCase(deps, settle);
  const retrigger = new RetriggerUseCase(deps);
  return {
    // Task 7: ingest, account projection, samplers
    project,
    ingest: new IngestInboundTurnUseCase(deps, project),
    stats: new CollectStatsUseCase(deps, lag),
    // Task 8: the send lane
    settle,
    proposeReply: new ProposeReplyUseCase(deps),
    operatorSend: new OperatorSendUseCase(deps),
    dispatch: new DispatchSendUseCase(deps, settle),
    retry: new RetrySendUseCase(deps, settle),
    deliveryFailure: new RecordDeliveryFailureUseCase(deps),
    reconcile: new ReconcileSendsUseCase(deps, settle),
    // Task 9: fence, takeover, re-trigger, AI mode, global stop
    cancel, retrigger,
    sendPermit: new SendPermitUseCase(deps),
    pauseAi: new PauseAiUseCase(deps, cancel),
    resumeAi: new ResumeAiUseCase(deps, retrigger),
    aiMode: new AiModeUseCase(deps),
    globalStop: new GlobalStopUseCase(deps),
    // Task 10: the smaller commands and the queries
    markWaiting: new MarkWaitingUseCase(deps),
    close: new CloseConversationUseCase(deps),
    dismissAttention: new DismissAttentionUseCase(deps),
    setAccountAi: new SetAccountAiUseCase(deps),
    setNotice: new SetNoticeSettingsUseCase(deps),
    clearOptOut: new ClearOptOutUseCase(deps),
    queries: new QueriesUseCase(deps),
  };
}
export type ConversationUseCases = ReturnType<typeof buildUseCases>;
```


- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application`
Expected: PASS, 6 suites (commands-and-queries 10, prune 2, takeover-and-fence 27, send-turn 24, ingest 15, stats 4 tests).

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/application
git commit -m "feat(v2-conversation): smaller commands, queries and the retention job"
```

### Task 11: Contact merge and erasure (erasure log, file, confirmations, re-apply after restore)

**Files:**
- Create: `v2/services/conversation/src/application/use-cases/merge-contact.use-case.ts`, `v2/services/conversation/src/application/use-cases/erasure.use-case.ts`
- Modify: `v2/services/conversation/src/application/use-cases/index.ts` (replace with the final version below)
- Test: `v2/services/conversation/src/application/use-cases/contacts-and-erasure.use-case.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/contracts` (§6.3(c) `erasure.ts`): `ErasureFileRecord`, `ErasureFileRecordSchema`, `erasureHmacInput(address)`, `RpcRequest`/`RpcResponse` of `merge-contact` and `erase-contact`, and the event `conversation.contact-erased`.
  - the `AddressHasher` port (`erasureHmacs(address): RingHashes`), the `ErasureFile` port (`append`, `readAll`), the `ErasureLogRepository` port.
  - Task 9: `CancelPendingAiUseCase`'s gateway call pattern (`ChannelGateway.cancel`).
- Produces:
  - `MergeContactUseCase.execute(req, ctx)`;
  - `ErasureUseCase.erase(req, ctx)`, `.confirm(erasureId, service: 'mail' | 'phone' | 'agent', ctx): Promise<Result<boolean | 'duplicate', AppError>>`, `.reapply(ctx): Promise<number>`, `.syncFile(ctx): Promise<number>`;
  - the final `buildUseCases` with `mergeContact` and `erasure`.

The rules:
- **`merge-contact`** (spec §7.3 "Kişi birleştirme"; phone only):
  - when no contact has the strong address, the weak contact is upgraded in place;
  - otherwise the weak conversation's turns move into the strong contact's OPEN conversation (ids and timestamps kept), the empty conversation closes, the weak contact gets `mergedInto`, and an opt-out carries over;
  - lock order: the weak contact's OPEN conversation, then the strong contact's, then the contacts (S2: conversations before contacts). This replaces S2's "ascending id" for this one writer, and it cannot deadlock: a weak contact's conversation is never another merge's strong one, and every other writer locks one conversation (or, erasure, the conversations of one strong contact);
  - a contact that is already strong with another address is refused.
- **`erase-contact`** (spec §10.4):
  0. The target is resolved first. A contact with `mergedInto` is the same person as its survivor, and its conversations and turns now hang under the survivor (merge re-points them). So the chain is followed to the survivor, and the survivor is erased together with every contact merged into it (the set the phone uses: `contactId` + `mergedContactIds`). Erasing the weak contact of a merge therefore deletes the survivor, the weak contact and all their turns, and one `erasure_log` row lists both ids.
  1. Best-effort `cancel-send` for every `PENDING` outbound turn of the survivor and of the contacts merged into it, operator turns included (C07-1).
  2. One transaction deletes the contacts, their conversations and their turns; it inserts an `erasure_log` row (`contactId` = the survivor, `mergedContactIds` = every contact merged into it); it emits `contact-erased` with ids only (every contact id and every conversation id).
  3. The row holds ids, counts and the address HMAC under `ring.current`. It holds no content and no address.
  4. After the commit the JSON-lines record is appended (fsync). A failed append leaves `fileWrittenAt` null, and the `erasure-file-sync` ticker writes it again.
- **Confirmations.** `erasure-completed` from mail, phone and agent each set their column. The heartbeat reports the oldest open confirmation (Task 14).
- **`reapply`** runs at start, before any consumer:
  - every file record the database does not have is inserted (`reapplied: true`), marked written and confirmed by the file;
  - contacts whose address HMAC is in `ring.all` are erased again, and `contact-erased` is re-published;
  - a contact created after the erasure is a new contact and stays (spec §10.4 "Kişi sonradan yeniden yazarsa bu yeni bir kişidir").

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/application/use-cases/contacts-and-erasure.use-case.spec.ts`:

```ts
import { ok } from '@jeeta/kernel';
import { EMAIL_ACCOUNT, T, WA_ACCOUNT, agentCtx, memoryWorld, proposal, triggered, type MemoryWorld } from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
  await w.account(WA_ACCOUNT, 'WHATSAPP', 'phone', { kind: 'PHONE_E164', value: '+447700900999' });
});
const phoneCtx = () => w.ctx({ actor: { kind: 'service', id: 'phone' }, command: { tenantId: T, subject: 'v2.conversation.cmd.merge-contact', idempotencyKey: `merge:${w.ids.next()}`, requestHash: 'h' } });
const weakIn = (text: string, key: string) => w.waIn(text, '+447700900001', { counterparty: { kind: 'THREAD_KEY', value: key }, automation: { state: 'suppressed', code: 'WEAK_IDENTITY' } });

describe('merge-contact (spec §7.3 "Kişi birleştirme")', () => {
  it('upgrades a weak contact in place when nobody has the strong address', async () => {
    await w.uc.ingest.execute(weakIn('Merhaba', 'k-1'), w.eventCtx('conversation--phone'));
    const weak = [...w.db.s.contacts.values()][0]!;
    const r = await w.uc.mergeContact.execute({ weakContactId: weak.id, strongAddress: { kind: 'PHONE_E164', value: '+447700900001' } }, phoneCtx());
    expect(r).toEqual(ok({ contactId: weak.id, outcome: 'UPGRADED_IN_PLACE', movedTurns: 0 }));
    expect(w.db.s.contacts.get(weak.id)).toMatchObject({ addressKind: 'PHONE_E164', strength: 'strong' });
  });
  it('moves the weak conversation turns into the strong one, keeps ids, closes the empty one and carries the opt-out', async () => {
    await w.uc.ingest.execute(w.waIn('Ben güçlüyüm'), w.eventCtx('conversation--phone'));
    await w.uc.ingest.execute(weakIn('DUR', 'k-2'), w.eventCtx('conversation--phone'));
    const [strong, weak] = [...w.db.s.contacts.values()];
    const weakTurns = [...w.db.s.turns.values()].filter((t) => w.db.s.conversations.get(t.conversationId)!.contactId === weak!.id).map((t) => t.id);
    const r = await w.uc.mergeContact.execute({ weakContactId: weak!.id, strongAddress: { kind: 'PHONE_E164', value: '+447700900001' } }, phoneCtx());
    expect(r).toEqual(ok({ contactId: strong!.id, outcome: 'MERGED', movedTurns: weakTurns.length }));
    const strongConv = [...w.db.s.conversations.values()].find((c) => c.contactId === strong!.id && c.status === 'OPEN')!;
    for (const id of weakTurns) expect(w.db.s.turns.get(id)!.conversationId).toBe(strongConv.id);
    expect(w.db.s.contacts.get(weak!.id)).toMatchObject({ mergedInto: strong!.id });
    expect(w.db.s.contacts.get(strong!.id)!.optedOutAt).not.toBeNull();
    expect([...w.db.s.conversations.values()].filter((c) => c.status === 'OPEN')).toHaveLength(1);
  });
  it('refuses a contact that is already strong with another address', async () => {
    await w.uc.ingest.execute(w.waIn('x'), w.eventCtx('conversation--phone'));
    const c = [...w.db.s.contacts.values()][0]!;
    expect(await w.uc.mergeContact.execute({ weakContactId: c.id, strongAddress: { kind: 'PHONE_E164', value: '+447700900002' } }, phoneCtx()))
      .toMatchObject({ ok: false, error: { code: 'CONV_CONTACT_NOT_WEAK' } });
  });
});

describe('erase-contact (spec §10.4)', () => {
  it('deletes contact, conversations and turns; logs ids and the address HMAC only; writes the file; emits contact-erased', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const contact = [...w.db.s.contacts.values()][0]!;
    const r = await w.uc.erasure.erase({ contactId: contact.id }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { conversationsDeleted: 1, turnsDeleted: 2 } });
    expect(w.gateways.email.cancels).toHaveLength(1);                         // its PENDING turn got cancel-send first
    expect(w.db.s.contacts.size).toBe(0);
    expect(w.db.s.turns.size).toBe(0);
    const line = w.erasureFile.lines[0]!;
    expect(JSON.stringify(line)).not.toContain('customer@example.com');
    expect(line.addressHmac).toMatch(/^[0-9a-f]{64}$/);
    const ev = w.db.ofType('conversation.contact-erased')[0]!.data;
    expect(ev).toMatchObject({ contactId: contact.id, conversationIds: [t.conversationId], reapplied: false });
    expect(ev.inboundLedgerRefs).toHaveLength(1);
    expect(w.db.s.erasures.get(ev.erasureId)!.fileWrittenAt).not.toBeNull();
  });
  it('erasing a contact that was merged erases its survivor and every contact merged into it, with one erasure_log row', async () => {
    await w.uc.ingest.execute(w.waIn('Ben güçlüyüm'), w.eventCtx('conversation--phone'));
    await w.uc.ingest.execute(weakIn('Merhaba', 'k-3'), w.eventCtx('conversation--phone'));
    const [strong, weak] = [...w.db.s.contacts.values()];
    expect(await w.uc.mergeContact.execute({ weakContactId: weak!.id, strongAddress: { kind: 'PHONE_E164', value: '+447700900001' } }, phoneCtx()))
      .toMatchObject({ ok: true, value: { outcome: 'MERGED' } });
    const conversationIds = [...w.db.s.conversations.values()].map((c) => c.id).sort();
    const r = await w.uc.erasure.erase({ contactId: weak!.id }, w.operator());
    expect(r).toMatchObject({ ok: true, value: { conversationsDeleted: conversationIds.length, turnsDeleted: 2 } });
    expect(w.db.s.contacts.size).toBe(0);
    expect(w.db.s.conversations.size).toBe(0);
    expect(w.db.s.turns.size).toBe(0);                                        // the weak contact's turns moved to the survivor
    expect([...w.db.s.erasures.values()]).toEqual([expect.objectContaining({ contactId: strong!.id, mergedContactIds: [weak!.id] })]);
    const ev = w.db.ofType('conversation.contact-erased')[0]!.data;
    expect(ev).toMatchObject({ contactId: strong!.id, mergedContactIds: [weak!.id] });
    expect([...ev.conversationIds].sort()).toEqual(conversationIds);
  });
  it('erasing the survivor also erases the contacts merged into it', async () => {
    await w.uc.ingest.execute(w.waIn('Ben güçlüyüm'), w.eventCtx('conversation--phone'));
    await w.uc.ingest.execute(weakIn('Merhaba', 'k-4'), w.eventCtx('conversation--phone'));
    const [strong, weak] = [...w.db.s.contacts.values()];
    await w.uc.mergeContact.execute({ weakContactId: weak!.id, strongAddress: { kind: 'PHONE_E164', value: '+447700900001' } }, phoneCtx());
    expect(await w.uc.erasure.erase({ contactId: strong!.id }, w.operator())).toMatchObject({ ok: true, value: { turnsDeleted: 2 } });
    expect(w.db.s.contacts.size).toBe(0);
    expect(w.db.s.turns.size).toBe(0);
    expect([...w.db.s.erasures.values()]).toEqual([expect.objectContaining({ contactId: strong!.id, mergedContactIds: [weak!.id] })]);
  });
  it('tracks the three confirmations', async () => {
    await triggered(w);
    const contact = [...w.db.s.contacts.values()][0]!;
    const r = await w.uc.erasure.erase({ contactId: contact.id }, w.operator());
    if (!r.ok) throw new Error('erase failed');
    for (const s of ['mail', 'phone', 'agent'] as const) await w.uc.erasure.confirm(r.value.erasureId, s, w.eventCtx());
    expect(await w.deps.erasures.unconfirmedStats(w.deps.rules.tenantId)).toEqual({ count: 0, oldestAgeMs: null });
  });
  it('a failed file write is retried by the file-sync ticker', async () => {
    await triggered(w);
    w.erasureFile.failNext = true;
    const contact = [...w.db.s.contacts.values()][0]!;
    expect((await w.uc.erasure.erase({ contactId: contact.id }, w.operator())).ok).toBe(true);
    expect(w.erasureFile.lines).toHaveLength(0);
    expect(await w.uc.erasure.syncFile(w.ctx())).toBe(1);
    expect(w.erasureFile.lines).toHaveLength(1);
  });
  it('after a restore, re-applies a file record the database lost: the old contact is erased again, a new one is not', async () => {
    await triggered(w);
    const contact = [...w.db.s.contacts.values()][0]!;
    const before = w.db.snapshot();                                        // the "backup" taken before the erasure
    await w.clock.advance(1000);
    const r = await w.uc.erasure.erase({ contactId: contact.id }, w.operator());
    if (!r.ok) throw new Error('erase failed');
    w.db.restore(before);                                                  // restore: contact back, erasure_log row gone
    expect(w.db.s.contacts.size).toBe(1);
    expect(await w.uc.erasure.reapply(w.ctx())).toBe(1);
    expect(w.db.s.contacts.size).toBe(0);
    expect(w.db.ofType('conversation.contact-erased').at(-1)!.data).toMatchObject({ erasureId: r.value.erasureId, reapplied: true });
    expect(await w.uc.erasure.reapply(w.ctx())).toBe(0);                    // idempotent
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application/use-cases/contacts-and-erasure`
Expected: FAIL with `TypeError: Cannot read properties of undefined (reading 'execute')` (no `mergeContact` yet).

- [ ] **Step 3: Implement**

`v2/services/conversation/src/application/use-cases/merge-contact.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';

export type MergeContactDeps = Pick<ConversationDeps, 'uow' | 'contacts' | 'conversations' | 'turns' | 'audit' | 'ids'>;
type Res = RpcResponse<'v2.conversation.cmd.merge-contact'>;

/** v2.conversation.cmd.merge-contact (phone only): a weak THREAD_KEY identity became strong (spec §7.3 "Kişi
 *  birleştirme", §7.5). Lock order: the weak contact's OPEN conversation, then the strong contact's, then the contacts
 *  (S2: conversations before contacts; deadlock-free because a weak contact's conversation is never a strong one's). */
export class MergeContactUseCase {
  constructor(private readonly deps: MergeContactDeps) {}

  async execute(req: RpcRequest<'v2.conversation.cmd.merge-contact'>, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx): Promise<Res> => {
      const weak = await d.contacts.get(tx, ctx.tenantId, req.weakContactId);
      if (weak === null) throw new AbortUnitOfWork(appError('CONV_CONTACT_NOT_FOUND', 'merge-contact for an unknown contact'));
      if (weak.mergedInto !== null) return { contactId: weak.mergedInto, outcome: 'ALREADY_DONE', movedTurns: 0 };
      if (weak.address.kind !== 'THREAD_KEY') {
        if (weak.address.kind === req.strongAddress.kind && weak.address.value === req.strongAddress.value) {
          return { contactId: weak.id, outcome: 'ALREADY_DONE', movedTurns: 0 };
        }
        throw new AbortUnitOfWork(appError('CONV_CONTACT_NOT_WEAK', 'the contact already has a strong address'));
      }
      const strong = await d.contacts.findByAddress(tx, ctx.tenantId, weak.channelAccountId, req.strongAddress);
      const weakConv = await d.conversations.openOfContact(tx, ctx.tenantId, weak.channelAccountId, weak.id);
      const strongConv = strong ? await d.conversations.openOfContact(tx, ctx.tenantId, weak.channelAccountId, strong.id) : null;
      await d.contacts.lockForUpdate(tx, ctx.tenantId, weak.id);
      const at = await d.conversations.dbNow(tx);
      if (strong === null) {
        await d.contacts.upgradeInPlace(tx, ctx.tenantId, weak.id, req.strongAddress);
        await audit(d, tx, ctx, at, 'CONTACT_MERGED', { kind: 'contact', id: weak.id }, { outcome: 'UPGRADED_IN_PLACE' });
        return { contactId: weak.id, outcome: 'UPGRADED_IN_PLACE', movedTurns: 0 };
      }
      await d.contacts.lockForUpdate(tx, ctx.tenantId, strong.id);
      let moved = 0;
      if (weakConv !== null && strongConv !== null) {
        moved = await d.turns.moveToConversation(tx, ctx.tenantId, weakConv.id, strongConv.id);
        await d.conversations.recomputeAnswer(tx, ctx.tenantId, strongConv.id);
        await d.conversations.recomputeInbound(tx, ctx.tenantId, strongConv.id);
        await d.conversations.recomputeAnswer(tx, ctx.tenantId, weakConv.id);
        await d.conversations.recomputeInbound(tx, ctx.tenantId, weakConv.id);
        await d.conversations.close(tx, ctx.tenantId, weakConv.id, ctx.actor, at);
      }
      await d.conversations.repointContact(tx, ctx.tenantId, weak.id, strong.id);   // the weak OPEN one too, when strong had none
      await d.contacts.markMerged(tx, ctx.tenantId, weak.id, strong.id, weak.optedOutAt);
      await audit(d, tx, ctx, at, 'CONTACT_MERGED', { kind: 'contact', id: strong.id }, { weakContactId: weak.id, movedTurns: moved });
      return { contactId: strong.id, outcome: 'MERGED', movedTurns: moved };
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/erasure.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import { AbortUnitOfWork, type TxHandle } from '@jeeta/persistence';
import type { Actor, AppError, ErasureFileRecord, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { ContactRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { runCommand, runEvent } from '../uow';

export type ErasureDeps = Pick<ConversationDeps,
  'uow' | 'contacts' | 'conversations' | 'turns' | 'accounts' | 'erasures' | 'erasureFile' | 'hasher' | 'gateways' | 'events'
  | 'audit' | 'ids' | 'clock'>;
type Res = RpcResponse<'v2.conversation.cmd.erase-contact'>;
const REAPPLY_ACTOR: Actor = { kind: 'system', id: 'conversation:erasure-reapply' };

/** Spec §10.4 "Silme talebi": erase the contact (and the contacts merged into it) with their conversations and turns,
 *  keep a content-free erasure_log row and an append-only file line, and track mail/phone/agent confirmations. */
export class ErasureUseCase {
  constructor(private readonly deps: ErasureDeps) {}

  /** v2.conversation.cmd.erase-contact. The target is the survivor of req.contactId (survivorOf); cancel-send of its
   *  PENDING turns first (best-effort), then one transaction, then the file line with fsync. A repeat returns the
   *  stored reply. */
  async erase(req: RpcRequest<'v2.conversation.cmd.erase-contact'>, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    const d = this.deps;
    const target = await this.survivorOf(null, ctx.tenantId, req.contactId);
    for (const t of await d.turns.pendingOutboundOfContact(null, ctx.tenantId, target?.id ?? req.contactId)) {
      const account = await d.accounts.get(null, ctx.tenantId, t.channelAccountId);
      const gateway = account ? d.gateways.get(account.kind, account.transport) : null;
      await gateway?.cancel(t.id, { correlationId: ctx.correlationId, causationId: ctx.causationId });
    }
    let record: ErasureFileRecord | null = null;
    const r = await runCommand(d.uow, ctx, async (tx) => {
      const contact = await this.survivorOf(tx, ctx.tenantId, req.contactId);
      if (contact === null) throw new AbortUnitOfWork(appError('CONV_CONTACT_NOT_FOUND', 'erase-contact for an unknown contact'));
      const account = await d.accounts.get(tx, ctx.tenantId, contact.channelAccountId);
      if (account === null) throw new AbortUnitOfWork(appError('CONV_ACCOUNT_NOT_FOUND', 'contact without its account'));
      const requestedAt = await d.conversations.dbNow(tx);
      const removed = await d.contacts.deleteWithMerged(tx, ctx.tenantId, contact.id);
      record = {
        v: 1, erasureId: d.ids.next(), tenantId: ctx.tenantId, channelAccountId: account.id, contactId: contact.id,
        mergedContactIds: removed.mergedContactIds, conversationIds: removed.conversationIds, channel: account.kind,
        addressKind: contact.address.kind, addressHmac: d.hasher.erasureHmacs(ctx.tenantId, account.id, contact.address).current,
        requestedAt: requestedAt.toISOString(),
      };
      await this.writeLog(tx, ctx, record, removed, ctx.actor, false);
      return { erasureId: record.erasureId, conversationsDeleted: removed.conversationIds.length, turnsDeleted: removed.turns };
    });
    const written = record as ErasureFileRecord | null;
    if (r.ok && written !== null) await this.appendFile(ctx, written);
    return r.ok ? ok(r.value) : r;
  }

  /** The erasure target (spec §10.4 with §7.3 "Kişi birleştirme"): a merged contact's conversations and turns hang
   *  under its survivor, so the chain of mergedInto is followed (at most 5 hops, like findOrCreate) and the survivor
   *  is erased with every contact merged into it (deleteWithMerged). null = no such contact. */
  private async survivorOf(tx: TxHandle | null, tenantId: string, contactId: string): Promise<ContactRecord | null> {
    let contact = await this.deps.contacts.get(tx, tenantId, contactId);
    for (let hops = 0; contact !== null && contact.mergedInto !== null && hops < 5; hops++) {
      const next = await this.deps.contacts.get(tx, tenantId, contact.mergedInto);
      if (next === null) break;
      contact = next;
    }
    return contact;
  }

  /** mail / phone / agent erasure-completed (consumers conversation--mail, --phone, --agent). */
  async confirm(erasureId: string, service: 'mail' | 'phone' | 'agent', ctx: UseCaseContext): Promise<Result<boolean | 'duplicate', AppError>> {
    const d = this.deps;
    return runEvent(d.uow, ctx, async (tx) => d.erasures.markConfirmed(tx, ctx.tenantId, erasureId, service, await d.conversations.dbNow(tx)));
  }

  /** At start, before consuming events (after a restore the file knows erasures the database lost, D172). */
  async reapply(ctx: UseCaseContext): Promise<number> {
    const d = this.deps;
    let replayed = 0;
    for (const f of await d.erasureFile.readAll()) {
      if (f.tenantId !== ctx.tenantId || (await d.erasures.has(ctx.tenantId, f.erasureId))) continue;
      const rctx: UseCaseContext = { ...ctx, actor: REAPPLY_ACTOR, correlationId: d.ids.next() };
      await d.uow.run(async (tx) => {
        const requestedAt = new Date(f.requestedAt);
        const merged = new Set(f.mergedContactIds);
        const conversations = new Set(f.conversationIds);
        const refs: Array<{ kind: 'inbound_item' | 'observed_message'; id: string }> = [];
        let turns = 0;
        for (const c of await d.contacts.listForErasure(tx, ctx.tenantId, f.channelAccountId)) {
          if (c.createdAt >= requestedAt || !d.hasher.erasureHmacs(ctx.tenantId, f.channelAccountId, c.address).all.includes(f.addressHmac)) continue;
          const removed = await d.contacts.deleteWithMerged(tx, ctx.tenantId, c.id);
          merged.add(c.id);
          removed.mergedContactIds.forEach((id) => merged.add(id));
          removed.conversationIds.forEach((id) => conversations.add(id));
          refs.push(...removed.inboundLedgerRefs);
          turns += removed.turns;
        }
        merged.delete(f.contactId);
        await this.writeLog(tx, rctx, { ...f, mergedContactIds: [...merged], conversationIds: [...conversations] },
          { conversationIds: [...conversations], inboundLedgerRefs: refs, turns }, REAPPLY_ACTOR, true);
      });
      await d.erasures.markFileWritten(ctx.tenantId, f.erasureId, d.clock.wallNow());   // it came from the file
      replayed++;
    }
    return replayed;
  }

  /** Ticker conversation.erasure-file-sync (60 s): lines whose file write failed after commit. */
  async syncFile(ctx: UseCaseContext): Promise<number> {
    let written = 0;
    for (const r of await this.deps.erasures.unwritten(ctx.tenantId, 100)) if (await this.appendFile(ctx, r)) written++;
    return written;
  }

  private async writeLog(tx: TxHandle, ctx: UseCaseContext, r: ErasureFileRecord,
    removed: { conversationIds: string[]; inboundLedgerRefs: Array<{ kind: 'inbound_item' | 'observed_message'; id: string }>; turns: number },
    by: Actor, reapplied: boolean): Promise<void> {
    const d = this.deps;
    await d.erasures.insert(tx, { ...r, requestedBy: by, conversationsDeleted: removed.conversationIds.length, turnsDeleted: removed.turns, reapplied });
    await emit(d, tx, ctx, 'conversation.contact-erased', {
      erasureId: r.erasureId, contactId: r.contactId, channelAccountId: r.channelAccountId, channel: r.channel,
      mergedContactIds: r.mergedContactIds, conversationIds: r.conversationIds, inboundLedgerRefs: removed.inboundLedgerRefs,
      requestedAt: r.requestedAt, reapplied,
    });
    await audit(d, tx, ctx, new Date(r.requestedAt), reapplied ? 'ERASURE_REAPPLIED' : 'CONTACT_ERASED', { kind: 'erasure', id: r.erasureId },
      { conversationsDeleted: removed.conversationIds.length, turnsDeleted: removed.turns });
  }

  /** A failed write leaves fileWrittenAt null; conversation.erasure-file-sync writes the line again. */
  private async appendFile(ctx: UseCaseContext, r: ErasureFileRecord): Promise<boolean> {
    try {
      await this.deps.erasureFile.append(r);
    } catch {
      return false;
    }
    await this.deps.erasures.markFileWritten(ctx.tenantId, r.erasureId, this.deps.clock.wallNow());
    return true;
  }
}
```


Replace `index.ts` with its final version:

`v2/services/conversation/src/application/use-cases/index.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';
import { AiModeUseCase } from './ai-mode.use-case';
import { CancelPendingAiUseCase } from './cancel-pending-ai.use-case';
import { ClearOptOutUseCase } from './clear-opt-out.use-case';
import { CloseConversationUseCase } from './close-conversation.use-case';
import { CollectStatsUseCase } from './collect-stats.use-case';
import { DismissAttentionUseCase } from './dismiss-attention.use-case';
import { DispatchSendUseCase } from './dispatch-send.use-case';
import { ErasureUseCase } from './erasure.use-case';
import { GlobalStopUseCase } from './global-stop.use-case';
import { IngestInboundTurnUseCase } from './ingest-inbound-turn.use-case';
import { MarkWaitingUseCase } from './mark-waiting.use-case';
import { MergeContactUseCase } from './merge-contact.use-case';
import { OperatorSendUseCase } from './operator-send.use-case';
import { PauseAiUseCase } from './pause-ai.use-case';
import { ProjectChannelAccountUseCase } from './project-channel-account.use-case';
import { ProposeReplyUseCase } from './propose-reply.use-case';
import { QueriesUseCase } from './queries.use-case';
import { ReconcileSendsUseCase } from './reconcile-sends.use-case';
import { RecordDeliveryFailureUseCase } from './record-delivery-failure.use-case';
import { ResumeAiUseCase } from './resume-ai.use-case';
import { RetriggerUseCase } from './retrigger.use-case';
import { RetrySendUseCase } from './retry-send.use-case';
import { SendPermitUseCase } from './send-permit.use-case';
import { SetAccountAiUseCase } from './set-account-ai.use-case';
import { SetNoticeSettingsUseCase } from './set-notice-settings.use-case';
import { SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

/** Every use case of the service, built from one ConversationDeps (composition and tests share this). */
export function buildUseCases(deps: ConversationDeps, lag: ConsumerLag) {
  const project = new ProjectChannelAccountUseCase(deps);
  const settle = new SettleOutboundTurnUseCase(deps);
  const cancel = new CancelPendingAiUseCase(deps, settle);
  const retrigger = new RetriggerUseCase(deps);
  return {
    // Task 7: ingest, account projection, samplers
    project,
    ingest: new IngestInboundTurnUseCase(deps, project),
    stats: new CollectStatsUseCase(deps, lag),
    // Task 8: the send lane
    settle,
    proposeReply: new ProposeReplyUseCase(deps),
    operatorSend: new OperatorSendUseCase(deps),
    dispatch: new DispatchSendUseCase(deps, settle),
    retry: new RetrySendUseCase(deps, settle),
    deliveryFailure: new RecordDeliveryFailureUseCase(deps),
    reconcile: new ReconcileSendsUseCase(deps, settle),
    // Task 9: fence, takeover, re-trigger, AI mode, global stop
    cancel, retrigger,
    sendPermit: new SendPermitUseCase(deps),
    pauseAi: new PauseAiUseCase(deps, cancel),
    resumeAi: new ResumeAiUseCase(deps, retrigger),
    aiMode: new AiModeUseCase(deps),
    globalStop: new GlobalStopUseCase(deps),
    // Task 10: the smaller commands and the queries
    markWaiting: new MarkWaitingUseCase(deps),
    close: new CloseConversationUseCase(deps),
    dismissAttention: new DismissAttentionUseCase(deps),
    setAccountAi: new SetAccountAiUseCase(deps),
    setNotice: new SetNoticeSettingsUseCase(deps),
    clearOptOut: new ClearOptOutUseCase(deps),
    queries: new QueriesUseCase(deps),
    // Task 11: merge and erasure
    mergeContact: new MergeContactUseCase(deps),
    erasure: new ErasureUseCase(deps),
  };
}
export type ConversationUseCases = ReturnType<typeof buildUseCases>;
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application src/domain test/contracts`
Expected: PASS, 12 suites, 145 tests:
- contacts-and-erasure 9, commands-and-queries 10, prune 2, takeover-and-fence 27, send-turn 24, ingest 15, stats 4;
- the domain suites (16 + 19 + 4 + 2);
- the memory contract suite (13).

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/application/use-cases
git commit -m "feat(v2-conversation): merge-contact and erase-contact with the append-only erasure log"
```

### Task 12: Outbound adapters — channel gateways over the bus, `v2-control`, account reader, consumer lag, address hasher, erasure file

**Files:**
- Create: `v2/services/conversation/src/adapters/outbound/channel/bus-channel.gateway.ts`
- Create: `v2/services/conversation/src/adapters/outbound/bus/{control-kv,account-reader,consumer-lag}.adapter.ts`
- Create: `v2/services/conversation/src/adapters/outbound/crypto/address-hasher.adapter.ts`
- Create: `v2/services/conversation/src/adapters/outbound/fs/erasure-file.adapter.ts`
- Test: `v2/services/conversation/src/adapters/outbound/channel/bus-channel.gateway.spec.ts`, `.../bus/control-kv.adapter.spec.ts`, `.../crypto/address-hasher.adapter.spec.ts`, `.../fs/erasure-file.adapter.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `v2/libs/bus/src/index.ts` (contracts §3.3):
    - `CommandBus.send<S>(subject: S, data: RpcRequest<S>, ctx: CallContext): Promise<Result<RpcResponse<S>, AppError>>`;
    - `MessageBus.kvGet(bucket, key): Promise<KvEntry | null>` and `MessageBus.kvPut(bucket, key, value, opts?): Promise<{ revision: number }>`;
    - `ConsumerSubscription.pending(): Promise<number | null>`;
    - `class InMemoryBus({ service, tenantId, clock, scheduler, network? })` and `InMemoryBusNetwork`, used by the tests.
  - plan 01a, `v2/libs/crypto/src/index.ts` (contracts §3.6): `parseKeyRing(spec): KeyRing`, `hmacSha256Hex(key: Uint8Array, data: string): string`.
  - plan 01a, `@jeeta/contracts`:
    - `sendAttemptKey(turnId, attemptNo)` (= `<turnId>:<attemptNo>`) and `channelImplementation(kind, transport)`;
    - `SendsHaltedValueSchema`, `AiModeValueSchema`, `erasureHmacInput(address)`, `ErasureFileRecordSchema`;
    - `ChannelAccountRegistered`, `AutomationMode`, and the `v2.mail.q.mailboxes` / `v2.phone.q.accounts` responses (§6.2, §6.5).
  - the Task 5 ports.
- Produces:
  - `MailChannelGateway(bus: CommandBus, clock)` and `PhoneChannelGateway(kind: 'WHATSAPP' | 'INSTAGRAM', bus, clock)`, both implementing `ChannelGateway`;
  - `StaticGatewayRegistry(gateways)`, implementing `ChannelGatewayRegistry` (`get(kind, transport)`);
  - `BusControlKv(bus: Pick<MessageBus, 'kvGet' | 'kvPut'>)`;
  - `BusAccountReader(bus: CommandBus, clock, ids)`;
  - `SubscriptionsConsumerLag` (`add(sub)`, `pending()`);
  - `RingAddressHasher(ring: KeyRing)`;
  - `JsonLinesErasureFile(path: string)`.

What each outbound port reports when it fails (PLAN-RULES 7):

| Port | Failure | Where it shows |
|---|---|---|
| `ChannelGateway` (`send`, `cancel`, `sendStatus`) | `Result.err` with `BUS_UNAVAILABLE`, `COMMON_TIMEOUT` or the channel's code; never throws | the dispatch job retries, then the reconciler takes over; the age shows in `conversation.outbound.oldestPendingOutboundAgeMs` (down > 900 000 ms) |
| `ChannelGateway.health` | always `unknown` with detail `NOT_SAMPLED_BY_CONVERSATION` | the channel's own heartbeat and the monitor grade channel health |
| `ControlKv` | `Result.err` `BUS_UNAVAILABLE` (also for a failed compare-and-set) | the database flag stays authoritative (the fence reads it); `control-sync` heals a stale `halted:true` within 5 s and re-asserts both keys within 30 s; standard check `conversation.bus` |
| `GatewayAccountReader` | `Result.err` | `accounts-sync` retries every 60 s; ingest refreshes once per unknown account |
| `ErasureFile` | throws, and the line stays `fileWrittenAt = null` | `erasure-file-sync` writes it again; `conversation.erasure` |
| `AddressHasher` | throws only on a malformed key ring at start | the service refuses to start (`ConfigError`) |

- [ ] **Step 1: Write the failing tests**

`v2/services/conversation/src/adapters/outbound/channel/bus-channel.gateway.spec.ts`:

```ts
import { ok } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID as T, type ChannelSendCommand } from '@jeeta/contracts';
import { BusCommandClient, FakeClock, InMemoryBus, InMemoryBusNetwork, SequenceIdGenerator } from '@jeeta/test-kit';
import { MailChannelGateway, PhoneChannelGateway, StaticGatewayRegistry } from './bus-channel.gateway';

const clock = new FakeClock('2026-10-02T09:00:00.000Z');
const ids = new SequenceIdGenerator(clock, 5);
const turnId = '0199a000-0000-7000-8000-0000000000f1';
const cmd: ChannelSendCommand = {
  account: { id: '0199a000-0000-7000-8000-00000000a001', kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' },
  conversationId: '0199a000-0000-7000-8000-0000000000c1', turnId, attemptNo: 2, author: 'AI', policyException: null,
  recipient: { kind: 'EMAIL', value: 'c@example.com' }, text: 'Merhaba', replyToExternalMessageId: 'm1@example.com',
  notAfter: '2026-10-02T09:02:00.000Z', probe: null,
};

describe('MailChannelGateway / PhoneChannelGateway (contracts §4.4)', () => {
  it('sends with idempotencyKey <turnId>:<attemptNo>, cancels with cancel:<turnId>, asks send-status keyless, as the conversation', async () => {
    const network = new InMemoryBusNetwork();
    const mail = new InMemoryBus({ service: 'mail', tenantId: T, clock, scheduler: clock, network });
    const seen: Array<{ subject: string; key: string | null; actor: unknown }> = [];
    const status = { turnId, attemptNo: 2, ledgerRef: { kind: 'outbound_mail' as const, id: turnId }, phase: 'QUEUED' as const, tombstoned: false, outcome: null, externalMessageId: `${turnId}@example.com` };
    await mail.handle('v2.mail.cmd.send', (r) => { seen.push({ subject: 'send', key: r.idempotencyKey, actor: r.actor }); return Promise.resolve(ok(status)); });
    await mail.handle('v2.mail.cmd.cancel-send', (r) => { seen.push({ subject: 'cancel', key: r.idempotencyKey, actor: r.actor }); return Promise.resolve(ok({ cancelled: true, status })); });
    await mail.handle('v2.mail.q.send-status', (r) => { seen.push({ subject: 'status', key: r.idempotencyKey, actor: r.actor }); return Promise.resolve(ok({ found: true as const, status })); });
    const conv = new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock, network });
    const gw = new MailChannelGateway(new BusCommandClient(conv, { tenantId: T, ids, clock, sleeper: clock }), clock);
    const ctx = { correlationId: ids.next(), causationId: null };
    expect(await gw.send(cmd, ctx)).toEqual(ok(status));
    expect((await gw.cancel(turnId, ctx)).ok).toBe(true);
    expect((await gw.sendStatus(turnId, ctx)).ok).toBe(true);
    expect(seen).toEqual([
      { subject: 'send', key: `${turnId}:2`, actor: { kind: 'service', id: 'conversation' } },
      { subject: 'cancel', key: `cancel:${turnId}`, actor: { kind: 'service', id: 'conversation' } },
      { subject: 'status', key: null, actor: { kind: 'service', id: 'conversation' } },
    ]);
    expect((await gw.health(cmd.account)).send).toBe('unknown');
  });
  it('is found by (kind, transport) only; the capabilities are the registry data', () => {
    const bus = new BusCommandClient(new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock }), { tenantId: T, ids, clock, sleeper: clock });
    const reg = new StaticGatewayRegistry([new MailChannelGateway(bus, clock), new PhoneChannelGateway('WHATSAPP', bus, clock), new PhoneChannelGateway('INSTAGRAM', bus, clock)]);
    expect(reg.get('WHATSAPP', 'phone')?.capabilities()).toMatchObject({ inbound: 'observe', canInitiate: false, maxTextLength: 4096, maxSettleMs: 420000 });
    expect(reg.get('EMAIL', 'phone')).toBeNull();
  });
});
```


`v2/services/conversation/src/adapters/outbound/bus/control-kv.adapter.spec.ts`:

```ts
import { DEFAULT_TENANT_ID as T } from '@jeeta/contracts';
import { FakeClock, InMemoryBus } from '@jeeta/test-kit';
import { BusControlKv } from './control-kv.adapter';

const clock = new FakeClock('2026-10-02T09:00:00.000Z');
const by = { kind: 'system' as const, id: 'breakglass' as const };

describe('BusControlKv (contracts §5.5 v2-control)', () => {
  it('round-trips sendsHalted with its revision and treats an invalid stored value as absent', async () => {
    const bus = new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock });
    const kv = new BusControlKv(bus);
    const put = await kv.putSendsHalted({ halted: true, at: clock.wallNowIso(), by, reason: 'test' });
    if (!put.ok) throw new Error('put failed');
    expect(await kv.getSendsHalted()).toEqual({ ok: true, value: { value: { halted: true, at: clock.wallNowIso(), by, reason: 'test' }, revision: put.value.revision } });
    await bus.kvPut('v2-control', 'sendsHalted', '{"halted":"yes"}');
    expect(await kv.getSendsHalted()).toEqual({ ok: true, value: null });
    await bus.kvPut('v2-control', 'sendsHalted', 'not json');
    expect(await kv.getSendsHalted()).toEqual({ ok: true, value: null });
  });
  it('compare-and-set: previousRevision 0 writes into a missing key only; previousRevision n only over revision n', async () => {
    const bus = new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock });
    const kv = new BusControlKv(bus);
    const off = { halted: false, at: clock.wallNowIso(), by: { kind: 'system' as const, id: 'conversation:control-sync' }, reason: null };
    expect((await kv.putSendsHalted(off, { previousRevision: 0 })).ok).toBe(true);
    const halt = await kv.putSendsHalted({ ...off, halted: true, by, reason: 'stop-all' });   // breakglass writes in between
    if (!halt.ok) throw new Error('put failed');
    expect((await kv.putSendsHalted(off, { previousRevision: 0 })).ok).toBe(false);
    expect((await kv.putSendsHalted(off, { previousRevision: halt.value.revision - 1 })).ok).toBe(false);
    expect(await kv.getSendsHalted()).toMatchObject({ ok: true, value: { value: { halted: true } } });
    expect((await kv.putSendsHalted(off, { previousRevision: halt.value.revision })).ok).toBe(true);
    expect(await kv.getSendsHalted()).toMatchObject({ ok: true, value: { value: { halted: false } } });
  });
  it('answers BUS_UNAVAILABLE instead of throwing when the bus is down', async () => {
    const bus = new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock });
    bus.setConnected(false);
    const kv = new BusControlKv(bus);
    expect(await kv.getSendsHalted()).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
    expect(await kv.putAiMode({ mode: 'OFF', at: clock.wallNowIso(), by, reason: null })).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
  });
});
```


`v2/services/conversation/src/adapters/outbound/crypto/address-hasher.adapter.spec.ts`:

```ts
import { parseKeyRing } from '@jeeta/crypto';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { RingAddressHasher } from './address-hasher.adapter';

const K1 = Buffer.alloc(32, 1).toString('base64');
const K2 = Buffer.alloc(32, 2).toString('base64');
const A = '0199a000-0000-7000-8000-00000000a001';
const addr = { kind: 'EMAIL' as const, value: 'c@example.com' };

describe('RingAddressHasher (D40, D172)', () => {
  it('writes with the current key and matches under every ring key, so a rotation keeps old rows matchable', () => {
    const before = new RingAddressHasher(parseKeyRing(`k1:${K1}`)).erasureHmacs(DEFAULT_TENANT_ID, A, addr);
    const after = new RingAddressHasher(parseKeyRing(`k2:${K2},k1:${K1}`)).erasureHmacs(DEFAULT_TENANT_ID, A, addr);
    expect(before.current).toMatch(/^[0-9a-f]{64}$/);
    expect(after.current).not.toBe(before.current);
    expect(after.all).toEqual([after.current, before.current]);
  });
  it('binds tenant, account and address kind into the input', () => {
    const h = new RingAddressHasher(parseKeyRing(`k1:${K1}`));
    const base = h.erasureHmacs(DEFAULT_TENANT_ID, A, addr).current;
    expect(h.erasureHmacs(DEFAULT_TENANT_ID, '0199a000-0000-7000-8000-00000000a002', addr).current).not.toBe(base);
    expect(h.erasureHmacs(DEFAULT_TENANT_ID, A, { kind: 'IG_USERNAME', value: addr.value }).current).not.toBe(base);
  });
});
```


`v2/services/conversation/src/adapters/outbound/fs/erasure-file.adapter.spec.ts`:

```ts
import { mkdtempSync, readFileSync, statSync, writeFileSync, appendFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DEFAULT_TENANT_ID, type ErasureFileRecord } from '@jeeta/contracts';
import { JsonLinesErasureFile } from './erasure-file.adapter';

const rec = (n: number): ErasureFileRecord => ({
  v: 1, erasureId: `0199a000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`, tenantId: DEFAULT_TENANT_ID,
  channelAccountId: '0199a000-0000-7000-8000-00000000a001', contactId: '0199a000-0000-7000-8000-00000000c001', mergedContactIds: [],
  conversationIds: [], channel: 'EMAIL', addressKind: 'EMAIL', addressHmac: 'b'.repeat(64), requestedAt: '2026-10-02T09:00:00.000Z',
});
const fresh = (): string => join(mkdtempSync(join(tmpdir(), 'erasure-')), 'erasure-log.jsonl');

describe('JsonLinesErasureFile (spec §10.4: append-only, independent of backups)', () => {
  it('appends one JSON line per record (mode 0600) and reads them back in order', async () => {
    const path = fresh(); const f = new JsonLinesErasureFile(path);
    await f.append(rec(1)); await f.append(rec(2));
    expect(readFileSync(path, 'utf8').split('\n')).toHaveLength(3);
    expect(statSync(path).mode & 0o777).toBe(0o600);
    expect((await f.readAll()).map((r) => r.erasureId)).toEqual([rec(1).erasureId, rec(2).erasureId]);
  });
  it('treats a missing file as empty and skips a torn last line', async () => {
    const path = fresh(); const f = new JsonLinesErasureFile(path);
    expect(await f.readAll()).toEqual([]);
    await f.append(rec(1));
    appendFileSync(path, '{"v":1,"erasureId":"0199');
    expect((await f.readAll()).map((r) => r.erasureId)).toEqual([rec(1).erasureId]);
  });
  it('refuses to start from a corrupt middle line instead of forgetting an erasure', async () => {
    const path = fresh();
    writeFileSync(path, `not json\n${JSON.stringify(rec(2))}\n`);
    await expect(new JsonLinesErasureFile(path).readAll()).rejects.toThrow('erasure log line 1 is corrupt');
  });
  it('never writes an address: a record with extra fields is stripped by the schema', async () => {
    const path = fresh(); const f = new JsonLinesErasureFile(path);
    await f.append({ ...rec(3), address: 'c@example.com' } as ErasureFileRecord);
    expect(readFileSync(path, 'utf8')).not.toContain('@example.com');
  });
});
```


- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/adapters/outbound`
Expected: FAIL, 4 suites, each with `Cannot find module` for its adapter.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/adapters/outbound/channel/bus-channel.gateway.ts`:

```ts
import type { Clock, Result } from '@jeeta/kernel';
import type { CommandBus } from '@jeeta/bus';
import {
  channelImplementation, sendAttemptKey, type AppError, type CapabilityDescriptor, type ChannelAccountRef, type ChannelCallContext,
  type ChannelCancelSendResponse, type ChannelGateway, type ChannelGatewayRegistry, type ChannelHealth, type ChannelKind,
  type ChannelSendCommand, type ChannelSendStatus, type ChannelSendStatusResponse, type Transport,
} from '@jeeta/contracts';

const ACTOR = { kind: 'service', id: 'conversation' } as const;

/** v2.mail.* — EMAIL/smtp-imap (contracts §4.4: the conversation's view of one implementation, over the bus). */
export class MailChannelGateway implements ChannelGateway {
  readonly kind: ChannelKind = 'EMAIL';
  readonly transport: Transport = 'smtp-imap';
  constructor(private readonly bus: CommandBus, private readonly clock: Clock) {}
  capabilities(): CapabilityDescriptor { return capabilitiesOf(this.kind, this.transport); }
  send(command: ChannelSendCommand, ctx: ChannelCallContext): Promise<Result<ChannelSendStatus, AppError>> {
    return this.bus.send('v2.mail.cmd.send', command, { ...ctx, actor: ACTOR, idempotencyKey: sendAttemptKey(command.turnId, command.attemptNo) });
  }
  cancel(turnId: string, ctx: ChannelCallContext): Promise<Result<ChannelCancelSendResponse, AppError>> {
    return this.bus.send('v2.mail.cmd.cancel-send', { turnId }, { ...ctx, actor: ACTOR, idempotencyKey: `cancel:${turnId}` });
  }
  sendStatus(turnId: string, ctx: ChannelCallContext): Promise<Result<ChannelSendStatusResponse, AppError>> {
    return this.bus.send('v2.mail.q.send-status', { turnId }, { ...ctx, actor: ACTOR, idempotencyKey: null });
  }
  /** The conversation never grades channel health (the monitor reads mail.q.mailbox-health): no evidence here. */
  health(account: ChannelAccountRef): Promise<ChannelHealth> { return Promise.resolve(noEvidence(account, this.clock)); }
}

/** v2.phone.* — WHATSAPP/phone and INSTAGRAM/phone. */
export class PhoneChannelGateway implements ChannelGateway {
  readonly transport: Transport = 'phone';
  constructor(readonly kind: 'WHATSAPP' | 'INSTAGRAM', private readonly bus: CommandBus, private readonly clock: Clock) {}
  capabilities(): CapabilityDescriptor { return capabilitiesOf(this.kind, this.transport); }
  send(command: ChannelSendCommand, ctx: ChannelCallContext): Promise<Result<ChannelSendStatus, AppError>> {
    return this.bus.send('v2.phone.cmd.im-send', command, { ...ctx, actor: ACTOR, idempotencyKey: sendAttemptKey(command.turnId, command.attemptNo) });
  }
  cancel(turnId: string, ctx: ChannelCallContext): Promise<Result<ChannelCancelSendResponse, AppError>> {
    return this.bus.send('v2.phone.cmd.cancel-send', { turnId }, { ...ctx, actor: ACTOR, idempotencyKey: `cancel:${turnId}` });
  }
  sendStatus(turnId: string, ctx: ChannelCallContext): Promise<Result<ChannelSendStatusResponse, AppError>> {
    return this.bus.send('v2.phone.q.send-status', { turnId }, { ...ctx, actor: ACTOR, idempotencyKey: null });
  }
  health(account: ChannelAccountRef): Promise<ChannelHealth> { return Promise.resolve(noEvidence(account, this.clock)); }
}

/** Keyed by (kind, transport) (spec §7.3, §16): a WHATSAPP/meta-cloud-api gateway is one more entry. */
export class StaticGatewayRegistry implements ChannelGatewayRegistry {
  constructor(private readonly gateways: readonly ChannelGateway[]) {}
  get(kind: ChannelKind, transport: Transport): ChannelGateway | null {
    return this.gateways.find((g) => g.kind === kind && g.transport === transport) ?? null;
  }
}

function capabilitiesOf(kind: ChannelKind, transport: Transport): CapabilityDescriptor {
  const impl = channelImplementation(kind, transport);
  if (impl === null) throw new Error(`no channel implementation ${kind}/${transport}`);
  return impl.capabilities;
}
const noEvidence = (account: ChannelAccountRef, clock: Clock): ChannelHealth =>
  ({ account, send: 'unknown', receive: 'unknown', detail: 'NOT_SAMPLED_BY_CONVERSATION', observedAt: clock.wallNowIso() });
```


`v2/services/conversation/src/adapters/outbound/bus/control-kv.adapter.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import {
  AiModeValueSchema, SendsHaltedValueSchema, type AiModeValue, type AppError, type SendsHaltedValue,
} from '@jeeta/contracts';
import type { ControlKv } from '../../../application/ports';

const BUCKET = 'v2-control' as const;
const down = (e: unknown): AppError => ({ code: 'BUS_UNAVAILABLE', message: `v2-control: ${e instanceof Error ? e.message : 'unavailable'}`, retriable: true });

/** v2-control/sendsHalted and /aiMode (contracts §5.5): direct get, full JSON values validated both ways; an invalid
 *  stored value reads as absent. The NATS user may put only these two keys (§5.7). */
export class BusControlKv implements ControlKv {
  constructor(private readonly bus: Pick<MessageBus, 'kvGet' | 'kvPut'>) {}

  async putSendsHalted(v: SendsHaltedValue, opts: { previousRevision?: number } = {}): Promise<Result<{ revision: number }, AppError>> {
    return this.put('sendsHalted', SendsHaltedValueSchema.parse(v), opts.previousRevision);
  }
  async putAiMode(v: AiModeValue): Promise<Result<{ revision: number }, AppError>> {
    return this.put('aiMode', AiModeValueSchema.parse(v));
  }
  /** The value with its revision (the compare-and-set token of C07-8); an invalid stored value reads as absent. */
  async getSendsHalted(): Promise<Result<{ value: SendsHaltedValue; revision: number } | null, AppError>> {
    try {
      const entry = await this.bus.kvGet(BUCKET, 'sendsHalted');
      if (entry === null) return ok(null);
      let raw: unknown;
      try { raw = JSON.parse(entry.value); } catch { return ok(null); }
      const parsed = SendsHaltedValueSchema.safeParse(raw);
      return ok(parsed.success ? { value: parsed.data, revision: entry.revision } : null);
    } catch (e) {
      return err(down(e));
    }
  }
  /** previousRevision 0 = the key must not exist (contracts §3.3 kvPut); a failed compare-and-set is an error too. */
  private async put(key: 'sendsHalted' | 'aiMode', value: unknown, previousRevision?: number): Promise<Result<{ revision: number }, AppError>> {
    try {
      return ok(await this.bus.kvPut(BUCKET, key, JSON.stringify(value), previousRevision === undefined ? undefined : { previousRevision }));
    } catch (e) {
      return err(down(e));
    }
  }
}
```


`v2/services/conversation/src/adapters/outbound/bus/account-reader.adapter.ts`:

```ts
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { CommandBus } from '@jeeta/bus';
import type { AppError, AutomationMode, ChannelAccountRegistered } from '@jeeta/contracts';
import type { GatewayAccountReader } from '../../../application/ports';

const ACTOR = { kind: 'service', id: 'conversation' } as const;
type Listed = Array<{ account: ChannelAccountRegistered; automationMode: AutomationMode; observedAt: Date }>;

/** The start-up and periodic refresh of the projection (spec §7.3: v2.mail.q.mailboxes + v2.phone.q.accounts).
 *  One channel answering is enough; both failing is an error (the next tick tries again). */
export class BusAccountReader implements GatewayAccountReader {
  constructor(private readonly bus: CommandBus, private readonly clock: Clock, private readonly ids: { next(): string }) {}

  async listAccounts(): Promise<Result<Listed, AppError>> {
    const ctx = { correlationId: this.ids.next(), causationId: null, actor: ACTOR, idempotencyKey: null };
    const [mail, phone] = await Promise.all([
      this.bus.send('v2.mail.q.mailboxes', { role: null, includeRemoved: false }, ctx),
      this.bus.send('v2.phone.q.accounts', { includeRemoved: false }, ctx),
    ]);
    if (!mail.ok && !phone.ok) return err(mail.error);
    const out: Listed = [];
    if (mail.ok) {
      for (const m of mail.value.mailboxes) {
        out.push({
          account: {
            account: { id: m.id, kind: 'EMAIL', transport: 'smtp-imap', role: m.role }, address: { kind: 'EMAIL', value: m.address },
            displayName: m.displayName, probeCounterpart: m.probeCounterpartAddress ? { kind: 'EMAIL', value: m.probeCounterpartAddress } : null,
          },
          automationMode: 'AUTO', observedAt: new Date(m.updatedAt),
        });
      }
    }
    if (phone.ok) {
      const modes = new Map(phone.value.accounts.map((a) => [a.id, a.automationMode]));
      const now = this.clock.wallNow();
      for (const r of phone.value.registrations) out.push({ account: r, automationMode: modes.get(r.account.id) ?? 'HUMAN_ONLY', observedAt: now });
    }
    return ok(out);
  }
}
```


`v2/services/conversation/src/adapters/outbound/bus/consumer-lag.adapter.ts`:

```ts
import type { ConsumerSubscription } from '@jeeta/bus';
import type { ConsumerLag } from '../../../application/ports';

/** consumerLag = the sum of num_pending of conversation--mail, --phone, --agent (contracts §6.3(f)); null while
 *  any of them cannot answer (the bus is down). */
export class SubscriptionsConsumerLag implements ConsumerLag {
  private readonly subs: ConsumerSubscription[] = [];
  add(s: ConsumerSubscription): void { this.subs.push(s); }
  async pending(): Promise<number | null> {
    if (this.subs.length === 0) return null;
    const all = await Promise.all(this.subs.map((s) => s.pending()));
    return all.some((n) => n === null) ? null : all.reduce<number>((a, n) => a + (n ?? 0), 0);
  }
}
```


`v2/services/conversation/src/adapters/outbound/crypto/address-hasher.adapter.ts`:

```ts
import { erasureHmacInput, type ContactAddress } from '@jeeta/contracts';
import { hmacSha256Hex, type KeyRing } from '@jeeta/crypto';
import type { AddressHasher, RingHashes } from '../../../application/ports';

/** HMAC-SHA256 of erasureHmacInput under the CONV_SECRET_KEYS_FILE ring (D40, D172): written with ring.current,
 *  matched under every key of ring.all, so a rotation keeps old erasure_log rows matchable. */
export class RingAddressHasher implements AddressHasher {
  constructor(private readonly ring: KeyRing) {}
  erasureHmacs(tenantId: string, channelAccountId: string, a: ContactAddress): RingHashes {
    const input = erasureHmacInput(tenantId, channelAccountId, a.kind, a.value);
    const all = [this.ring.current, ...this.ring.all.filter((k) => k.id !== this.ring.current.id)].map((k) => hmacSha256Hex(k.key, input));
    return { current: all[0] ?? hmacSha256Hex(this.ring.current.key, input), all };
  }
}
```


`v2/services/conversation/src/adapters/outbound/fs/erasure-file.adapter.ts`:

```ts
import { open, readFile } from 'node:fs/promises';
import { ErasureFileRecordSchema, type ErasureFileRecord } from '@jeeta/contracts';
import type { ErasureFile } from '../../../application/ports';

/** CONV_ERASURE_LOG_FILE (spec §10.4): one JSON line per erasure, appended and fsync'ed, never rewritten. plan 10's
 *  erasure-log-ship job copies it off-site on every change, independently of the database backups. */
export class JsonLinesErasureFile implements ErasureFile {
  constructor(private readonly path: string) {}

  async append(r: ErasureFileRecord): Promise<void> {
    const line = `${JSON.stringify(ErasureFileRecordSchema.parse(r))}\n`;
    const fh = await open(this.path, 'a', 0o600);
    try {
      await fh.appendFile(line, 'utf8');
      await fh.sync();
    } finally {
      await fh.close();
    }
  }

  /** A missing file is an empty log (first boot); a torn last line (crash mid-append) is skipped, every other line
   *  must parse — a corrupt erasure log stops the start-up rather than forgetting an erasure. */
  async readAll(): Promise<ErasureFileRecord[]> {
    let text: string;
    try {
      text = await readFile(this.path, 'utf8');
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === 'ENOENT') return [];
      throw e;
    }
    const lines = text.split('\n');
    const last = lines.length - 1;
    return lines.flatMap((line, i) => {
      if (line.trim() === '') return [];
      try {
        return [ErasureFileRecordSchema.parse(JSON.parse(line))];
      } catch (e) {
        if (i === last && !text.endsWith('\n')) return [];
        throw new Error(`erasure log line ${i + 1} is corrupt`, { cause: e });
      }
    });
  }
}
```


- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/adapters/outbound`
Expected: PASS, 4 suites, 11 tests.

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/adapters/outbound
git commit -m "feat(v2-conversation): channel gateways over the bus, control KV, hasher and erasure file"
```

### Task 13: Inbound adapters — RPC handlers, durable consumers, job handlers, tickers

**Files:**
- Create: `v2/services/conversation/src/adapters/inbound/bus/{context,handlers,consumers}.ts`
- Create: `v2/services/conversation/src/adapters/inbound/jobs/job-handlers.ts`
- Create: `v2/services/conversation/src/adapters/inbound/schedule/tickers.ts`
- Test: `v2/services/conversation/src/adapters/inbound/bus/handlers.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `@jeeta/bus` (§3.3):
    - `MessageBus.handle(subject, (req: RequestEnvelope, call: RpcCall) => Promise<Result>, opts?: { concurrency })`;
    - `MessageBus.serveDlqRedrive()`;
    - `MessageBus.consume(consumer, handler: EventHandler, opts: { concurrency; gate })`;
    - `RetriableEventError`, `PermanentEventError`, `BusSubscription`, `ConsumerSubscription`, `InMemoryBus`, `InMemoryBusNetwork`.
  - plan 01b, `@jeeta/persistence`: `JobHandler` (`(job: JobRecord) => Promise<JobResult>`), `ExclusiveLock.runExclusive(name, fn)`.
  - plan 01b, `@jeeta/platform` (§3.5): `startTicker({ name, intervalMs, runImmediately?, run, scheduler, clock, logger }): Ticker`.
  - from `@jeeta/contracts`: `CONTROL_ADOPT_POLL_MS`, `RequestEnvelope`, `EventEnvelope`, `EventType`, `EventData`.
  - Tasks 7–11: `ConversationUseCases`.
- Produces:
  - `requestContext(req, call): UseCaseContext` (it passes `{ ...call.command, tenantId: req.tenantId }` as the `CommandKey` and `call.stepUpAt` through, C07-3 / D292), `eventContext(consumer, e)`, `failEvent(e: AppError): never` (retriable → `RetriableEventError`, else `PermanentEventError`);
  - `registerConversationHandlers(bus, uc): Promise<BusSubscription[]>` for all 23 subjects plus `dlq-redrive`;
  - `mailHandler(uc)`, `phoneHandler(uc)`, `agentHandler(uc)`, `startConsumers(bus, uc, gate: () => boolean): Promise<ConsumerSubscription[]>`;
  - `buildJobHandlers(uc, ids): Record<string, JobHandler>` with zod-checked payloads;
  - `startConversationTickers({ uc, prune, lock, cfg: TickerConfig, scheduler, clock, logger, ids }): Ticker[]` with `TickerConfig { tenantId; reconcileIntervalMs; accountsSyncIntervalMs }`.

Admission is done by `MessageBus.handle` (`admitRequest` of contracts §3.2): schema, tenant, deadline, caller, publisher table, step-up flag and key format. The handlers only translate. Subject callers come from the publisher table:
- `propose-reply`, `mark-waiting` and `unanswered`: agent only;
- `merge-contact`: phone only;
- `send-permit`: mail and phone, with concurrency 8;
- every operator subject: gateway only;
- `enable-ai` and `global-resume`: step-up;
- `global-stop`: also the `breakglass` user.

The three consumers run at concurrency 1, behind the database gate (`dbUp` of `registerStandardChecks`). Each event type is checked before its data is read. A use-case error that is retriable is NAKed with the bus's delays; anything else becomes a metadata-only dead letter. Tickers that must not run twice use `ExclusiveLock`: `reconcile-sends`, `control-sync` and `prune`.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/adapters/inbound/bus/handlers.spec.ts`:

```ts
import { makeEvent } from '@jeeta/contracts';
import { BusCommandClient, InMemoryBus, InMemoryBusNetwork } from '@jeeta/test-kit';
import { EMAIL_ACCOUNT, T, memoryWorld, triggered } from '../../../../test/support/memory-world';
import { mailHandler } from './consumers';
import { registerConversationHandlers } from './handlers';
import { PermanentEventError } from '@jeeta/bus';

describe('bus adapters: RPC handlers and the conversation--mail consumer', () => {
  it('serves operator, agent and channel subjects through the use cases', async () => {
    const w = memoryWorld();
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
    const t = await triggered(w);
    const network = new InMemoryBusNetwork();
    const conv = new InMemoryBus({ service: 'conversation', tenantId: T, clock: w.clock, scheduler: w.clock, network });
    await registerConversationHandlers(conv, w.uc);
    const client = (service: 'gateway' | 'agent' | 'mail') =>
      new BusCommandClient(new InMemoryBus({ service, tenantId: T, clock: w.clock, scheduler: w.clock, network }), { tenantId: T, ids: w.ids, clock: w.clock, sleeper: w.clock });
    const operator = { kind: 'operator' as const, id: '0199a000-0000-7000-8000-0000000000ff', stepUpAt: 0 };
    const paused = await client('gateway').send('v2.conversation.cmd.pause-ai', { conversationId: t.conversationId }, { correlationId: w.ids.next(), causationId: null, actor: operator, idempotencyKey: w.ids.next() });
    expect(paused).toMatchObject({ ok: true, value: { conversation: { ai: { paused: true, pauseReason: 'MANUAL' } } } });
    const unanswered = await client('agent').send('v2.conversation.q.unanswered', { limit: 10 }, { correlationId: w.ids.next(), causationId: null, actor: { kind: 'service', id: 'agent' }, idempotencyKey: null });
    expect(unanswered).toMatchObject({ ok: true, value: { truncated: false, turns: [{ turnId: t.turnId, channel: 'EMAIL' }] } });
    const permit = await client('mail').send('v2.conversation.q.send-permit', { turnId: w.ids.next() }, { correlationId: w.ids.next(), causationId: null, actor: { kind: 'service', id: 'mail' }, idempotencyKey: null });
    expect(permit).toMatchObject({ ok: false, error: { code: 'CONV_TURN_NOT_FOUND' } });
  });

  it('routes mail.inbound-received to the ingest and dead-letters an envelope for an unknown account', async () => {
    const w = memoryWorld();
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
    const handle = mailHandler(w.uc);
    const meta = { id: w.ids.next(), occurredAt: w.clock.wallNowIso(), tenantId: T, correlationId: w.ids.next(), causationId: null, actor: { kind: 'service' as const, id: 'mail' as const } };
    const delivery = { consumer: 'conversation--mail' as const, stream: 'V2_MAIL' as const, streamSeq: 1, subject: 'v2.mail.evt.inbound-received.v1', deliveryCount: 1, redrive: false };
    await handle(makeEvent('mail.inbound-received', w.emailIn('Merhaba'), meta), delivery);
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);
    const stranger = w.emailIn('x', 'a@example.com', { account: { id: w.ids.next(), kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' } });
    await expect(handle(makeEvent('mail.inbound-received', stranger, { ...meta, id: w.ids.next() }), delivery)).rejects.toBeInstanceOf(PermanentEventError);
    expect(await handle(makeEvent('mail.probe-marker-missing', { mailboxId: EMAIL_ACCOUNT, inboundItemId: w.ids.next(), reason: 'BAD_SIGNATURE', runId: null, turn: null, receivedAt: w.clock.wallNowIso() } as never, { ...meta, id: w.ids.next() }), delivery)).toBe('skip');
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/adapters/inbound`
Expected: FAIL with `Cannot find module './handlers' from 'src/adapters/inbound/bus/handlers.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/adapters/inbound/bus/context.ts`:

```ts
import type { RpcCall } from '@jeeta/bus';
import type { EventEnvelope, EventType, RequestEnvelope } from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError } from '@jeeta/bus';
import type { AppError } from '@jeeta/contracts';
import type { UseCaseContext } from '../../../application/use-case-context';

/** RPC → use-case context: the gateway's operator actor (with stepUpAt) and the processed_commands key
 *  (RpcCall.command + the request's tenantId = CommandKey, D292) pass through. */
export const requestContext = (req: RequestEnvelope<unknown>, call: RpcCall): UseCaseContext => ({
  tenantId: req.tenantId, actor: req.actor, correlationId: req.correlationId, causationId: req.id,
  ...(call.command ? { command: { ...call.command, tenantId: req.tenantId } } : {}), stepUpAt: call.stepUpAt,
});

/** Event → use-case context with the inbox key (spec §6.3 "Inbox"). */
export const eventContext = (consumer: string, e: EventEnvelope<EventType>): UseCaseContext => ({
  tenantId: e.tenantId, actor: e.actor, correlationId: e.correlationId, causationId: e.id,
  dedupe: { tenantId: e.tenantId, consumer, eventId: e.id, eventType: e.type },
});

/** A use-case error inside a consumer: deterministic codes dead-letter at once, everything else naks (D67). */
export function failEvent(e: AppError): never {
  if (e.retriable) throw new RetriableEventError(e.code, e.message);
  throw new PermanentEventError(e.code, e.message);
}
```


`v2/services/conversation/src/adapters/inbound/bus/handlers.ts`:

```ts
import type { BusSubscription, MessageBus } from '@jeeta/bus';
import type { ConversationUseCases } from '../../../application/use-cases';
import { requestContext as c } from './context';

/** Every v2.conversation.cmd.* / q.* subject (contracts §6.3(c), §5.8). Admission — schema, tenant, deadline, actor,
 *  publisher, step-up, key format — has already run in MessageBus.handle (admitRequest, contracts §3.2). */
export async function registerConversationHandlers(bus: MessageBus, uc: ConversationUseCases): Promise<BusSubscription[]> {
  return Promise.all([
    bus.handle('v2.conversation.cmd.propose-reply', (r, k) => uc.proposeReply.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.mark-waiting', (r, k) => uc.markWaiting.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.merge-contact', (r, k) => uc.mergeContact.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.operator-send', (r, k) => uc.operatorSend.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.pause-ai', (r, k) => uc.pauseAi.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.resume-ai', (r, k) => uc.resumeAi.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.close', (r, k) => uc.close.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.dismiss-attention', (r, k) => uc.dismissAttention.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.set-account-ai', (r, k) => uc.setAccountAi.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.set-notice-settings', (r, k) => uc.setNotice.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.clear-opt-out', (r, k) => uc.clearOptOut.execute(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.enable-ai', (r, k) => uc.aiMode.enable(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.disable-ai', (r, k) => uc.aiMode.disable(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.global-stop', (r, k) => uc.globalStop.stop(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.global-resume', (r, k) => uc.globalStop.resume(r.data, c(r, k))),
    bus.handle('v2.conversation.cmd.erase-contact', (r, k) => uc.erasure.erase(r.data, c(r, k))),
    bus.handle('v2.conversation.q.list', (r, k) => uc.queries.list(r.data, c(r, k))),
    bus.handle('v2.conversation.q.get', (r, k) => uc.queries.get(r.data, c(r, k))),
    bus.handle('v2.conversation.q.history', (r, k) => uc.queries.history(r.data, c(r, k))),
    bus.handle('v2.conversation.q.accounts', (r, k) => uc.queries.accounts(c(r, k))),
    bus.handle('v2.conversation.q.settings', (r, k) => uc.queries.settings(c(r, k))),
    bus.handle('v2.conversation.q.unanswered', (r, k) => uc.queries.unanswered(r.data, c(r, k))),
    bus.handle('v2.conversation.q.send-permit', (r, k) => uc.sendPermit.execute(r.data.turnId, c(r, k)), { concurrency: 8 }),
    bus.serveDlqRedrive(),                                          // v2.conversation.cmd.dlq-redrive (contracts §5.4)
  ]);
}
```


`v2/services/conversation/src/adapters/inbound/bus/consumers.ts`:

```ts
import type { ConsumeOptions, ConsumerSubscription, EventHandler, MessageBus } from '@jeeta/bus';
import { PermanentEventError } from '@jeeta/bus';
import type { EventData, EventEnvelope, EventType } from '@jeeta/contracts';
import type { ConversationUseCases } from '../../../application/use-cases';
import { eventContext, failEvent } from './context';

/** The data of an event of `type` (parseEvent validated it against EVENTS[type] before the handler runs). */
function data<T extends EventType>(e: EventEnvelope<EventType>, type: T): EventData<T> {
  if (e.type !== type) throw new PermanentEventError('UNKNOWN_TYPE', `expected ${type}`);
  return e.data as EventData<T>;
}

/** conversation--mail (contracts §5.3): inbound-received, send-settled, mailbox-registered/-removed, bounce-recorded,
 *  erasure-completed. parseEvent has validated `data` against EVENTS[type] before the handler runs. */
export function mailHandler(uc: ConversationUseCases): EventHandler {
  return async (e) => {
    const ctx = eventContext('conversation--mail', e);
    let r;
    switch (e.type) {
      case 'mail.inbound-received': r = await uc.ingest.execute(data(e, 'mail.inbound-received'), ctx); break;
      case 'mail.send-settled': { const d = data(e, 'mail.send-settled'); r = await uc.settle.execute({ turnId: d.turnId, attemptNo: d.attemptNo, outcome: d.outcome, promotedFrom: d.promotedFrom }, ctx); break; }
      case 'mail.mailbox-registered': r = await uc.project.register(data(e, 'mail.mailbox-registered'), new Date(e.occurredAt), ctx); break;
      case 'mail.mailbox-removed': r = await uc.project.remove(data(e, 'mail.mailbox-removed').account, new Date(e.occurredAt), ctx); break;
      case 'mail.bounce-recorded': r = await uc.deliveryFailure.execute(data(e, 'mail.bounce-recorded'), ctx); break;
      case 'mail.erasure-completed': r = await uc.erasure.confirm(data(e, 'mail.erasure-completed').erasureId, 'mail', ctx); break;
      default: return 'skip';
    }
    if (!r.ok) failEvent(r.error);
  };
}

/** conversation--phone: im-inbound-observed, im-echo-observed, im-send-settled, account-registered/-removed,
 *  app-state-changed (automationMode, D182), erasure-completed. */
export function phoneHandler(uc: ConversationUseCases): EventHandler {
  return async (e) => {
    const ctx = eventContext('conversation--phone', e);
    let r;
    switch (e.type) {
      case 'phone.im-inbound-observed': r = await uc.ingest.execute(data(e, 'phone.im-inbound-observed'), ctx); break;
      case 'phone.im-echo-observed': r = await uc.ingest.execute(data(e, 'phone.im-echo-observed'), ctx); break;
      case 'phone.im-send-settled': { const d = data(e, 'phone.im-send-settled'); r = await uc.settle.execute({ turnId: d.turnId, attemptNo: d.attemptNo, outcome: d.outcome, promotedFrom: d.promotedFrom }, ctx); break; }
      case 'phone.account-registered': r = await uc.project.register(data(e, 'phone.account-registered'), new Date(e.occurredAt), ctx); break;
      case 'phone.account-removed': r = await uc.project.remove(data(e, 'phone.account-removed').account, new Date(e.occurredAt), ctx); break;
      case 'phone.app-state-changed': { const d = data(e, 'phone.app-state-changed'); r = await uc.project.applyMode(d.account.id, d.automationMode, new Date(d.at), ctx); break; }
      case 'phone.erasure-completed': r = await uc.erasure.confirm(data(e, 'phone.erasure-completed').erasureId, 'phone', ctx); break;
      default: return 'skip';
    }
    if (!r.ok) failEvent(r.error);
  };
}

/** conversation--agent: agent.erasure-completed. */
export function agentHandler(uc: ConversationUseCases): EventHandler {
  return async (e) => {
    if (e.type !== 'agent.erasure-completed') return 'skip';
    const r = await uc.erasure.confirm(data(e, 'agent.erasure-completed').erasureId, 'agent', eventContext('conversation--agent', e));
    if (!r.ok) failEvent(r.error);
  };
}

/** One durable per source stream, concurrency 1 so a stream's events apply in order; pulls only while the own DB is up. */
export async function startConsumers(bus: MessageBus, uc: ConversationUseCases, gate: () => boolean): Promise<ConsumerSubscription[]> {
  const opts: ConsumeOptions = { concurrency: 1, gate };
  return Promise.all([
    bus.consume('conversation--mail', mailHandler(uc), opts),
    bus.consume('conversation--phone', phoneHandler(uc), opts),
    bus.consume('conversation--agent', agentHandler(uc), opts),
  ]);
}
```


`v2/services/conversation/src/adapters/inbound/jobs/job-handlers.ts`:

```ts
import { z } from 'zod';
import type { JobHandler, JobRecord, JobResult } from '@jeeta/persistence';
import { CancelReasonSchema, RetriggerCauseSchema, type Actor } from '@jeeta/contracts';
import { JOB } from '../../../application/conversation-ops';
import type { ConversationUseCases } from '../../../application/use-cases';
import type { UseCaseContext } from '../../../application/use-case-context';

const DispatchPayload = z.object({ turnId: z.uuidv7(), attemptNo: z.number().int().min(1).max(4) });
const RetryPayload = z.object({ turnId: z.uuidv7() });
const CancelPayload = z.object({ scope: z.enum(['conversation', 'contact', 'account', 'all']), id: z.uuidv7().nullable(), cause: CancelReasonSchema });
const RetriggerPayload = z.object({ cause: RetriggerCauseSchema, afterConversationId: z.string().max(36) });
const SweepPayload = z.object({ reason: z.enum(['AI_OFF', 'RESTORE_HOLD']) });

const JOB_ACTOR: Actor = { kind: 'system', id: 'conversation:jobs' };
const ctxOf = (job: JobRecord, ids: { next(): string }): UseCaseContext =>
  ({ tenantId: job.tenantId, actor: JOB_ACTOR, correlationId: job.correlationId ?? ids.next(), causationId: null });
const invalid = (job: JobRecord, e: z.ZodError): JobResult => ({ kind: 'fail', error: `${job.kind}: invalid payload (${e.issues.length} issues)` });

/** The five job kinds of contracts §6.3(c) "Job kinds"; payloads are validated (a bad row fails, it is not retried). */
export function buildJobHandlers(uc: ConversationUseCases, ids: { next(): string }): Record<string, JobHandler> {
  return {
    [JOB.dispatch]: async (job) => {
      const p = DispatchPayload.safeParse(job.payload);
      return p.success ? uc.dispatch.execute({ ...p.data, attempts: job.attempts, firstTriedAt: job.createdAt }, ctxOf(job, ids)) : invalid(job, p.error);
    },
    [JOB.retry]: async (job) => {
      const p = RetryPayload.safeParse(job.payload);
      return p.success ? uc.retry.execute(p.data.turnId, ctxOf(job, ids)) : invalid(job, p.error);
    },
    [JOB.cancel]: async (job) => {
      const p = CancelPayload.safeParse(job.payload);
      if (!p.success) return invalid(job, p.error);
      const scope = p.data.scope === 'all' ? { scope: 'all' as const, id: null } : { scope: p.data.scope, id: p.data.id ?? '' };
      const r = await uc.cancel.execute(scope, p.data.cause, ctxOf(job, ids));
      return r.busFailed ? { kind: 'retry', error: 'channel unreachable during cancel-send', delayMs: 5_000 } : { kind: 'done' };
    },
    [JOB.retrigger]: async (job) => {
      const p = RetriggerPayload.safeParse(job.payload);
      return p.success ? uc.retrigger.page(p.data.cause, p.data.afterConversationId, ctxOf(job, ids)) : invalid(job, p.error);
    },
    [JOB.modeSweep]: async (job) => {
      const p = SweepPayload.safeParse(job.payload);
      return p.success ? uc.aiMode.sweep(p.data.reason, ctxOf(job, ids)) : invalid(job, p.error);
    },
  };
}
```


`v2/services/conversation/src/adapters/inbound/schedule/tickers.ts`:

```ts
import { CONTROL_ADOPT_POLL_MS } from '@jeeta/contracts';
import type { Clock, Scheduler } from '@jeeta/kernel';
import type { ExclusiveLock } from '@jeeta/persistence';
import { startTicker, type Logger, type Ticker } from '@jeeta/platform';
import type { ConversationUseCases } from '../../../application/use-cases';
import type { PruneRetentionUseCase } from '../../../application/use-cases/prune-retention.use-case';
import type { UseCaseContext } from '../../../application/use-case-context';

export interface TickerConfig { tenantId: string; reconcileIntervalMs: number; accountsSyncIntervalMs: number }
const DAY_MS = 86_400_000;
const ERASURE_FILE_SYNC_MS = 60_000;

/** The service's tickers (contracts §6.3(c) "Tickers"; never @Cron): reconcile-sends, accounts-sync, control-sync,
 *  erasure-file-sync, prune. conversation.stats is the HealthRegistry's samplers (composition/health-checks.ts). */
export function startConversationTickers(o: {
  uc: ConversationUseCases; prune: PruneRetentionUseCase; lock: ExclusiveLock; cfg: TickerConfig;
  scheduler: Scheduler; clock: Clock; logger: Logger; ids: { next(): string };
}): Ticker[] {
  const ctx = (component: string): UseCaseContext => ({
    tenantId: o.cfg.tenantId, actor: { kind: 'system', id: `conversation:${component}` }, correlationId: o.ids.next(), causationId: null,
  });
  const base = { scheduler: o.scheduler, clock: o.clock, logger: o.logger };
  const exclusive = (name: string, fn: () => Promise<unknown>) => async (): Promise<void> => { await o.lock.runExclusive(name, async () => { await fn(); }); };
  return [
    startTicker({ ...base, name: 'conversation.reconcile-sends', intervalMs: o.cfg.reconcileIntervalMs,
      run: exclusive('conversation.reconcile-sends', () => o.uc.reconcile.execute(ctx('reconciler'))) }),
    startTicker({ ...base, name: 'conversation.accounts-sync', intervalMs: o.cfg.accountsSyncIntervalMs, runImmediately: true,
      run: async () => { await o.uc.project.refreshFromChannels(ctx('accounts-sync')); } }),
    startTicker({ ...base, name: 'conversation.control-sync', intervalMs: CONTROL_ADOPT_POLL_MS, runImmediately: true,
      run: exclusive('conversation.control-sync', () => o.uc.globalStop.sync(ctx('control-sync'))) }),
    startTicker({ ...base, name: 'conversation.erasure-file-sync', intervalMs: ERASURE_FILE_SYNC_MS,
      run: async () => { await o.uc.erasure.syncFile(ctx('erasure-file-sync')); } }),
    startTicker({ ...base, name: 'conversation.prune', intervalMs: DAY_MS, runImmediately: true,
      run: exclusive('conversation.prune', () => o.prune.execute(o.cfg.tenantId)) }),
  ];
}
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/adapters/inbound`
Expected: PASS, 2 tests.

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/adapters/inbound
git commit -m "feat(v2-conversation): bus handlers, durable consumers, job handlers and tickers"
```

### Task 14: Composition — heartbeat checks, wiring, health endpoint, restore-hold CLI, image, env template, compose

**Files:**
- Create: `v2/services/conversation/src/composition/{rules,health-checks,wiring,app.module,main,cli}.ts`
- Create: `v2/services/conversation/Dockerfile`
- Create: `v2/deploy/env/conversation.env.example`
- Modify: `v2/deploy/compose/compose.yaml` (add the services `conversation` and `conversation-migrate` and the three file secrets)
- Test: `v2/services/conversation/src/composition/health-checks.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `@jeeta/platform` (contracts §3.5):
    - `loadConfig(schema)`, `readSecretFile(path)`, `readSecretFileBytes(path)`, `createLogger({ service, version, level })`, `runWithContext`;
    - `HealthRegistry({ service, clock, scheduler, clockStep? })` with `define`, `start`, `stop`, `evaluateAll`, `stateOf`;
    - `registerStandardChecks({ service, registry, clockStep, bus, db, outbox, jobs }): { dbUp }`, `ClockStepDetector`, `MetricsRegistry`, `GracefulShutdown` (phases `stop-intake`, `drain`, `close`), `ProcessWatchdog` (`registerLoop`, `registerDependency`), `startTicker`;
    - `PlatformModule.forRoot({ service, version, startedAt, registry, metrics, watchdog })`, `bootstrapService({ service, appModule, host, port, logger, shutdown, watchdog })`;
    - `type Evaluation`, `SampleOutcome`.
  - plan 01b, `@jeeta/bus-nats` (§3.3): `createNatsBus({ service, instance, servers, nkeySeed, tenantId, clock, ids, scheduler, logger, runInContext?, onClosed? })` (`start`, `firstConnect`, `probeFreshConnection`, `close`), `BusCommandClient(bus, { tenantId, ids, clock, sleeper })`, `OutboxRelay`, `HeartbeatPublisher`.
  - plan 01b, `@jeeta/persistence-pg` (§3.4): `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands`, `PgOutboxStore`, `OutboxEventSink`, `PgJobQueue`, `JobRunner`, `PgExclusiveLock`, `PgAuditLog`, `pgPing`, `probeFreshPg`.
  - plan 01a: `parseKeyRing` (`@jeeta/crypto`); `SystemClock`, `RealScheduler`, `RealSleeper`, `UuidV7Generator` (`@jeeta/kernel`).
  - Tasks 1–13: everything this service has built.
- Produces:
  - `rulesOf(config): ConversationRules`;
  - `defineConversationChecks(registry, uc, prune, clock, tenantId)`;
  - `configureConversationApp(config, overrides?): ConversationApp` (overrides `bus`, `probeFreshBus`, `prisma`, `databaseUrl`, `databaseSchema`, `clock`, `scheduler`, `ids`, `logger`) with `ConversationApp { deps; useCases; registry; metrics; watchdog; shutdown; logger; startedAt; prisma; bus; start(); stop() }`;
  - `conversationAppModule(app, version)`;
  - `runCli(argv): Promise<number>`;
  - the images `jeeta-v2/conversation` (runtime) and `jeeta-v2/conversation-migrate`.

**Supervision (PLAN-RULES 7).**
- **Heartbeat:** 1 Hz (`HEARTBEAT_INTERVAL_MS` = 1 000) on core NATS `v2.sys.hb.conversation`, published by `HeartbeatPublisher` from `registry.evaluateAll()`. It carries the checks of contracts §6.3(f) with exactly these metric keys:
  - `conversation.control`: `aiMode`, `sendsHalted`;
  - `conversation.outbound`: `oldestPendingOutboundAgeMs`, `unconfirmedOutbound`; down when the age is over 900 000;
  - `conversation.inbound`: `oldestUnansweredInboundAgeMs`, `inboundPending.count`, `inboundPending.oldestAgeMs`, `inboundWithoutReason`, `inboundWithoutReasonOldestAgeMs`, `pausedConversations`, `attentionOpen`, `firstContactCapHits1h`; never down, because the monitor derives the B5 alarms;
  - `conversation.consumers`: `consumerLag`; down when it is over 100 for 3 samples;
  - `conversation.erasure`: `erasureUnconfirmed`, `erasureOldestUnconfirmedAgeMs`; down when the age is over 600 000;
  - `conversation.retention`: `lastOkAgeMs`; down when it is over 172 800 000, counted from process start before the first run;
  - the standard `conversation.db` (readiness), `.bus`, `.outbox`, `.jobs` and `.clock-step` of `registerStandardChecks`.

  Every sampler runs at 1 s with a 900 ms timeout. A sampler error makes its check `unknown` with the error as detail, never `up`.
- **Health endpoint:** `GET /health/live` and `/health/ready` (readiness = `conversation.db`) and `/metrics` on `HTTP_PORT` 4140, served by `PlatformModule`. NestJS appears nowhere else.
- **Start order** (`start()`):
  1. clock-step detector, registry samplers and the heartbeat, so that a start that waits is visible on the monitor;
  2. re-apply erasures from the file, before any consumer. While the database is down this waits (retried every 5 s; spec §6.4: a missing dependency is no reason to exit) and `conversation.db` reports it; with the database up, a failure (a corrupt erasure file) stops the start;
  3. RPC handlers;
  4. consumers, whose lag is registered;
  5. outbox relay; job runner; tickers;
  6. watchdog loops and dependencies (`nats`, and `postgres` through a fresh connection).
- **Shutdown** in three phases within the 25 s compose grace:
  1. stop intake (handlers and consumers);
  2. drain (relay, runner, tickers, registry);
  3. close (heartbeat, watchdog, bus, Prisma).

The restore-hold CLI (spec §12.6 step 2, contracts §6.3(c) *AI mode*, C07-5) runs in the runtime image before the services start:

```bash
docker compose -p jeeta-v2 run --rm conversation node dist/composition/cli.js restore-hold --reason "<why>"
```

- It waits at most 3 s for NATS. Without NATS the KV write is skipped, and `control-sync` re-asserts the key after start.
- Exit 0: done, also when already in `RESTORE_HOLD`. Exit 1: database error. Exit 2: usage.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/composition/health-checks.spec.ts`:

```ts
import { HealthRegistry } from '@jeeta/platform';
import { PruneRetentionUseCase } from '../application/use-cases/prune-retention.use-case';
import { EMAIL_ACCOUNT, T, memoryWorld, triggered } from '../../test/support/memory-world';
import { defineConversationChecks } from './health-checks';

describe('conversation heartbeat checks (contracts §6.3(f))', () => {
  it('reports the six checks with exactly the contract metric keys, from memory, at the 1 s cadence', async () => {
    const w = memoryWorld();
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
    await triggered(w);
    const registry = new HealthRegistry({ service: 'conversation', clock: w.clock, scheduler: w.clock });
    const prune = new PruneRetentionUseCase({ consumed: { claim: () => Promise.resolve('new'), prune: () => Promise.resolve(0) }, processed: { find: () => Promise.resolve(null), record: () => Promise.resolve(), prune: () => Promise.resolve(0) }, audit: w.deps.audit, clock: w.clock });
    defineConversationChecks(registry, w.uc, prune, w.clock, T);
    registry.start();
    await w.clock.advance(1_000);
    const checks = new Map(registry.evaluateAll().map((c) => [c.name, c]));
    expect(Object.keys(checks.get('conversation.inbound')!.metrics).sort()).toEqual([
      'attentionOpen', 'firstContactCapHits1h', 'inboundPending.count', 'inboundPending.oldestAgeMs', 'inboundWithoutReason',
      'inboundWithoutReasonOldestAgeMs', 'oldestUnansweredInboundAgeMs', 'pausedConversations',
    ]);
    expect(checks.get('conversation.control')).toMatchObject({ state: 'up', metrics: { aiMode: 'ON', sendsHalted: false } });
    expect(checks.get('conversation.outbound')?.metrics).toEqual({ oldestPendingOutboundAgeMs: null, unconfirmedOutbound: 0 });
    expect(checks.get('conversation.erasure')?.metrics).toEqual({ erasureUnconfirmed: 0, erasureOldestUnconfirmedAgeMs: null });
    expect(checks.get('conversation.retention')?.state).toBe('up');
    w.lag.value = 101;
    await w.clock.advance(3_000);
    expect(registry.stateOf('conversation.consumers')).toBe('down');
    await registry.stop();
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/composition/health-checks`
Expected: FAIL with `Cannot find module './health-checks' from 'src/composition/health-checks.spec.ts'`.

- [ ] **Step 3: Implement the composition root**

`v2/services/conversation/src/composition/rules.ts`:

```ts
import type { ConversationRules } from '../application/deps';
import type { ConversationEnv } from './config';

/** The env-tunable numbers (spec §7.3 "ayarlanabilir"; D159). */
export const rulesOf = (c: ConversationEnv): ConversationRules => ({
  tenantId: c.TENANT_ID,
  maxReplyDelayMs: { EMAIL: c.CONV_MAX_REPLY_DELAY_EMAIL_MS, WHATSAPP: c.CONV_MAX_REPLY_DELAY_WHATSAPP_MS, INSTAGRAM: c.CONV_MAX_REPLY_DELAY_INSTAGRAM_MS },
  firstContactCapPerHour: c.CONV_FIRST_CONTACT_CAP_PER_HOUR,
});
```


`v2/services/conversation/src/composition/health-checks.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { Metrics } from '@jeeta/contracts';
import type { Evaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import type { ConversationUseCases } from '../application/use-cases';
import type { PruneRetentionUseCase } from '../application/use-cases/prune-retention.use-case';

const CADENCE = 1_000;                 // the K1 catalog cadence of every conversation.* check (contracts §8.11, D230)
const TIMEOUT = 900;
const OUTBOUND_DOWN_MS = 900_000;
const ERASURE_DOWN_MS = 600_000;
const RETENTION_DOWN_MS = 172_800_000;  // 2 × the daily prune
const LAG_DOWN = 100;
const LAG_SAMPLES = 3;

const unknown = (o: { ok: false; error: string }): Evaluation => ({ state: 'unknown', detail: o.error, metrics: {}, ref: null });
const up = (metrics: Metrics): Evaluation => ({ state: 'up', detail: null, metrics, ref: null });

/** The service's own heartbeat checks, exactly the rows and metric keys of contracts §6.3(f); the standard
 *  conversation.{db,bus,outbox,jobs,clock-step} come from registerStandardChecks. Samplers do the IO at 1 s; the
 *  heartbeat only reads the registry's memory (spec §9.2). */
export function defineConversationChecks(registry: HealthRegistry, uc: ConversationUseCases, prune: PruneRetentionUseCase,
  clock: Clock, tenantId: string): void {
  registry.define({
    name: 'conversation.control', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'sampler', timeoutMs: TIMEOUT, sample: () => uc.stats.control(tenantId) },
    evaluate: (o: SampleOutcome<{ aiMode: string; sendsHalted: boolean }>) => (o.ok ? up({ aiMode: o.value.aiMode, sendsHalted: o.value.sendsHalted }) : unknown(o)),
  });
  registry.define({
    name: 'conversation.outbound', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'sampler', timeoutMs: TIMEOUT, sample: () => uc.stats.outbound(tenantId) },
    evaluate: (o) => {
      if (!o.ok) return unknown(o);
      const metrics = { oldestPendingOutboundAgeMs: o.value.oldestPendingOutboundAgeMs, unconfirmedOutbound: o.value.unconfirmedOutbound };
      return (o.value.oldestPendingOutboundAgeMs ?? 0) > OUTBOUND_DOWN_MS ? { state: 'down', detail: 'OUTBOUND_STUCK', metrics, ref: null } : up(metrics);
    },
  });
  registry.define({
    name: 'conversation.inbound', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'sampler', timeoutMs: TIMEOUT, sample: () => uc.stats.inbound(tenantId) },
    evaluate: (o) => (o.ok ? up({                                   // never down: the monitor's derived checks grade B5
      oldestUnansweredInboundAgeMs: o.value.oldestUnansweredInboundAgeMs, 'inboundPending.count': o.value.inboundPendingCount,
      'inboundPending.oldestAgeMs': o.value.inboundPendingOldestAgeMs, inboundWithoutReason: o.value.inboundWithoutReason,
      inboundWithoutReasonOldestAgeMs: o.value.inboundWithoutReasonOldestAgeMs, pausedConversations: o.value.pausedConversations,
      attentionOpen: o.value.attentionOpen, firstContactCapHits1h: o.value.firstContactCapHits1h,
    }) : unknown(o)),
  });
  let over = 0;
  registry.define({
    name: 'conversation.consumers', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'sampler', timeoutMs: TIMEOUT, sample: async () => {
      const lag = await uc.stats.consumerLag();
      over = lag !== null && lag > LAG_DOWN ? over + 1 : 0;
      return { lag, over };
    } },
    evaluate: (o) => {
      if (!o.ok) return unknown(o);
      if (o.value.lag === null) return { state: 'unknown', detail: 'BUS_UNAVAILABLE', metrics: { consumerLag: null }, ref: null };
      return o.value.over >= LAG_SAMPLES ? { state: 'down', detail: 'CONSUMER_LAG', metrics: { consumerLag: o.value.lag }, ref: null } : up({ consumerLag: o.value.lag });
    },
  });
  registry.define({
    name: 'conversation.erasure', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'sampler', timeoutMs: TIMEOUT, sample: () => uc.stats.erasure(tenantId) },
    evaluate: (o) => {
      if (!o.ok) return unknown(o);
      const metrics = { erasureUnconfirmed: o.value.count, erasureOldestUnconfirmedAgeMs: o.value.oldestAgeMs };
      return (o.value.oldestAgeMs ?? 0) > ERASURE_DOWN_MS ? { state: 'down', detail: 'ERASURE_UNCONFIRMED', metrics, ref: null } : up(metrics);
    },
  });
  const startedMs = clock.monotonicMs();
  registry.define({
    name: 'conversation.retention', tier: 'K1', readiness: false, cadenceMs: CADENCE,
    source: { kind: 'memory', read: () => clock.monotonicMs() - (prune.lastOkMs() ?? startedMs) },
    evaluate: (o) => {
      if (!o.ok) return unknown(o);
      const metrics = { lastOkAgeMs: Math.round(o.value) };
      return o.value > RETENTION_DOWN_MS ? { state: 'down', detail: 'PRUNE_OVERDUE', metrics, ref: null } : up(metrics);
    },
  });
}
```


`v2/services/conversation/src/composition/wiring.ts`:

```ts
import { hostname } from 'node:os';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler } from '@jeeta/kernel';
import type { BusSubscription, ConsumerSubscription, MessageBus } from '@jeeta/bus';
import { BusCommandClient, HeartbeatPublisher, OutboxRelay, createNatsBus } from '@jeeta/bus-nats';
import {
  JobRunner, OutboxEventSink, PgAuditLog, PgConsumedEvents, PgExclusiveLock, PgJobQueue, PgOutboxStore, PgProcessedCommands,
  PrismaUnitOfWork, pgPing, probeFreshPg,
} from '@jeeta/persistence-pg';
import {
  ClockStepDetector, GracefulShutdown, HealthRegistry, MetricsRegistry, ProcessWatchdog, createLogger, readSecretFile,
  readSecretFileBytes, registerStandardChecks, runWithContext, type Logger, type Ticker,
} from '@jeeta/platform';
import { parseKeyRing } from '@jeeta/crypto';
import type { ConversationDeps } from '../application/deps';
import type { UseCaseContext } from '../application/use-case-context';
import { buildUseCases, type ConversationUseCases } from '../application/use-cases';
import { PruneRetentionUseCase } from '../application/use-cases/prune-retention.use-case';
import { startConsumers } from '../adapters/inbound/bus/consumers';
import { registerConversationHandlers } from '../adapters/inbound/bus/handlers';
import { buildJobHandlers } from '../adapters/inbound/jobs/job-handlers';
import { startConversationTickers } from '../adapters/inbound/schedule/tickers';
import { BusAccountReader } from '../adapters/outbound/bus/account-reader.adapter';
import { SubscriptionsConsumerLag } from '../adapters/outbound/bus/consumer-lag.adapter';
import { BusControlKv } from '../adapters/outbound/bus/control-kv.adapter';
import { MailChannelGateway, PhoneChannelGateway, StaticGatewayRegistry } from '../adapters/outbound/channel/bus-channel.gateway';
import { RingAddressHasher } from '../adapters/outbound/crypto/address-hasher.adapter';
import { JsonLinesErasureFile } from '../adapters/outbound/fs/erasure-file.adapter';
import { PgChannelAccountRepository } from '../adapters/outbound/persistence/channel-account.pg';
import { PgContactRepository } from '../adapters/outbound/persistence/contact.pg';
import { PgConversationRepository } from '../adapters/outbound/persistence/conversation.pg';
import { PgErasureLogRepository } from '../adapters/outbound/persistence/erasure-log.pg';
import { createPrismaClient, type PrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { PgReplyProposalRepository } from '../adapters/outbound/persistence/reply-proposal.pg';
import { PgSettingsRepository } from '../adapters/outbound/persistence/settings.pg';
import { PgTurnRepository } from '../adapters/outbound/persistence/turn.pg';
import type { ConversationEnv } from './config';
import { defineConversationChecks } from './health-checks';
import { rulesOf } from './rules';

const SERVICE = 'conversation' as const;
/** While the database is down at start, the erasure re-apply is tried again this often. */
const REAPPLY_RETRY_MS = 5_000;

/** Tests swap the bus (InMemoryBus), the database client, the clock and the logger. */
export interface ConversationOverrides {
  bus?: MessageBus; probeFreshBus?: (timeoutMs: number) => Promise<boolean>;
  prisma?: PrismaClient; databaseUrl?: string; clock?: Clock; scheduler?: Scheduler; ids?: IdGenerator; logger?: Logger;
  /** The per-suite test schema the Prisma client is bound to (contracts §9.2, D82); production leaves it unset. */
  databaseSchema?: string;
}
export interface ConversationApp {
  deps: ConversationDeps; useCases: ConversationUseCases; registry: HealthRegistry; metrics: MetricsRegistry;
  watchdog: ProcessWatchdog; shutdown: GracefulShutdown; logger: Logger; startedAt: Date; prisma: PrismaClient; bus: MessageBus;
  /** samplers + heartbeat → reapply erasures (waits for the database) → RPC handlers → consumers → relay → jobs →
   *  tickers → watchdog. */
  start(): Promise<void>;
  /** The three shutdown phases in order (the GracefulShutdown steps call the same). */
  stop(): Promise<void>;
}

/** The composition root (contracts §3.5 "Composition order"): the only place that binds ports to adapters. */
export function configureConversationApp(config: ConversationEnv, o: ConversationOverrides = {}): ConversationApp {
  const logger = o.logger ?? createLogger({ service: SERVICE, version: config.APP_VERSION, level: config.LOG_LEVEL });
  const clock = o.clock ?? new SystemClock();
  const scheduler = o.scheduler ?? new RealScheduler();
  const ids = o.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const startedAt = clock.wallNow();
  const shutdown = new GracefulShutdown({ service: SERVICE, logger });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: SERVICE, clock, scheduler, clockStep });
  const metrics = new MetricsRegistry(SERVICE);
  const databaseUrl = o.databaseUrl ?? readSecretFile(config.DATABASE_URL_FILE);
  const prisma = o.prisma ?? createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX, ...(o.databaseSchema ? { schema: o.databaseSchema } : {}) });
  const nats = o.bus ? null : createNatsBus({
    service: SERVICE, instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE),
    tenantId: config.TENANT_ID, clock, ids, scheduler, logger, runInContext: (ctx, fn) => runWithContext(ctx, fn),
  });
  nats?.start();                                                  // never awaited: the service runs without NATS (D76)
  const bus: MessageBus = o.bus ?? (nats as MessageBus);
  const sleeper = new RealSleeper(scheduler);
  const commands = new BusCommandClient(bus, { tenantId: config.TENANT_ID, ids, clock, sleeper });
  const outboxStore = new PgOutboxStore(prisma);
  let relay: OutboxRelay | null = null;
  let runner: JobRunner | null = null;
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const audit = new PgAuditLog(prisma);
  const rules = rulesOf(config);
  const lag = new SubscriptionsConsumerLag();
  const deps: ConversationDeps = {
    clock, ids, rules, audit,
    uow: new PrismaUnitOfWork(prisma, { consumed, processed, clock }),
    events: new OutboxEventSink(outboxStore, { onAppended: () => relay?.wake() }),
    jobs: new PgJobQueue(prisma, { ids, clock, onEnqueued: () => runner?.wake() }),
    accounts: new PgChannelAccountRepository(prisma), contacts: new PgContactRepository(prisma),
    conversations: new PgConversationRepository(prisma), turns: new PgTurnRepository(prisma, rules.maxReplyDelayMs),
    proposals: new PgReplyProposalRepository(prisma), settings: new PgSettingsRepository(prisma), erasures: new PgErasureLogRepository(prisma),
    erasureFile: new JsonLinesErasureFile(config.CONV_ERASURE_LOG_FILE),
    hasher: new RingAddressHasher(parseKeyRing(readSecretFile(config.CONV_SECRET_KEYS_FILE))),
    control: new BusControlKv(bus),
    gateways: new StaticGatewayRegistry([
      new MailChannelGateway(commands, clock), new PhoneChannelGateway('WHATSAPP', commands, clock), new PhoneChannelGateway('INSTAGRAM', commands, clock),
    ]),
    accountReader: new BusAccountReader(commands, clock, ids),
    hops: bus,
  };
  const useCases = buildUseCases(deps, lag);
  const prune = new PruneRetentionUseCase({ consumed, processed, audit, clock });
  const { dbUp } = registerStandardChecks({
    service: SERVICE, registry, clockStep, bus, db: { ping: (t) => pgPing(prisma, t) },
    outbox: { stats: () => outboxStore.stats(clock.wallNow()) },
    jobs: { stats: () => (runner ? runner.sampleStats() : Promise.reject(new Error('job runner not started'))) },
  });
  defineConversationChecks(registry, useCases, prune, clock, config.TENANT_ID);
  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  const heartbeat = new HeartbeatPublisher({ bus, checks: () => registry.evaluateAll(), service: SERVICE, instance, version: config.APP_VERSION, startedAt, clock, scheduler });
  let handlers: BusSubscription[] = [];
  let consumers: ConsumerSubscription[] = [];
  let tickers: Ticker[] = [];

  const stopIntake = async (): Promise<void> => { await Promise.all([...handlers, ...consumers].map((s) => s.stop())); };
  const drain = async (): Promise<void> => { await Promise.all([relay?.stop(), runner?.stop(), ...tickers.map((t) => t.stop()), registry.stop()]); };
  const close = async (): Promise<void> => { heartbeat.stop(); clockStep.stop(); watchdog.stop(); await bus.close(); await prisma.$disconnect(); };
  shutdown.register({ name: 'conversation-intake', phase: 'stop-intake', run: stopIntake });
  shutdown.register({ name: 'conversation-workers', phase: 'drain', run: drain });
  shutdown.register({ name: 'conversation-close', phase: 'close', run: close });

  /** The erasure file is re-applied before any consumer runs (spec §10.4, D172). A database that is down at start is no
   *  reason to exit (spec §6.4: it would only make a crash loop): the start waits for it while the heartbeat already
   *  reports conversation.db. With the database up, a failure (a corrupt erasure file) stops the start: it must never
   *  forget an erasure. */
  const reapplyErasures = async (ctx: UseCaseContext): Promise<number> => {
    for (let attempt = 1; ; attempt++) {
      try {
        return await useCases.erasure.reapply(ctx);
      } catch (e) {
        if (registry.stateOf('conversation.db') === 'up') throw e;
        logger.warn('erasure re-apply waits for the database', { attempt });
        await sleeper.sleep(REAPPLY_RETRY_MS);
      }
    }
  };

  return {
    deps, useCases, registry, metrics, watchdog, shutdown, logger, startedAt, prisma, bus,
    async start() {
      clockStep.start();
      registry.start();                                           // samplers and heartbeat first: a slow start is visible
      heartbeat.start();
      const ctx: UseCaseContext = { tenantId: config.TENANT_ID, actor: { kind: 'system', id: 'conversation:erasure-reapply' }, correlationId: ids.next(), causationId: null };
      const reapplied = await reapplyErasures(ctx);               // before consuming events (spec §10.4, D172)
      if (reapplied > 0) logger.warn('erasures re-applied from the erasure log file', { reapplied });
      handlers = await registerConversationHandlers(bus, useCases);
      consumers = await startConsumers(bus, useCases, dbUp);
      for (const c of consumers) lag.add(c);
      relay = new OutboxRelay({ store: outboxStore, bus, clock, scheduler, logger });
      relay.start();
      runner = new JobRunner({ db: prisma, handlers: buildJobHandlers(useCases, ids), workerId: instance, clock, scheduler, logger });
      runner.start();
      tickers = startConversationTickers({
        uc: useCases, prune, lock: new PgExclusiveLock(prisma, { logger }), scheduler, clock, logger, ids,
        cfg: { tenantId: config.TENANT_ID, reconcileIntervalMs: config.CONV_RECONCILE_INTERVAL_MS, accountsSyncIntervalMs: config.CONV_ACCOUNTS_SYNC_INTERVAL_MS },
      });
      const r = relay; const j = runner;
      watchdog.registerLoop({ name: 'outbox-relay', cadenceMs: 250, lastProgressMs: () => r.lastProgressMs(), hasPendingWork: () => r.hasPendingWork(), rebuild: () => r.restart() });
      watchdog.registerLoop({ name: 'job-runner', cadenceMs: 1_000, lastProgressMs: () => j.lastProgressMs(), hasPendingWork: () => j.hasPendingWork(), rebuild: () => j.restart() });
      watchdog.registerLoop({ name: 'heartbeat', cadenceMs: 1_000, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });
      watchdog.registerDependency({ name: 'nats', connected: () => bus.status().connected, probeFresh: o.probeFreshBus ?? ((t) => nats?.probeFreshConnection(t) ?? Promise.resolve(false)) });
      watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf('conversation.db') === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });
      watchdog.start();
    },
    async stop() { await stopIntake(); await drain(); await close(); },
  };
}
```


`v2/services/conversation/src/composition/app.module.ts`:

```ts
import { Module, type Type } from '@nestjs/common';
import { PlatformModule } from '@jeeta/platform';
import type { ConversationApp } from './wiring';

/** NestJS only at the edge (spec §6.1): /health/live, /health/ready and /metrics on HTTP_PORT 4140. Every bus surface
 *  is registered by wiring.ts, not by Nest. */
export function conversationAppModule(app: ConversationApp, version: string): Type<unknown> {
  @Module({ imports: [PlatformModule.forRoot({ service: 'conversation', version, startedAt: app.startedAt, registry: app.registry, metrics: app.metrics, watchdog: app.watchdog })] })
  class ConversationAppModule {}
  return ConversationAppModule;
}
```


`v2/services/conversation/src/composition/main.ts`:

```ts
import 'reflect-metadata';
import { bootstrapService, loadConfig } from '@jeeta/platform';
import { ConversationEnvSchema } from './config';
import { conversationAppModule } from './app.module';
import { configureConversationApp } from './wiring';

async function main(): Promise<void> {
  const config = loadConfig(ConversationEnvSchema);              // the only process.env reader (spec §6.1)
  const app = configureConversationApp(config);
  await app.start();
  await bootstrapService({
    service: 'conversation', appModule: conversationAppModule(app, config.APP_VERSION), host: config.HTTP_HOST,
    port: config.HTTP_PORT, logger: app.logger, shutdown: app.shutdown, watchdog: app.watchdog,
  });
}

main().catch((e: unknown) => {
  console.error(e);
  process.exit(1);
});
```


`v2/services/conversation/src/composition/cli.ts`:

```ts
import { err, RealScheduler, SystemClock, UuidV7Generator, type Result } from '@jeeta/kernel';
import { createNatsBus } from '@jeeta/bus-nats';
import { OutboxEventSink, PgAuditLog, PgConsumedEvents, PgJobQueue, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createLogger, loadConfig, readSecretFile, readSecretFileBytes } from '@jeeta/platform';
import type { AppError } from '@jeeta/contracts';
import { AiModeUseCase } from '../application/use-cases/ai-mode.use-case';
import type { ControlKv } from '../application/ports';
import { BusControlKv } from '../adapters/outbound/bus/control-kv.adapter';
import { PgConversationRepository } from '../adapters/outbound/persistence/conversation.pg';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { PgSettingsRepository } from '../adapters/outbound/persistence/settings.pg';
import { PgTurnRepository } from '../adapters/outbound/persistence/turn.pg';
import { ConversationEnvSchema } from './config';
import { rulesOf } from './rules';

const NATS_WAIT_MS = 3_000;
const offline: ControlKv = {
  putSendsHalted: () => Promise.resolve(err<AppError>({ code: 'BUS_UNAVAILABLE', message: 'offline', retriable: true })),
  getSendsHalted: () => Promise.resolve(err<AppError>({ code: 'BUS_UNAVAILABLE', message: 'offline', retriable: true })),
  putAiMode: () => Promise.resolve(err<AppError>({ code: 'BUS_UNAVAILABLE', message: 'offline', retriable: true })),
};

/** `node dist/composition/cli.js restore-hold --reason <text>` (spec §12.6 step 2; D175): run by the restore step
 *  BEFORE the services start (`docker compose run --rm conversation node dist/composition/cli.js restore-hold --reason <text>`).
 *  One transaction: aiMode = RESTORE_HOLD, S12 with RESTORE_HOLD, ai-mode-changed in the outbox; then
 *  v2-control/aiMode best-effort (the service re-asserts it at start). Exit 0 (also when already held), 1 on error. */
export async function runCli(argv: readonly string[]): Promise<number> {
  const [command, flag, ...rest] = argv;
  if (command !== 'restore-hold' || flag !== '--reason' || rest.join(' ').trim() === '') {
    console.error('usage: cli.js restore-hold --reason <text>');
    return 2;
  }
  const reason = rest.join(' ').trim().slice(0, 200);
  const config = loadConfig(ConversationEnvSchema);
  const logger = createLogger({ service: 'conversation', version: config.APP_VERSION, level: config.LOG_LEVEL });
  const clock = new SystemClock();
  const scheduler = new RealScheduler();
  const ids = new UuidV7Generator(clock);
  const prisma = createPrismaClient(readSecretFile(config.DATABASE_URL_FILE), { max: 2 });
  const bus = createNatsBus({ service: 'conversation', instance: 'conversation:cli', servers: config.NATS_URL,
    nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE), tenantId: config.TENANT_ID, clock, ids, scheduler, logger, onClosed: () => undefined });
  bus.start();
  const connected = await Promise.race([bus.firstConnect().then(() => true), new Promise<boolean>((r) => { scheduler.setTimeout(() => r(false), NATS_WAIT_MS); })]);
  const store = new PgOutboxStore(prisma);
  const uc = new AiModeUseCase({
    uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
    settings: new PgSettingsRepository(prisma), conversations: new PgConversationRepository(prisma),
    turns: new PgTurnRepository(prisma, rulesOf(config).maxReplyDelayMs), events: new OutboxEventSink(store, {}),
    jobs: new PgJobQueue(prisma, { ids, clock }), audit: new PgAuditLog(prisma), ids, clock, control: connected ? new BusControlKv(bus) : offline,
  });
  let r: Result<unknown, AppError>;
  try {
    r = await uc.restoreHold(reason, { tenantId: config.TENANT_ID, actor: { kind: 'system', id: 'conversation:cli' }, correlationId: ids.next(), causationId: null });
  } catch (e) {
    logger.error('restore-hold failed', { err: e });
    r = err({ code: 'COMMON_DB_UNAVAILABLE', message: 'database error', retriable: true });
  } finally {
    await bus.close().catch(() => undefined);
    await prisma.$disconnect();
  }
  if (!r.ok) { logger.error('restore-hold failed', { code: r.error.code }); return 1; }
  logger.info('restore-hold done', { result: r.value as Record<string, unknown>, kvWritten: connected });
  return 0;
}

if (require.main === module) {
  void runCli(process.argv.slice(2)).then((code) => process.exit(code));
}
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/composition`
Expected: PASS, 2 suites (health-checks 1 test, config 2 tests).

Run: `pnpm typecheck && pnpm build`
Expected: exit 0, and `services/conversation/dist/composition/main.js` and `dist/composition/cli.js` exist.

- [ ] **Step 5: Image, env template and compose block**

`v2/services/conversation/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# Build from the v2 root:
#   docker build -f services/conversation/Dockerfile --target runtime -t jeeta-v2/conversation:<tag> .
#   docker build -f services/conversation/Dockerfile --target migrate -t jeeta-v2/conversation-migrate:<tag> .
# contracts §11 b.10 with two changes: (1) the `manifests` stage copies EVERY workspace package.json, because pnpm 12
# refuses `install --frozen-lockfile` when a lockfile importer's package.json is missing; (2) only this service and the
# libraries it references are generated and compiled (the root build would need every service's Prisma client).
ARG NODE_IMAGE=node:24.21.0-bookworm-slim

FROM ${NODE_IMAGE} AS manifests
WORKDIR /src
COPY . .
RUN mkdir -p /m && cp package.json pnpm-workspace.yaml pnpm-lock.yaml /m/ \
 && find . -name package.json -not -path '*/node_modules/*' -not -path './package.json' \
    | while read -r f; do mkdir -p "/m/$(dirname "$f")" && cp "$f" "/m/$f"; done

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
# bookworm-slim has no libssl: without it Prisma's postinstall picks the openssl-1.1.x schema engine
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
WORKDIR /w
# Optional build secret for networks behind a TLS-inspecting proxy:
#   docker build --secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt ...
COPY --from=manifests /m/ ./
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm --version \
 && pnpm install --frozen-lockfile
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && pnpm --filter @jeeta/conversation exec prisma generate --config prisma.config.ts \
 && pnpm exec tsc -b services/conversation/tsconfig.build.json \
 && pnpm --filter @jeeta/conversation --prod deploy /out \
 && pnpm --filter @jeeta/conversation deploy /out-migrate

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
EXPOSE 4140
# exec form: node is PID 1 and receives SIGTERM itself (main.ts → bootstrapService handles it and exits 0).
# The restore-hold entry point (spec §12.6) runs in this image: `node dist/composition/cli.js restore-hold --reason <text>`.
CMD ["node", "dist/composition/main.js"]

# One-shot migration image (compose: conversation-migrate, `service_completed_successfully` before conversation).
FROM ${NODE_IMAGE} AS migrate
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
ENV CHECKPOINT_DISABLE=1
WORKDIR /app
COPY --from=build --chown=node:node /out-migrate ./
USER node
CMD ["node_modules/.bin/prisma", "migrate", "deploy", "--config", "prisma.config.ts"]
```


`v2/deploy/env/conversation.env.example`:

```text
# Template of deploy/env/conversation.env (compose `env_file`, contracts §9.5). Keys = ConversationEnvSchema minus the
# *_FILE keys compose sets in `environment:` (NATS_NKEY_SEED_FILE, DATABASE_URL_FILE, CONV_SECRET_KEYS_FILE).
# No secret belongs in this file: secrets are files under /run/secrets (spec §10.2).
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=conversation-1
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
NATS_URL=nats://nats:4222
DB_POOL_MAX=5
HTTP_PORT=4140
CONV_ERASURE_LOG_FILE=/var/lib/jeeta/conversation/erasure-log.jsonl
CONV_MAX_REPLY_DELAY_EMAIL_MS=14400000
CONV_MAX_REPLY_DELAY_WHATSAPP_MS=3600000
CONV_MAX_REPLY_DELAY_INSTAGRAM_MS=3600000
CONV_FIRST_CONTACT_CAP_PER_HOUR=10
CONV_RECONCILE_INTERVAL_MS=10000
CONV_ACCOUNTS_SYNC_INTERVAL_MS=60000
```


In `v2/deploy/compose/compose.yaml` (created by plan 01b), add these three entries under `secrets:`, next to the other services' secrets. The host files are owned by uid 10140 with mode 0400 (spec §10.2, D61):

```yaml
  conversation_nats_seed: { file: /etc/jeeta/secrets/conversation/nats_seed }
  conversation_database_url: { file: /etc/jeeta/secrets/conversation/database_url }
  conversation_secret_keys: { file: /etc/jeeta/secrets/conversation/secret_keys }
```

Then add these two services under `services:`. They follow the contracts §9.5 template literally, with the conversation row of its table (user 10140, port 4140, 25 s grace, the bind mount for `CONV_ERASURE_LOG_FILE`). Keep the image references in the form the file already uses for its other services. The §9.5 form is `ghcr.io/<owner>/jeeta-v2-<svc>@sha256:<digest>`, filled in by plan 10's release step (§9.6).

```yaml
  conversation:
    image: ghcr.io/<owner>/jeeta-v2-conversation@sha256:<digest>          # §9.6; never a bare tag
    user: "10140:10140"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 25s                                        # SHUTDOWN_BUDGET_MS.conversation + STOP_GRACE_EXTRA_MS
    env_file: ../env/conversation.env                             # keys = ConversationEnvSchema minus the *_FILE keys below (fitness rule 10)
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
      DATABASE_URL_FILE: /run/secrets/database_url
      CONV_SECRET_KEYS_FILE: /run/secrets/secret_keys
    secrets:
      - { source: conversation_nats_seed, target: nats_seed }
      - { source: conversation_database_url, target: database_url }
      - { source: conversation_secret_keys, target: secret_keys }
    volumes:
      - { type: bind, source: /var/lib/jeeta/conversation, target: /var/lib/jeeta/conversation }   # CONV_ERASURE_LOG_FILE
    tmpfs: ["/tmp:size=64m,mode=1777"]
    networks: [jeeta-v2]
    ports: ["127.0.0.1:4140:4140"]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }   # spec §9.7: 5 × 20 MB per service
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4140/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      conversation-migrate: { condition: service_completed_successfully }
      nats-provision: { condition: service_completed_successfully }
  conversation-migrate:
    image: ghcr.io/<owner>/jeeta-v2-conversation-migrate@sha256:<digest>  # the `migrate` target of §11 b.10
    user: "10140:10140"
    read_only: true
    restart: "no"
    environment: { DATABASE_URL_FILE: /run/secrets/database_url }
    secrets: [{ source: conversation_database_url, target: database_url }]
    networks: [jeeta-v2]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    depends_on: { postgres: { condition: service_healthy } }
```

Run (from `v2/`): `cp deploy/env/conversation.env.example deploy/env/conversation.env && docker compose -f deploy/compose/compose.yaml config --quiet; echo "exit=$?"; rm deploy/env/conversation.env`
Expected: `exit=0`. The block was validated this way with Docker Compose v5.1.3 while this plan was written.

Run (from `v2/`, about 3 min each):

```bash
docker build -f services/conversation/Dockerfile --target runtime -t jeeta-v2/conversation:dev .
docker build -f services/conversation/Dockerfile --target migrate -t jeeta-v2/conversation-migrate:dev .
docker run --rm jeeta-v2/conversation:dev node -e "require('./dist/composition/cli.js')" ; echo "exit=$?"
```

Expected:
- both builds succeed;
- the last command prints nothing and `exit=0` (the module loads; `runCli` only runs as the main module);
- behind a TLS-inspecting proxy, add `--secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt` to both builds.

**Manual check on the machine (owner, after plan 10 has set up the host).** It needs the real secrets, so CI cannot run it:
1. `sudo install -d -o 10140 -g 10140 -m 0750 /var/lib/jeeta/conversation`.
2. Create the three secret files under `/etc/jeeta/secrets/conversation/`, owned by 10140 with mode 0400:
   - the NATS seed from the provisioning step;
   - `postgresql://v2_conversation:<pw>@postgres:5432/v2_conversation`;
   - a key ring line `k1:<base64 of 32 random bytes>`.
3. `docker compose -p jeeta-v2 up -d conversation`. Then `curl -s http://127.0.0.1:4140/health/ready` must print a JSON body with `"status":"up"`.
4. `docker compose -p jeeta-v2 logs conversation | tail` shows no `error`.
5. `docker compose -p jeeta-v2 stop conversation` exits within 25 s, and the log shows the three shutdown phases.

- [ ] **Step 6: Commit**

```bash
git add v2/services/conversation/src/composition v2/services/conversation/Dockerfile v2/deploy/env/conversation.env.example v2/deploy/compose/compose.yaml
git commit -m "feat(v2-conversation): composition root, heartbeat checks, restore-hold CLI, image and compose"
```

### Task 15: Host CLI `jeeta stop-all` and the global-stop runbook

**Files:**
- Create: `v2/deploy/jeeta/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`
- Create: `v2/deploy/jeeta/src/stop-all.ts`, `v2/deploy/jeeta/src/cli.ts`
- Create: `v2/docs/runbooks/global-stop.md`
- Modify: `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs`
- Test: `v2/deploy/jeeta/src/stop-all.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `@jeeta/bus-nats` (contracts §3.3, D79): `breakglassStop({ servers, nkeySeed, tenantId, reason, clock, ids, logger, commandTimeoutMs?, connectTimeoutMs? }): Promise<BreakglassResult>`, with `type BreakglassResult = { result: 'COMMAND_ACCEPTED' } | { result: 'KV_WRITTEN'; revision: number } | { result: 'BUS_DOWN' }`.
  - plan 01b, `@jeeta/platform`: `readSecretFileBytes(path)` (refuses a group- or world-readable file), `createLogger`.
  - plan 01a: `SystemClock`, `UuidV7Generator` (`@jeeta/kernel`); `DEFAULT_TENANT_ID` (`@jeeta/contracts`).
  - Node `child_process.execFile` (argument arrays, never a shell).
- Produces:
  - package `@jeeta/jeeta-cli` with bin `jeeta` (C07-5);
  - `stopAll(reason, deps: StopAllDeps): Promise<StopAllOutcome>`, with `StopAllOutcome = 'HALTED_BY_CONVERSATION' | 'HALTED_IN_KV' | 'SENDERS_STOPPED' | 'FAILED'`;
  - `LOCAL_STOPS`;
  - `main(argv): Promise<number>`.

Spec §6.3 "Acil durum kullanıcısı", §7.3 "Genel durdurma", §8.5:
1. The CLI connects as user `breakglass` with the root-only seed `/etc/jeeta/breakglass.nk` (0400). It sends `v2.conversation.cmd.global-stop` with key `breakglass:<UUIDv7>`.
2. When the service gives no ok reply within 5 s, the CLI writes `v2-control.sendsHalted` itself. The service adopts that halt on its next `control-sync` (Task 9).
3. Without NATS it stops the mail container and the phone unit itself.
4. It never resumes.

The bus side of steps 1–2 is plan 01b's `breakglassStop`; this package is the thin host wrapper around it.

- [ ] **Step 1: Write the failing test**

`v2/deploy/jeeta/src/stop-all.spec.ts`:

```ts
import { LOCAL_STOPS, stopAll, type StopAllDeps } from './stop-all';

const deps = (result: Awaited<ReturnType<StopAllDeps['breakglass']>>, exit = 0) => {
  const runs: Array<{ file: string; args: readonly string[] }> = [];
  const lines: string[] = [];
  const d: StopAllDeps = {
    breakglass: () => Promise.resolve(result),
    run: (file, args) => { runs.push({ file, args }); return Promise.resolve(exit); },
    print: (l) => lines.push(l),
  };
  return { d, runs, lines };
};

describe('jeeta stop-all (spec §6.3 "Acil durum kullanıcısı", §8.5)', () => {
  it('stops through the conversation when it answers, touching nothing locally', async () => {
    const { d, runs } = deps({ result: 'COMMAND_ACCEPTED' });
    expect(await stopAll('yangın', d)).toBe('HALTED_BY_CONVERSATION');
    expect(runs).toEqual([]);
  });
  it('reports the direct KV write when the conversation is silent', async () => {
    const { d, lines } = deps({ result: 'KV_WRITTEN', revision: 7 });
    expect(await stopAll('yangın', d)).toBe('HALTED_IN_KV');
    expect(lines[0]).toContain('revision 7');
  });
  it('without NATS stops the mail container and the phone unit with argument arrays (no shell)', async () => {
    const { d, runs } = deps({ result: 'BUS_DOWN' });
    expect(await stopAll('yangın', d)).toBe('SENDERS_STOPPED');
    expect(runs).toEqual(LOCAL_STOPS.map((s) => ({ file: s.file, args: s.args })));
    expect(runs.every((r) => !r.args.join(' ').includes(';'))).toBe(true);
  });
  it('fails (exit 1 in the CLI) when a local stop fails', async () => {
    const { d } = deps({ result: 'BUS_DOWN' }, 1);
    expect(await stopAll('yangın', d)).toBe('FAILED');
  });
});
```


- [ ] **Step 2: Create the package shell and see the test fail**

`v2/deploy/jeeta/package.json`:

```json
{
  "name": "@jeeta/jeeta-cli",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/cli.js",
  "bin": {
    "jeeta": "./dist/cli.js"
  },
  "files": ["dist"],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/platform": "workspace:*"
  }
}
```


`v2/deploy/jeeta/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/jeeta-cli.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```


`v2/deploy/jeeta/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"]
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```


`v2/deploy/jeeta/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'jeeta-cli',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```


Register the package:
- In `v2/pnpm-workspace.yaml`, add `  - deploy/jeeta` under `packages:`, after `  - tools/*`. `deploy/*` is not a glob on purpose: the other directories under `deploy/` are not packages.
- In `v2/tsconfig.json`, add `{ "path": "deploy/jeeta" }` to `references`.
- In `v2/tsconfig.build.json`, add `{ "path": "deploy/jeeta/tsconfig.build.json" }`.
- In `v2/tools/check-catalog.cjs`, add the package to the scanned list, right after the `'deploy/nats'` entry plan 01b put there (Task 13 of 01b). Before:

```js
const dirs = ['.', 'deploy/nats', ...['libs', 'services', 'tools', 'tests'].flatMap((d) =>
```

after:

```js
const dirs = ['.', 'deploy/nats', 'deploy/jeeta', ...['libs', 'services', 'tools', 'tests'].flatMap((d) =>
```

`deploy` is never added as a whole directory: like `pnpm-workspace.yaml`, the list names each package under `deploy/` on its own. If another plan has already inserted its own `'deploy/<package>'` entry after `'deploy/nats'`, keep it and insert `'deploy/jeeta'` directly after `'deploy/nats'`.

Run: `pnpm install && pnpm --filter @jeeta/jeeta-cli test`
Expected: FAIL with `Cannot find module './stop-all' from 'src/stop-all.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/jeeta/src/stop-all.ts`:

```ts
import type { BreakglassResult } from '@jeeta/bus-nats';

/** What `jeeta stop-all` needs from the machine; the real ones are in cli.ts, the tests pass fakes. */
export interface StopAllDeps {
  /** breakglassStop of @jeeta/bus-nats with the root-only breakglass nkey (spec §6.3 "Acil durum kullanıcısı"). */
  breakglass(reason: string): Promise<BreakglassResult>;
  /** Runs one program with an argument array (never a shell); resolves the exit code. */
  run(file: string, args: readonly string[]): Promise<number>;
  print(line: string): void;
}
export type StopAllOutcome = 'HALTED_BY_CONVERSATION' | 'HALTED_IN_KV' | 'SENDERS_STOPPED' | 'FAILED';

/** The local senders when NATS itself is down (spec §7.3 "NATS de yoksa posta konteynerini ve telefon birimini durdurur"). */
export const LOCAL_STOPS: ReadonlyArray<{ file: string; args: readonly string[]; what: string }> = [
  { file: 'docker', args: ['compose', '-p', 'jeeta-v2', 'stop', 'mail'], what: 'mail container' },
  { file: 'systemctl', args: ['stop', 'jeeta-phone'], what: 'jeeta-phone unit' },
];

/** `jeeta stop-all --reason <text>` (spec §8.5, D79): global-stop as breakglass; no reply in 5 s → write
 *  v2-control.sendsHalted directly; no NATS → stop the mail container and the phone unit. It never resumes. */
export async function stopAll(reason: string, deps: StopAllDeps): Promise<StopAllOutcome> {
  const r = await deps.breakglass(reason);
  if (r.result === 'COMMAND_ACCEPTED') { deps.print('sends halted: v2.conversation.cmd.global-stop accepted'); return 'HALTED_BY_CONVERSATION'; }
  if (r.result === 'KV_WRITTEN') { deps.print(`sends halted: conversation did not answer; v2-control.sendsHalted written (revision ${r.revision})`); return 'HALTED_IN_KV'; }
  deps.print('NATS unreachable: stopping the senders on this machine');
  let failed = 0;
  for (const s of LOCAL_STOPS) {
    const code = await deps.run(s.file, s.args);
    deps.print(`${code === 0 ? 'stopped' : 'FAILED to stop'}: ${s.what} (exit ${code})`);
    if (code !== 0) failed++;
  }
  return failed === 0 ? 'SENDERS_STOPPED' : 'FAILED';
}
```


`v2/deploy/jeeta/src/cli.ts`:

```ts
#!/usr/bin/env node
import { execFile } from 'node:child_process';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { breakglassStop } from '@jeeta/bus-nats';
import { createLogger, readSecretFileBytes } from '@jeeta/platform';
import { stopAll } from './stop-all';

const USAGE = 'usage: jeeta stop-all --reason <text> [--nats-url nats://127.0.0.1:4222] [--seed-file /etc/jeeta/breakglass.nk]';

function option(args: string[], name: string, fallback: string): string {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] !== undefined ? (args[i + 1] as string) : fallback;
}

/** Host CLI `jeeta` (spec §5.2 deploy/). Only `stop-all` exists; it is run as root (the breakglass seed is 0400 root). */
export async function main(argv: string[]): Promise<number> {
  const [command, ...args] = argv;
  const reason = option(args, '--reason', '').trim();
  if (command !== 'stop-all' || reason === '') { console.error(USAGE); return 2; }
  const clock = new SystemClock();
  const logger = createLogger({ service: 'conversation', version: 'jeeta-cli', level: 'warn' });
  const seed = readSecretFileBytes(option(args, '--seed-file', '/etc/jeeta/breakglass.nk'));
  const outcome = await stopAll(reason.slice(0, 200), {
    breakglass: (r) => breakglassStop({ servers: option(args, '--nats-url', 'nats://127.0.0.1:4222'), nkeySeed: seed, tenantId: DEFAULT_TENANT_ID,
      reason: r, clock, ids: new UuidV7Generator(clock), logger, commandTimeoutMs: 5_000, connectTimeoutMs: 3_000 }),
    run: (file, a) => new Promise((resolve) => { execFile(file, [...a], { timeout: 60_000 }, (e) => resolve(e ? (typeof e.code === 'number' ? e.code : 1) : 0)); }),
    print: (line) => console.log(line),
  });
  return outcome === 'FAILED' ? 1 : 0;
}

if (require.main === module) {
  // An unreadable seed file (missing, not 0400) or any other failure is exit 1, never an unhandled rejection.
  void main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e: unknown) => { console.error(`jeeta stop-all FAILED: ${e instanceof Error ? e.message : String(e)}`); process.exit(1); },
  );
}
```


- [ ] **Step 4: Run it and see it pass; write the runbook**

Run: `pnpm --filter @jeeta/jeeta-cli test && pnpm check:catalog && pnpm typecheck && pnpm build`
Expected: PASS, 4 tests; `catalog check OK (<n> package.json files)`; both type-check and build exit 0; `deploy/jeeta/dist/cli.js` exists.

Run: `node deploy/jeeta/dist/cli.js; echo "exit=$?"`
Expected: `usage: jeeta stop-all --reason <text> [--nats-url nats://127.0.0.1:4222] [--seed-file /etc/jeeta/breakglass.nk]` on stderr and `exit=2`.

The runbook (spec §12.8 "genel durdurma (konsoldan ve makineden)"):

`v2/docs/runbooks/global-stop.md`:

````markdown
# Runbook: stop every send (global stop) and the restore hold

Spec §8.5, §6.3 "Acil durum kullanıcısı", §12.6. Owner: the operator on the machine.

## 1. From the console (normal case)

Press **"gönderimleri durdur"**. The console sends `v2.conversation.cmd.global-stop`. Within one second:

- `settings.sendsHalted = true` is committed and `v2-control/sendsHalted` is written before the reply;
- every channel gateway refuses the irreversible step (send-permit answers `deny SENDS_HALTED`, the gateways read the key);
- job `conversation.cancel-pending-ai {all, SENDS_HALTED}` cancels the AI turns that are still `PENDING`;
- new inbound turns are stored with `noReply = SENDS_HALTED` (nothing is lost; they wait).

Resume: **"gönderimleri sürdür"** (step-up). It writes `sendsHalted = false`, emits `sends-resumed` and re-triggers the
turns that waited only for this (job `conversation.retrigger {SENDS_HALTED}`).

## 2. From the machine: `jeeta stop-all`

When the console or the gateway is unreachable. Run as root (the breakglass seed `/etc/jeeta/breakglass.nk` is root, 0400):

```bash
sudo jeeta stop-all --reason "<why, ids only>"
# the same from a built v2 checkout (before plan 10 installs `jeeta` on root's PATH), run in v2/:
sudo node deploy/jeeta/dist/cli.js stop-all --reason "<why, ids only>"
```

Options: `--nats-url` (default `nats://127.0.0.1:4222`), `--seed-file` (default `/etc/jeeta/breakglass.nk`).

The output's first line says what happened:

| Output | Meaning | Exit |
|---|---|---|
| `sends halted: v2.conversation.cmd.global-stop accepted` | the conversation service stopped the sends itself | 0 |
| `sends halted: conversation did not answer; v2-control.sendsHalted written (revision N)` | the service did not answer in 5 s; the CLI wrote the control key; the gateways stop, and the service adopts the halt on its next control-sync (≤ 5 s after it is back) | 0 |
| `NATS unreachable: stopping the senders on this machine` followed by `stopped: mail container`, `stopped: jeeta-phone unit` | no broker: the CLI stopped `docker compose -p jeeta-v2 stop mail` and `systemctl stop jeeta-phone` | 0 |
| a line starting `FAILED to stop` | one of the local stops failed: stop that sender by hand | 1 |
| `jeeta stop-all FAILED: <reason>` on stderr | the CLI could not run (for example the seed file is missing or not mode 0400): nothing was halted, stop the senders by hand | 1 |
| `usage: jeeta stop-all --reason <text> [--nats-url nats://127.0.0.1:4222] [--seed-file /etc/jeeta/breakglass.nk]` | `--reason` missing or empty | 2 |

`jeeta stop-all` never resumes. Resuming is always the console's step-up "gönderimleri sürdür". After a `NATS unreachable`
stop, start the senders again with `docker compose -p jeeta-v2 start mail` and `systemctl start jeeta-phone` only after
the console shows `sendsHalted = true` (so they come back halted).

## 3. Restore hold (spec §12.6 step 2)

After a restore and before the services start, put the AI on hold so no restored turn is answered automatically:

```bash
docker compose -p jeeta-v2 run --rm conversation node dist/composition/cli.js restore-hold --reason "restore <date>"
```

Exit 0: `aiMode = RESTORE_HOLD`, every unanswered turn carries `RESTORE_HOLD`, `ai-mode-changed` is in the outbox.
Exit 1: database error (nothing changed). Exit 2: usage. Undo: the console's step-up "AI'ı aç" (`enable-ai`); the turns
that waited for `RESTORE_HOLD` stay with an operator ("insan bekliyor") and are not re-triggered.

## 4. Checks after any stop

- Console: the "gönderimler durduruldu" banner and the heartbeat field `sendsHalted = true` (`conversation.control`).
- `conversation.outbound.oldestPendingOutboundAgeMs` does not grow: no turn is waiting on a channel.
````


**Manual check on the machine (owner; needs the real breakglass seed and a running stack).**
1. With the stack up, run `sudo node deploy/jeeta/dist/cli.js stop-all --reason "drill"` from a built checkout. Expected first line: `sends halted: v2.conversation.cmd.global-stop accepted`, exit 0. The console shows the halt banner.
2. `docker compose -p jeeta-v2 stop conversation`, then the same command again. Expected: `sends halted: conversation did not answer; v2-control.sendsHalted written (revision <n>)`.
3. `docker compose -p jeeta-v2 start conversation`. Within 5 s its heartbeat `conversation.control` shows `sendsHalted: true` (adopted).
4. Resume from the console with step-up only.

- [ ] **Step 5: Commit**

```bash
git add v2/deploy/jeeta v2/docs/runbooks/global-stop.md v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tsconfig.json v2/tsconfig.build.json v2/tools/check-catalog.cjs
git commit -m "feat(v2-deploy): jeeta stop-all host CLI and the global-stop runbook"
```

### Task 16: The service's architecture-fitness test

**Files:**
- Test: `v2/services/conversation/test/arch/conversation.arch.spec.ts`

**Interfaces:**
- Consumes, from plans 01a/01c, `@jeeta/test-kit` (contracts §3.8):
  - `walkFiles(root, opts?: { extensions?; ignore? }): string[]`;
  - `importsOf(file): Array<{ specifier: string; typeOnly: boolean }>`;
  - `assertNoPattern({ files, patterns, reason, exemptions? })`;
  - `assertTenantScopedQueries({ root, delegates, exemptions? })`;
  - `assertMigrationPairs(migrationsDir)`.
- Produces: the unit-lane test `conversation architecture`. The repo-wide detectors of `v2/tools/arch` (plan 01c, `pnpm arch:test`) and `pnpm arch` (dependency-cruiser) run over this service too.

The rules pinned here (spec §6.1, §13.2):

| Rule | What is checked |
|---|---|
| 1 | `src/domain` and `src/application` import only relative paths, `@jeeta/kernel`, `@jeeta/contracts`, `@jeeta/bus` and `@jeeta/persistence`. `src/domain` imports neither `application/` nor `adapters/`. |
| 2 | The core uses no `process.env`, `Date.now()`, `new Date()`, `setTimeout` or `setInterval`. |
| 9 | The core never branches on `transport`; it reads capabilities only. |
| 6 | Every SQL statement under `src/adapters/outbound/persistence` that names a table names `tenantId` in the literal of its `$queryRawUnsafe` / `$executeRawUnsafe` call, typed or not (that is what plan 01c's detector reads, contracts §3.8). No exemption: S1 `SELECT now()` in `sql.ts` names no table, so it is not a finding (C07-9), and an exemption that silences no site is itself rejected. |
| 7 | Every migration directory has both halves. |
| 10 | `deploy/env/conversation.env.example` holds exactly the schema keys minus the three `*_FILE` keys that compose sets in `environment:` (contracts §9.5). The test checks that set directly: §3.8 declares `assertEnvParity` as "the same set", which contradicts §9.5 (reported under spec problems). |
| (audit) | No audit detail and no event detail written by the core carries `text`, `body` or `address` (spec §10.1: ids and codes only). |

- [ ] **Step 1: Write the test**

`v2/services/conversation/test/arch/conversation.arch.spec.ts`:

```ts
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { assertMigrationPairs, assertNoPattern, assertTenantScopedQueries, importsOf, walkFiles } from '@jeeta/test-kit';
import { ConversationEnvSchema } from '../../src/composition/config';

const SVC = join(__dirname, '../..');
const core = walkFiles(join(SVC, 'src'), { extensions: ['.ts'], ignore: [/\.spec\.ts$/, /\/adapters\//, /\/composition\//] });

/** The conversation's own fitness tests (spec §6.1, §13.2); the repo-wide detectors of v2/tools/arch run too. */
describe('conversation architecture', () => {
  it('rule 1: domain/ and application/ import only their own layers, @jeeta/kernel, @jeeta/contracts, @jeeta/bus, @jeeta/persistence', () => {
    const allowed = /^(\.{1,2}\/|@jeeta\/(kernel|contracts|bus|persistence)$)/;
    const bad = core.flatMap((f) => importsOf(f).filter((i) => !allowed.test(i.specifier)).map((i) => `${f}: ${i.specifier}`));
    expect(bad).toEqual([]);
    const upward = walkFiles(join(SVC, 'src/domain'), { extensions: ['.ts'] })
      .flatMap((f) => importsOf(f).filter((i) => i.specifier.includes('/application/') || i.specifier.includes('/adapters/')).map((i) => `${f}: ${i.specifier}`));
    expect(upward).toEqual([]);
  });
  it('rule 2: no clock, env or timer in the core', () => {
    assertNoPattern({ files: core, patterns: [/\bprocess\.env\b/, /\bDate\.now\(/, /new Date\(\)/, /\bsetTimeout\(/, /\bsetInterval\(/], reason: 'use the Clock / Scheduler / Sleeper ports' });
  });
  it('rule 9: the core never branches on the channel transport (capabilities only)', () => {
    assertNoPattern({ files: core, patterns: [/\.transport\s*[!=]==/, /case\s+'(smtp-imap|phone|meta-cloud-api)'/, /transport\s*\)\s*\{/], reason: 'spec §13.2 rule 9' });
  });
  it('rule 6: every SQL statement of the persistence adapters is tenant-scoped', () => {
    // No exemption (C07-9): S1 `SELECT now()` in sql.ts names no table, so the detector does not flag it (contracts §3.8).
    assertTenantScopedQueries({ root: join(SVC, 'src/adapters/outbound/persistence'), delegates: [] });
  });
  it('rule 7: both halves in every migration directory', () => {
    assertMigrationPairs(join(SVC, 'prisma/migrations'));
  });
  it('rule 10: deploy/env/conversation.env.example holds the schema keys minus the *_FILE keys compose sets (contracts §9.5)', () => {
    const composeSet = ['NATS_NKEY_SEED_FILE', 'DATABASE_URL_FILE', 'CONV_SECRET_KEYS_FILE'];
    const template = readFileSync(join(SVC, '../../deploy/env/conversation.env.example'), 'utf8').split('\n')
      .map((l) => /^([A-Z][A-Z0-9_]*)=/.exec(l)?.[1]).filter((k): k is string => k !== undefined).sort();
    const schema = Object.keys(ConversationEnvSchema.shape).filter((k) => !composeSet.includes(k)).sort();
    expect(template).toEqual(schema);
  });
  it('the core never reads customer text into a log, an event or the audit detail it does not own', () => {
    const emits = walkFiles(join(SVC, 'src/application'), { extensions: ['.ts'], ignore: [/\.spec\.ts$/] });
    assertNoPattern({ files: emits, patterns: [/audit\([^)]*\btext\b/, /detail:\s*\{[^}]*\b(text|body|address)\b/], reason: 'audit rows carry ids and codes only (spec §10.1)' });
  });
});
```


- [ ] **Step 2: Prove each rule fails when broken, then restore**

Each check must fail on a deliberate violation before it is trusted. Run every probe from `v2/`, and remove each probe line again before the next one.

1. Append `export const leak = process.env['X'];` to `services/conversation/src/domain/views/list-cursor.ts`. Run `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs test/arch`. Expected: FAIL in "rule 2", and (because of the `process` global) also in `pnpm lint`.
2. Add `import '@jeeta/persistence-pg';` at the top of `services/conversation/src/application/emit.ts`. Expected: FAIL in "rule 1".
3. In `services/conversation/src/adapters/outbound/persistence/settings.pg.ts`, add a method `bad(): Promise<unknown> { return this.db.$queryRawUnsafe('SELECT "aiMode" FROM "settings"'); }`. Expected: FAIL in "rule 6".
4. Add `FOO=1` to `deploy/env/conversation.env.example`. Expected: FAIL in "rule 10" with `FOO` in the received list.

After the four probes, `git status --short` must show no change outside `services/conversation/test/arch/`.

- [ ] **Step 3: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs test/arch && pnpm arch && pnpm lint`
Expected: PASS, 7 tests; `pnpm arch` reports no violation; `pnpm lint` exits 0.

- [ ] **Step 4: Commit**

```bash
git add v2/services/conversation/test/arch
git commit -m "test(v2-conversation): architecture fitness rules of the service"
```

### Task 17: Component test — the three takeover races × 100, global stop ≤ 1 s, single opt-out acknowledgement (real Postgres)

**Files:**
- Create: `v2/services/conversation/test/support/fake-mail-service.ts`
- Test: `v2/services/conversation/test/component/takeover-races.component.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/test-kit` (contracts §3.8, its "doubles" re-exports): `InMemoryBus`, `BusCommandClient`, `InMemoryBusNetwork`, `FakeClock`, `SequenceIdGenerator`, `startPostgres`, `createTestSchema`;
  - from `@jeeta/platform`: `loadConfig(schema, env)`;
  - Task 14: `configureConversationApp(config, { bus, databaseUrl, databaseSchema, clock, scheduler, ids })`; the `ConversationApp` fields `useCases`, `deps`, `prisma`.
- Produces: `FakeMailService(network, clock, ids)`, the mail channel as the conversation sees it on the bus, minus SMTP:
  - `start()` serves `v2.mail.cmd.send` (a new row is `QUEUED`; a retry with a higher `attemptNo` re-queues a retriable failure), `v2.mail.cmd.cancel-send` (drops a `QUEUED` row; an unknown turn gets a tombstone), `v2.mail.q.send-status` and `v2.mail.q.mailboxes`;
  - `transmit(turnId, fail?): Promise<SendOutcome | null>` is the point of no return. It asks `v2.conversation.q.send-permit`:
    - `deny` → `FAILED{retriable:false, <code>}`;
    - an error → `FAILED{retriable:true, PERMIT_TIMEOUT}`;
    - `allow` → the given `fail`, or else `SENT`, recorded in `transmitted`;
  - `transmitted: ChannelSendCommand[]` holds what actually "went out".

This is the acceptance test of spec §8.3: "Kabul testi: sahte taşıma, gönderimi izin sorgusundan **önce** tutarken, üç yarış koşulunun her birinde (karar sırasında, kanal kuyruğunda, yeniden deneme beklemesinde) 100 denemede sıfır AI mesajı çıkar." It runs the real composition root over Postgres; only the bus is the in-memory one and only mail is fake. Each run uses a fresh contact, and each run's result is asserted. `TAKEOVER_RUNS` (default 100) may be lowered locally, never in CI.

The three races:
1. **While the AI decides:** `pause-ai`, then `propose-reply` → `REJECTED{PAUSED}`; no send command exists.
2. **While the turn waits in the channel queue:** the send is held. `pause-ai` sends `cancel-send`, which drops it. If the cancel came too late, `transmit` asks the permit and gets `deny PAUSED`. Zero sends.
3. **While the turn waits for a retry:** the first attempt settles `FAILED{retriable:true}` and the turn waits for its retry. `pause-ai` fails it; the retry job re-runs the policy and finds `PAUSED`. Zero sends.

The three further cases:
- **Global stop:** after `global-stop`, every held send's permit is `deny SENDS_HALTED` within 1 s, and the KV key is present before the reply returns.
- **Opt-out:** `DUR` gives exactly one SYSTEM acknowledgement and no AI turn; a second `DUR` gives no second acknowledgement.
- **Start without the database:** with a record in the erasure file and the database unreachable, `start()` waits (Task 14 `reapplyErasures`) instead of rejecting, so the container does not crash-loop.

Every inbound of the races comes from a new contact, so the config sets `CONV_FIRST_CONTACT_CAP_PER_HOUR` to its maximum (1000): otherwise the 11th contact of the hour would be stored `AUTOMATION_SUPPRESSED{FIRST_CONTACT_CAP}` and the runs after it would test a turn the agent never sees. For the same reason the set-up records the privacy link and the operator's KVKK declaration through the real `set-notice-settings` first (C07-10): the races are customer traffic, and without the declaration every proposal would be `REJECTED{KVKK_NOT_CONFIRMED}` and every permit denied.

- [ ] **Step 1: Write the fake channel and the failing test**

`v2/services/conversation/test/support/fake-mail-service.ts`:

```ts
import { ok } from '@jeeta/kernel';
import type { ChannelSendCommand, ChannelSendStatus, SendOutcome } from '@jeeta/contracts';
import { DEFAULT_TENANT_ID as T } from '@jeeta/contracts';
import { BusCommandClient, InMemoryBus, type FakeClock, type InMemoryBusNetwork } from '@jeeta/test-kit';

interface Row { command: ChannelSendCommand; phase: ChannelSendStatus['phase']; outcome: SendOutcome | null; tombstoned: boolean }

/** The mail channel as the conversation sees it on the bus (contracts §4.3/§4.4), minus SMTP: it HOLDS every send
 *  before its point of no return until the test calls transmit(), then asks send-permit like the real fence. */
export class FakeMailService {
  readonly transmitted: ChannelSendCommand[] = [];
  private readonly rows = new Map<string, Row>();
  private readonly bus: InMemoryBus;
  private readonly client: BusCommandClient;
  constructor(network: InMemoryBusNetwork, private readonly clock: FakeClock, private readonly ids: { next(): string }) {
    this.bus = new InMemoryBus({ service: 'mail', tenantId: T, clock, scheduler: clock, network });
    this.client = new BusCommandClient(this.bus, { tenantId: T, ids, clock, sleeper: clock });
  }
  private status(turnId: string): ChannelSendStatus {
    const r = this.rows.get(turnId);
    if (!r) return { turnId, attemptNo: null, ledgerRef: null, phase: 'SETTLED', tombstoned: true, outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, externalMessageId: null };
    return { turnId, attemptNo: r.command.attemptNo, ledgerRef: { kind: 'outbound_mail', id: turnId }, phase: r.phase, tombstoned: r.tombstoned, outcome: r.outcome, externalMessageId: `${turnId}@example.com` };
  }
  async start(): Promise<void> {
    await this.bus.handle('v2.mail.cmd.send', (req) => {
      const c = req.data; const r = this.rows.get(c.turnId);
      if (!r) this.rows.set(c.turnId, { command: c, phase: 'QUEUED', outcome: null, tombstoned: false });
      else if (r.phase === 'SETTLED' && r.outcome?.status === 'FAILED' && r.outcome.retriable && c.attemptNo > r.command.attemptNo) {
        this.rows.set(c.turnId, { command: c, phase: 'QUEUED', outcome: null, tombstoned: false });
      }
      return Promise.resolve(ok(this.status(c.turnId)));
    });
    await this.bus.handle('v2.mail.cmd.cancel-send', (req) => {
      const r = this.rows.get(req.data.turnId);
      if (!r) { this.rows.set(req.data.turnId, { command: { turnId: req.data.turnId, attemptNo: 1 } as ChannelSendCommand, phase: 'SETTLED', outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, tombstoned: true }); return Promise.resolve(ok({ cancelled: true, status: this.status(req.data.turnId) })); }
      if (r.phase !== 'QUEUED') return Promise.resolve(ok({ cancelled: false, status: this.status(req.data.turnId) }));
      Object.assign(r, { phase: 'SETTLED', outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null } });
      return Promise.resolve(ok({ cancelled: true, status: this.status(req.data.turnId) }));
    });
    await this.bus.handle('v2.mail.q.send-status', (req) => Promise.resolve(ok(this.rows.has(req.data.turnId) ? { found: true as const, status: this.status(req.data.turnId) } : { found: false as const })));
    await this.bus.handle('v2.mail.q.mailboxes', () => Promise.resolve(ok({ mailboxes: [] })));
  }
  /** The point of no return: fence (send-permit), then the SMTP transaction. Returns the settled outcome. */
  async transmit(turnId: string, fail?: SendOutcome): Promise<SendOutcome | null> {
    const r = this.rows.get(turnId);
    if (!r || r.phase !== 'QUEUED') return null;
    const permit = await this.client.send('v2.conversation.q.send-permit', { turnId }, { correlationId: this.ids.next(), causationId: null, actor: { kind: 'service', id: 'mail' }, idempotencyKey: null });
    let outcome: SendOutcome;
    if (!permit.ok) outcome = { status: 'FAILED', retriable: true, code: 'PERMIT_TIMEOUT', retryAfterMs: null, detail: null };
    else if (permit.value.decision === 'deny') outcome = { status: 'FAILED', retriable: false, code: permit.value.code, retryAfterMs: null, detail: null };
    else if (fail) outcome = fail;
    else { this.transmitted.push(r.command); outcome = { status: 'SENT', externalMessageId: `${turnId}@example.com`, sentAt: this.clock.wallNowIso() }; }
    Object.assign(r, { phase: 'SETTLED', outcome });
    return outcome;
  }
}
```


`v2/services/conversation/test/component/takeover-races.component.spec.ts`:

```ts
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { loadConfig } from '@jeeta/platform';
import { DEFAULT_TENANT_ID as T, type ChannelInboundEnvelope } from '@jeeta/contracts';
import { FakeClock, InMemoryBus, InMemoryBusNetwork, SequenceIdGenerator, createTestSchema, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { ConversationEnvSchema } from '../../src/composition/config';
import { configureConversationApp, type ConversationApp } from '../../src/composition/wiring';
import { FakeMailService } from '../support/fake-mail-service';

const RUNS = Number(process.env['TAKEOVER_RUNS'] ?? 100);
const ACCOUNT = '0199a000-0000-7000-8000-00000000a001';
const OPERATOR = { kind: 'operator' as const, id: '0199a000-0000-7000-8000-0000000000ff', stepUpAt: 0 };
let pg: PgContainer; let schema: TestSchema; let app: ConversationApp; let mail: FakeMailService;
const clock = new FakeClock(new Date().toISOString());              // wall time ≈ the database's now() (S1)
const ids = new SequenceIdGenerator(clock, 9);
jest.setTimeout(300_000);

beforeAll(async () => {
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'conversation', serviceDir: join(__dirname, '../..') });
  const dir = mkdtempSync(join(tmpdir(), 'conv-'));
  writeFileSync(join(dir, 'keys'), `k1:${Buffer.alloc(32, 7).toString('base64')}`); chmodSync(join(dir, 'keys'), 0o400);
  const config = loadConfig(ConversationEnvSchema, {
    NATS_URL: 'nats://127.0.0.1:1', NATS_NKEY_SEED_FILE: join(dir, 'unused'), DATABASE_URL_FILE: join(dir, 'unused'),
    CONV_SECRET_KEYS_FILE: join(dir, 'keys'), CONV_ERASURE_LOG_FILE: join(dir, 'erasure.jsonl'), APP_VERSION: 'test',
    CONV_FIRST_CONTACT_CAP_PER_HOUR: '1000',                        // every run is a new contact (see the task text)
  });
  const network = new InMemoryBusNetwork();
  mail = new FakeMailService(network, clock, ids);
  await mail.start();
  app = configureConversationApp(config, {
    bus: new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock, network }), databaseUrl: schema.runtimeUrl, databaseSchema: schema.schema,
    clock, scheduler: clock, ids,
  });
  const ctx = { tenantId: T, actor: { kind: 'service' as const, id: 'mail' as const }, correlationId: ids.next(), causationId: null };
  await app.useCases.project.register({ account: { id: ACCOUNT, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, address: { kind: 'EMAIL', value: 'biz@example.com' }, displayName: null, probeCounterpart: null }, clock.wallNow(), { ...ctx, dedupe: { tenantId: T, consumer: 'conversation--mail', eventId: ids.next(), eventType: 'mail.mailbox-registered' } });
  await app.deps.uow.run((tx) => app.deps.accounts.setAiEnabled(tx, T, ACCOUNT, true, { kind: 'system', id: 'conversation:test' }, clock.wallNow()));
  // Spec §7.3 "KVKK kapısı" (C07-10): the AI answers a customer only after the privacy link and the operator's dated
  // KVKK declaration are recorded, so the set-up records both through the real command (and the jsonb actor column).
  const declared = await app.useCases.setNotice.execute({ aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmed: true },
    { ...ctx, actor: OPERATOR, command: { tenantId: T, subject: 'v2.conversation.cmd.set-notice-settings', idempotencyKey: ids.next(), requestHash: ids.next() } });
  if (!declared.ok || declared.value.kvkkTransferConfirmedBy?.kind !== 'operator') throw new Error('KVKK declaration not recorded');
});
afterAll(async () => { await app?.prisma.$disconnect(); await schema?.drop(); await pg?.stop(); });

const sys = () => ({ tenantId: T, actor: { kind: 'system' as const, id: 'conversation:test' }, correlationId: ids.next(), causationId: null });
const operator = () => ({ ...sys(), actor: OPERATOR, command: { tenantId: T, subject: 'v2.conversation.cmd.pause-ai', idempotencyKey: ids.next(), requestHash: ids.next() } });
const envelope = (from: string, text: string): ChannelInboundEnvelope => {
  const m = `${ids.next()}@example.com`;
  return { account: { id: ACCOUNT, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, ledgerRef: { kind: 'inbound_item', id: ids.next() }, direction: 'INBOUND',
    externalMessageId: m, counterparty: { kind: 'EMAIL', value: from }, counterpartyDisplayName: null, subject: 'Soru', text, media: [], sentAt: null,
    observedAt: clock.wallNowIso(), automation: { state: 'allowed' }, channelMode: 'AUTO', authVerdict: 'pass', probe: null,
    email: { messageId: m, inReplyTo: null, references: [] }, phone: null };
};
async function inbound(i: number, text = 'Merhaba'): Promise<{ turnId: string; conversationId: string }> {
  const r = await app.useCases.ingest.execute(envelope(`race${i}-${ids.next().slice(-6)}@example.com`, text), { ...sys(), dedupe: { tenantId: T, consumer: 'conversation--mail', eventId: ids.next(), eventType: 'mail.inbound-received' } });
  if (!r.ok) throw new Error(r.error.code);
  const conv = await app.deps.turns.get(null, T, r.value.turnId);
  return { turnId: r.value.turnId, conversationId: conv!.conversationId };
}
async function propose(t: { turnId: string; conversationId: string }) {
  return app.useCases.proposeReply.execute({ attemptId: ids.next(), epoch: 1, conversationId: t.conversationId, triggerTurnId: t.turnId, aiGeneration: 0,
    decision: { kind: 'REPLY', text: 'Fiyat listemiz ekte.' }, decidedAt: clock.wallNowIso() }, { ...sys(), actor: { kind: 'service', id: 'agent' } });
}
async function dispatch(turnId: string, attemptNo: number): Promise<void> {
  await app.useCases.dispatch.execute({ turnId, attemptNo, attempts: 1, firstTriedAt: clock.wallNow() }, sys());
}

describe(`takeover: zero AI messages in the three race conditions × ${RUNS} (spec §8.3 acceptance)`, () => {
  it('(1) while the AI is deciding: the proposal after the takeover is REJECTED{PAUSED}', async () => {
    for (let i = 0; i < RUNS; i++) {
      const t = await inbound(i);
      await app.useCases.pauseAi.execute({ conversationId: t.conversationId }, operator());
      expect(await propose(t)).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'PAUSED' } });
    }
    expect(mail.transmitted).toHaveLength(0);
  });

  it('(2) while the AI turn waits in the channel queue: cancel-send drops it or the fence denies it', async () => {
    for (let i = 0; i < RUNS; i++) {
      const t = await inbound(i);
      const v = await propose(t);
      if (!v.ok || v.value.verdict !== 'ACCEPTED') throw new Error('not accepted');
      await dispatch(v.value.turnId, 1);                           // QUEUED in the fake channel, held before the permit
      const paused = await app.useCases.pauseAi.execute({ conversationId: t.conversationId }, operator());
      expect(paused).toMatchObject({ ok: true, value: { pastPointOfNoReturn: [] } });
      await mail.transmit(v.value.turnId);                         // released: it was dropped, or the permit says PAUSED
    }
    expect(mail.transmitted).toHaveLength(0);
  });

  it('(3) while the AI turn waits for a retry: the retry re-checks the policy and nothing goes out', async () => {
    for (let i = 0; i < RUNS; i++) {
      const t = await inbound(i);
      const v = await propose(t);
      if (!v.ok || v.value.verdict !== 'ACCEPTED') throw new Error('not accepted');
      await dispatch(v.value.turnId, 1);
      const failed = await mail.transmit(v.value.turnId, { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null });
      await app.useCases.settle.execute({ turnId: v.value.turnId, attemptNo: 1, outcome: failed!, promotedFrom: null }, { ...sys(), dedupe: { tenantId: T, consumer: 'conversation--mail', eventId: ids.next(), eventType: 'mail.send-settled' } });
      await app.useCases.pauseAi.execute({ conversationId: t.conversationId }, operator());
      await app.useCases.retry.execute(v.value.turnId, sys());   // the retry job (no-op: the cancellation made it final)
      await dispatch(v.value.turnId, 2);
      await mail.transmit(v.value.turnId);
      expect(await app.deps.turns.get(null, T, v.value.turnId)).toMatchObject({ status: 'FAILED' });
    }
    expect(mail.transmitted).toHaveLength(0);
  });
});

describe('global stop and opt-out, against Postgres', () => {
  it('global-stop: within 1 s every permit is denied SENDS_HALTED and the KV key is written before the reply', async () => {
    const t = await inbound(9000);
    const v = await propose(t);
    if (!v.ok || v.value.verdict !== 'ACCEPTED') throw new Error('not accepted');
    await dispatch(v.value.turnId, 1);
    const started = Date.now();
    const r = await app.useCases.globalStop.stop({ reason: 'test' }, { ...operator(), command: { tenantId: T, subject: 'v2.conversation.cmd.global-stop', idempotencyKey: ids.next(), requestHash: ids.next() } });
    expect(r).toMatchObject({ ok: true, value: { sendsHalted: true } });
    expect(JSON.parse((await app.bus.kvGet('v2-control', 'sendsHalted'))!.value)).toMatchObject({ halted: true });
    expect(await mail.transmit(v.value.turnId)).toMatchObject({ status: 'FAILED', code: 'SENDS_HALTED' });
    expect(Date.now() - started).toBeLessThan(1_000);
    expect(mail.transmitted).toHaveLength(0);
    await app.useCases.globalStop.resume({}, { ...operator(), command: { tenantId: T, subject: 'v2.conversation.cmd.global-resume', idempotencyKey: ids.next(), requestHash: ids.next() } });
  });

  it('opt-out: one fixed acknowledgement, no AI turn, no second acknowledgement', async () => {
    const from = 'optout@example.com';
    await app.useCases.ingest.execute(envelope(from, 'DUR'), { ...sys(), dedupe: { tenantId: T, consumer: 'conversation--mail', eventId: ids.next(), eventType: 'mail.inbound-received' } });
    await app.useCases.ingest.execute(envelope(from, 'DUR'), { ...sys(), dedupe: { tenantId: T, consumer: 'conversation--mail', eventId: ids.next(), eventType: 'mail.inbound-received' } });
    const rows = await app.prisma.$queryRawUnsafe<Array<{ author: string; policyException: string | null }>>(
      `SELECT t."author", t."policyException" FROM "turns" t JOIN "contacts" c ON c."id" = (SELECT "contactId" FROM "conversations" WHERE "id" = t."conversationId")
       WHERE t."tenantId" = $1 AND c."addressValue" = $2 AND t."direction" = 'OUTBOUND'`, T, from);
    expect(rows).toEqual([{ author: 'SYSTEM', policyException: 'OPT_OUT_ACK' }]);
  });
});

describe('start-up without its database (spec §6.4: a missing dependency is no reason to exit)', () => {
  it('waits for the database instead of exiting when the erasure file has a record to re-apply', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'conv-down-'));
    writeFileSync(join(dir, 'keys'), `k1:${Buffer.alloc(32, 7).toString('base64')}`); chmodSync(join(dir, 'keys'), 0o400);
    writeFileSync(join(dir, 'erasure.jsonl'), `${JSON.stringify({
      v: 1, erasureId: ids.next(), tenantId: T, channelAccountId: ACCOUNT, contactId: ids.next(), mergedContactIds: [], conversationIds: [],
      channel: 'EMAIL', addressKind: 'EMAIL', addressHmac: 'c'.repeat(64), requestedAt: clock.wallNowIso(),
    })}\n`);
    const config = loadConfig(ConversationEnvSchema, {
      NATS_URL: 'nats://127.0.0.1:1', NATS_NKEY_SEED_FILE: join(dir, 'unused'), DATABASE_URL_FILE: join(dir, 'unused'),
      CONV_SECRET_KEYS_FILE: join(dir, 'keys'), CONV_ERASURE_LOG_FILE: join(dir, 'erasure.jsonl'), APP_VERSION: 'test',
    });
    const down = configureConversationApp(config, {
      bus: new InMemoryBus({ service: 'conversation', tenantId: T, clock, scheduler: clock, network: new InMemoryBusNetwork() }),
      databaseUrl: 'postgresql://nobody:nothing@127.0.0.1:1/none', clock, scheduler: clock, ids,
    });
    let outcome = 'pending';
    void down.start().then(() => { outcome = 'started'; }, (e: unknown) => { outcome = `exited: ${String(e)}`; });
    for (let i = 0; i < 3; i++) { await clock.advance(5_000); await new Promise((r) => setTimeout(r, 200)); }   // real IO of the refused connects
    expect(outcome).toBe('pending');                               // before the fix: "exited: … ECONNREFUSED …" at once
    expect(down.registry.stateOf('conversation.db')).not.toBe('up');
    await down.stop();
  });
});
```


- [ ] **Step 2: Run it**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/component`
Expected: PASS, 6 tests; `mail.transmitted` is empty after every race.

The test is written after the code it checks, so it passes at once. Prove that it can fail: in `FakeMailService.transmit`, temporarily delete the line that starts `else if (permit.value.decision === 'deny')`, so the fake ignores a denied permit. The case "global-stop: within 1 s every permit is denied SENDS_HALTED and the KV key is written before the reply" must then FAIL: `transmit` returns `SENT` and `mail.transmitted` has length 1. Restore the line.

With `TAKEOVER_RUNS=100` the suite makes 300 runs against Postgres. Its duration was not measured while writing this plan (it needs plan 01b's `InMemoryBus`); the test timeout is 300 s. If it is exceeded on the CI runner, raise `jest.setTimeout` in the file. Never lower `RUNS`.

- [ ] **Step 3: Commit**

```bash
git add v2/services/conversation/test/support/fake-mail-service.ts v2/services/conversation/test/component
git commit -m "test(v2-conversation): takeover races, global stop and opt-out against Postgres"
```

### Task 18: End-to-end — the conversation loop and `breakglassStop` on real NATS + Postgres

**Files:**
- Test: `v2/services/conversation/test/e2e/conversation-loop.e2e.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/test-kit` (contracts §3.8): `startNats(opts?: { provision?: boolean }): Promise<NatsContainer>`, where `NatsContainer.seeds` holds one nkey seed per principal (every `ServiceName`, `breakglass` and `provisioner`) and the server runs the generated permissions; plus `startPostgres` and `createTestSchema`.
  - from plan 01b, `@jeeta/bus-nats`: `createNatsBus`, `NatsMessageBus`, `BusCommandClient`, `breakglassStop`.
  - from `@jeeta/contracts`: `makeEvent`, `ChannelSendCommand`, `EventData`.
  - Task 14: `configureConversationApp(config, { databaseSchema: schema.schema })`: the real NATS bus, the real Prisma client (bound to the suite's schema, contracts §9.2 / D82) and the real clock; no other override.
- Produces: the proof of the plan's goal (PLAN-RULES 4: one end-to-end test per plan).

The test runs the conversation service exactly as `main.ts` composes it; the one difference is the Prisma client's binding to the suite's schema (`databaseSchema`, which production leaves unset). The topology is provisioned and the users have the generated, least-privilege permissions, so a subject this service may not publish fails here. Mail and agent are thin fakes on their own NATS users; they speak the exact contracts of §6.2 and §6.4.

Case 1 — the full loop (the set-up records the privacy link and the operator's KVKK declaration, C07-10, because the inbound comes from a customer, not from the probe address):
1. The fake mail service publishes `mail.mailbox-registered`, then `mail.inbound-received`.
2. The conversation emits `turn-ingested` (to mail) and `turn-received` (to the fake agent).
3. The agent reads `history` and sends `propose-reply`.
4. The conversation writes the `PENDING` AI turn and sends `v2.mail.cmd.send` with key `<turnId>:1`.
5. The fake mail service asks `send-permit` (allow) and publishes `mail.send-settled SENT`.
6. The conversation publishes `turn-settled SENT`.

Case 2 — the machine path:
1. `breakglassStop` runs as user `breakglass`. It returns `COMMAND_ACCEPTED`.
2. `v2-control/sendsHalted` reads `halted: true` by `{ kind: 'system', id: 'breakglass' }`.
3. The next inbound turn is stored with `noReplyReason = SENDS_HALTED`, and no send command goes out.

- [ ] **Step 1: Write the test**

`v2/services/conversation/test/e2e/conversation-loop.e2e.spec.ts`:

```ts
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { ok, RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { BusCommandClient, breakglassStop, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { createLogger, loadConfig } from '@jeeta/platform';
import { DEFAULT_TENANT_ID as T, makeEvent, type ChannelSendCommand, type EventData, type ServiceName } from '@jeeta/contracts';
import { createTestSchema, startNats, startPostgres, type NatsContainer, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { ConversationEnvSchema } from '../../src/composition/config';
import { configureConversationApp, type ConversationApp } from '../../src/composition/wiring';

/** The plan's goal end to end on the real infrastructure: real NATS (provisioned topology, per-service nkeys, the
 *  generated permissions) and real Postgres; mail and agent are thin fakes speaking the exact contracts. */
const ACCOUNT = '0199a000-0000-7000-8000-00000000a001';
const clock = new SystemClock(); const scheduler = new RealScheduler(); const ids = new UuidV7Generator(clock);
const logger = createLogger({ service: 'conversation', version: 'e2e', level: 'warn' });
let nats: NatsContainer; let pg: PgContainer; let schema: TestSchema; let app: ConversationApp;
let mailBus: NatsMessageBus; let agentBus: NatsMessageBus;
const sends: Array<{ command: ChannelSendCommand; key: string | null }> = [];
const settled: Array<EventData<'conversation.turn-settled'>> = [];
jest.setTimeout(120_000);

const seedFile = (dir: string, name: string, seed: Uint8Array): string => { const p = join(dir, name); writeFileSync(p, seed); chmodSync(p, 0o400); return p; };
const busFor = (service: ServiceName): NatsMessageBus =>
  createNatsBus({ service, instance: `${service}:e2e`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: T, clock, ids, scheduler, logger });
async function until(what: string, f: () => boolean, ms = 20_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) { if (Date.now() > end) throw new Error(`timed out waiting for ${what}`); await new Promise((r) => setTimeout(r, 100)); }
}

beforeAll(async () => {
  [nats, pg] = await Promise.all([startNats(), startPostgres()]);
  schema = await createTestSchema(pg, { service: 'conversation', serviceDir: join(__dirname, '../..') });
  const dir = mkdtempSync(join(tmpdir(), 'conv-e2e-'));
  const keys = join(dir, 'keys'); writeFileSync(keys, `k1:${Buffer.alloc(32, 9).toString('base64')}`); chmodSync(keys, 0o400);
  const dbUrl = join(dir, 'db'); writeFileSync(dbUrl, schema.runtimeUrl); chmodSync(dbUrl, 0o400);
  const config = loadConfig(ConversationEnvSchema, {
    NATS_URL: nats.url, NATS_NKEY_SEED_FILE: seedFile(dir, 'seed', nats.seeds.conversation), DATABASE_URL_FILE: dbUrl,
    CONV_SECRET_KEYS_FILE: keys, CONV_ERASURE_LOG_FILE: join(dir, 'erasure.jsonl'), APP_VERSION: 'e2e', LOG_LEVEL: 'warn',
  });
  app = configureConversationApp(config, { databaseSchema: schema.schema });

  mailBus = busFor('mail'); mailBus.start();
  await mailBus.handle('v2.mail.q.mailboxes', () => Promise.resolve(ok({ mailboxes: [] })));
  await mailBus.handle('v2.mail.cmd.send', async (req) => {
    sends.push({ command: req.data, key: req.idempotencyKey });
    const turnId = req.data.turnId;
    const permitCtx = { correlationId: req.correlationId, causationId: req.id, actor: { kind: 'service' as const, id: 'mail' as const }, idempotencyKey: null };
    const permit = await new BusCommandClient(mailBus, { tenantId: T, ids, clock, sleeper: { sleep: (ms) => new Promise((r) => setTimeout(r, ms)) } })
      .send('v2.conversation.q.send-permit', { turnId }, permitCtx);
    const outcome = permit.ok && permit.value.decision === 'allow'
      ? { status: 'SENT' as const, externalMessageId: `${turnId}@example.com`, sentAt: clock.wallNowIso() }
      : { status: 'FAILED' as const, retriable: false, code: permit.ok && permit.value.decision === 'deny' ? permit.value.code : 'NOT_PENDING' as const, retryAfterMs: null, detail: null };
    await mailBus.publishEvent(makeEvent('mail.send-settled', {
      account: req.data.account, conversationId: req.data.conversationId, turnId, attemptNo: req.data.attemptNo,
      ledgerRef: { kind: 'outbound_mail', id: turnId }, outcome, settledAt: clock.wallNowIso(), probe: req.data.probe, promotedFrom: null,
    }, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: T, correlationId: req.correlationId, causationId: req.id, actor: { kind: 'service', id: 'mail' } }));
    return ok({ turnId, attemptNo: req.data.attemptNo, ledgerRef: { kind: 'outbound_mail' as const, id: turnId }, phase: 'QUEUED' as const, tombstoned: false, outcome: null, externalMessageId: `${turnId}@example.com` });
  });

  agentBus = busFor('agent'); agentBus.start();
  const agent = new BusCommandClient(agentBus, { tenantId: T, ids, clock, sleeper: { sleep: (ms) => new Promise((r) => setTimeout(r, ms)) } });
  await agentBus.consume('agent--conversation', async (e) => {
    if (e.type === 'conversation.turn-settled') { settled.push(e.data as EventData<'conversation.turn-settled'>); return; }
    if (e.type !== 'conversation.turn-received') return 'skip';
    const d = e.data as EventData<'conversation.turn-received'>;
    const ctx = { correlationId: e.correlationId, causationId: e.id, actor: { kind: 'service' as const, id: 'agent' as const } };
    const h = await agent.send('v2.conversation.q.history', { conversationId: d.conversationId, beforeTurnId: null, limit: 12, turnIds: null }, { ...ctx, idempotencyKey: null });
    if (!h.ok) throw new Error(h.error.code);
    const attemptId = ids.next();
    await agent.send('v2.conversation.cmd.propose-reply', { attemptId, epoch: 1, conversationId: d.conversationId, triggerTurnId: d.turnId,
      aiGeneration: d.aiGeneration, decision: { kind: 'REPLY', text: 'Fiyat listemiz ekte.' }, decidedAt: clock.wallNowIso() }, { ...ctx, idempotencyKey: attemptId });
  });

  await Promise.all([mailBus.firstConnect(), agentBus.firstConnect()]);
  await app.start();
  await app.deps.uow.run(async (tx) => {
    await app.deps.accounts.project(tx, T, { account: { id: ACCOUNT, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, address: { kind: 'EMAIL', value: 'biz@example.com' }, displayName: null, probeCounterpart: null }, clock.wallNow());
    await app.deps.accounts.setAiEnabled(tx, T, ACCOUNT, true, { kind: 'system', id: 'conversation:e2e' }, clock.wallNow());
    // Spec §7.3 "KVKK kapısı" (C07-10): customer traffic is answered only after the privacy link and the declaration.
    await app.deps.settings.setNotice(tx, T, 'AI yazdı.', 'https://example.com/aydinlatma');
    await app.deps.settings.setKvkkTransferConfirmed(tx, T, { at: clock.wallNow(), by: { kind: 'operator', id: '0199a000-0000-7000-8000-0000000000ff', stepUpAt: 0 } });
  });
});
afterAll(async () => {
  await app?.stop(); await mailBus?.close(); await agentBus?.close();
  await schema?.drop(); await Promise.all([nats?.stop(), pg?.stop()]);
});

const inbound = async (text: string): Promise<void> => {
  const m = `${ids.next()}@example.com`;
  await mailBus.publishEvent(makeEvent('mail.inbound-received', {
    account: { id: ACCOUNT, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, ledgerRef: { kind: 'inbound_item', id: ids.next() },
    direction: 'INBOUND', externalMessageId: m, counterparty: { kind: 'EMAIL', value: 'customer@example.com' }, counterpartyDisplayName: null,
    subject: 'Fiyat', text, media: [], sentAt: null, observedAt: clock.wallNowIso(), automation: { state: 'allowed' }, channelMode: 'AUTO',
    authVerdict: 'pass', probe: null, email: { messageId: m, inReplyTo: null, references: [] }, phone: null,
  }, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: T, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'mail' } }));
};
const latestInboundReason = async (): Promise<string | null> => (await app.prisma.$queryRawUnsafe<Array<{ noReplyReason: string | null }>>(
  `SELECT "noReplyReason" FROM "turns" WHERE "tenantId" = $1 AND "direction" = 'INBOUND' ORDER BY "id" DESC LIMIT 1`, T))[0]?.noReplyReason ?? null;

describe('conversation service on real NATS + Postgres', () => {
  it('inbound mail → turn-received → propose-reply → mail.cmd.send <turnId>:1 → send-permit allow → send-settled → turn-settled SENT', async () => {
    await inbound('Merhaba, fiyat alabilir miyim?');
    await until('turn-settled SENT', () => settled.some((s) => s.status === 'SENT'));
    const send = sends[0]!;
    expect(send.key).toBe(`${send.command.turnId}:1`);
    expect(send.command).toMatchObject({ author: 'AI', recipient: { kind: 'EMAIL', value: 'customer@example.com' } });
    const turn = await app.deps.turns.get(null, T, send.command.turnId);
    expect(turn?.status).toBe('SENT');
    expect(turn?.hops.sendRequestedAt).not.toBeNull();
    expect(turn?.hops.settledAt).not.toBeNull();
  });

  it('jeeta stop-all as the breakglass user halts sends (KV written before the reply); inbound is still stored, SENDS_HALTED', async () => {
    const started = Date.now();
    const r = await breakglassStop({ servers: nats.url, nkeySeed: nats.seeds.breakglass, tenantId: T, reason: 'e2e', clock, ids, logger });
    expect(r).toEqual({ result: 'COMMAND_ACCEPTED' });
    expect(Date.now() - started).toBeLessThan(5_000);                 // breakglassStop's own command budget (D79)
    const kv = await app.bus.kvGet('v2-control', 'sendsHalted');        // written before global-stop replied
    expect(JSON.parse(kv!.value)).toMatchObject({ halted: true, by: { kind: 'system', id: 'breakglass' } });
    const before = sends.length;
    await inbound('Bir sorum daha var');
    let reason: string | null = null;
    for (let i = 0; i < 100 && reason !== 'SENDS_HALTED'; i++) { reason = await latestInboundReason(); await new Promise((res) => setTimeout(res, 100)); }
    expect(reason).toBe('SENDS_HALTED');
    expect(sends.length).toBe(before);
  });
});
```


- [ ] **Step 2: Run it**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/e2e`
Expected: PASS, 2 tests. The suite fails, never skips, when Docker is missing (spec §13.1).

If case 1 fails with a permission error, compare the subject with the publisher table of `@jeeta/contracts` (§5.8). That error means the conversation or a fake publishes a subject its user may not publish. Do not widen the permissions.

To prove the test can fail: in `src/application/use-cases/write-outbound-turn.use-case.ts`, temporarily change `enqueueDispatch(this.deps, tx, ctx, turn.id, 1, f.dbNow)` to use attempt `2`. The dispatch job then finds no matching attempt and sends nothing, so case 1 must FAIL with `timed out waiting for turn-settled SENT`. Restore the line.

- [ ] **Step 3: Commit**

```bash
git add v2/services/conversation/test/e2e
git commit -m "test(v2-conversation): end-to-end loop and breakglass stop on NATS and Postgres"
```

### Task 19: Verification — prove the plan's goal end to end

**Files:**
- Modify: none (evidence only; paste the outputs into the pull-request description)

**Interfaces:**
- Consumes: everything above; the CI lanes of plan 01c (`.github/workflows/v2-ci.yml`).
- Produces: the evidence below.

Run every command from `v2/` on a clean checkout of `feat/v2-07-conversation-service`. Docker must be running for steps 4–6.

- [ ] **Step 1: Install, generate, type-check, lint, architecture, catalog**

```bash
pnpm install --frozen-lockfile && pnpm generate && pnpm typecheck && pnpm lint && pnpm arch && pnpm check:catalog
```

Expected: every command exits 0. `pnpm arch` reports no violation. `check:catalog` prints `catalog check OK (<n> package.json files)`, where `<n>` now counts `services/conversation` and `deploy/jeeta`.

- [ ] **Step 2: Unit lane (no infrastructure)**

```bash
pnpm --filter @jeeta/conversation test && pnpm --filter @jeeta/jeeta-cli test
```

Expected: `Test Suites: 20 passed`, `Tests: 155 passed` for the conversation, made up of:
- the domain: 4 suites, 41 tests;
- the application: 7 suites, 91 tests;
- the memory contract suite: 13 tests;
- the outbound adapters: 4 suites, 11 tests;
- the inbound handlers: 2 tests;
- composition: 3 tests;
- architecture: 7 tests.

Then `Tests: 4 passed` for the CLI.

- [ ] **Step 3: The repo-wide unit and architecture lanes still pass**

```bash
pnpm test && pnpm arch:test
```

Expected: exit 0 (plan 01c's detectors now scan `services/conversation` too).

- [ ] **Step 4: Contract lane — real PostgreSQL 16.15 and NATS**

```bash
pnpm --filter @jeeta/conversation test:contract
```

Expected: `Test Suites: 4 passed`, `Tests: 37 passed`:
- `migration-checks.contract.spec.ts`: 3;
- `repositories.pg.contract.spec.ts`: 26;
- `takeover-races.component.spec.ts`: 6, with `TAKEOVER_RUNS` unset, i.e. 100 runs per race;
- `conversation-loop.e2e.spec.ts`: 2.

A missing Docker daemon fails the lane; it never skips.

- [ ] **Step 5: Migration gates (spec §11.2)**

Repeat Task 2 Steps 5 and 6 verbatim. Expected:
- `round trip OK for conversation`;
- the six-hash witness with `up = up-twice = re-up` and `empty = down = down-twice`;
- `No difference detected.` with `exit=0`.

Then check CI. `pnpm test` and `pnpm test:contract` pick the new packages up by themselves. If plan 01c's migration round-trip lane in `.github/workflows/v2-ci.yml` names its services explicitly rather than looping over `services/*/prisma`, add `conversation` to that list, with the `--url-env DATABASE_URL` of Task 2. Commit it:

```bash
git add .github/workflows/v2-ci.yml && git commit -m "ci(v2-conversation): migration round trip lane covers the conversation service"
```

- [ ] **Step 6: Images**

```bash
docker build -f services/conversation/Dockerfile --target runtime -t jeeta-v2/conversation:verify .
docker build -f services/conversation/Dockerfile --target migrate -t jeeta-v2/conversation-migrate:verify .
docker run --rm jeeta-v2/conversation:verify node dist/composition/cli.js; echo "exit=$?"
docker rmi jeeta-v2/conversation:verify jeeta-v2/conversation-migrate:verify
```

Expected:
- both builds succeed;
- the `run` prints `usage: cli.js restore-hold --reason <text>` on stderr and `exit=2`, which shows the restore-hold entry point is in the image;
- `docker rmi` removes both tags.

- [ ] **Step 7: Owner's manual checks (they need the real machine and real secrets)**

1. Task 14 Step 5, "Manual check on the machine": health ready on `127.0.0.1:4140`, and shutdown within 25 s.
2. Task 15 Step 4, "Manual check on the machine": `jeeta stop-all` through the service, then with the service stopped (`KV_WRITTEN`), then the adoption after restart.
3. With the stack up and a mailbox connected (plan 06/09), and the privacy link and the KVKK declaration recorded in Kurulum (C07-10; before that the mail is held as `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` and shows up in the attention list, which is the expected result), send one e-mail from an `example.org` test mailbox you control:
   - the console's heartbeat view shows `conversation.inbound.inboundWithoutReason = 0` before and after;
   - `conversation.outbound.oldestPendingOutboundAgeMs` returns to `null` after the reply settles.
4. Restore drill dry run (plan 10 runs it monthly): `docker compose -p jeeta-v2 run --rm conversation node dist/composition/cli.js restore-hold --reason "drill"` → exit 0. The console then shows the AI mode `RESTORE_HOLD`. Re-enable it with the console's step-up "AI'ı aç".

- [ ] **Step 8: Open the pull request**

```bash
git push -u origin feat/v2-07-conversation-service
gh pr create --base main --title "feat(v2-conversation): conversation service" --body-file <file with the evidence of Steps 1-7>
```

The PR body is the evidence above, in plain text. Add no AI or Claude trailer, marker or "Generated with" line.

**What this plan deliberately does not do:**
- **The reply text, prompts, model calls, the agent's attempt lease and its `LLM_UNAVAILABLE` handoff timing.** Plan 08 (agent) owns them. This service only accepts `propose-reply` / `mark-waiting` and serves `unanswered` / `history`.
- **The channels.** These are the mail service's SMTP/IMAP lines, ledgers, send-permit call site and erasure tombstones (plan 06), and the phone service's observation, send intents, device lease, its own per-app caps of 60/h and 400/day, and `merge-contact` publishing (plans 11–13). Each runs `describeChannelGatewayContract` against itself; this plan only consumes their subjects.
- **The console screens** ("insan bekliyor" list, halt banner, takeover buttons, the Kurulum "KVKK beyanı" card and the text for a turn held as `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` or a send denied `KVKK_NOT_CONFIRMED`; plan 09) and the gateway's HTTP routes and step-up (plan 04).
- **The KVKK legal work itself** (the model provider's standard contract, the Board notification, the published privacy notice; spec §10.4 (b), §15.3). This service only holds every non-probe customer turn for a human — at ingest, in `ReplyPolicy` and at the send fence — until the operator has recorded that it is done and the privacy link is set (C07-10); the owner's go-live check is plan 09's.
- **The monitor's derived alarms** `monitor.b5-unexplained`, `monitor.b5-overdue`, `monitor.first-contact-cap`, the probe pause during a global stop, and attention notifications (plan 03).
- **Host installation of `jeeta` on root's PATH, the secret files, the bind-mount directory ownership, the off-site shipping of the erasure-log file (`erasure-log-ship`), backups and the monthly restore drill** (plan 10).
- **Key rotation of `CONV_SECRET_KEYS_FILE`, power-loss and clean-machine drills, the 72 h soak** (plan 14). The erasure HMAC is looked up under every ring key, so rotation needs no rewrap here (contracts §9.6).
- **A WhatsApp Cloud API transport.** The registry is keyed by (kind, transport), so it would be one new gateway and no core change. It is out of scope for v2.
