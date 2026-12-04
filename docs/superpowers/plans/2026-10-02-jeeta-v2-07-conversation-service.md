# Jeeta v2 — 07 Conversation Service Implementation Plan

> **Part 1 of 2** — Tasks 1–8. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-07-conversation-service.md` and `2026-10-02-jeeta-v2-07-conversation-service-part-N.md` in this directory.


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

### Task 1: Service package, Prisma schema and the environment schema

**Files:**
- Create: `v2/services/conversation/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs`, `prisma.config.ts`
- Create: `v2/services/conversation/prisma/schema.prisma` (assembled from contracts.md blocks, Step 3), `v2/services/conversation/prisma/migrations/migration_lock.toml`
- Create: `v2/services/conversation/src/composition/config.ts` (copy of the contracts §6.3(a) block)
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/services/conversation/src/composition/config.spec.ts`

**Interfaces:**
- Consumes:
  - `BaseEnvSchema`, `DatabaseEnvSchema` from plan 01b, `v2/libs/platform/src/index.ts` (contracts §3.5). Both are zod objects with `.shape`.
  - the root `jest.base.cjs`, `tsconfig.base.json` and the catalog of plan 01a (Task 1 there).
- Produces:
  - package `@jeeta/conversation` with the scripts `test`, `test:contract`, `prisma:generate`, `migrate:up`, `migrate:down`, `restore-hold`, `start`;
  - `ConversationEnvSchema`, `type ConversationEnv` (contracts §6.3(a));
  - the generated Prisma client at `src/adapters/outbound/persistence/generated/` (git-ignored; `pnpm generate` recreates it).

Start from an up-to-date `main` with plans 01a, 01b, 01c and 06 merged: `git checkout main && git pull && git checkout -b feat/v2-07-conversation-service`. Every command below runs from `v2/` unless the step says otherwise.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/composition/config.spec.ts`:

```ts
import { ConversationEnvSchema } from './config';

/** The minimum a deployment sets (contracts §6.3(a)); every other key has its contract default. */
const REQUIRED = {
  NATS_URL: 'nats://nats:4222',
  NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed',
  DATABASE_URL_FILE: '/run/secrets/database_url',
  CONV_SECRET_KEYS_FILE: '/run/secrets/secret_keys',
};

describe('ConversationEnvSchema (contracts §6.3(a))', () => {
  it('fills the contract defaults: port 4140, the erasure log path, the per-channel reply delays and the caps', () => {
    const c = ConversationEnvSchema.parse(REQUIRED);
    expect(c).toMatchObject({
      HTTP_PORT: 4140, TENANT_ID: '01900000-0000-7000-8000-000000000001', DB_POOL_MAX: 5,
      CONV_ERASURE_LOG_FILE: '/var/lib/jeeta/conversation/erasure-log.jsonl',
      CONV_MAX_REPLY_DELAY_EMAIL_MS: 14_400_000, CONV_MAX_REPLY_DELAY_WHATSAPP_MS: 3_600_000, CONV_MAX_REPLY_DELAY_INSTAGRAM_MS: 3_600_000,
      CONV_FIRST_CONTACT_CAP_PER_HOUR: 10, CONV_RECONCILE_INTERVAL_MS: 10_000, CONV_ACCOUNTS_SYNC_INTERVAL_MS: 60_000,
    });
  });
  it('refuses a missing key file and a reply delay outside 5 minutes to 24 hours', () => {
    expect(ConversationEnvSchema.safeParse({ ...REQUIRED, CONV_SECRET_KEYS_FILE: undefined }).success).toBe(false);
    expect(ConversationEnvSchema.safeParse({ ...REQUIRED, CONV_MAX_REPLY_DELAY_EMAIL_MS: '299999' }).success).toBe(false);
    expect(ConversationEnvSchema.safeParse({ ...REQUIRED, CONV_MAX_REPLY_DELAY_WHATSAPP_MS: '86400001' }).success).toBe(false);
    expect(ConversationEnvSchema.parse({ ...REQUIRED, CONV_MAX_REPLY_DELAY_EMAIL_MS: '300000' }).CONV_MAX_REPLY_DELAY_EMAIL_MS).toBe(300_000);
  });
});
```


- [ ] **Step 2: Create the package shell and run the test to see it fail**

`v2/services/conversation/package.json`:

```json
{
  "name": "@jeeta/conversation",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/composition/main.js",
  "files": ["dist", "prisma", "prisma.config.ts"],
  "scripts": {
    "start": "node dist/composition/main.js",
    "restore-hold": "node dist/composition/cli.js restore-hold",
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
    "pg": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@types/pg": "catalog:",
    "prisma": "catalog:"
  }
}
```


`v2/services/conversation/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/conversation.tsbuildinfo",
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


`v2/services/conversation/tsconfig.build.json`:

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


`v2/services/conversation/jest.config.cjs`:

```js
/** Unit layer (domain + application + in-memory adapters + the service's fitness tests): no infrastructure. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'conversation:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/contracts/**/*.memory.spec.ts', '<rootDir>/test/arch/**/*.arch.spec.ts'],
};
```


`v2/services/conversation/jest.contract.config.cjs`:

```js
/** Contract layer: real PostgreSQL and NATS (component and end-to-end tests included). Fails, never skips, when they are missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'conversation:contract',
  rootDir: __dirname,
  testMatch: [
    '<rootDir>/test/**/*.contract.spec.ts',
    '<rootDir>/test/component/**/*.component.spec.ts',
    '<rootDir>/test/e2e/**/*.e2e.spec.ts',
  ],
  testTimeout: 60_000,
};
```


In `v2/tsconfig.json` add `{ "path": "services/conversation" }` to `references`. In `v2/tsconfig.build.json` add `{ "path": "services/conversation/tsconfig.build.json" }`.

Run: `pnpm install && pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/composition/config.spec.ts`
Expected: FAIL with `Cannot find module './config' from 'src/composition/config.spec.ts'`.

- [ ] **Step 3: Implement — environment schema, Prisma config and schema**

Create `v2/services/conversation/src/composition/config.ts` as a verbatim copy of the `ts` block in contracts.md §6.3(a) whose first line is `// v2/services/conversation/src/composition/config.ts`. Do not edit it; the test above exercises its defaults and bounds. The result is:

`v2/services/conversation/src/composition/config.ts`:

```ts
// v2/services/conversation/src/composition/config.ts
import { z } from 'zod';
import { BaseEnvSchema, DatabaseEnvSchema } from '@jeeta/platform';

export const ConversationEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...DatabaseEnvSchema.shape,
  HTTP_PORT: z.coerce.number().int().default(4140),
  /** Key ring (D40, parseKeyRing §3.6) of erasure_log.addressHmac (spec §10.2: conversation has its own key):
   *  written with ring.current, looked up under ring.all, so rotation keeps old rows matchable. */
  CONV_SECRET_KEYS_FILE: z.string().min(1),
  /** Append-only JSON-lines copy of erasure_log (spec §10.4); the backup job of plan 10 ships it off-site on every change. */
  CONV_ERASURE_LOG_FILE: z.string().min(1).default('/var/lib/jeeta/conversation/erasure-log.jsonl'),
  /** Spec §7.3 "en uzun yanıt gecikmesi", one number per channel (ayarlanabilir). Same meaning in TOO_LATE, the agent's
   *  LLM_UNAVAILABLE handoff (it receives replyDeadlineAt) and the re-trigger rule. */
  CONV_MAX_REPLY_DELAY_EMAIL_MS: z.coerce.number().int().min(300000).max(86400000).default(14400000),
  CONV_MAX_REPLY_DELAY_WHATSAPP_MS: z.coerce.number().int().min(300000).max(86400000).default(3600000),
  CONV_MAX_REPLY_DELAY_INSTAGRAM_MS: z.coerce.number().int().min(300000).max(86400000).default(3600000),
  /** Spec §7.3 ilk-temas sınırı (ayarlanabilir): new contacts per account per hour whose first message triggers the AI. */
  CONV_FIRST_CONTACT_CAP_PER_HOUR: z.coerce.number().int().min(0).max(1000).default(10),
  CONV_RECONCILE_INTERVAL_MS: z.coerce.number().int().min(1000).max(60000).default(10000),
  CONV_ACCOUNTS_SYNC_INTERVAL_MS: z.coerce.number().int().min(10000).default(60000),
});
export type ConversationEnv = z.output<typeof ConversationEnvSchema>;
```


`prisma.config.ts` is the §11 b.6 form with the variable names of §9.2. The URL comes from `DATABASE_URL`, or else from the trimmed content of `DATABASE_URL_FILE`. It stays optional so that `prisma generate` works in a build stage that has no database.

`v2/services/conversation/prisma.config.ts`:

```ts
import { readFileSync } from 'node:fs';
import { defineConfig } from 'prisma/config';
const fromFile = (name: string): string | undefined => {
  const f = process.env[`${name}_FILE`];
  return f ? readFileSync(f, 'utf8').trim() : undefined;
};
const url = process.env['DATABASE_URL'] ?? fromFile('DATABASE_URL');
const shadowDatabaseUrl = process.env['SHADOW_DATABASE_URL'];
export default defineConfig({
  schema: 'prisma/schema.prisma',
  migrations: { path: process.env['PRISMA_MIGRATIONS_PATH'] ?? 'prisma/migrations' },
  ...(url ? { datasource: { url, ...(shadowDatabaseUrl ? { shadowDatabaseUrl } : {}) } } : {}),
});
```


`v2/services/conversation/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```


`prisma/schema.prisma` is three contracts.md blocks joined, never retyped:
- the generator and datasource of §9.2;
- the conversation models of §6.3(b) (the block that starts `/// Projection of the channel services' accounts`);
- the five shared models of §3.4.1 (the block that starts `model OutboxEvent {`).

Generate it with this one-off command. It fails if a block is missing or ambiguous. Run it from `v2/services/conversation`:

```bash
node -e '
const fs = require("node:fs");
const md = fs.readFileSync("../../../docs/v2/contracts.md", "utf8");
const blocks = [...md.matchAll(/```prisma\n([\s\S]*?)```/g)].map((m) => m[1]);
const pick = (first) => {
  const found = blocks.filter((b) => b.startsWith(first));
  if (found.length !== 1) throw new Error(`${found.length} prisma blocks start with ${first}`);
  return found[0];
};
fs.writeFileSync("prisma/schema.prisma", [
  pick("generator client {"),                               // contracts §9.2
  pick("/// Projection of the channel services"),           // contracts §6.3(b)
  pick("model OutboxEvent {"),                              // contracts §3.4.1
].join("\n"));
'
```

Expected: no output, and `prisma/schema.prisma` has the models `ChannelAccount`, `Contact`, `Conversation`, `Turn`, `ReplyProposal`, `Settings`, `ErasureLog`, `OutboxEvent`, `ConsumedEvent`, `ProcessedCommand`, `Job` and `AuditLog`. Check it with `grep -c '^model ' prisma/schema.prisma`, which should print `12`.

The `Settings` model must carry the two KVKK columns of C07-10. Check it with `grep -cE '^\s+kvkkTransferConfirmed(At|By)\s' prisma/schema.prisma`, which should print `2`, and with `grep -cE '^\s+kvkkTransferConfirmedBy\s+Json\?\s+@db\.JsonB' prisma/schema.prisma`, which should print `1` (the whole actor, not a bare id). If either prints `0`, contracts.md does not yet have the C07-10 lines (spec §7.3 "KVKK kapısı"): stop and get contracts.md updated first, never add the fields by hand here (the schema is assembled, never retyped).

- [ ] **Step 4: Run it and see it pass; validate and generate**

Run: `pnpm --filter @jeeta/conversation exec prisma validate --config prisma.config.ts`
Expected: `The schema at prisma/schema.prisma is valid 🚀`

Run: `pnpm --filter @jeeta/conversation run prisma:generate`
Expected: exit 0, and `services/conversation/src/adapters/outbound/persistence/generated/client.ts` exists. The root `.gitignore` of plan 01a already ignores `services/*/src/adapters/outbound/persistence/generated/`.

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/composition/config.spec.ts`
Expected: PASS, 2 tests.

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml
git commit -m "feat(v2-conversation): service package, Prisma schema and env schema"
```

### Task 2: Reversible baseline and seed migrations

**Files:**
- Create: `v2/services/conversation/prisma/migrations/20261002000000_baseline/migration.sql`, `.../20261002000000_baseline/down.sql`
- Create: `v2/services/conversation/prisma/migrations/20261002000100_seed_settings/migration.sql`, `.../20261002000100_seed_settings/down.sql`
- Create: `v2/services/conversation/prisma/migrations/20261003000000_settings_kvkk/migration.sql`, `.../20261003000000_settings_kvkk/down.sql`
- Test: `v2/services/conversation/test/contracts/migration-checks.contract.spec.ts`

**Interfaces:**
- Consumes:
  - `startPostgres(): Promise<PgContainer>` and `createTestSchema(pg, { service, serviceDir, migrate? }): Promise<TestSchema>` (`migrate` defaults to true) from plans 01a/01b, `v2/libs/test-kit/src/index.ts` (contracts §3.8);
  - the CLIs `jeeta-migrate-down` and `jeeta-migration-roundtrip` from plan 01b, `@jeeta/persistence-pg` (contracts §11.4 steps 10–11);
  - the vocabularies of `@jeeta/contracts` (§4, §6.3(c)) that the test imports, from `ACCOUNT_ROLES` to `TURN_STATUSES`.
- Produces:
  - the schema of contracts §6.3(b) in `v2_conversation`, with the shared tables of §3.4.1;
  - 28 CHECK constraints named `<table>_<column>_check`;
  - partial indexes: `conversations_one_open`, `turns_one_ai_reply`, `turns_pending_outbound`, `turns_inbound_without_reason`, `turns_ai_window`, `erasure_log_unconfirmed`;
  - the trigger `erasure_log_no_delete`;
  - the seeded `settings` row of tenant `01900000-0000-7000-8000-000000000001`;
  - the nullable columns `settings.kvkkTransferConfirmedAt` (`TIMESTAMPTZ(3)`) and `settings.kvkkTransferConfirmedBy` (`JSONB`, the recording actor) of C07-10, in their own reversible pair.

The baseline is written in this order:
1. the §3.4.1 shared SQL blocks for `outbox`, `consumed_events`, `processed_commands`, `jobs` and `audit_log`, verbatim;
2. the Prisma 7.10.0 DDL of `prisma/schema.prisma`, made idempotent: `CREATE TABLE IF NOT EXISTS`, `CREATE [UNIQUE] INDEX IF NOT EXISTS`, and each foreign key as `ALTER TABLE ... DROP CONSTRAINT IF EXISTS <name>, ADD CONSTRAINT <name> ...`;
3. one CHECK per enum column, with the values copied from the `@jeeta/contracts` vocabularies (D2; `turns.automationReason` deliberately has none);
4. the "raw part" `sql` block of contracts §6.3(b), verbatim.

`down.sql` is the raw down of §6.3(b) followed by the shared down of §3.4.1. The KVKK columns (C07-10) are not in the baseline: they arrive in the third pair, `20261003000000_settings_kvkk`, which adds exactly those two columns and whose down drops exactly those two. No file contains `BEGIN`/`COMMIT` or `CONCURRENTLY`; `jeeta-migrate-down` sends `down.sql` as one script inside its own transaction (contracts §11.4 step 10).

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/test/contracts/migration-checks.contract.spec.ts`:

```ts
import { join } from 'node:path';
import { Client } from 'pg';
import {
  ACCOUNT_ROLES, ADDRESS_KINDS, ADDRESS_STRENGTHS, AI_MODES, ATTENTION_KINDS, AUTOMATION_MODES, CANCEL_REASONS, CHANNEL_ACCOUNT_STATUSES,
  CHANNEL_KINDS, CONVERSATION_AUDIT_ACTIONS, CONVERSATION_STATUSES, NO_REPLY_REASONS, PAUSE_REASONS, PENDING_REASONS, POLICY_EXCEPTIONS,
  PROBE_DEPTHS, REJECT_CODES, REPLY_DECISION_KINDS, REPLY_VERDICT_KINDS, TRANSPORTS, TURN_AUTHORS, TURN_DIRECTIONS, TURN_STATUSES,
} from '@jeeta/contracts';
import { createTestSchema, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';

/** D2: every enum column has CHECK "<table>_<column>_check" whose values are exactly the @jeeta/contracts vocabulary. */
const EXPECTED: Record<string, readonly string[]> = {
  channel_accounts_kind_check: CHANNEL_KINDS, channel_accounts_transport_check: TRANSPORTS, channel_accounts_role_check: ACCOUNT_ROLES,
  channel_accounts_addressKind_check: ADDRESS_KINDS, channel_accounts_probeCounterpartKind_check: ADDRESS_KINDS,
  channel_accounts_status_check: CHANNEL_ACCOUNT_STATUSES, channel_accounts_automationMode_check: AUTOMATION_MODES,
  contacts_addressKind_check: ADDRESS_KINDS, contacts_strength_check: ADDRESS_STRENGTHS, conversations_channel_check: CHANNEL_KINDS,
  conversations_status_check: CONVERSATION_STATUSES, conversations_pauseReason_check: PAUSE_REASONS, conversations_attentionKind_check: ATTENTION_KINDS,
  turns_direction_check: TURN_DIRECTIONS, turns_author_check: TURN_AUTHORS, turns_status_check: TURN_STATUSES,
  turns_policyException_check: POLICY_EXCEPTIONS, turns_cancelReason_check: CANCEL_REASONS, turns_noReplyReason_check: NO_REPLY_REASONS,
  turns_pendingReason_check: PENDING_REASONS, turns_probeDepth_check: PROBE_DEPTHS, reply_proposals_decisionKind_check: REPLY_DECISION_KINDS,
  reply_proposals_verdictKind_check: REPLY_VERDICT_KINDS, reply_proposals_verdictCode_check: REJECT_CODES, settings_aiMode_check: AI_MODES,
  erasure_log_channel_check: CHANNEL_KINDS, erasure_log_addressKind_check: ADDRESS_KINDS, audit_log_action_check: CONVERSATION_AUDIT_ACTIONS,
};
let pg: PgContainer; let schema: TestSchema; let db: Client;
beforeAll(async () => {
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'conversation', serviceDir: join(__dirname, '../..') });
  db = new Client({ connectionString: schema.runtimeUrl }); await db.connect();
}, 120_000);
afterAll(async () => { await db?.end(); await schema?.drop(); await pg?.stop(); });

describe('baseline migration vs @jeeta/contracts', () => {
  it('has one CHECK per enum column with exactly the contract values', async () => {
    const r = await db.query<{ conname: string; def: string }>(
      `SELECT conname, pg_get_constraintdef(oid) AS def FROM pg_constraint WHERE contype = 'c' AND connamespace = current_schema()::regnamespace AND conname LIKE '%\\_check'`);
    const actual = Object.fromEntries(r.rows.filter((x) => x.conname in EXPECTED).map((x) => [x.conname, [...x.def.matchAll(/'([^']+)'::text/g)].map((m) => m[1]).sort()]));
    expect(actual).toEqual(Object.fromEntries(Object.entries(EXPECTED).map(([k, v]) => [k, [...v].sort()])));
  });
  it('refuses to delete an erasure_log row and keeps the two partial unique indexes', async () => {
    await expect(db.query(`DELETE FROM "erasure_log"`)).resolves.toBeDefined();          // zero rows: the trigger only fires per row
    await db.query(`INSERT INTO "erasure_log" ("id","tenantId","channelAccountId","contactId","mergedContactIds","conversationIds","channel","addressKind","addressHmac","requestedAt","requestedByKind","requestedById","conversationsDeleted","turnsDeleted") VALUES ('0199a000-0000-7000-8000-000000000001','01900000-0000-7000-8000-000000000001','a','c','{}','{}','EMAIL','EMAIL','x',now(),'system','t',0,0)`);
    await expect(db.query(`DELETE FROM "erasure_log"`)).rejects.toThrow('erasure_log rows are never deleted');
    const idx = await db.query<{ indexname: string }>(`SELECT indexname FROM pg_indexes WHERE schemaname = current_schema() AND indexname IN ('conversations_one_open', 'turns_one_ai_reply')`);
    expect(idx.rows.map((x) => x.indexname).sort()).toEqual(['conversations_one_open', 'turns_one_ai_reply']);
  });
  it('seeds exactly one settings row with the default AI notice and no KVKK transfer confirmation (C07-10)', async () => {
    const r = await db.query(`SELECT "aiMode", "sendsHalted", "kvkkTransferConfirmedAt", "kvkkTransferConfirmedBy" FROM "settings"`);
    expect(r.rows).toEqual([{ aiMode: 'ON', sendsHalted: false, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null }]);
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/contracts/migration-checks.contract.spec.ts`
Expected: FAIL. `prisma migrate deploy` finds no migration, so the first case fails on `expect(received).toEqual(expected)` with `{}` received, and the other two fail on `relation "erasure_log" does not exist` and `relation "settings" does not exist`.

- [ ] **Step 3: Implement the three migration pairs**

`v2/services/conversation/prisma/migrations/20261002000000_baseline/migration.sql`:

```sql
-- Baseline of v2_conversation (contracts §6.3(b), §3.4.1). Hand-checked: up → down → down → up and schema parity.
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

-- ── conversation tables (Prisma 7.10.0 DDL of prisma/schema.prisma, CREATE TABLE IF NOT EXISTS, CREATE INDEX IF NOT EXISTS) ──
-- CreateTable
CREATE TABLE IF NOT EXISTS "channel_accounts" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "transport" TEXT NOT NULL,
    "role" TEXT NOT NULL,
    "addressKind" TEXT NOT NULL,
    "addressValue" TEXT NOT NULL,
    "displayName" TEXT NOT NULL,
    "probeCounterpartKind" TEXT,
    "probeCounterpartValue" TEXT,
    "status" TEXT NOT NULL,
    "automationMode" TEXT NOT NULL,
    "capabilities" JSONB NOT NULL,
    "aiEnabled" BOOLEAN NOT NULL DEFAULT false,
    "aiEnabledAt" TIMESTAMPTZ(3),
    "aiEnabledBy" JSONB,
    "sourceObservedAt" TIMESTAMPTZ(3) NOT NULL,
    "removedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "channel_accounts_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "contacts" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "channelAccountId" TEXT NOT NULL,
    "addressKind" TEXT NOT NULL,
    "addressValue" TEXT NOT NULL,
    "strength" TEXT NOT NULL,
    "displayName" TEXT,
    "isProbe" BOOLEAN NOT NULL DEFAULT false,
    "optedOutAt" TIMESTAMPTZ(3),
    "optOutTurnId" TEXT,
    "mergedInto" TEXT,
    "firstContactAiAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "contacts_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "conversations" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "channelAccountId" TEXT NOT NULL,
    "contactId" TEXT NOT NULL,
    "channel" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'OPEN',
    "isProbe" BOOLEAN NOT NULL DEFAULT false,
    "subject" TEXT,
    "gatewayThreadKey" TEXT,
    "aiPaused" BOOLEAN NOT NULL DEFAULT false,
    "pausedBy" JSONB,
    "pausedAt" TIMESTAMPTZ(3),
    "pauseReason" TEXT,
    "aiGeneration" INTEGER NOT NULL DEFAULT 0,
    "aiNoticeOwed" BOOLEAN NOT NULL DEFAULT false,
    "attentionKind" TEXT,
    "attentionCode" TEXT,
    "attentionSince" TIMESTAMPTZ(3),
    "lastInboundTurnId" TEXT,
    "lastInboundAt" TIMESTAMPTZ(3),
    "lastAnswerTurnId" TEXT,
    "lastMessageAt" TIMESTAMPTZ(3),
    "openedAt" TIMESTAMPTZ(3) NOT NULL,
    "closedAt" TIMESTAMPTZ(3),
    "closedBy" JSONB,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "conversations_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "turns" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "conversationId" TEXT NOT NULL,
    "channelAccountId" TEXT NOT NULL,
    "direction" TEXT NOT NULL,
    "author" TEXT NOT NULL,
    "status" TEXT NOT NULL,
    "text" TEXT NOT NULL,
    "textTruncated" BOOLEAN NOT NULL DEFAULT false,
    "subject" TEXT,
    "attachments" JSONB NOT NULL DEFAULT '[]',
    "externalMessageId" TEXT NOT NULL,
    "replyToTurnId" TEXT,
    "aiGeneration" INTEGER,
    "replyAttemptId" TEXT,
    "policyException" TEXT,
    "attemptNo" INTEGER NOT NULL DEFAULT 1,
    "retryAt" TIMESTAMPTZ(3),
    "cancelReason" TEXT,
    "permitGrantedAt" TIMESTAMPTZ(3),
    "outcomeCode" TEXT,
    "outcomeRetriable" BOOLEAN,
    "outcomeDetail" TEXT,
    "gatewayRefKind" TEXT,
    "gatewayRefId" TEXT,
    "noReplyReason" TEXT,
    "noReplyCode" TEXT,
    "noReplyAt" TIMESTAMPTZ(3),
    "pendingReason" TEXT,
    "pendingSince" TIMESTAMPTZ(3),
    "pendingAttemptId" TEXT,
    "automationAllowed" BOOLEAN NOT NULL DEFAULT true,
    "automationReason" TEXT,
    "aiTriggeredAt" TIMESTAMPTZ(3),
    "isProbe" BOOLEAN NOT NULL DEFAULT false,
    "probeRunId" TEXT,
    "probeTurn" INTEGER,
    "probeDepth" TEXT,
    "relatedConversationId" TEXT,
    "emailMessageId" TEXT,
    "emailInReplyTo" TEXT,
    "emailReferences" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "actor" JSONB NOT NULL,
    "correlationId" TEXT NOT NULL,
    "observedAt" TIMESTAMPTZ(3),
    "ingestedAt" TIMESTAMPTZ(3),
    "decidedAt" TIMESTAMPTZ(3),
    "sendRequestedAt" TIMESTAMPTZ(3),
    "settledAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "turns_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "reply_proposals" (
    "attemptId" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "conversationId" TEXT NOT NULL,
    "triggerTurnId" TEXT NOT NULL,
    "aiGeneration" INTEGER NOT NULL,
    "epoch" INTEGER NOT NULL,
    "decisionKind" TEXT NOT NULL,
    "decisionCode" TEXT,
    "verdictKind" TEXT NOT NULL,
    "verdictCode" TEXT,
    "turnId" TEXT,
    "decidedAt" TIMESTAMPTZ(3) NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "reply_proposals_pkey" PRIMARY KEY ("attemptId")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "settings" (
    "tenantId" TEXT NOT NULL,
    "aiMode" TEXT NOT NULL DEFAULT 'ON',
    "aiModeChangedAt" TIMESTAMPTZ(3) NOT NULL,
    "aiModeChangedBy" JSONB NOT NULL,
    "aiModeReason" TEXT,
    "sendsHalted" BOOLEAN NOT NULL DEFAULT false,
    "sendsHaltedAt" TIMESTAMPTZ(3),
    "sendsHaltedBy" JSONB,
    "haltReason" TEXT,
    "aiNoticeText" TEXT NOT NULL,
    "privacyNoticeUrl" TEXT,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "settings_pkey" PRIMARY KEY ("tenantId")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "erasure_log" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "channelAccountId" TEXT NOT NULL,
    "contactId" TEXT NOT NULL,
    "mergedContactIds" TEXT[],
    "conversationIds" TEXT[],
    "channel" TEXT NOT NULL,
    "addressKind" TEXT NOT NULL,
    "addressHmac" TEXT NOT NULL,
    "requestedAt" TIMESTAMPTZ(3) NOT NULL,
    "requestedByKind" TEXT NOT NULL,
    "requestedById" TEXT NOT NULL,
    "conversationsDeleted" INTEGER NOT NULL,
    "turnsDeleted" INTEGER NOT NULL,
    "reapplied" BOOLEAN NOT NULL DEFAULT false,
    "fileWrittenAt" TIMESTAMPTZ(3),
    "mailConfirmedAt" TIMESTAMPTZ(3),
    "phoneConfirmedAt" TIMESTAMPTZ(3),
    "agentConfirmedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "erasure_log_pkey" PRIMARY KEY ("id")
);

-- CreateIndex
CREATE INDEX IF NOT EXISTS "channel_accounts_tenantId_kind_role_idx" ON "channel_accounts"("tenantId", "kind", "role");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "contacts_tenantId_channelAccountId_firstContactAiAt_idx" ON "contacts"("tenantId", "channelAccountId", "firstContactAiAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "contacts_tenantId_mergedInto_idx" ON "contacts"("tenantId", "mergedInto");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "contacts_tenantId_channelAccountId_addressKind_addressValue_key" ON "contacts"("tenantId", "channelAccountId", "addressKind", "addressValue");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "conversations_tenantId_status_lastMessageAt_idx" ON "conversations"("tenantId", "status", "lastMessageAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "conversations_tenantId_channelAccountId_contactId_idx" ON "conversations"("tenantId", "channelAccountId", "contactId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "conversations_tenantId_attentionSince_idx" ON "conversations"("tenantId", "attentionSince");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "turns_tenantId_conversationId_id_idx" ON "turns"("tenantId", "conversationId", "id");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "turns_tenantId_replyAttemptId_idx" ON "turns"("tenantId", "replyAttemptId");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "turns_tenantId_channelAccountId_externalMessageId_key" ON "turns"("tenantId", "channelAccountId", "externalMessageId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "reply_proposals_tenantId_conversationId_idx" ON "reply_proposals"("tenantId", "conversationId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "erasure_log_tenantId_requestedAt_idx" ON "erasure_log"("tenantId", "requestedAt");

-- AddForeignKey
ALTER TABLE "contacts" DROP CONSTRAINT IF EXISTS "contacts_channelAccountId_fkey", ADD CONSTRAINT "contacts_channelAccountId_fkey" FOREIGN KEY ("channelAccountId") REFERENCES "channel_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "contacts" DROP CONSTRAINT IF EXISTS "contacts_mergedInto_fkey", ADD CONSTRAINT "contacts_mergedInto_fkey" FOREIGN KEY ("mergedInto") REFERENCES "contacts"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "contacts" DROP CONSTRAINT IF EXISTS "contacts_optOutTurnId_fkey", ADD CONSTRAINT "contacts_optOutTurnId_fkey" FOREIGN KEY ("optOutTurnId") REFERENCES "turns"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_channelAccountId_fkey", ADD CONSTRAINT "conversations_channelAccountId_fkey" FOREIGN KEY ("channelAccountId") REFERENCES "channel_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_contactId_fkey", ADD CONSTRAINT "conversations_contactId_fkey" FOREIGN KEY ("contactId") REFERENCES "contacts"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_lastInboundTurnId_fkey", ADD CONSTRAINT "conversations_lastInboundTurnId_fkey" FOREIGN KEY ("lastInboundTurnId") REFERENCES "turns"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_lastAnswerTurnId_fkey", ADD CONSTRAINT "conversations_lastAnswerTurnId_fkey" FOREIGN KEY ("lastAnswerTurnId") REFERENCES "turns"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_conversationId_fkey", ADD CONSTRAINT "turns_conversationId_fkey" FOREIGN KEY ("conversationId") REFERENCES "conversations"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_channelAccountId_fkey", ADD CONSTRAINT "turns_channelAccountId_fkey" FOREIGN KEY ("channelAccountId") REFERENCES "channel_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_replyToTurnId_fkey", ADD CONSTRAINT "turns_replyToTurnId_fkey" FOREIGN KEY ("replyToTurnId") REFERENCES "turns"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_relatedConversationId_fkey", ADD CONSTRAINT "turns_relatedConversationId_fkey" FOREIGN KEY ("relatedConversationId") REFERENCES "conversations"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "reply_proposals" DROP CONSTRAINT IF EXISTS "reply_proposals_conversationId_fkey", ADD CONSTRAINT "reply_proposals_conversationId_fkey" FOREIGN KEY ("conversationId") REFERENCES "conversations"("id") ON DELETE CASCADE ON UPDATE CASCADE;


-- ── CHECK constraints (D2): one per enum column, values = the @jeeta/contracts vocabularies ──
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_kind_check", ADD CONSTRAINT "channel_accounts_kind_check" CHECK ("kind" IN ('EMAIL', 'WHATSAPP', 'INSTAGRAM'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_transport_check", ADD CONSTRAINT "channel_accounts_transport_check" CHECK ("transport" IN ('smtp-imap', 'phone'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_role_check", ADD CONSTRAINT "channel_accounts_role_check" CHECK ("role" IN ('BUSINESS', 'PROBE'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_addressKind_check", ADD CONSTRAINT "channel_accounts_addressKind_check" CHECK ("addressKind" IN ('EMAIL', 'PHONE_E164', 'IG_USERNAME', 'THREAD_KEY'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_probeCounterpartKind_check", ADD CONSTRAINT "channel_accounts_probeCounterpartKind_check" CHECK ("probeCounterpartKind" IN ('EMAIL', 'PHONE_E164', 'IG_USERNAME', 'THREAD_KEY'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_status_check", ADD CONSTRAINT "channel_accounts_status_check" CHECK ("status" IN ('ACTIVE', 'REMOVED'));
ALTER TABLE "channel_accounts" DROP CONSTRAINT IF EXISTS "channel_accounts_automationMode_check", ADD CONSTRAINT "channel_accounts_automationMode_check" CHECK ("automationMode" IN ('AUTO', 'HUMAN_ONLY', 'CANARY', 'HALTED'));
ALTER TABLE "contacts" DROP CONSTRAINT IF EXISTS "contacts_addressKind_check", ADD CONSTRAINT "contacts_addressKind_check" CHECK ("addressKind" IN ('EMAIL', 'PHONE_E164', 'IG_USERNAME', 'THREAD_KEY'));
ALTER TABLE "contacts" DROP CONSTRAINT IF EXISTS "contacts_strength_check", ADD CONSTRAINT "contacts_strength_check" CHECK ("strength" IN ('strong', 'weak'));
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_channel_check", ADD CONSTRAINT "conversations_channel_check" CHECK ("channel" IN ('EMAIL', 'WHATSAPP', 'INSTAGRAM'));
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_status_check", ADD CONSTRAINT "conversations_status_check" CHECK ("status" IN ('OPEN', 'CLOSED'));
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_pauseReason_check", ADD CONSTRAINT "conversations_pauseReason_check" CHECK ("pauseReason" IN ('OPERATOR_REPLY', 'MANUAL', 'KEYWORD_HANDOFF', 'MODEL_HANDOFF', 'EXTERNAL_REPLY', 'LOOP_SUSPECTED', 'LLM_UNAVAILABLE'));
ALTER TABLE "conversations" DROP CONSTRAINT IF EXISTS "conversations_attentionKind_check", ADD CONSTRAINT "conversations_attentionKind_check" CHECK ("attentionKind" IN ('HANDOFF', 'SUPPRESSED_INBOUND', 'SEND_FAILED', 'UNCONFIRMED', 'DELIVERY_FAILED', 'LOOP_SUSPECTED', 'EXTERNAL_REPLY', 'WEAK_IDENTITY', 'MEDIA_ONLY', 'MESSAGE_REQUEST', 'PAUSED_INBOUND', 'RATE_LIMITED'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_direction_check", ADD CONSTRAINT "turns_direction_check" CHECK ("direction" IN ('INBOUND', 'OUTBOUND', 'ECHO'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_author_check", ADD CONSTRAINT "turns_author_check" CHECK ("author" IN ('CUSTOMER', 'AI', 'OPERATOR', 'SYSTEM', 'EXTERNAL'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_status_check", ADD CONSTRAINT "turns_status_check" CHECK ("status" IN ('RECEIVED', 'PENDING', 'SENT', 'FAILED', 'UNCONFIRMED', 'DELIVERY_FAILED'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_policyException_check", ADD CONSTRAINT "turns_policyException_check" CHECK ("policyException" IN ('OPT_OUT_ACK'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_cancelReason_check", ADD CONSTRAINT "turns_cancelReason_check" CHECK ("cancelReason" IN ('PAUSED', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'CLOSED'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_noReplyReason_check", ADD CONSTRAINT "turns_noReplyReason_check" CHECK ("noReplyReason" IN ('AUTOMATION_SUPPRESSED', 'EMPTY_TEXT', 'OPTED_OUT', 'ACCOUNT_AI_OFF', 'AI_OFF', 'RESTORE_HOLD', 'PAUSED', 'CHANNEL_HUMAN_ONLY', 'SENDS_HALTED', 'DECLINE', 'HANDOFF', 'STALE', 'TOO_LATE', 'CONVERSATION_CLOSED', 'REPLY_WINDOW_CLOSED', 'RATE_LIMITED', 'LOOP_SUSPECTED', 'TEXT_TOO_LONG', 'SEND_FAILED', 'DELIVERY_FAILED', 'CANCELLED'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_pendingReason_check", ADD CONSTRAINT "turns_pendingReason_check" CHECK ("pendingReason" IN ('AWAITING_LLM', 'AGENT_BACKLOG'));
ALTER TABLE "turns" DROP CONSTRAINT IF EXISTS "turns_probeDepth_check", ADD CONSTRAINT "turns_probeDepth_check" CHECK ("probeDepth" IN ('transport', 'full'));
ALTER TABLE "reply_proposals" DROP CONSTRAINT IF EXISTS "reply_proposals_decisionKind_check", ADD CONSTRAINT "reply_proposals_decisionKind_check" CHECK ("decisionKind" IN ('REPLY', 'DECLINE', 'HANDOFF'));
ALTER TABLE "reply_proposals" DROP CONSTRAINT IF EXISTS "reply_proposals_verdictKind_check", ADD CONSTRAINT "reply_proposals_verdictKind_check" CHECK ("verdictKind" IN ('ACCEPTED', 'REJECTED', 'RECORDED'));
ALTER TABLE "reply_proposals" DROP CONSTRAINT IF EXISTS "reply_proposals_verdictCode_check", ADD CONSTRAINT "reply_proposals_verdictCode_check" CHECK ("verdictCode" IN ('SENDS_HALTED', 'CONVERSATION_CLOSED', 'AI_OFF', 'RESTORE_HOLD', 'ACCOUNT_AI_OFF', 'CHANNEL_HUMAN_ONLY', 'PAUSED', 'STALE', 'TOO_LATE', 'KVKK_NOT_CONFIRMED', 'OPTED_OUT', 'REPLY_WINDOW_CLOSED', 'RATE_LIMITED', 'LOOP_SUSPECTED', 'EMPTY_TEXT', 'TEXT_TOO_LONG', 'STALE_EPOCH'));
ALTER TABLE "settings" DROP CONSTRAINT IF EXISTS "settings_aiMode_check", ADD CONSTRAINT "settings_aiMode_check" CHECK ("aiMode" IN ('ON', 'OFF', 'RESTORE_HOLD'));
ALTER TABLE "erasure_log" DROP CONSTRAINT IF EXISTS "erasure_log_channel_check", ADD CONSTRAINT "erasure_log_channel_check" CHECK ("channel" IN ('EMAIL', 'WHATSAPP', 'INSTAGRAM'));
ALTER TABLE "erasure_log" DROP CONSTRAINT IF EXISTS "erasure_log_addressKind_check", ADD CONSTRAINT "erasure_log_addressKind_check" CHECK ("addressKind" IN ('EMAIL', 'PHONE_E164', 'IG_USERNAME', 'THREAD_KEY'));
ALTER TABLE "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check", ADD CONSTRAINT "audit_log_action_check" CHECK ("action" IN ('AI_PAUSED', 'AI_RESUMED', 'OPERATOR_SEND', 'AI_SEND', 'SYSTEM_SEND', 'CONVERSATION_CLOSED', 'ATTENTION_DISMISSED', 'ACCOUNT_AI_ENABLED', 'ACCOUNT_AI_DISABLED', 'NOTICE_SETTINGS_CHANGED', 'CONTACT_OPTED_OUT', 'OPT_OUT_CLEARED', 'CONTACT_MERGED', 'CONTACT_ERASED', 'ERASURE_REAPPLIED', 'AI_MODE_CHANGED', 'SENDS_HALTED', 'SENDS_RESUMED', 'FOREIGN_ECHO', 'SEND_PERMIT_DENIED'));

-- migration.sql (raw part)
-- spec §7.3: one OPEN conversation per contact per account
CREATE UNIQUE INDEX IF NOT EXISTS "conversations_one_open" ON "conversations"("tenantId", "channelAccountId", "contactId")
  WHERE "status" = 'OPEN';
-- spec §7.3: a trigger turn gets at most one live AI reply
CREATE UNIQUE INDEX IF NOT EXISTS "turns_one_ai_reply" ON "turns"("tenantId", "conversationId", "replyToTurnId")
  WHERE "author" = 'AI' AND "status" IN ('PENDING', 'SENT', 'UNCONFIRMED');
-- reconciler scan (spec §7.3 step 7)
CREATE INDEX IF NOT EXISTS "turns_pending_outbound" ON "turns"("tenantId", "sendRequestedAt")
  WHERE "direction" = 'OUTBOUND' AND "status" = 'PENDING';
-- B5 counters, unanswered query, mode sweep
CREATE INDEX IF NOT EXISTS "turns_inbound_without_reason" ON "turns"("tenantId", "observedAt")
  WHERE "direction" = 'INBOUND' AND "noReplyReason" IS NULL;
-- hard caps (sliding windows over live AI turns)
CREATE INDEX IF NOT EXISTS "turns_ai_window" ON "turns"("tenantId", "channelAccountId", "createdAt")
  WHERE "author" = 'AI' AND "status" IN ('PENDING', 'SENT', 'UNCONFIRMED') AND "isProbe" = false;
-- erasure confirmations still open (heartbeat)
CREATE INDEX IF NOT EXISTS "erasure_log_unconfirmed" ON "erasure_log"("tenantId", "requestedAt")
  WHERE "mailConfirmedAt" IS NULL OR "phoneConfirmedAt" IS NULL OR "agentConfirmedAt" IS NULL;
-- erasure_log rows are never deleted (spec §10.4 "süresiz")
CREATE OR REPLACE FUNCTION "erasure_log_no_delete"() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'erasure_log rows are never deleted'; END $$;
DROP TRIGGER IF EXISTS "erasure_log_no_delete" ON "erasure_log";
CREATE TRIGGER "erasure_log_no_delete" BEFORE DELETE ON "erasure_log" FOR EACH ROW EXECUTE FUNCTION "erasure_log_no_delete"();
```


`v2/services/conversation/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- Reverts 20261002000000_baseline exactly. Idempotent; a no-op once reverted.
DROP TRIGGER IF EXISTS "erasure_log_no_delete" ON "erasure_log";
DROP FUNCTION IF EXISTS "erasure_log_no_delete"();
DROP INDEX IF EXISTS "erasure_log_unconfirmed";
DROP INDEX IF EXISTS "turns_ai_window";
DROP INDEX IF EXISTS "turns_inbound_without_reason";
DROP INDEX IF EXISTS "turns_pending_outbound";
DROP INDEX IF EXISTS "turns_one_ai_reply";
DROP INDEX IF EXISTS "conversations_one_open";
DROP TABLE IF EXISTS "reply_proposals" CASCADE;
DROP TABLE IF EXISTS "turns" CASCADE;              -- conversations ↔ turns reference each other
DROP TABLE IF EXISTS "conversations" CASCADE;
DROP TABLE IF EXISTS "contacts" CASCADE;
DROP TABLE IF EXISTS "channel_accounts" CASCADE;
DROP TABLE IF EXISTS "settings";
DROP TABLE IF EXISTS "erasure_log";

-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "jobs";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
DROP TABLE IF EXISTS "outbox";
```


The seed pair is the `sql` block of contracts §6.3(b) that starts `-- migration.sql` / `-- down.sql` under "Seed migration pair", split into two files:

`v2/services/conversation/prisma/migrations/20261002000100_seed_settings/migration.sql`:

```sql
-- migration.sql
INSERT INTO "settings" ("tenantId", "aiMode", "aiModeChangedAt", "aiModeChangedBy", "sendsHalted", "aiNoticeText", "updatedAt")
VALUES ('01900000-0000-7000-8000-000000000001', 'ON', '2026-10-02T00:00:00.000Z', '{"kind":"system","id":"conversation:seed"}'::jsonb,
        false, 'Bu yanıtı yapay zekâ asistanımız yazdı; dilerseniz bir yetkiliye aktarabilirim.', '2026-10-02T00:00:00.000Z')
ON CONFLICT ("tenantId") DO NOTHING;
```


`v2/services/conversation/prisma/migrations/20261002000100_seed_settings/down.sql`:

```sql
-- down.sql (idempotent; a no-op when the table is already gone)
DO $$
BEGIN
  IF to_regclass('settings') IS NOT NULL THEN
    DELETE FROM "settings" WHERE "tenantId" = '01900000-0000-7000-8000-000000000001';
  END IF;
END
$$;
```


The KVKK pair is the `sql` block of C07-10 (contracts §6.3(b) once merged), split into two files:

`v2/services/conversation/prisma/migrations/20261003000000_settings_kvkk/migration.sql`:

```sql
-- KVKK gate (spec §7.3 "KVKK kapısı", §10.4 (b); C07-10): the operator's dated statement that the transfer work is
-- done, and the actor (ActorSchema, jsonb like every other *By column) who recorded it.
ALTER TABLE "settings" ADD COLUMN IF NOT EXISTS "kvkkTransferConfirmedAt" TIMESTAMPTZ(3),
                       ADD COLUMN IF NOT EXISTS "kvkkTransferConfirmedBy" JSONB;
```


`v2/services/conversation/prisma/migrations/20261003000000_settings_kvkk/down.sql`:

```sql
-- Reverts 20261003000000_settings_kvkk exactly. Idempotent; a no-op once reverted or when the table is already gone.
ALTER TABLE IF EXISTS "settings" DROP COLUMN IF EXISTS "kvkkTransferConfirmedBy", DROP COLUMN IF EXISTS "kvkkTransferConfirmedAt";
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/contracts/migration-checks.contract.spec.ts`
Expected: PASS, 3 tests.

- [ ] **Step 5: Prove up → down → down → up against a real PostgreSQL 16.15 (spec §11.2 gates 1 and 2)**

Start a throw-away server. It carries the test label, so `removeTestContainers()` of the test-kit can also clean it up:

```bash
docker run -d --name jeeta-v2-conv-rt --label jeeta-v2-test=1 -e POSTGRES_PASSWORD=rtpw -p 127.0.0.1::5432 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until docker exec jeeta-v2-conv-rt pg_isready -U postgres >/dev/null 2>&1; do sleep 1; done
export RT_PORT=$(docker port jeeta-v2-conv-rt 5432/tcp | cut -d: -f2)
export ADMIN_DATABASE_URL="postgresql://postgres:rtpw@127.0.0.1:${RT_PORT}/postgres"
cd services/conversation
pnpm exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
```

Expected (exit 0):

```
up      20261002000000_baseline
up      20261002000100_seed_settings
up      20261003000000_settings_kvkk
down x2 20261003000000_settings_kvkk
down x2 20261002000100_seed_settings
down x2 20261002000000_baseline
down    whole chain again: no-op
up      whole chain again (3 migrations): identical
round trip OK for conversation
```

Second witness with plain `psql` and `pg_dump`, run from `v2/services/conversation`. This sequence was executed while writing this plan, on PostgreSQL 16.15.

The `pg_dump` of 16.15 prints a `\restrict <random key>` line and an `\unrestrict` line in every dump. They must be filtered, or two identical schemas compare different.

```bash
docker exec jeeta-v2-conv-rt psql -U postgres -qc 'CREATE DATABASE rt_witness'
run() { (echo 'SET client_min_messages = warning;'; cat "$1") \
  | docker exec -i jeeta-v2-conv-rt psql -U postgres -d rt_witness -v ON_ERROR_STOP=1 -q -f - >/dev/null && echo "ok $1"; }
snap() { docker exec jeeta-v2-conv-rt pg_dump -U postgres -d rt_witness --schema-only --no-owner --no-privileges \
  | grep -v '^--' | grep -v '^\\\(un\)\?restrict' | md5sum | cut -c1-12; }
M=prisma/migrations
EMPTY=$(snap)
K=20261003000000_settings_kvkk
run $M/20261002000000_baseline/migration.sql; run $M/20261002000100_seed_settings/migration.sql; run $M/$K/migration.sql; UP=$(snap)
run $M/20261002000000_baseline/migration.sql; run $M/20261002000100_seed_settings/migration.sql; run $M/$K/migration.sql; UP2=$(snap)
run $M/$K/down.sql; run $M/20261002000100_seed_settings/down.sql; run $M/20261002000000_baseline/down.sql; DOWN=$(snap)
run $M/$K/down.sql; run $M/20261002000100_seed_settings/down.sql; run $M/20261002000000_baseline/down.sql; DOWN2=$(snap)
run $M/20261002000000_baseline/migration.sql; run $M/20261002000100_seed_settings/migration.sql; run $M/$K/migration.sql; REUP=$(snap)
echo "empty=$EMPTY up=$UP up-twice=$UP2 down=$DOWN down-twice=$DOWN2 re-up=$REUP"
docker exec jeeta-v2-conv-rt psql -U postgres -d rt_witness -tAc 'SELECT count(*) FROM settings'
```

Expected:
- every `run` prints `ok <file>` (15 lines);
- then `up` = `up-twice` = `re-up`, and `empty` = `down` = `down-twice`;
- then `1`.

When this plan was last revised (the KVKK pair with its `JSONB` actor column, and `KVKK_NOT_CONFIRMED` in the `verdictCode` CHECK) the six values were `empty=2c534602a0e2 up=61e7222dc489 up-twice=61e7222dc489 down=2c534602a0e2 down-twice=2c534602a0e2 re-up=61e7222dc489`. The hashes depend on the server build; only the equalities matter.

- [ ] **Step 6: Schema ↔ migrations parity gate (spec §11.2 gate 3)**

Run it from `v2/services/conversation`, on the same throw-away server:

```bash
docker exec jeeta-v2-conv-rt psql -U postgres -qc 'CREATE DATABASE conv_dev' -c 'CREATE DATABASE conv_shadow'
export DATABASE_URL="postgresql://postgres:rtpw@127.0.0.1:${RT_PORT}/conv_dev"
export SHADOW_DATABASE_URL="postgresql://postgres:rtpw@127.0.0.1:${RT_PORT}/conv_shadow"
: "${DATABASE_URL:?must be set}" "${SHADOW_DATABASE_URL:?must be set}"
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
echo "exit=$?"
pnpm run migrate:up && pnpm run migrate:down --all && pnpm run migrate:up
docker rm -f jeeta-v2-conv-rt
unset DATABASE_URL SHADOW_DATABASE_URL ADMIN_DATABASE_URL RT_PORT
```

Expected:
- `migrate diff` prints `No difference detected.` and `exit=0`. Exit code 2 means the schema and the migrations drifted; fix the migration, never the gate.
- `migrate:up` applies 3 migrations.
- `migrate:down --all` rolls back all three migrations, newest first. Run it a second time and it prints `nothing to roll back`.
- The second `migrate:up` applies 3 again.

- [ ] **Step 7: Commit**

```bash
git add v2/services/conversation/prisma/migrations v2/services/conversation/test/contracts/migration-checks.contract.spec.ts
git commit -m "feat(v2-conversation): reversible baseline, settings seed and KVKK settings migrations"
```

### Task 3: Opt-out detection (lifted from v1)

**Files:**
- Copy: `backend/src/modules/marketing/channels/inbound/optout-keywords.ts` → `v2/services/conversation/src/domain/optout/optout-keywords.ts` (then edit; see Step 3)
- Test: `v2/services/conversation/src/domain/optout/optout-keywords.spec.ts` (new; its phrase cases come from v1's `optout-keywords.spec.ts`, plus the chat-style false positives that spec §7.3 asks for)

**Interfaces:**
- Consumes: nothing (pure).
- Produces: `detectOptOut(text: string | null | undefined): OptOutDetection` and `interface OptOutDetection { matched: boolean; phrase: string | null }`. These are v1's exports, minus `OptOutOptions`.

Spec §7.3 "Vazgeçme" keeps v1's contract unchanged:
- the phrase list counts anywhere in the message;
- the single words (`dur`, `stop`, `iptal`, and the rest of v1's list) count only when they are the whole message (at most `WHOLE_MESSAGE_MAX_TOKENS` tokens);
- quoted lines never count;
- the subject line is never examined.

In v2 the channels deliver the quote-stripped text and the subject in separate envelope fields (contracts §4.3). So the e-mail-only parameter `skipFirstLine` and the call to v1's `stripQuotedReply` are removed. The `>`-line filter stays as a second guard.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/domain/optout/optout-keywords.spec.ts`:

```ts
import { detectOptOut } from './optout-keywords';

/** A miss is a KVKK breach, a false positive silences a customer: both directions are asserted (spec §7.3 "Vazgeçme"). */
describe('detectOptOut — Turkish', () => {
  it('reads "abonelikten çıkmak istiyorum" as an opt-out', () => {
    expect(detectOptOut('Merhaba, abonelikten çıkmak istiyorum.').matched).toBe(true);
  });
  it('reads the ASCII-typed Turkish spelling too', () => {
    expect(detectOptOut('abonelikten cikmak istiyorum').matched).toBe(true);
    expect(detectOptOut('LUTFEN BENI LISTEDEN CIKARIN').matched).toBe(true);
  });
  it('reads the other phrasings people actually use', () => {
    expect(detectOptOut('Beni listeden çıkarın lütfen').matched).toBe(true);
    expect(detectOptOut('Artık mail göndermeyin.').matched).toBe(true);
    expect(detectOptOut('Bu e-postaları almak istemiyorum').matched).toBe(true);
    expect(detectOptOut('İleti istemiyorum').matched).toBe(true);
  });
  it('names the phrase that fired, for the audit trail', () => {
    expect(detectOptOut('abonelikten çıkmak istiyorum').phrase).toBe('abonelikten cik');
  });
});

describe('detectOptOut — English', () => {
  it('reads the standard phrasings', () => {
    expect(detectOptOut('Please unsubscribe me from this list.').matched).toBe(true);
    expect(detectOptOut('stop emailing me').matched).toBe(true);
    expect(detectOptOut('Remove me from your mailing list').matched).toBe(true);
  });
});

describe('detectOptOut — what must NOT fire', () => {
  it('ignores an unsubscribe footer quoted back at us with ">" lines', () => {
    const reply = [
      'Teşekkürler, fiyat listesini bekliyorum.',
      '',
      'On Mon, 1 Sep 2026 at 10:00, Jeeta <info@example.com> wrote:',
      '> Kampanyamız başladı!',
      '> Listeden çıkmak için tıklayın: https://example.com/u/abc',
      '> unsubscribe',
    ].join('\n');
    expect(detectOptOut(reply).matched).toBe(false);
  });
  it('ignores an order cancellation — "iptal" is not an opt-out', () => {
    expect(detectOptOut('Siparişimi iptal edin lütfen, yanlış ürün geldi.').matched).toBe(false);
  });
  it('does not fire on a word that merely CONTAINS a trigger', () => {
    expect(detectOptOut('Siparişimin durumu nedir?').matched).toBe(false);
    expect(detectOptOut('Stopaj oranını sorabilir miyim?').matched).toBe(false);
  });
  it('accepts a bare STOP / DUR / İPTAL only when it is the whole message', () => {
    expect(detectOptOut('DUR').matched).toBe(true);
    expect(detectOptOut('stop').matched).toBe(true);
    expect(detectOptOut('İPTAL').matched).toBe(true);
    expect(detectOptOut('Stop by the office tomorrow').matched).toBe(false);
  });
  it('answers false for nothing at all', () => {
    expect(detectOptOut('').matched).toBe(false);
    expect(detectOptOut(null).matched).toBe(false);
    expect(detectOptOut(undefined).matched).toBe(false);
  });
});

/** Spec §7.3: "her kanalda geçerlidir (WhatsApp ve Instagram için yanlış-pozitif testleriyle)". Chat messages are short. */
describe('detectOptOut — chat-style false positives (WhatsApp, Instagram)', () => {
  it.each([
    'dur bi dakika',
    'Dur, adresi yanlış yazdım',
    'iptal mi oldu sipariş?',
    'stop',                               // positive control is below; this line is the whole message
  ])('"%s" is judged on its own words', (text) => {
    const expected = text === 'stop';
    expect(detectOptOut(text).matched).toBe(expected);
  });
  it('does not fire on emoji, a sticker caption or a voice-note placeholder', () => {
    expect(detectOptOut('👍').matched).toBe(false);
    expect(detectOptOut('🙏🙏 teşekkürler').matched).toBe(false);
    expect(detectOptOut('ret ettiler mi başvurumu?').matched).toBe(false);
  });
  it('fires on a chat-style whole-message refusal', () => {
    expect(detectOptOut('ÇIK').matched).toBe(true);
    expect(detectOptOut('  iptal  ').matched).toBe(true);
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/domain/optout`
Expected: FAIL with `Cannot find module './optout-keywords' from 'src/domain/optout/optout-keywords.spec.ts'`.

- [ ] **Step 3: Copy the v1 file and apply exactly these edits**

From the repository root (v1 stays untouched):

```bash
mkdir -p v2/services/conversation/src/domain/optout
cp backend/src/modules/marketing/channels/inbound/optout-keywords.ts v2/services/conversation/src/domain/optout/optout-keywords.ts
```

Edits in `v2/services/conversation/src/domain/optout/optout-keywords.ts`, top to bottom:

1. Delete the first two lines, i.e. the import and the blank line after it:

   ```ts
   import { stripQuotedReply } from '../email-reply-text';

   ```

2. Delete the whole `export interface OptOutOptions` block (v1 lines 39–50, from `export interface OptOutOptions {` to its closing `}`, and the blank line after it).

3. In the token-matching loop, before:

   ```ts
         const want = pattern[i];
         const got = tokens[start + i];
   ```

   after (`noUncheckedIndexedAccess` is on in v2):

   ```ts
         const want = pattern[i] ?? '';
         const got = tokens[start + i] ?? '';
   ```

4. Replace the whole `humanText` function. Before (v1 lines 139–148 open it):

   ```ts
   /** The part the human typed, with any quote of ours removed. */
   function humanText(text: string, opts: OptOutOptions): string {
     let source = String(text ?? '');
     if (opts.skipFirstLine) {
       const lines = source.split(/\r?\n/);
       // Only a first line that OPENS a block is the prepended subject. A message
       // that is one line long is the message.
       if (lines.length > 2 && !lines[1].trim()) source = lines.slice(2).join('\n');
     }
     return stripQuotedReply(source)
   ```

   After (the chained `.split(...)`, `.filter(...)` and `.join(...)` lines that follow stay as they are):

   ```ts
   /** The part the human typed: v2 channels deliver quote-stripped text and the subject separately (contracts §4.3). */
   function humanText(text: string): string {
     return String(text ?? '')
   ```

   In the same function, replace the two comment lines

   ```ts
       // Belt and braces over `stripQuotedReply`: an interleaved answer legitimately
       // keeps quoted lines around it, and OUR footer is in those lines.
   ```

   with

   ```ts
       // The mail channel already cut the quoted thread; a `>` line that survives
       // (an interleaved answer keeps them) may hold OUR footer, so it never counts.
   ```

5. The exported function. Before:

   ```ts
   export function detectOptOut(
     text: string | null | undefined,
     opts: OptOutOptions = {},
   ): OptOutDetection {
     const tokens = words(humanText(String(text ?? ''), opts));
   ```

   After:

   ```ts
   export function detectOptOut(text: string | null | undefined): OptOutDetection {
     const tokens = words(humanText(String(text ?? '')));
   ```

6. The whole-message branch. Before:

   ```ts
     if (tokens.length <= WHOLE_MESSAGE_MAX_TOKENS && WHOLE_MESSAGE_WORDS.includes(tokens[0])) {
       return { matched: true, phrase: tokens[0] };
   ```

   After:

   ```ts
     if (tokens.length <= WHOLE_MESSAGE_MAX_TOKENS && WHOLE_MESSAGE_WORDS.includes(tokens[0] ?? '')) {
       return { matched: true, phrase: tokens[0] ?? null };
   ```

Nothing else changes: the phrase list, `WHOLE_MESSAGE_WORDS`, `WHOLE_MESSAGE_MAX_TOKENS`, the normalisation and `words` are v1's. To check the result, run `diff backend/src/modules/marketing/channels/inbound/optout-keywords.ts v2/services/conversation/src/domain/optout/optout-keywords.ts` from the repository root. It must show exactly the six hunks above: two deletions, one two-line change, the `humanText` header, the comment, the `detectOptOut` header and the whole-message branch.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/domain/optout`
Expected: PASS, 16 tests.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/domain/optout
git commit -m "feat(v2-conversation): lift detectOptOut for every channel"
```

### Task 4: Pure domain rules — automation decision, re-trigger rule, list cursor

**Files:**
- Create: `v2/services/conversation/src/domain/ingest/automation-decision.ts`
- Create: `v2/services/conversation/src/domain/retrigger/retrigger-rule.ts`
- Create: `v2/services/conversation/src/domain/views/list-cursor.ts`
- Test: `v2/services/conversation/src/domain/ingest/automation-decision.spec.ts`, `v2/services/conversation/src/domain/retrigger/retrigger-rule.spec.ts`, `v2/services/conversation/src/domain/views/list-cursor.spec.ts`

**Interfaces:**
- Consumes:
  - from plan 01a, `@jeeta/contracts` (§6.3(c) `vocabulary.ts`, §4.3): `type AiMode`, `AttentionKind`, `AutomationMode`, `InboundAutomation`, `NoReplyReason`, `RetriggerCause`.
- Produces:
  - `interface AttentionRequest { kind: AttentionKind; code: string | null }`;
  - `interface AutomationFacts`, with the fields of the file below;
  - `type AutomationDecision = { trigger: true } | { trigger: false; reason: NoReplyReason; code: string | null; attention: AttentionRequest | null }`;
  - `attentionForSuppression(code: string): AttentionRequest | null`;
  - `kvkkGateOpen(s: { privacyNoticeUrl: string | null; kvkkTransferConfirmedAt: Date | null }): boolean` (C07-10: the one definition of the open KVKK gate; ingest, `WriteOutboundTurn.policy`, the re-trigger and both `permitFacts` adapters use it);
  - `decideAutomation(f: AutomationFacts): AutomationDecision`;
  - `interface RetriggerTurn { answered: boolean; noReplyReason: NoReplyReason | null; noReplyCode: string | null; observedAtMs: number }`;
  - `type RetriggerBlockers`;
  - `type RetriggerVerdict = { kind: 'skip' } | { kind: 'retrigger' } | { kind: 'replace'; reason: NoReplyReason; code: string | null }`;
  - `decideRetrigger(cause, turn, nowMs, maxReplyDelayMs, blockers): RetriggerVerdict`;
  - `encodeListCursor(at: Date, id: string): string`, `decodeListCursor(cursor: string | null): { at: Date; id: string } | null`.

`decideAutomation` is the table of contracts §6.3(c) *IngestInboundTurn* step 10. Rows are evaluated in this order:
1. the channel suppressed the turn → `AUTOMATION_SUPPRESSED{code}`, with attention unless the code is backlog (`FIRST_CONNECT`, `UIDVALIDITY_RESET`, `FIRST_SYNC`);
2. empty text → `EMPTY_TEXT`, with attention `SUPPRESSED_INBOUND{EMPTY_TEXT}`;
3. opted out → `OPTED_OUT`;
4. account AI off → `ACCOUNT_AI_OFF`;
5. the channel is in `HUMAN_ONLY` mode, or the account mode is neither `AUTO` nor (`CANARY` and probe) → `CHANNEL_HUMAN_ONLY`;
6. AI mode `OFF` / `RESTORE_HOLD` → `AI_OFF` / `RESTORE_HOLD`;
7. paused → `PAUSED`, with attention `PAUSED_INBOUND`;
8. halted → `SENDS_HALTED`;
9. a non-probe contact while the KVKK gate is closed (C07-10: no privacy link or no recorded declaration) → `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` with attention `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`;
10. a new non-probe contact over the hourly cap → `AUTOMATION_SUPPRESSED{FIRST_CONTACT_CAP}` with attention.

A paused conversation additionally raises `PAUSED_INBOUND` whenever the row itself raised no attention. The KVKK row comes after the operational obstacles on purpose: a turn the AI would not answer anyway (account AI off, AI mode off, paused, halted) keeps that reason, and the KVKK reason marks exactly the customer turns that the missing declaration alone holds back.

`decideRetrigger` is spec §7.3 "Yeniden tetikleme":
- the newest inbound turn is re-opened only when it is unanswered, its reason is exactly the lifted obstacle (`PAUSED`, `SENDS_HALTED` or `AI_OFF`; `RESTORE_HOLD` is never a cause), and it is younger than the channel's maximum reply delay;
- when another obstacle still blocks, the reason is replaced by the first failing row of the same table, so the turn waits for that obstacle instead; the KVKK gate is one of those rows (C07-10).

Before Step 1, check that the `@jeeta/contracts` on `main` carries the C07-10 lines (run from `v2/`):

```bash
grep -c 'KVKK_NOT_CONFIRMED' libs/contracts/src/conversation/vocabulary.ts libs/contracts/src/conversation/rules.ts libs/contracts/src/channel/channel.ts libs/contracts/src/errors.ts
grep -c 'kvkkTransferConfirmed' libs/contracts/src/conversation/schemas.ts
grep -c 'kvkkConfirmed' libs/contracts/src/conversation/rules.ts
```

Expected: every count of the first command is at least `1` (`vocabulary.ts`: `REPLY_POLICY_CODES`; `rules.ts`: the two new rules and `PERMIT_DENY`; `channel.ts`: `SEND_PERMIT_DENY_CODES` and `SEND_FAILURE_CODES`; `errors.ts`: `CONV_KVKK_NOT_CONFIRMED`), then `3` (`kvkkTransferConfirmed` in the request schema, `kvkkTransferConfirmedAt` and `kvkkTransferConfirmedBy` in `SettingsViewSchema`), then at least `4` (`ReplyPolicyInput`, `SendPermitInput` and the two rules). A `0` means contracts.md and plan 01a's library have not taken C07-10 yet: stop and get them updated first; this plan never defines an error code, a vocabulary value, a policy rule or a schema field itself (PLAN-RULES 15).

- [ ] **Step 1: Write the failing tests**

`v2/services/conversation/src/domain/ingest/automation-decision.spec.ts`:

```ts
import { attentionForSuppression, decideAutomation, kvkkGateOpen, type AutomationFacts } from './automation-decision';

const base: AutomationFacts = {
  automation: { state: 'allowed' }, channelMode: 'AUTO', hasText: true, contactOptedOut: false, accountAiEnabled: true,
  accountAutomationMode: 'AUTO', isProbe: false, aiMode: 'ON', conversationPaused: false, sendsHalted: false,
  kvkkConfirmed: true, newContact: false, firstContactsLastHour: 0, firstContactCapPerHour: 10,
};

describe('decideAutomation — the ingest table (contracts §6.3(c) step 10)', () => {
  it('triggers the AI when nothing blocks', () => {
    expect(decideAutomation(base)).toEqual({ trigger: true });
  });
  it.each([
    [{ automation: { state: 'suppressed', code: 'UNAUTHENTICATED_SENDER' } }, 'AUTOMATION_SUPPRESSED', 'UNAUTHENTICATED_SENDER', { kind: 'SUPPRESSED_INBOUND', code: 'UNAUTHENTICATED_SENDER' }],
    [{ hasText: false }, 'EMPTY_TEXT', null, { kind: 'SUPPRESSED_INBOUND', code: 'EMPTY_TEXT' }],
    [{ contactOptedOut: true }, 'OPTED_OUT', null, null],
    [{ accountAiEnabled: false }, 'ACCOUNT_AI_OFF', null, null],
    [{ channelMode: 'HUMAN_ONLY' }, 'CHANNEL_HUMAN_ONLY', null, null],
    [{ accountAutomationMode: 'HALTED' }, 'CHANNEL_HUMAN_ONLY', null, null],
    [{ aiMode: 'OFF' }, 'AI_OFF', null, null],
    [{ aiMode: 'RESTORE_HOLD' }, 'RESTORE_HOLD', null, null],
    [{ conversationPaused: true }, 'PAUSED', null, { kind: 'PAUSED_INBOUND', code: null }],
    [{ sendsHalted: true }, 'SENDS_HALTED', null, null],
    [{ kvkkConfirmed: false }, 'AUTOMATION_SUPPRESSED', 'KVKK_NOT_CONFIRMED', { kind: 'SUPPRESSED_INBOUND', code: 'KVKK_NOT_CONFIRMED' }],
    [{ newContact: true, firstContactsLastHour: 10 }, 'AUTOMATION_SUPPRESSED', 'FIRST_CONTACT_CAP', { kind: 'SUPPRESSED_INBOUND', code: 'FIRST_CONTACT_CAP' }],
  ] as const)('%j → %s{%s}', (patch, reason, code, attention) => {
    expect(decideAutomation({ ...base, ...patch })).toEqual({ trigger: false, reason, code, attention });
  });
  it('takes the FIRST matching row: opted out beats paused and halted', () => {
    const d = decideAutomation({ ...base, contactOptedOut: true, conversationPaused: true, sendsHalted: true });
    expect(d).toMatchObject({ trigger: false, reason: 'OPTED_OUT' });
  });
  it('raises PAUSED_INBOUND on a paused conversation when the matching row raises nothing itself', () => {
    expect(decideAutomation({ ...base, aiMode: 'OFF', conversationPaused: true }))
      .toEqual({ trigger: false, reason: 'AI_OFF', code: null, attention: { kind: 'PAUSED_INBOUND', code: null } });
    expect(decideAutomation({ ...base, hasText: false, conversationPaused: true }))
      .toMatchObject({ attention: { kind: 'SUPPRESSED_INBOUND', code: 'EMPTY_TEXT' } });
  });
  it('lets a probe through the canary mode and never caps a probe as a first contact', () => {
    expect(decideAutomation({ ...base, accountAutomationMode: 'CANARY', isProbe: true })).toEqual({ trigger: true });
    expect(decideAutomation({ ...base, accountAutomationMode: 'CANARY' })).toMatchObject({ reason: 'CHANNEL_HUMAN_ONLY' });
    expect(decideAutomation({ ...base, isProbe: true, newContact: true, firstContactsLastHour: 99 })).toEqual({ trigger: true });
  });
  it('KVKK gate (spec §7.3 "KVKK kapısı", C07-10): exempts a probe, keeps an operational reason, and opens only with link and declaration', () => {
    expect(decideAutomation({ ...base, isProbe: true, kvkkConfirmed: false })).toEqual({ trigger: true });
    expect(decideAutomation({ ...base, kvkkConfirmed: false, aiMode: 'OFF' })).toMatchObject({ reason: 'AI_OFF', code: null });
    expect(decideAutomation({ ...base, kvkkConfirmed: false, newContact: true, firstContactsLastHour: 99 })).toMatchObject({ code: 'KVKK_NOT_CONFIRMED' });
    const at = new Date('2026-10-03T09:00:00.000Z');
    expect(kvkkGateOpen({ privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmedAt: at })).toBe(true);
    expect(kvkkGateOpen({ privacyNoticeUrl: null, kvkkTransferConfirmedAt: at })).toBe(false);
    expect(kvkkGateOpen({ privacyNoticeUrl: '   ', kvkkTransferConfirmedAt: at })).toBe(false);
    expect(kvkkGateOpen({ privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmedAt: null })).toBe(false);
  });
  it('caps first contacts only for a contact created by this ingest', () => {
    expect(decideAutomation({ ...base, newContact: false, firstContactsLastHour: 99 })).toEqual({ trigger: true });
    expect(decideAutomation({ ...base, newContact: true, firstContactsLastHour: 9 })).toEqual({ trigger: true });
  });
});

describe('attentionForSuppression', () => {
  it('maps own kinds, keeps backlog silent and sends every other code to SUPPRESSED_INBOUND', () => {
    expect(attentionForSuppression('WEAK_IDENTITY')).toEqual({ kind: 'WEAK_IDENTITY', code: null });
    expect(attentionForSuppression('MEDIA_ONLY')).toEqual({ kind: 'MEDIA_ONLY', code: null });
    expect(attentionForSuppression('MESSAGE_REQUEST')).toEqual({ kind: 'MESSAGE_REQUEST', code: null });
    for (const c of ['FIRST_CONNECT', 'UIDVALIDITY_RESET', 'FIRST_SYNC']) expect(attentionForSuppression(c)).toBeNull();
    expect(attentionForSuppression('REPLY_TO_UNVERIFIED')).toEqual({ kind: 'SUPPRESSED_INBOUND', code: 'REPLY_TO_UNVERIFIED' });
    expect(attentionForSuppression('A_FUTURE_CODE')).toEqual({ kind: 'SUPPRESSED_INBOUND', code: 'A_FUTURE_CODE' });
  });
});
```


`v2/services/conversation/src/domain/retrigger/retrigger-rule.spec.ts`:

```ts
import { decideRetrigger, type RetriggerBlockers, type RetriggerTurn } from './retrigger-rule';

const free: RetriggerBlockers = {
  contactOptedOut: false, accountAiEnabled: true, accountAutomationMode: 'AUTO', isProbe: false, aiMode: 'ON',
  conversationPaused: false, sendsHalted: false, kvkkConfirmed: true,
};
const HOUR = 3_600_000;
const turn = (p: Partial<RetriggerTurn> = {}): RetriggerTurn =>
  ({ answered: false, noReplyReason: 'PAUSED', noReplyCode: null, observedAtMs: 0, ...p });

describe('decideRetrigger (spec §7.3 "Yeniden tetikleme")', () => {
  it('re-opens the turn whose reason is the lifted obstacle', () => {
    expect(decideRetrigger('PAUSED', turn(), HOUR - 1, HOUR, free)).toEqual({ kind: 'retrigger' });
  });
  it('matches CANCELLED{cause} and DECLINE{cause} too (D157)', () => {
    expect(decideRetrigger('SENDS_HALTED', turn({ noReplyReason: 'CANCELLED', noReplyCode: 'SENDS_HALTED' }), 0, HOUR, free)).toEqual({ kind: 'retrigger' });
    expect(decideRetrigger('AI_OFF', turn({ noReplyReason: 'DECLINE', noReplyCode: 'AI_OFF' }), 0, HOUR, free)).toEqual({ kind: 'retrigger' });
  });
  it('skips an answered turn, another reason, and a turn older than the max reply delay', () => {
    expect(decideRetrigger('PAUSED', turn({ answered: true }), 0, HOUR, free)).toEqual({ kind: 'skip' });
    expect(decideRetrigger('PAUSED', turn({ noReplyReason: 'RESTORE_HOLD' }), 0, HOUR, free)).toEqual({ kind: 'skip' });
    expect(decideRetrigger('PAUSED', turn(), HOUR, HOUR, free)).toEqual({ kind: 'skip' });
  });
  it('replaces the reason with the obstacle that still blocks, so the turn waits for that one', () => {
    expect(decideRetrigger('PAUSED', turn(), 0, HOUR, { ...free, sendsHalted: true }))
      .toEqual({ kind: 'replace', reason: 'SENDS_HALTED', code: null });
    expect(decideRetrigger('SENDS_HALTED', turn({ noReplyReason: 'SENDS_HALTED' }), 0, HOUR, { ...free, aiMode: 'OFF' }))
      .toEqual({ kind: 'replace', reason: 'AI_OFF', code: null });
    expect(decideRetrigger('PAUSED', turn(), 0, HOUR, { ...free, kvkkConfirmed: false }))          // C07-10
      .toEqual({ kind: 'replace', reason: 'AUTOMATION_SUPPRESSED', code: 'KVKK_NOT_CONFIRMED' });
    expect(decideRetrigger('PAUSED', turn(), 0, HOUR, { ...free, kvkkConfirmed: false, isProbe: true })).toEqual({ kind: 'retrigger' });
  });
});
```


`v2/services/conversation/src/domain/views/list-cursor.spec.ts`:

```ts
import { decodeListCursor, encodeListCursor } from './list-cursor';

describe('list-conversations keyset cursor', () => {
  it('round-trips the sort time and the id', () => {
    const at = new Date('2026-10-02T09:00:00.123Z');
    const c = encodeListCursor(at, '0199a000-0000-7000-8000-000000000004');
    expect(c).toBe('2026-10-02T09:00:00.123Z|0199a000-0000-7000-8000-000000000004');
    expect(decodeListCursor(c)).toEqual({ at, id: '0199a000-0000-7000-8000-000000000004' });
  });
  it('treats null and a malformed cursor as "from the start"', () => {
    expect(decodeListCursor(null)).toBeNull();
    expect(decodeListCursor('garbage')).toBeNull();
    expect(decodeListCursor('not-a-date|0199a000-0000-7000-8000-000000000004')).toBeNull();
  });
});
```


- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/domain/ingest src/domain/retrigger src/domain/views`
Expected: FAIL, three suites, each with `Cannot find module` for its subject file.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/domain/ingest/automation-decision.ts`:

```ts
import type { AiMode, AttentionKind, AutomationMode, InboundAutomation, NoReplyReason } from '@jeeta/contracts';

/** Attention slot written next to a reason (contracts §6.3(c) IngestInboundTurn step 10). */
export interface AttentionRequest { kind: AttentionKind; code: string | null }

/** Everything the automation decision of an inbound turn reads; dbNow-based numbers are computed by the caller. */
export interface AutomationFacts {
  automation: InboundAutomation;            // the channel's verdict (envelope.automation)
  channelMode: 'AUTO' | 'HUMAN_ONLY';       // envelope.channelMode (D95)
  hasText: boolean;                         // text non-empty after trimming, or a captioned attachment
  contactOptedOut: boolean;
  accountAiEnabled: boolean;
  accountAutomationMode: AutomationMode;    // channel_accounts.automationMode (D163)
  isProbe: boolean;
  aiMode: AiMode;
  conversationPaused: boolean;
  sendsHalted: boolean;
  /** kvkkGateOpen(settings): the privacy link and the KVKK transfer declaration are recorded (C07-10). */
  kvkkConfirmed: boolean;
  /** The contact was created by this ingest (step 3) — only then the first-contact cap applies. */
  newContact: boolean;
  firstContactsLastHour: number;            // S5
  firstContactCapPerHour: number;           // CONV_FIRST_CONTACT_CAP_PER_HOUR
}

export type AutomationDecision =
  | { trigger: true }
  | { trigger: false; reason: NoReplyReason; code: string | null; attention: AttentionRequest | null };

/** Channel suppression codes that are backlog, not a human's job (FIRST_CONNECT, UIDVALIDITY_RESET, FIRST_SYNC). */
const BACKLOG_CODES: ReadonlySet<string> = new Set(['FIRST_CONNECT', 'UIDVALIDITY_RESET', 'FIRST_SYNC']);
/** Suppression codes that name their own attention kind. */
const OWN_KIND: Readonly<Record<string, AttentionKind>> = {
  WEAK_IDENTITY: 'WEAK_IDENTITY', MEDIA_ONLY: 'MEDIA_ONLY', MESSAGE_REQUEST: 'MESSAGE_REQUEST',
};

/** Suppression → attention map (contracts §6.3(c) step 10): unknown future codes are a human's job too. */
export function attentionForSuppression(code: string): AttentionRequest | null {
  if (BACKLOG_CODES.has(code)) return null;
  const own = OWN_KIND[code];
  return own !== undefined ? { kind: own, code: null } : { kind: 'SUPPRESSED_INBOUND', code };
}

const no = (reason: NoReplyReason, code: string | null, attention: AttentionRequest | null): AutomationDecision =>
  ({ trigger: false, reason, code, attention });

/** Spec §7.3 "KVKK kapısı" (C07-10): the AI may answer a customer only while the privacy-notice link is set (not blank)
 *  and the operator's dated KVKK transfer declaration is recorded. The one definition; ingest, the policy call, the
 *  re-trigger and the send-permit facts all use it. */
export function kvkkGateOpen(s: { privacyNoticeUrl: string | null; kvkkTransferConfirmedAt: Date | null }): boolean {
  return s.privacyNoticeUrl !== null && s.privacyNoticeUrl.trim() !== '' && s.kvkkTransferConfirmedAt !== null;
}

/** The table of IngestInboundTurn step 10, in order; the first match decides. A paused conversation raises
 *  PAUSED_INBOUND whichever row matched, unless that row raised its own attention (D169, D242). */
export function decideAutomation(f: AutomationFacts): AutomationDecision {
  const d = firstMatch(f);
  if (d.trigger || !f.conversationPaused || d.attention !== null) return d;
  return { ...d, attention: { kind: 'PAUSED_INBOUND', code: null } };
}

function firstMatch(f: AutomationFacts): AutomationDecision {
  if (f.automation.state === 'suppressed') return no('AUTOMATION_SUPPRESSED', f.automation.code, attentionForSuppression(f.automation.code));
  if (!f.hasText) return no('EMPTY_TEXT', null, { kind: 'SUPPRESSED_INBOUND', code: 'EMPTY_TEXT' });
  if (f.contactOptedOut) return no('OPTED_OUT', null, null);
  if (!f.accountAiEnabled) return no('ACCOUNT_AI_OFF', null, null);
  const canaryProbe = f.accountAutomationMode === 'CANARY' && f.isProbe;
  if (f.channelMode === 'HUMAN_ONLY' || !(f.accountAutomationMode === 'AUTO' || canaryProbe)) return no('CHANNEL_HUMAN_ONLY', null, null);
  if (f.aiMode !== 'ON') return no(f.aiMode === 'RESTORE_HOLD' ? 'RESTORE_HOLD' : 'AI_OFF', null, null);
  if (f.conversationPaused) return no('PAUSED', null, { kind: 'PAUSED_INBOUND', code: null });
  if (f.sendsHalted) return no('SENDS_HALTED', null, null);
  if (!f.isProbe && !f.kvkkConfirmed) {                        // C07-10: probes are exempt (synthetic traffic only)
    return no('AUTOMATION_SUPPRESSED', 'KVKK_NOT_CONFIRMED', { kind: 'SUPPRESSED_INBOUND', code: 'KVKK_NOT_CONFIRMED' });
  }
  if (f.newContact && !f.isProbe && f.firstContactsLastHour >= f.firstContactCapPerHour) {
    return no('AUTOMATION_SUPPRESSED', 'FIRST_CONTACT_CAP', { kind: 'SUPPRESSED_INBOUND', code: 'FIRST_CONTACT_CAP' });
  }
  return { trigger: true };
}
```


`v2/services/conversation/src/domain/retrigger/retrigger-rule.ts`:

```ts
import type { NoReplyReason, RetriggerCause } from '@jeeta/contracts';
import { decideAutomation, type AutomationFacts } from '../ingest/automation-decision';

/** What spec §7.3 "Yeniden tetikleme" reads about the newest inbound turn. */
export interface RetriggerTurn {
  answered: boolean;
  noReplyReason: NoReplyReason | null;
  noReplyCode: string | null;
  observedAtMs: number;
}
/** Automation conditions 3–9 of the ingest table (9 = the KVKK gate, C07-10), evaluated now (D157). */
export type RetriggerBlockers = Pick<AutomationFacts,
  'contactOptedOut' | 'accountAiEnabled' | 'accountAutomationMode' | 'isProbe' | 'aiMode' | 'conversationPaused' | 'sendsHalted'
  | 'kvkkConfirmed'>;

export type RetriggerVerdict =
  | { kind: 'skip' }                                                   // not this obstacle's turn, answered or too old
  | { kind: 'retrigger' }                                              // clear the reason, aiGeneration + 1, turn-received
  | { kind: 'replace'; reason: NoReplyReason; code: string | null };  // another obstacle still blocks: wait for it

/** Pure: does lifting `cause` re-open the newest inbound turn (contracts §6.3(c) "Pause / resume / re-trigger")? */
export function decideRetrigger(cause: RetriggerCause, turn: RetriggerTurn, nowMs: number, maxReplyDelayMs: number,
  blockers: RetriggerBlockers): RetriggerVerdict {
  if (turn.answered) return { kind: 'skip' };
  const matches = turn.noReplyReason === cause
    || ((turn.noReplyReason === 'CANCELLED' || turn.noReplyReason === 'DECLINE') && turn.noReplyCode === cause);
  if (!matches) return { kind: 'skip' };
  if (nowMs >= turn.observedAtMs + maxReplyDelayMs) return { kind: 'skip' };
  const d = decideAutomation({
    ...blockers, automation: { state: 'allowed' }, channelMode: 'AUTO', hasText: true, newContact: false,
    firstContactsLastHour: 0, firstContactCapPerHour: 0,
  });
  return d.trigger ? { kind: 'retrigger' } : { kind: 'replace', reason: d.reason, code: d.code };
}
```


`v2/services/conversation/src/domain/views/list-cursor.ts`:

```ts
/** Opaque keyset cursor of v2.conversation.q.list: "<ISO time>|<conversation id>" (the sort key of the last row). */
export function encodeListCursor(at: Date, id: string): string {
  return `${at.toISOString()}|${id}`;
}

export function decodeListCursor(cursor: string | null): { at: Date; id: string } | null {
  if (cursor === null) return null;
  const bar = cursor.indexOf('|');
  if (bar <= 0) return null;
  const at = new Date(cursor.slice(0, bar));
  const id = cursor.slice(bar + 1);
  return Number.isNaN(at.getTime()) || !/^[0-9a-f-]{36}$/.test(id) ? null : { at, id };
}
```


- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/domain`
Expected: PASS, 4 suites (opt-out 16, automation 19, re-trigger 4, cursor 2 tests).

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/domain
git commit -m "feat(v2-conversation): automation decision table, re-trigger rule and list cursor"
```

### Task 5: Ports, the in-memory store and the repository contract suite

**Files:**
- Create: `v2/services/conversation/src/application/ports/{address-hasher,channel-account.repository,channel-gateway,consumer-lag,contact.repository,control-kv,conversation.repository,erasure-file,erasure-log.repository,gateway-account-reader,reply-proposal.repository,settings.repository,turn.repository}.port.ts`, `v2/services/conversation/src/application/ports/index.ts`
- Create: `v2/services/conversation/src/adapters/outbound/persistence/rows.ts` (the row shapes and mappers; Postgres and the fakes both read through them)
- Create: `v2/services/conversation/test/fakes/memory-db.fake.ts`, `v2/services/conversation/test/fakes/memory-repositories.fake.ts`
- Create: `v2/services/conversation/test/contracts/repositories.contract.ts`, `v2/services/conversation/test/contracts/memory-kit.ts`
- Test: `v2/services/conversation/test/contracts/repositories.memory.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `v2/libs/persistence/src/index.ts` (contracts §3.4): `TxHandle`, `UnitOfWork`, `UowOutcome<T>`, `DedupeKey`, `CommandKey`, `EventSink`, `JobQueue`, `NewJob`, `AuditLog`, `AuditEntry`, and `class InMemoryUnitOfWork` (`new InMemoryUnitOfWork({ clock })`, the reference dedupe/idempotency semantics).
  - plan 01a, `@jeeta/kernel` (§3.1): `type Clock`, `class FakeClock`.
  - plan 01a, `@jeeta/contracts` (§6.3(c)): `ConversationView`, `TurnView`, `UnansweredTurn`, `SendPermitInput`, `LoopTurn`, `ErasureFileRecord`, `ChannelGateway`, `ChannelGatewayRegistry`, `ChannelCallContext`, `DEFAULT_AI_NOTICE_TEXT`, `DEFAULT_TENANT_ID`, `CHANNEL_IMPLEMENTATIONS`, the vocabularies, `evaluateLoopGuard` input types.
  - plan 01a, `@jeeta/test-kit` (§3.8): `describeRepositoryContract<P>(name, { memory, postgres? }, cases)`.
- Produces:
  - the port interfaces of contracts §6.3(e), one per file, with C07-1 and C07-2: `ChannelAccountRepository` + `ChannelAccountRecord`, `ContactRepository` + `ContactRecord`, `ConversationRepository` + `ConversationRecord`, `TurnRepository` + `NewTurn` + `PendingOutbound` + `NoticeFacts`, `ReplyProposalRepository` + `ReplyProposalRecord`, `SettingsRepository` + `SettingsRecord`, `ErasureLogRepository`, `ErasureFile`, `AddressHasher` + `RingHashes`, `ControlKv`, `GatewayAccountReader`, `ConsumerLag`, and the re-exported `ChannelGateway`, `ChannelGatewayRegistry`, `ChannelCallContext`;
  - row types `ChannelAccountRow`, `ContactRow`, `ConversationRow`, `TurnRow`, `ReplyProposalRow`, `SettingsRow`, `ErasureRow`;
  - mappers `toAccountRecord`, `toContactRecord`, `toConversationRecord`, `toConversationView(r, contact, unconfirmedOutbound)`, `toTurnView(r, { lastAnswerTurnId, maxReplyDelayMs })`, `toProposalRecord(r, replyText)`, `toSettingsRecord`;
  - the in-memory store: `class MemoryDb { constructor(clock); s; snapshot(); restore(); seedSettings(tenantId); ofType(type); pendingJobs(kind) }`, `MemoryUnitOfWork`, `MemoryEventSink`, `MemoryJobQueue`, `MemoryAuditLog`;
  - `InMemoryChannelAccountRepository`, `InMemoryContactRepository`, `InMemoryConversationRepository`, `InMemoryTurnRepository(db, delays)`, `InMemoryReplyProposalRepository`, `InMemorySettingsRepository`, `InMemoryErasureLogRepository`;
  - `interface RepoKit`, `repositoryCases(kit: () => RepoKit, now: () => Date)`, `turn(p)`;
  - `memoryKit(): RepoKit`, `DELAYS`, `memoryClock`.

The port files are the `ts` block of contracts §6.3(e), split at its `// <file>.port.ts` comments, with the C07-1 and C07-2 additions. Each file imports only the types it uses.

`rows.ts` lives with the Postgres adapter because it is the column-for-column shape of the tables. The in-memory fakes store the same rows and read them through the same mappers. Postgres and the fakes therefore cannot drift on how a row becomes a `TurnView`. The contract suite pins it.

- [ ] **Step 1: Write the ports (types only; nothing to run yet)**

`v2/services/conversation/src/application/ports/address-hasher.port.ts`:

```ts
import type { ContactAddress } from '@jeeta/contracts';

/** HMAC-SHA256 under the CONV_SECRET_KEYS_FILE ring (D40). */
export interface RingHashes { current: string; all: readonly string[] }   // hex; `all` = one per ring key, current first
export interface AddressHasher {
  /** `current` is written to erasure_log; reapply (start, after a restore) matches erasure_log rows under `all`. */
  erasureHmacs(tenantId: string, channelAccountId: string, address: ContactAddress): RingHashes;
}
```


`v2/services/conversation/src/application/ports/channel-account.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type {
  Actor, AutomationMode, CapabilityDescriptor, ChannelAccountRegistered, ChannelAccountStatus, ChannelKind, ContactAddress,
  Transport,
} from '@jeeta/contracts';

export interface ChannelAccountRecord {
  id: string; tenantId: string; kind: ChannelKind; transport: Transport; role: 'BUSINESS' | 'PROBE';
  address: ContactAddress; displayName: string; probeCounterpart: ContactAddress | null; status: ChannelAccountStatus;
  automationMode: AutomationMode; capabilities: CapabilityDescriptor; aiEnabled: boolean; aiEnabledAt: Date | null;
  sourceObservedAt: Date; removedAt: Date | null; updatedAt: Date;
}
export interface ChannelAccountRepository {
  get(tx: TxHandle | null, tenantId: string, id: string): Promise<ChannelAccountRecord | null>;
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ChannelAccountRecord | null>;            // S2
  list(tenantId: string): Promise<ChannelAccountRecord[]>;
  /** Upsert from mail.mailbox-registered / phone.account-registered (or the start-up queries); capabilities from
   *  CHANNEL_IMPLEMENTATIONS[kind/transport]; 'stale' when observedAt (the event's occurredAt) < sourceObservedAt. */
  project(tx: TxHandle, tenantId: string, d: ChannelAccountRegistered, observedAt: Date): Promise<'inserted' | 'updated' | 'stale'>;
  /** From phone.app-state-changed (D182); an e-mail account stays AUTO. */
  applyMode(tx: TxHandle, tenantId: string, id: string, s: { automationMode: AutomationMode; observedAt: Date }): Promise<boolean>;
  markRemoved(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean>;
  setAiEnabled(tx: TxHandle, tenantId: string, id: string, enabled: boolean, by: Actor, at: Date): Promise<ChannelAccountRecord | null>;
}
```


`v2/services/conversation/src/application/ports/channel-gateway.port.ts`:

```ts
// contracts §4.4, D28: the channel ports live in @jeeta/contracts; this service re-exports them.
export type { ChannelCallContext, ChannelGateway, ChannelGatewayRegistry } from '@jeeta/contracts';
```


`v2/services/conversation/src/application/ports/consumer-lag.port.ts`:

```ts
/** num_pending of conversation--mail, --phone, --agent (MessageBus consumer info). */
export interface ConsumerLag { pending(): Promise<number | null> }
```


`v2/services/conversation/src/application/ports/contact.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { ContactAddress } from '@jeeta/contracts';

export interface ContactRecord {
  id: string; tenantId: string; channelAccountId: string; address: ContactAddress; isProbe: boolean;
  optedOutAt: Date | null; optOutTurnId: string | null; mergedInto: string | null; firstContactAiAt: Date | null; createdAt: Date;
}
export interface ContactRepository {
  /** Follows mergedInto to the survivor. created = this call inserted it. */
  findOrCreate(tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; address: ContactAddress; isProbe: boolean; at: Date }): Promise<{ contact: ContactRecord; created: boolean }>;
  get(tx: TxHandle | null, tenantId: string, id: string): Promise<ContactRecord | null>;
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null>;
  findByAddress(tx: TxHandle, tenantId: string, channelAccountId: string, address: ContactAddress): Promise<ContactRecord | null>;
  countFirstContactsSince(tx: TxHandle, tenantId: string, channelAccountId: string, dbNow: Date): Promise<number>; // S5
  markFirstContactAi(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void>;
  markOptedOut(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<boolean>;      // false = already
  clearOptOut(tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null>;
  upgradeInPlace(tx: TxHandle, tenantId: string, id: string, strong: ContactAddress): Promise<void>;
  markMerged(tx: TxHandle, tenantId: string, weakId: string, strongId: string, optedOutAt: Date | null): Promise<void>;
  listForErasure(tx: TxHandle, tenantId: string, channelAccountId: string): Promise<ContactRecord[]>;          // reapply: an erasure_log addressHmac ∈ erasureHmacs(address).all
  deleteWithMerged(tx: TxHandle, tenantId: string, id: string): Promise<{ conversationIds: string[]; mergedContactIds: string[]; inboundLedgerRefs: Array<{ kind: 'inbound_item' | 'observed_message'; id: string }>; turns: number }>;
}
```


`v2/services/conversation/src/application/ports/control-kv.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AiModeValue, AppError, SendsHaltedValue } from '@jeeta/contracts';

/** v2-control: this service's two keys (contracts §5.5). */
export interface ControlKv {
  /** `previousRevision` = compare-and-set (kvPut previousRevision, Contract addition C07-8): 0 = the key must not exist,
   *  n = it must still be at revision n. A halted:false write never lands on a breakglass halt:true written after this
   *  service read the key. */
  putSendsHalted(v: SendsHaltedValue, opts?: { previousRevision?: number }): Promise<Result<{ revision: number }, AppError>>;
  /** The stored value and its KV revision; null when the key is absent (an invalid value reads as absent, §5.5). */
  getSendsHalted(): Promise<Result<{ value: SendsHaltedValue; revision: number } | null, AppError>>;
  putAiMode(v: AiModeValue): Promise<Result<{ revision: number }, AppError>>;
}
```


`v2/services/conversation/src/application/ports/conversation.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { Actor, AttentionKind, ChannelKind, ConversationView, PauseReason } from '@jeeta/contracts';

export interface ConversationRecord {
  id: string; tenantId: string; channelAccountId: string; contactId: string; channel: ChannelKind; status: 'OPEN' | 'CLOSED';
  isProbe: boolean; subject: string | null; gatewayThreadKey: string | null; aiPaused: boolean; pausedBy: Actor | null;
  pausedAt: Date | null; pauseReason: PauseReason | null; aiGeneration: number; aiNoticeOwed: boolean;
  attention: { kind: AttentionKind; code: string | null; since: Date } | null;
  lastInboundTurnId: string | null; lastInboundAt: Date | null; lastAnswerTurnId: string | null; lastMessageAt: Date | null;
  openedAt: Date; closedAt: Date | null;
}
export interface ConversationRepository {
  dbNow(tx: TxHandle): Promise<Date>;                                                                         // S1
  /** S3 then S2's FOR UPDATE. */
  openOrLock(tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; contactId: string; channel: ChannelKind; isProbe: boolean; subject: string | null; gatewayThreadKey: string | null; at: Date }): Promise<{ conversation: ConversationRecord; created: boolean }>;
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null>;              // S2
  lockForShare(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null>;               // S13
  get(tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationRecord | null>;
  /** Contract addition C07-2: reads inside the caller's transaction when tx is given, so a command's stored reply
   *  shows the state it just wrote. */
  view(tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationView | null>;
  list(q: { tenantId: string; status: 'OPEN' | 'CLOSED' | null; channelAccountId: string | null; awaitingReply: boolean | null; attention: boolean | null; aiPaused: boolean | null; includeProbe: boolean; cursor: string | null; limit: number }): Promise<{ items: ConversationView[]; nextCursor: string | null }>;
  setPause(tx: TxHandle, tenantId: string, id: string, p: { paused: true; by: Actor; at: Date; reason: PauseReason } | { paused: false; noticeOwed: boolean }): Promise<boolean>;
  setAttention(tx: TxHandle, tenantId: string, id: string, a: { kind: AttentionKind; code: string | null; at: Date } | null): Promise<void>;
  recordInbound(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<void>;
  recomputeAnswer(tx: TxHandle, tenantId: string, id: string): Promise<string | null>;                       // S6
  recomputeInbound(tx: TxHandle, tenantId: string, id: string): Promise<void>;                               // after merge
  bumpGeneration(tx: TxHandle, tenantId: string, id: string): Promise<number>;
  clearNoticeOwed(tx: TxHandle, tenantId: string, id: string): Promise<void>;
  close(tx: TxHandle, tenantId: string, id: string, by: Actor, at: Date): Promise<boolean>;
  retriggerCandidates(tenantId: string, cause: 'PAUSED' | 'SENDS_HALTED' | 'AI_OFF', afterId: string, limit: number): Promise<string[]>; // S11
  stats(tenantId: string): Promise<{ pausedConversations: number; attentionOpen: number }>;
  /** Contract addition C07-2 (merge-contact): the contact's OPEN conversation on the account, FOR UPDATE. */
  openOfContact(tx: TxHandle, tenantId: string, channelAccountId: string, contactId: string): Promise<ConversationRecord | null>;
  /** Contract addition C07-2 (merge-contact): every conversation of fromContactId now belongs to toContactId. */
  repointContact(tx: TxHandle, tenantId: string, fromContactId: string, toContactId: string): Promise<number>;
}
```


`v2/services/conversation/src/application/ports/erasure-file.port.ts`:

```ts
import type { ErasureFileRecord } from '@jeeta/contracts';

/** CONV_ERASURE_LOG_FILE: append + fsync; read at start (spec §10.4). */
export interface ErasureFile { append(r: ErasureFileRecord): Promise<void>; readAll(): Promise<ErasureFileRecord[]> }
```


`v2/services/conversation/src/application/ports/erasure-log.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { Actor, ErasureFileRecord } from '@jeeta/contracts';

export interface ErasureLogRepository {
  insert(tx: TxHandle, r: ErasureFileRecord & { requestedBy: Actor; conversationsDeleted: number; turnsDeleted: number; reapplied: boolean }): Promise<void>;
  has(tenantId: string, erasureId: string): Promise<boolean>;
  markFileWritten(tenantId: string, erasureId: string, at: Date): Promise<void>;
  markConfirmed(tx: TxHandle, tenantId: string, erasureId: string, service: 'mail' | 'phone' | 'agent', at: Date): Promise<boolean>;
  markAllConfirmed(tx: TxHandle, tenantId: string, erasureId: string, at: Date): Promise<void>;
  unwritten(tenantId: string, limit: number): Promise<ErasureFileRecord[]>;
  unconfirmedStats(tenantId: string): Promise<{ count: number; oldestAgeMs: number | null }>;
}
```


`v2/services/conversation/src/application/ports/gateway-account-reader.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, AutomationMode, ChannelAccountRegistered } from '@jeeta/contracts';

/** v2.mail.q.mailboxes + v2.phone.q.accounts. */
export interface GatewayAccountReader { listAccounts(): Promise<Result<Array<{ account: ChannelAccountRegistered; automationMode: AutomationMode; observedAt: Date }>, AppError>> }
```


`v2/services/conversation/src/application/ports/reply-proposal.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { ReplyDecision, ReplyVerdict } from '@jeeta/contracts';

/** decision.kind and its code are stored; a REPLY's text lives in the accepted turn (read back as ''). */
export interface ReplyProposalRecord { attemptId: string; conversationId: string; triggerTurnId: string; aiGeneration: number; epoch: number; decision: ReplyDecision; verdict: ReplyVerdict }
export interface ReplyProposalRepository {
  lock(tx: TxHandle, tenantId: string, attemptId: string): Promise<ReplyProposalRecord | null>;
  insert(tx: TxHandle, tenantId: string, r: ReplyProposalRecord & { decidedAt: Date }): Promise<void>;
  raiseEpoch(tx: TxHandle, tenantId: string, attemptId: string, epoch: number): Promise<void>;
}
```


`v2/services/conversation/src/application/ports/settings.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { Actor, AiMode } from '@jeeta/contracts';

export interface SettingsRecord {
  aiMode: AiMode; aiModeChangedAt: Date; aiModeChangedBy: Actor; aiModeReason: string | null;
  sendsHalted: boolean; sendsHaltedAt: Date | null; sendsHaltedBy: Actor | null; haltReason: string | null;
  aiNoticeText: string; privacyNoticeUrl: string | null;
  /** C07-10: the operator's dated KVKK transfer statement (spec §10.4 (b)) and the actor who recorded it; both null until recorded. */
  kvkkTransferConfirmedAt: Date | null; kvkkTransferConfirmedBy: Actor | null;
}
export interface SettingsRepository {
  read(tx: TxHandle | null, tenantId: string, lock: 'share' | 'update' | 'none'): Promise<SettingsRecord>;
  setAiMode(tx: TxHandle, tenantId: string, mode: AiMode, by: Actor, at: Date, reason: string | null): Promise<AiMode>;   // returns previous
  setHalted(tx: TxHandle, tenantId: string, halted: boolean, by: Actor, at: Date, reason: string | null): Promise<boolean>; // false = unchanged
  setNotice(tx: TxHandle, tenantId: string, aiNoticeText: string, privacyNoticeUrl: string | null): Promise<SettingsRecord>;
  /** C07-10, set-notice-settings: record (at, by) or clear (null) the KVKK transfer confirmation; returns the row after it. */
  setKvkkTransferConfirmed(tx: TxHandle, tenantId: string, confirmed: { at: Date; by: Actor } | null): Promise<SettingsRecord>;
}
```


`v2/services/conversation/src/application/ports/turn.repository.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type {
  Actor, CancelReason, ChannelKind, LoopTurn, NoReplyReason, PendingReason, SendPermitInput, Transport, TurnView,
  UnansweredTurn,
} from '@jeeta/contracts';

export interface NewTurn {
  id: string; tenantId: string; conversationId: string; channelAccountId: string;
  direction: 'INBOUND' | 'OUTBOUND' | 'ECHO'; author: 'CUSTOMER' | 'AI' | 'OPERATOR' | 'SYSTEM' | 'EXTERNAL';
  status: 'RECEIVED' | 'PENDING' | 'SENT'; text: string; textTruncated: boolean; subject: string | null; attachments: unknown[];
  externalMessageId: string; replyToTurnId: string | null; aiGeneration: number | null; replyAttemptId: string | null;
  policyException: 'OPT_OUT_ACK' | null; automationAllowed: boolean; automationReason: string | null; isProbe: boolean;
  probe: { runId: string; turn: number; depth: 'transport' | 'full' } | null; relatedConversationId: string | null;
  email: { messageId: string | null; inReplyTo: string | null; references: string[] } | null; actor: Actor; correlationId: string;
  gatewayRef: { kind: string; id: string } | null; observedAt: Date | null; ingestedAt: Date | null; decidedAt: Date | null;
}
export interface PendingOutbound { turnId: string; conversationId: string; channelAccountId: string; attemptNo: number; lastDispatchAt: Date; kind: ChannelKind; transport: Transport }
/** Contract addition C07-1: what decideNotice (contracts §6.3(c) rules.ts) reads. */
export interface NoticeFacts { priorOutbound: boolean; priorAiReply: boolean; previousTurnAtMs: number | null; triggerAtMs: number | null }
export interface TurnRepository {
  /** INSERT with ON CONFLICT DO NOTHING; 'duplicate' returns the existing turn. */
  insert(tx: TxHandle, t: NewTurn): Promise<{ turn: TurnView; outcome: 'inserted' | 'duplicate' }>;
  findByExternalMessageId(tx: TxHandle | null, tenantId: string, channelAccountId: string, externalMessageId: string): Promise<TurnView | null>;
  get(tx: TxHandle | null, tenantId: string, id: string): Promise<TurnView | null>;
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<TurnView | null>;
  history(tenantId: string, conversationId: string, q: { beforeTurnId: string | null; limit: number; turnIds: string[] | null }): Promise<{ turns: TurnView[]; hasMore: boolean }>;
  loopWindow(tx: TxHandle, tenantId: string, conversationId: string, limit: number): Promise<LoopTurn[]>;   // INBOUND rows carry `text`
  aiCounts(tx: TxHandle, tenantId: string, channelAccountId: string, conversationId: string, dbNow: Date, excludeTurnId: string | null): Promise<{ convHour: number; convDay: number; accountHour: number; accountDay: number }>; // S4
  writeNoReply(tx: TxHandle, tenantId: string, inboundTurnId: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<boolean>; // S7
  markWaiting(tx: TxHandle, tenantId: string, triggerTurnId: string, r: { reason: PendingReason; attemptId: string; at: Date }): Promise<boolean>;     // S8
  markAiTriggered(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void>;
  clearNoReply(tx: TxHandle, tenantId: string, id: string): Promise<void>;
  markDispatched(tx: TxHandle, tenantId: string, id: string, attemptNo: number, r: { gatewayRef: { kind: string; id: string }; externalMessageId: string | null; at: Date }): Promise<boolean>;
  scheduleRetry(tx: TxHandle, tenantId: string, id: string, nextAttemptNo: number, retryAt: Date): Promise<boolean>;
  clearRetry(tx: TxHandle, tenantId: string, id: string): Promise<void>;
  settleFinal(tx: TxHandle, tenantId: string, id: string, s: { status: 'SENT' | 'UNCONFIRMED' | 'FAILED'; code: string | null; retriable: boolean | null; detail: string | null; externalMessageId: string | null; at: Date }): Promise<boolean>;
  markDeliveryFailed(tx: TxHandle, tenantId: string, id: string, code: string, at: Date): Promise<boolean>;
  promoteUnconfirmed(tx: TxHandle, tenantId: string, channelAccountId: string, externalMessageIds: string[], at: Date): Promise<string[]>;
  setCancelReason(tx: TxHandle, tenantId: string, ids: string[], reason: CancelReason): Promise<void>;
  markPermitGranted(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void>;
  pendingAi(tx: TxHandle | null, tenantId: string, scope: { conversationId: string } | { contactId: string } | { channelAccountId: string } | 'all', limit: number): Promise<TurnView[]>;
  pendingOutboundOlderThan(tenantId: string, before: Date, limit: number): Promise<PendingOutbound[]>;
  moveToConversation(tx: TxHandle, tenantId: string, fromConversationId: string, toConversationId: string): Promise<number>;
  /** S10. Contract addition C07-1: returns the query's own rows (channel, aiGeneration and isProbe are conversation columns). */
  unanswered(tenantId: string, dbNow: Date, limit: number): Promise<UnansweredTurn[]>;
  b5Stats(tenantId: string, delays: Record<ChannelKind, number>): Promise<{
    oldestUnansweredInboundAgeMs: number | null; inboundPendingCount: number; inboundPendingOldestAgeMs: number | null;
    inboundWithoutReason: number; inboundWithoutReasonOldestAgeMs: number | null;
  }>;                                                                                                          // S9
  firstContactCapHits1h(tenantId: string, dbNow: Date): Promise<number>;                                      // S9b
  outboundStats(tenantId: string): Promise<{ oldestPendingOutboundAgeMs: number | null; unconfirmedOutbound: number }>;
  sweepMode(tx: TxHandle, tenantId: string, reason: 'AI_OFF' | 'RESTORE_HOLD', dbNow: Date): Promise<number>; // S12
  // ── Contract addition C07-1 ─────────────────────────────────────────────────────────────────────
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


`v2/services/conversation/src/application/ports/index.ts`:

```ts
export * from './address-hasher.port';
export * from './channel-account.repository.port';
export * from './channel-gateway.port';
export * from './consumer-lag.port';
export * from './contact.repository.port';
export * from './control-kv.port';
export * from './conversation.repository.port';
export * from './erasure-file.port';
export * from './erasure-log.repository.port';
export * from './gateway-account-reader.port';
export * from './reply-proposal.repository.port';
export * from './settings.repository.port';
export * from './turn.repository.port';
```


Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 2: Write the failing contract suite and its memory runner**

The suite names every statement it pins (S1–S13 of contracts §6.3(b)). The PG runner of Task 6 imports the same file.

`v2/services/conversation/test/contracts/repositories.contract.ts`:

```ts
import { DEFAULT_TENANT_ID as T, type Actor } from '@jeeta/contracts';
import type { TxHandle, UnitOfWork } from '@jeeta/persistence';
import type {
  ChannelAccountRepository, ContactRepository, ConversationRepository, ErasureLogRepository, NewTurn, ReplyProposalRepository,
  SettingsRepository, TurnRepository,
} from '../../src/application/ports';

/** One kit = the seven repository ports over one store (memory or Postgres); settings seeded, everything else empty. */
export interface RepoKit {
  uow: UnitOfWork; accounts: ChannelAccountRepository; contacts: ContactRepository; conversations: ConversationRepository;
  turns: TurnRepository; proposals: ReplyProposalRepository; settings: SettingsRepository; erasures: ErasureLogRepository;
}
const ACTOR: Actor = { kind: 'service', id: 'conversation' };
const id = (n: number): string => `0199a000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;
/** The console's operator, as the gateway forwards it: the KVKK declaration stores the whole actor (C07-10). */
const OPERATOR: Actor = { kind: 'operator', id: id(90), stepUpAt: 0 };
const tx = async <V>(k: RepoKit, fn: (t: TxHandle) => Promise<V>): Promise<V> => {
  const out = await k.uow.run(fn);
  if (out.kind !== 'ran') throw new Error(out.kind);
  return out.value;
};
/** Account id(1), contact id(2), OPEN conversation id(4) and inbound turn id(10) observed 10 minutes ago. */
async function seed(k: RepoKit, now: Date): Promise<void> {
  await tx(k, async (t) => {
    await k.accounts.project(t, T, { account: { id: id(1), kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, address: { kind: 'EMAIL', value: 'biz@example.com' }, displayName: null, probeCounterpart: null }, now);
    await k.contacts.findOrCreate(t, { id: id(2), tenantId: T, channelAccountId: id(1), address: { kind: 'EMAIL', value: 'c@example.com' }, isProbe: false, at: now });
    await k.conversations.openOrLock(t, { id: id(4), tenantId: T, channelAccountId: id(1), contactId: id(2), channel: 'EMAIL', isProbe: false, subject: null, gatewayThreadKey: null, at: now });
    await k.turns.insert(t, turn({ id: id(10), direction: 'INBOUND', author: 'CUSTOMER', status: 'RECEIVED', text: 'merhaba', externalMessageId: 'm1@example.com', observedAt: new Date(now.getTime() - 600_000), gatewayRef: { kind: 'inbound_item', id: id(50) } }));
    await k.conversations.recordInbound(t, T, id(4), id(10), new Date(now.getTime() - 600_000));
  });
}
export function turn(p: Partial<NewTurn> & Pick<NewTurn, 'id' | 'direction' | 'author' | 'status' | 'text' | 'externalMessageId'>): NewTurn {
  return {
    tenantId: T, conversationId: id(4), channelAccountId: id(1), textTruncated: false, subject: null, attachments: [], replyToTurnId: null,
    aiGeneration: null, replyAttemptId: null, policyException: null, automationAllowed: true, automationReason: null, isProbe: false,
    probe: null, relatedConversationId: null, email: null, actor: ACTOR, correlationId: id(99), gatewayRef: null, observedAt: null,
    ingestedAt: null, decidedAt: null, ...p,
  };
}
const aiReply = (n: number, replyTo = id(10)): NewTurn =>
  turn({ id: id(n), direction: 'OUTBOUND', author: 'AI', status: 'PENDING', text: 'yanıt', externalMessageId: `out:${id(n)}`, replyToTurnId: replyTo, aiGeneration: 0 });

/** The cases every implementation of the conversation's repository ports must pass (spec §13.1: one suite per port,
 *  run against the in-memory fake AND Postgres). `now` is a recent instant both stores accept. */
export function repositoryCases(kit: () => RepoKit, now: () => Date): void {
  describe('ChannelAccountRepository', () => {
    it('projects inserted → updated, ignores stale data, keeps aiEnabled across updates', async () => {
      const k = kit(); const n = now();
      const d = { account: { id: id(1), kind: 'EMAIL' as const, transport: 'smtp-imap' as const, role: 'BUSINESS' as const }, address: { kind: 'EMAIL' as const, value: 'biz@example.com' }, displayName: 'Biz', probeCounterpart: null };
      expect(await tx(k, (t) => k.accounts.project(t, T, d, n))).toBe('inserted');
      await tx(k, (t) => k.accounts.setAiEnabled(t, T, id(1), true, ACTOR, n));
      expect(await tx(k, (t) => k.accounts.project(t, T, d, new Date(n.getTime() + 1000)))).toBe('updated');
      expect(await tx(k, (t) => k.accounts.project(t, T, d, new Date(n.getTime() - 1000)))).toBe('stale');
      expect(await k.accounts.get(null, T, id(1))).toMatchObject({ aiEnabled: true, automationMode: 'AUTO', capabilities: { inbound: 'push', maxTextLength: 20000 } });
      expect(await tx(k, (t) => k.accounts.markRemoved(t, T, id(1), n))).toBe(true);
      expect((await k.accounts.list(T))[0]?.status).toBe('REMOVED');
    });
  });

  describe('ContactRepository', () => {
    it('finds or creates by (account, address), follows mergedInto, opts out once', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      const again = await tx(k, (t) => k.contacts.findOrCreate(t, { id: id(3), tenantId: T, channelAccountId: id(1), address: { kind: 'EMAIL', value: 'c@example.com' }, isProbe: false, at: n }));
      expect(again).toMatchObject({ created: false, contact: { id: id(2) } });
      expect(await tx(k, (t) => k.contacts.markOptedOut(t, T, id(2), id(10), n))).toBe(true);
      expect(await tx(k, (t) => k.contacts.markOptedOut(t, T, id(2), id(10), n))).toBe(false);
      await tx(k, (t) => k.contacts.findOrCreate(t, { id: id(5), tenantId: T, channelAccountId: id(1), address: { kind: 'THREAD_KEY', value: 'k' }, isProbe: false, at: n }));
      await tx(k, (t) => k.contacts.markMerged(t, T, id(5), id(2), null));
      const merged = await tx(k, (t) => k.contacts.findOrCreate(t, { id: id(6), tenantId: T, channelAccountId: id(1), address: { kind: 'THREAD_KEY', value: 'k' }, isProbe: false, at: n }));
      expect(merged.contact.id).toBe(id(2));
    });
    it('counts first contacts in the last hour (S5) and deletes a contact with its merged contacts, conversations and turns', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.contacts.markFirstContactAi(t, T, id(2), n));
      expect(await tx(k, (t) => k.contacts.countFirstContactsSince(t, T, id(1), n))).toBe(1);
      expect(await tx(k, (t) => k.contacts.countFirstContactsSince(t, T, id(1), new Date(n.getTime() + 3_600_001)))).toBe(0);
      const r = await tx(k, (t) => k.contacts.deleteWithMerged(t, T, id(2)));
      expect(r).toEqual({ conversationIds: [id(4)], mergedContactIds: [], inboundLedgerRefs: [{ kind: 'inbound_item', id: id(50) }], turns: 1 });
      expect(await k.conversations.get(null, T, id(4))).toBeNull();
    });
  });

  describe('ConversationRepository', () => {
    it('keeps one OPEN conversation per contact and opens a new one after close', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      const again = await tx(k, (t) => k.conversations.openOrLock(t, { id: id(7), tenantId: T, channelAccountId: id(1), contactId: id(2), channel: 'EMAIL', isProbe: false, subject: null, gatewayThreadKey: null, at: n }));
      expect(again).toMatchObject({ created: false, conversation: { id: id(4) } });
      await tx(k, (t) => k.conversations.close(t, T, id(4), ACTOR, n));
      const fresh = await tx(k, (t) => k.conversations.openOrLock(t, { id: id(7), tenantId: T, channelAccountId: id(1), contactId: id(2), channel: 'EMAIL', isProbe: false, subject: null, gatewayThreadKey: null, at: n }));
      expect(fresh).toMatchObject({ created: true, conversation: { id: id(7) } });
    });
    it('keeps attention `since` while the slot is set, recomputes the answer pointer (S6), lists newest first', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.conversations.setAttention(t, T, id(4), { kind: 'HANDOFF', code: null, at: n }));
      await tx(k, (t) => k.conversations.setAttention(t, T, id(4), { kind: 'SEND_FAILED', code: 'X', at: new Date(n.getTime() + 5000) }));
      expect((await k.conversations.get(null, T, id(4)))?.attention).toEqual({ kind: 'SEND_FAILED', code: 'X', since: n });
      await tx(k, (t) => k.turns.insert(t, aiReply(11)));
      expect(await tx(k, (t) => k.conversations.recomputeAnswer(t, T, id(4)))).toBe(id(11));
      const page = await k.conversations.list({ tenantId: T, status: 'OPEN', channelAccountId: null, awaitingReply: false, attention: true, aiPaused: null, includeProbe: false, cursor: null, limit: 10 });
      expect(page.items.map((c) => c.id)).toEqual([id(4)]);
      expect(page.items[0]).toMatchObject({ awaitingReply: false, contact: { address: { value: 'c@example.com' } } });
    });
  });

  describe('TurnRepository', () => {
    it('deduplicates on (account, externalMessageId) and refuses a second live AI reply to one trigger', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      const dup = await tx(k, (t) => k.turns.insert(t, turn({ id: id(12), direction: 'INBOUND', author: 'CUSTOMER', status: 'RECEIVED', text: 'x', externalMessageId: 'm1@example.com' })));
      expect(dup).toMatchObject({ outcome: 'duplicate', turn: { id: id(10) } });
      await tx(k, (t) => k.turns.insert(t, aiReply(13)));
      await expect(tx(k, (t) => k.turns.insert(t, aiReply(14)))).rejects.toThrow();
    });
    it('writes a noReplyReason only while the inbound turn is unanswered and reason-less (S7), mark-waiting likewise (S8)', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      expect(await tx(k, (t) => k.turns.markWaiting(t, T, id(10), { reason: 'AWAITING_LLM', attemptId: id(60), at: n }))).toBe(true);
      expect(await tx(k, (t) => k.turns.writeNoReply(t, T, id(10), { reason: 'DECLINE', code: 'MODEL_EMPTY', at: n }))).toBe(true);
      expect(await tx(k, (t) => k.turns.writeNoReply(t, T, id(10), { reason: 'STALE', code: null, at: n }))).toBe(false);
      expect(await k.turns.get(null, T, id(10))).toMatchObject({ noReply: { reason: 'DECLINE', code: 'MODEL_EMPTY' }, pending: null, answered: false });
    });
    it('counts live AI turns in sliding windows (S4), excluding probes and the retried turn', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.turns.insert(t, aiReply(15)));
      expect(await tx(k, (t) => k.turns.aiCounts(t, T, id(1), id(4), n, null))).toEqual({ convHour: 1, convDay: 1, accountHour: 1, accountDay: 1 });
      expect(await tx(k, (t) => k.turns.aiCounts(t, T, id(1), id(4), n, id(15)))).toEqual({ convHour: 0, convDay: 0, accountHour: 0, accountDay: 0 });
      expect((await tx(k, (t) => k.turns.aiCounts(t, T, id(1), id(4), new Date(n.getTime() + 3_660_000), null))).convHour).toBe(0);
    });
    it('reads the fence facts (S13), settles only a PENDING turn, promotes UNCONFIRMED by Message-ID', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.turns.insert(t, aiReply(16)));
      expect(await tx(k, (t) => k.turns.permitFacts(t, T, id(16)))).toEqual({
        turn: { status: 'PENDING', author: 'AI', replyToTurnId: id(10), policyException: null, retryPending: false },
        conversation: { open: true, aiPaused: false, isProbe: false, lastInboundTurnId: id(10) }, accountAiEnabled: false, contactOptedOut: false,
        aiMode: 'ON', sendsHalted: false, kvkkConfirmed: false,
      });
      await tx(k, async (t) => {                                     // C07-10: the link and the declaration open the gate
        await k.settings.setNotice(t, T, 'AI yazdı.', 'https://example.com/aydinlatma');
        await k.settings.setKvkkTransferConfirmed(t, T, { at: n, by: OPERATOR });
      });
      expect(await tx(k, (t) => k.turns.permitFacts(t, T, id(16)))).toMatchObject({ kvkkConfirmed: true });
      await tx(k, (t) => k.turns.markDispatched(t, T, id(16), 1, { gatewayRef: { kind: 'outbound_mail', id: id(70) }, externalMessageId: 'r1@example.com', at: n }));
      expect(await tx(k, (t) => k.turns.settleFinal(t, T, id(16), { status: 'UNCONFIRMED', code: 'OUTCOME_UNKNOWN', retriable: null, detail: null, externalMessageId: null, at: n }))).toBe(true);
      expect(await tx(k, (t) => k.turns.settleFinal(t, T, id(16), { status: 'FAILED', code: 'X', retriable: false, detail: null, externalMessageId: null, at: n }))).toBe(false);
      expect(await tx(k, (t) => k.turns.promoteUnconfirmed(t, T, id(1), ['r1@example.com'], n))).toEqual([id(16)]);
    });
    it('answers the unanswered query (S10), the B5 counters (S9) and the mode sweep (S12)', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.turns.markAiTriggered(t, T, id(10), n));
      expect((await k.turns.unanswered(T, n, 10)).map((u) => u.turnId)).toEqual([id(10)]);
      expect(await k.turns.b5Stats(T, { EMAIL: 14_400_000, WHATSAPP: 3_600_000, INSTAGRAM: 3_600_000 })).toMatchObject({ inboundWithoutReason: 1 });
      expect(await tx(k, (t) => k.turns.sweepMode(t, T, 'AI_OFF', n))).toBe(1);
      expect(await k.turns.unanswered(T, n, 10)).toEqual([]);
    });
  });

  describe('ReplyProposalRepository, SettingsRepository, ErasureLogRepository', () => {
    it('stores a verdict and raises only a higher epoch', async () => {
      const k = kit(); const n = now(); await seed(k, n);
      await tx(k, (t) => k.proposals.insert(t, T, { attemptId: id(60), conversationId: id(4), triggerTurnId: id(10), aiGeneration: 0, epoch: 2, decision: { kind: 'HANDOFF', reason: 'MODEL_HANDOFF' }, verdict: { verdict: 'RECORDED' }, decidedAt: n }));
      await tx(k, (t) => k.proposals.raiseEpoch(t, T, id(60), 1));
      expect(await tx(k, (t) => k.proposals.lock(t, T, id(60)))).toMatchObject({ epoch: 2, decision: { kind: 'HANDOFF', reason: 'MODEL_HANDOFF' } });
    });
    it('reads the seeded settings, reports whether a halt changed anything and records / clears the KVKK confirmation', async () => {
      const k = kit(); const n = now();
      expect((await k.settings.read(null, T, 'none')).aiMode).toBe('ON');
      expect(await tx(k, (t) => k.settings.setHalted(t, T, true, ACTOR, n, 'x'))).toBe(true);
      expect(await tx(k, (t) => k.settings.setHalted(t, T, true, ACTOR, n, 'x'))).toBe(false);
      expect(await tx(k, (t) => k.settings.setAiMode(t, T, 'RESTORE_HOLD', ACTOR, n, null))).toBe('ON');
      expect(await k.settings.read(null, T, 'none')).toMatchObject({ kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
      expect(await tx(k, (t) => k.settings.setKvkkTransferConfirmed(t, T, { at: n, by: OPERATOR })))
        .toMatchObject({ kvkkTransferConfirmedAt: n, kvkkTransferConfirmedBy: OPERATOR });
      expect(await k.settings.read(null, T, 'none')).toMatchObject({ kvkkTransferConfirmedBy: { kind: 'operator', id: id(90), stepUpAt: 0 } });
      expect(await tx(k, (t) => k.settings.setKvkkTransferConfirmed(t, T, null))).toMatchObject({ kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
    });
    it('logs an erasure, tracks confirmations and lines not yet written to the file', async () => {
      const k = kit(); const n = now();
      await tx(k, (t) => k.erasures.insert(t, { v: 1, erasureId: id(80), tenantId: T, channelAccountId: id(1), contactId: id(2), mergedContactIds: [], conversationIds: [id(4)], channel: 'EMAIL', addressKind: 'EMAIL', addressHmac: 'a'.repeat(64), requestedAt: n.toISOString(), requestedBy: ACTOR, conversationsDeleted: 1, turnsDeleted: 1, reapplied: false }));
      expect(await k.erasures.has(T, id(80))).toBe(true);
      expect((await k.erasures.unwritten(T, 10)).map((r) => r.erasureId)).toEqual([id(80)]);
      await k.erasures.markFileWritten(T, id(80), n);
      expect(await k.erasures.unwritten(T, 10)).toEqual([]);
      for (const s of ['mail', 'phone', 'agent'] as const) await tx(k, (t) => k.erasures.markConfirmed(t, T, id(80), s, n));
      expect(await k.erasures.unconfirmedStats(T)).toEqual({ count: 0, oldestAgeMs: null });
    });
  });
}
```


`v2/services/conversation/test/contracts/memory-kit.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { MemoryDb, MemoryUnitOfWork } from '../fakes/memory-db.fake';
import {
  InMemoryChannelAccountRepository, InMemoryContactRepository, InMemoryConversationRepository, InMemoryErasureLogRepository,
  InMemoryReplyProposalRepository, InMemorySettingsRepository, InMemoryTurnRepository,
} from '../fakes/memory-repositories.fake';
import type { RepoKit } from './repositories.contract';

/** MAX_REPLY_DELAY_MS per channel (contracts §6.3(a) defaults), shared by both kits. */
export const DELAYS = { EMAIL: 14_400_000, WHATSAPP: 3_600_000, INSTAGRAM: 3_600_000 } as const;
export const memoryClock = new FakeClock('2026-10-02T09:00:00.000Z');

/** The seven repository ports over one fresh in-memory store, settings seeded. */
export function memoryKit(): RepoKit {
  const db = new MemoryDb(memoryClock);
  db.seedSettings(DEFAULT_TENANT_ID);
  return {
    uow: new MemoryUnitOfWork(db), accounts: new InMemoryChannelAccountRepository(db), contacts: new InMemoryContactRepository(db),
    conversations: new InMemoryConversationRepository(db), turns: new InMemoryTurnRepository(db, DELAYS),
    proposals: new InMemoryReplyProposalRepository(db), settings: new InMemorySettingsRepository(db), erasures: new InMemoryErasureLogRepository(db),
  };
}
```


`v2/services/conversation/test/contracts/repositories.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { memoryClock, memoryKit } from './memory-kit';
import { repositoryCases, type RepoKit } from './repositories.contract';

describeRepositoryContract<RepoKit>('conversation repositories', { memory: () => Promise.resolve(memoryKit()) },
  (subject) => repositoryCases(subject, () => memoryClock.wallNow()));
```


Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs test/contracts/repositories.memory.spec.ts`
Expected: FAIL with `Cannot find module '../fakes/memory-db.fake' from 'test/contracts/memory-kit.ts'`.

- [ ] **Step 3: Implement the row mappers and the in-memory store**

`v2/services/conversation/src/adapters/outbound/persistence/rows.ts`:

```ts
import type {
  Actor, AiMode, AttentionKind, AutomationMode, CapabilityDescriptor, ChannelKind, ConversationView, MediaMarker, NoReplyReason,
  PauseReason, PendingReason, ReplyDecision, ReplyVerdict, Transport, TurnView,
} from '@jeeta/contracts';
import type {
  ChannelAccountRecord, ContactRecord, ConversationRecord, ReplyProposalRecord, SettingsRecord,
} from '../../../application/ports';

/** Column-for-column shapes of the v2_conversation tables (contracts §6.3(b); D1: camelCase quoted columns), as
 *  `SELECT *` returns them through @prisma/adapter-pg (timestamptz → Date, jsonb → parsed, text[] → string[]).
 *  The in-memory fakes store the same shapes, so both read through these mappers. */
export interface ChannelAccountRow {
  id: string; tenantId: string; kind: string; transport: string; role: string; addressKind: string; addressValue: string;
  displayName: string; probeCounterpartKind: string | null; probeCounterpartValue: string | null; status: string;
  automationMode: string; capabilities: unknown; aiEnabled: boolean; aiEnabledAt: Date | null; aiEnabledBy: unknown;
  sourceObservedAt: Date; removedAt: Date | null; createdAt: Date; updatedAt: Date;
}
export interface ContactRow {
  id: string; tenantId: string; channelAccountId: string; addressKind: string; addressValue: string; strength: string;
  displayName: string | null; isProbe: boolean; optedOutAt: Date | null; optOutTurnId: string | null; mergedInto: string | null;
  firstContactAiAt: Date | null; createdAt: Date; updatedAt: Date;
}
export interface ConversationRow {
  id: string; tenantId: string; channelAccountId: string; contactId: string; channel: string; status: string; isProbe: boolean;
  subject: string | null; gatewayThreadKey: string | null; aiPaused: boolean; pausedBy: unknown; pausedAt: Date | null;
  pauseReason: string | null; aiGeneration: number; aiNoticeOwed: boolean; attentionKind: string | null;
  attentionCode: string | null; attentionSince: Date | null; lastInboundTurnId: string | null; lastInboundAt: Date | null;
  lastAnswerTurnId: string | null; lastMessageAt: Date | null; openedAt: Date; closedAt: Date | null; closedBy: unknown;
  createdAt: Date; updatedAt: Date;
}
export interface TurnRow {
  id: string; tenantId: string; conversationId: string; channelAccountId: string; direction: string; author: string;
  status: string; text: string; textTruncated: boolean; subject: string | null; attachments: unknown;
  externalMessageId: string; replyToTurnId: string | null; aiGeneration: number | null; replyAttemptId: string | null;
  policyException: string | null; attemptNo: number; retryAt: Date | null; cancelReason: string | null;
  permitGrantedAt: Date | null; outcomeCode: string | null; outcomeRetriable: boolean | null; outcomeDetail: string | null;
  gatewayRefKind: string | null; gatewayRefId: string | null; noReplyReason: string | null; noReplyCode: string | null;
  noReplyAt: Date | null; pendingReason: string | null; pendingSince: Date | null; pendingAttemptId: string | null;
  automationAllowed: boolean; automationReason: string | null; aiTriggeredAt: Date | null; isProbe: boolean;
  probeRunId: string | null; probeTurn: number | null; probeDepth: string | null; relatedConversationId: string | null;
  emailMessageId: string | null; emailInReplyTo: string | null; emailReferences: string[]; actor: unknown;
  correlationId: string; observedAt: Date | null; ingestedAt: Date | null; decidedAt: Date | null;
  sendRequestedAt: Date | null; settledAt: Date | null; createdAt: Date;
}
export interface ReplyProposalRow {
  attemptId: string; tenantId: string; conversationId: string; triggerTurnId: string; aiGeneration: number; epoch: number;
  decisionKind: string; decisionCode: string | null; verdictKind: string; verdictCode: string | null; turnId: string | null;
  decidedAt: Date; createdAt: Date; updatedAt: Date;
}
export interface SettingsRow {
  tenantId: string; aiMode: string; aiModeChangedAt: Date; aiModeChangedBy: unknown; aiModeReason: string | null;
  sendsHalted: boolean; sendsHaltedAt: Date | null; sendsHaltedBy: unknown; haltReason: string | null;
  aiNoticeText: string; privacyNoticeUrl: string | null; kvkkTransferConfirmedAt: Date | null; kvkkTransferConfirmedBy: unknown;
  updatedAt: Date;
}
export interface ErasureRow {
  id: string; tenantId: string; channelAccountId: string; contactId: string; mergedContactIds: string[];
  conversationIds: string[]; channel: string; addressKind: string; addressHmac: string; requestedAt: Date;
  requestedByKind: string; requestedById: string; conversationsDeleted: number; turnsDeleted: number; reapplied: boolean;
  fileWrittenAt: Date | null; mailConfirmedAt: Date | null; phoneConfirmedAt: Date | null; agentConfirmedAt: Date | null;
  createdAt: Date;
}

const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());

export function toAccountRecord(r: ChannelAccountRow): ChannelAccountRecord {
  return {
    id: r.id, tenantId: r.tenantId, kind: r.kind as ChannelKind, transport: r.transport as Transport,
    role: r.role as 'BUSINESS' | 'PROBE', address: { kind: r.addressKind as never, value: r.addressValue },
    displayName: r.displayName,
    probeCounterpart: r.probeCounterpartKind && r.probeCounterpartValue ? { kind: r.probeCounterpartKind as never, value: r.probeCounterpartValue } : null,
    status: r.status as 'ACTIVE' | 'REMOVED', automationMode: r.automationMode as AutomationMode,
    capabilities: r.capabilities as CapabilityDescriptor, aiEnabled: r.aiEnabled, aiEnabledAt: r.aiEnabledAt,
    sourceObservedAt: r.sourceObservedAt, removedAt: r.removedAt, updatedAt: r.updatedAt,
  };
}

export function toContactRecord(r: ContactRow): ContactRecord {
  return {
    id: r.id, tenantId: r.tenantId, channelAccountId: r.channelAccountId, address: { kind: r.addressKind as never, value: r.addressValue },
    isProbe: r.isProbe, optedOutAt: r.optedOutAt, optOutTurnId: r.optOutTurnId, mergedInto: r.mergedInto,
    firstContactAiAt: r.firstContactAiAt, createdAt: r.createdAt,
  };
}

export function toConversationRecord(r: ConversationRow): ConversationRecord {
  return {
    id: r.id, tenantId: r.tenantId, channelAccountId: r.channelAccountId, contactId: r.contactId, channel: r.channel as ChannelKind,
    status: r.status as 'OPEN' | 'CLOSED', isProbe: r.isProbe, subject: r.subject, gatewayThreadKey: r.gatewayThreadKey,
    aiPaused: r.aiPaused, pausedBy: (r.pausedBy ?? null) as Actor | null, pausedAt: r.pausedAt, pauseReason: r.pauseReason as PauseReason | null,
    aiGeneration: r.aiGeneration, aiNoticeOwed: r.aiNoticeOwed,
    attention: r.attentionKind && r.attentionSince ? { kind: r.attentionKind as AttentionKind, code: r.attentionCode, since: r.attentionSince } : null,
    lastInboundTurnId: r.lastInboundTurnId, lastInboundAt: r.lastInboundAt, lastAnswerTurnId: r.lastAnswerTurnId,
    lastMessageAt: r.lastMessageAt, openedAt: r.openedAt, closedAt: r.closedAt,
  };
}

export function toConversationView(r: ConversationRow, contact: ContactRow, unconfirmedOutbound: number): ConversationView {
  const c = toConversationRecord(r);
  return {
    id: c.id, channelAccountId: c.channelAccountId, channel: c.channel, status: c.status, isProbe: c.isProbe,
    contact: {
      id: contact.id, channelAccountId: contact.channelAccountId, address: { kind: contact.addressKind as never, value: contact.addressValue },
      isProbe: contact.isProbe, optedOutAt: iso(contact.optedOutAt), mergedInto: contact.mergedInto, createdAt: contact.createdAt.toISOString(),
    },
    subject: c.subject, gatewayThreadKey: c.gatewayThreadKey,
    ai: { paused: c.aiPaused, pausedBy: c.pausedBy, pausedAt: iso(c.pausedAt), pauseReason: c.pauseReason, aiGeneration: c.aiGeneration },
    attention: c.attention ? { kind: c.attention.kind, code: c.attention.code, since: c.attention.since.toISOString() } : null,
    lastInboundTurnId: c.lastInboundTurnId, lastInboundAt: iso(c.lastInboundAt), lastAnswerTurnId: c.lastAnswerTurnId,
    awaitingReply: c.lastInboundTurnId !== null && (c.lastAnswerTurnId === null || c.lastAnswerTurnId < c.lastInboundTurnId),
    lastMessageAt: iso(c.lastMessageAt), unconfirmedOutbound, openedAt: c.openedAt.toISOString(), closedAt: iso(c.closedAt),
  };
}

/** `conv` = the turn's conversation: answered (spec §7.3, D160) and the reply deadline need it. */
export function toTurnView(r: TurnRow, conv: { lastAnswerTurnId: string | null; maxReplyDelayMs: number }): TurnView {
  const inbound = r.direction === 'INBOUND';
  return {
    id: r.id, conversationId: r.conversationId, channelAccountId: r.channelAccountId, direction: r.direction as TurnView['direction'],
    author: r.author as TurnView['author'], status: r.status as TurnView['status'], text: r.text, textTruncated: r.textTruncated,
    subject: r.subject, attachments: (r.attachments ?? []) as MediaMarker[], externalMessageId: r.externalMessageId,
    replyToTurnId: r.replyToTurnId, aiGeneration: r.aiGeneration, replyAttemptId: r.replyAttemptId,
    policyException: r.policyException as 'OPT_OUT_ACK' | null, attemptNo: r.attemptNo, retryAt: iso(r.retryAt),
    outcome: r.outcomeCode !== null ? { code: r.outcomeCode, retriable: r.outcomeRetriable, detail: r.outcomeDetail } : null,
    answered: inbound ? conv.lastAnswerTurnId !== null && conv.lastAnswerTurnId > r.id : null,
    noReply: r.noReplyReason !== null && r.noReplyAt !== null
      ? { reason: r.noReplyReason as NoReplyReason, code: r.noReplyCode, at: r.noReplyAt.toISOString() } : null,
    pending: r.pendingReason !== null && r.pendingSince !== null && r.pendingAttemptId !== null
      ? { reason: r.pendingReason as PendingReason, since: r.pendingSince.toISOString(), attemptId: r.pendingAttemptId } : null,
    replyDeadlineAt: inbound && r.observedAt ? new Date(r.observedAt.getTime() + conv.maxReplyDelayMs).toISOString() : null,
    automation: r.automationAllowed || r.automationReason === null ? { state: 'allowed' } : { state: 'suppressed', code: r.automationReason as never },
    probe: r.probeRunId !== null && r.probeTurn !== null && r.probeDepth !== null
      ? { runId: r.probeRunId, turn: r.probeTurn, depth: r.probeDepth as 'transport' | 'full' } : null,
    relatedConversationId: r.relatedConversationId,
    email: r.emailMessageId !== null || r.emailInReplyTo !== null || r.emailReferences.length > 0
      ? { messageId: r.emailMessageId, inReplyTo: r.emailInReplyTo, references: r.emailReferences } : null,
    hops: { observedAt: iso(r.observedAt), ingestedAt: iso(r.ingestedAt), decidedAt: iso(r.decidedAt), sendRequestedAt: iso(r.sendRequestedAt), settledAt: iso(r.settledAt) },
    correlationId: r.correlationId, createdAt: r.createdAt.toISOString(),
  };
}

export function toProposalRecord(r: ReplyProposalRow, replyText: string | null): ReplyProposalRecord {
  const decision: ReplyDecision = r.decisionKind === 'REPLY' ? { kind: 'REPLY', text: replyText ?? '' }
    : r.decisionKind === 'DECLINE' ? { kind: 'DECLINE', code: r.decisionCode as never } : { kind: 'HANDOFF', reason: r.decisionCode as never };
  const verdict: ReplyVerdict = r.verdictKind === 'ACCEPTED' && r.turnId !== null ? { verdict: 'ACCEPTED', turnId: r.turnId }
    : r.verdictKind === 'REJECTED' ? { verdict: 'REJECTED', code: r.verdictCode as never } : { verdict: 'RECORDED' };
  return { attemptId: r.attemptId, conversationId: r.conversationId, triggerTurnId: r.triggerTurnId, aiGeneration: r.aiGeneration, epoch: r.epoch, decision, verdict };
}

export function toSettingsRecord(r: SettingsRow): SettingsRecord {
  return {
    aiMode: r.aiMode as AiMode, aiModeChangedAt: r.aiModeChangedAt, aiModeChangedBy: r.aiModeChangedBy as Actor,
    aiModeReason: r.aiModeReason, sendsHalted: r.sendsHalted, sendsHaltedAt: r.sendsHaltedAt,
    sendsHaltedBy: (r.sendsHaltedBy ?? null) as Actor | null, haltReason: r.haltReason, aiNoticeText: r.aiNoticeText,
    privacyNoticeUrl: r.privacyNoticeUrl, kvkkTransferConfirmedAt: r.kvkkTransferConfirmedAt,
    kvkkTransferConfirmedBy: (r.kvkkTransferConfirmedBy ?? null) as Actor | null,
  };
}
```


`v2/services/conversation/test/fakes/memory-db.fake.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { AuditEntry, EventSink, JobQueue, NewJob, TxHandle, UnitOfWork, UowOutcome, AuditLog, CommandKey, DedupeKey } from '@jeeta/persistence';
import { InMemoryUnitOfWork } from '@jeeta/persistence';
import { DEFAULT_AI_NOTICE_TEXT, type EventData, type EventEnvelope, type EventType } from '@jeeta/contracts';
import type {
  ChannelAccountRow, ContactRow, ConversationRow, ErasureRow, ReplyProposalRow, SettingsRow, TurnRow,
} from '../../src/adapters/outbound/persistence/rows';

export interface MemoryJob extends NewJob { id: string; status: 'PENDING' | 'CANCELLED' }
interface State {
  accounts: Map<string, ChannelAccountRow>; contacts: Map<string, ContactRow>; conversations: Map<string, ConversationRow>;
  turns: Map<string, TurnRow>; proposals: Map<string, ReplyProposalRow>; settings: Map<string, SettingsRow>;
  erasures: Map<string, ErasureRow>; outbox: Array<EventEnvelope<EventType>>; jobs: MemoryJob[]; audit: AuditEntry[];
}

/** The v2_conversation tables in memory, with the same row shapes as Postgres (rows.ts). Every write of a
 *  MemoryUnitOfWork run is rolled back when the run throws or aborts, like a transaction. */
export class MemoryDb {
  s: State = MemoryDb.empty();
  private seq = 0;
  constructor(readonly clock: Clock) {}

  static empty(): State {
    return { accounts: new Map(), contacts: new Map(), conversations: new Map(), turns: new Map(), proposals: new Map(),
      settings: new Map(), erasures: new Map(), outbox: [], jobs: [], audit: [] };
  }
  snapshot(): State { return structuredClone(this.s); }
  restore(state: State): void { this.s = state; }
  nextJobId(): string { this.seq++; return `0199f000-0000-7000-8000-${this.seq.toString(16).padStart(12, '0')}`; }

  /** The row 20261002000100_seed_settings inserts. */
  seedSettings(tenantId: string): void {
    this.s.settings.set(tenantId, {
      tenantId, aiMode: 'ON', aiModeChangedAt: this.clock.wallNow(), aiModeChangedBy: { kind: 'system', id: 'conversation:seed' },
      aiModeReason: null, sendsHalted: false, sendsHaltedAt: null, sendsHaltedBy: null, haltReason: null,
      aiNoticeText: DEFAULT_AI_NOTICE_TEXT, privacyNoticeUrl: null, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null,
      updatedAt: this.clock.wallNow(),
    });
  }
  events(): ReadonlyArray<EventEnvelope<EventType>> { return this.s.outbox; }
  ofType<T extends EventType>(type: T): Array<EventEnvelope<T, EventData<T>>> { return this.s.outbox.filter((e) => e.type === type) as Array<EventEnvelope<T, EventData<T>>>; }
  pendingJobs(kind?: string): MemoryJob[] { return this.s.jobs.filter((j) => j.status === 'PENDING' && (kind === undefined || j.kind === kind)); }
}

/** Serialised runs (one transaction at a time) with snapshot rollback; dedupe and command records come from the
 *  @jeeta/persistence fake, so its consumed_events / processed_commands semantics are the shared ones. */
export class MemoryUnitOfWork implements UnitOfWork {
  private chain: Promise<unknown> = Promise.resolve();
  private readonly inner: InMemoryUnitOfWork;
  constructor(private readonly db: MemoryDb) { this.inner = new InMemoryUnitOfWork({ clock: db.clock }); }

  run<T>(fn: (tx: TxHandle) => Promise<T>, opts?: { dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown } }): Promise<UowOutcome<T>> {
    const next = this.chain.then(async () => {
      const snap = this.db.snapshot();
      try {
        const out = await this.inner.run(fn, opts);
        if (out.kind === 'aborted') this.db.restore(snap);
        return out;
      } catch (e) {
        this.db.restore(snap);
        throw e;
      }
    });
    this.chain = next.catch(() => undefined);
    return next;
  }
}

export class MemoryEventSink implements EventSink {
  constructor(private readonly db: MemoryDb) {}
  emit(_tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>): Promise<void> {
    this.db.s.outbox.push(...events);
    return Promise.resolve();
  }
}

export class MemoryJobQueue implements JobQueue {
  constructor(private readonly db: MemoryDb) {}
  enqueue(_tx: TxHandle | null, job: NewJob): Promise<{ id: string; deduplicated: boolean }> {
    const same = job.dedupKey === undefined ? undefined
      : this.db.s.jobs.find((j) => j.status === 'PENDING' && j.tenantId === job.tenantId && j.kind === job.kind && j.dedupKey === job.dedupKey);
    if (same) {
      if (job.onDuplicate === 'replace') Object.assign(same, { payload: job.payload, runAt: job.runAt });
      return Promise.resolve({ id: same.id, deduplicated: true });
    }
    const id = this.db.nextJobId();
    this.db.s.jobs.push({ ...job, id, status: 'PENDING' });
    return Promise.resolve({ id, deduplicated: false });
  }
  cancel(_tx: TxHandle | null, tenantId: string, kind: string, dedupKey: string): Promise<number> {
    let n = 0;
    for (const j of this.db.s.jobs) if (j.status === 'PENDING' && j.tenantId === tenantId && j.kind === kind && j.dedupKey === dedupKey) { j.status = 'CANCELLED'; n++; }
    return Promise.resolve(n);
  }
}

export class MemoryAuditLog implements AuditLog {
  constructor(private readonly db: MemoryDb) {}
  append(_tx: TxHandle, entry: AuditEntry): Promise<void> { this.db.s.audit.push(entry); return Promise.resolve(); }
  prune(tenantId: string, before: Date): Promise<number> {
    const keep = this.db.s.audit.filter((a) => a.tenantId !== tenantId || a.at >= before);
    const n = this.db.s.audit.length - keep.length;
    this.db.s.audit = keep;
    return Promise.resolve(n);
  }
}
```


`v2/services/conversation/test/fakes/memory-repositories.fake.ts`:

```ts
import {
  addressStrength, channelImplementation, type Actor, type AiMode, type AttentionKind, type AutomationMode, type CancelReason,
  type ChannelAccountRegistered, type ChannelKind, type ContactAddress, type ConversationView, type ErasureFileRecord,
  type LoopTurn, type NoReplyReason, type PauseReason, type PendingReason, type SendPermitInput, type TurnView, type UnansweredTurn,
} from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import type {
  ChannelAccountRecord, ChannelAccountRepository, ContactRecord, ContactRepository, ConversationRecord, ConversationRepository,
  ErasureLogRepository, NewTurn, NoticeFacts, PendingOutbound, ReplyProposalRecord, ReplyProposalRepository, SettingsRecord,
  SettingsRepository, TurnRepository,
} from '../../src/application/ports';
import { kvkkGateOpen } from '../../src/domain/ingest/automation-decision';
import { decodeListCursor, encodeListCursor } from '../../src/domain/views/list-cursor';
import {
  toAccountRecord, toContactRecord, toConversationRecord, toConversationView, toProposalRecord, toSettingsRecord, toTurnView,
  type ConversationRow, type TurnRow,
} from '../../src/adapters/outbound/persistence/rows';
import type { MemoryDb } from './memory-db.fake';

type Delays = Readonly<Record<ChannelKind, number>>;
const HOUR = 3_600_000;
const DAY = 86_400_000;
const live = (s: string): boolean => s === 'PENDING' || s === 'SENT' || s === 'UNCONFIRMED';
const unanswered = (t: TurnRow, c: ConversationRow): boolean =>
  t.direction === 'INBOUND' && t.noReplyReason === null && (c.lastAnswerTurnId === null || c.lastAnswerTurnId < t.id);

export class InMemoryChannelAccountRepository implements ChannelAccountRepository {
  constructor(private readonly db: MemoryDb) {}
  get(_tx: TxHandle | null, tenantId: string, id: string): Promise<ChannelAccountRecord | null> {
    const r = this.db.s.accounts.get(id);
    return Promise.resolve(r && r.tenantId === tenantId ? toAccountRecord(r) : null);
  }
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ChannelAccountRecord | null> { return this.get(tx, tenantId, id); }
  list(tenantId: string): Promise<ChannelAccountRecord[]> {
    return Promise.resolve([...this.db.s.accounts.values()].filter((r) => r.tenantId === tenantId).map(toAccountRecord));
  }
  project(_tx: TxHandle, tenantId: string, d: ChannelAccountRegistered, observedAt: Date): Promise<'inserted' | 'updated' | 'stale'> {
    const impl = channelImplementation(d.account.kind, d.account.transport);
    if (impl === null) throw new Error(`no channel implementation ${d.account.kind}/${d.account.transport}`);
    const old = this.db.s.accounts.get(d.account.id);
    if (old && (old.tenantId !== tenantId || old.sourceObservedAt > observedAt)) return Promise.resolve('stale');
    const now = this.db.clock.wallNow();
    this.db.s.accounts.set(d.account.id, {
      id: d.account.id, tenantId, kind: d.account.kind, transport: d.account.transport, role: d.account.role,
      addressKind: d.address.kind, addressValue: d.address.value, displayName: d.displayName ?? d.address.value,
      probeCounterpartKind: d.probeCounterpart?.kind ?? null, probeCounterpartValue: d.probeCounterpart?.value ?? null,
      status: 'ACTIVE', automationMode: old?.automationMode ?? (impl.capabilities.inbound === 'push' ? 'AUTO' : 'HUMAN_ONLY'),
      capabilities: impl.capabilities, aiEnabled: old?.aiEnabled ?? false, aiEnabledAt: old?.aiEnabledAt ?? null,
      aiEnabledBy: old?.aiEnabledBy ?? null, sourceObservedAt: observedAt, removedAt: null, createdAt: old?.createdAt ?? now, updatedAt: now,
    });
    return Promise.resolve(old ? 'updated' : 'inserted');
  }
  applyMode(_tx: TxHandle, tenantId: string, id: string, s: { automationMode: AutomationMode; observedAt: Date }): Promise<boolean> {
    const r = this.db.s.accounts.get(id);
    if (!r || r.tenantId !== tenantId) return Promise.resolve(false);
    r.automationMode = s.automationMode;
    return Promise.resolve(true);
  }
  markRemoved(_tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean> {
    const r = this.db.s.accounts.get(id);
    if (!r || r.tenantId !== tenantId || r.status !== 'ACTIVE') return Promise.resolve(false);
    Object.assign(r, { status: 'REMOVED', removedAt: at });
    return Promise.resolve(true);
  }
  setAiEnabled(_tx: TxHandle, tenantId: string, id: string, enabled: boolean, by: Actor, at: Date): Promise<ChannelAccountRecord | null> {
    const r = this.db.s.accounts.get(id);
    if (!r || r.tenantId !== tenantId) return Promise.resolve(null);
    Object.assign(r, { aiEnabled: enabled, aiEnabledAt: at, aiEnabledBy: by, updatedAt: at });
    return Promise.resolve(toAccountRecord(r));
  }
}

export class InMemoryContactRepository implements ContactRepository {
  constructor(private readonly db: MemoryDb) {}
  private byAddress(tenantId: string, accountId: string, a: ContactAddress) {
    return [...this.db.s.contacts.values()].find((c) => c.tenantId === tenantId && c.channelAccountId === accountId && c.addressKind === a.kind && c.addressValue === a.value);
  }
  findOrCreate(_tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; address: ContactAddress; isProbe: boolean; at: Date }): Promise<{ contact: ContactRecord; created: boolean }> {
    let row = this.byAddress(c.tenantId, c.channelAccountId, c.address);
    if (!row) {
      row = { id: c.id, tenantId: c.tenantId, channelAccountId: c.channelAccountId, addressKind: c.address.kind, addressValue: c.address.value,
        strength: addressStrength(c.address), displayName: null, isProbe: c.isProbe, optedOutAt: null, optOutTurnId: null, mergedInto: null,
        firstContactAiAt: null, createdAt: c.at, updatedAt: c.at };
      this.db.s.contacts.set(row.id, row);
      return Promise.resolve({ contact: toContactRecord(row), created: true });
    }
    for (let hops = 0; row.mergedInto !== null && hops < 5; hops++) row = this.db.s.contacts.get(row.mergedInto) ?? row;
    return Promise.resolve({ contact: toContactRecord(row), created: false });
  }
  get(_tx: TxHandle | null, tenantId: string, id: string): Promise<ContactRecord | null> {
    const r = this.db.s.contacts.get(id);
    return Promise.resolve(r && r.tenantId === tenantId ? toContactRecord(r) : null);
  }
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null> { return this.get(tx, tenantId, id); }
  findByAddress(_tx: TxHandle, tenantId: string, accountId: string, a: ContactAddress): Promise<ContactRecord | null> {
    const r = this.byAddress(tenantId, accountId, a);
    return Promise.resolve(r ? toContactRecord(r) : null);
  }
  countFirstContactsSince(_tx: TxHandle, tenantId: string, accountId: string, dbNow: Date): Promise<number> {
    return Promise.resolve([...this.db.s.contacts.values()].filter((c) => c.tenantId === tenantId && c.channelAccountId === accountId && !c.isProbe
      && c.firstContactAiAt !== null && c.firstContactAiAt.getTime() > dbNow.getTime() - HOUR).length);
  }
  markFirstContactAi(_tx: TxHandle, _t: string, id: string, at: Date): Promise<void> {
    const r = this.db.s.contacts.get(id); if (r) r.firstContactAiAt = at; return Promise.resolve();
  }
  markOptedOut(_tx: TxHandle, _t: string, id: string, turnId: string, at: Date): Promise<boolean> {
    const r = this.db.s.contacts.get(id);
    if (!r || r.optedOutAt !== null) return Promise.resolve(false);
    Object.assign(r, { optedOutAt: at, optOutTurnId: turnId });
    return Promise.resolve(true);
  }
  clearOptOut(_tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null> {
    const r = this.db.s.contacts.get(id);
    if (!r || r.tenantId !== tenantId) return Promise.resolve(null);
    Object.assign(r, { optedOutAt: null, optOutTurnId: null });
    return Promise.resolve(toContactRecord(r));
  }
  upgradeInPlace(_tx: TxHandle, _t: string, id: string, strong: ContactAddress): Promise<void> {
    const r = this.db.s.contacts.get(id); if (r) Object.assign(r, { addressKind: strong.kind, addressValue: strong.value, strength: 'strong' });
    return Promise.resolve();
  }
  markMerged(_tx: TxHandle, _t: string, weakId: string, strongId: string, optedOutAt: Date | null): Promise<void> {
    const w = this.db.s.contacts.get(weakId); const s = this.db.s.contacts.get(strongId);
    if (w) w.mergedInto = strongId;
    if (s && s.optedOutAt === null) s.optedOutAt = optedOutAt;
    return Promise.resolve();
  }
  listForErasure(_tx: TxHandle, tenantId: string, accountId: string): Promise<ContactRecord[]> {
    return Promise.resolve([...this.db.s.contacts.values()].filter((c) => c.tenantId === tenantId && c.channelAccountId === accountId && c.mergedInto === null).map(toContactRecord));
  }
  deleteWithMerged(_tx: TxHandle, tenantId: string, id: string): Promise<{ conversationIds: string[]; mergedContactIds: string[]; inboundLedgerRefs: Array<{ kind: 'inbound_item' | 'observed_message'; id: string }>; turns: number }> {
    const merged = [...this.db.s.contacts.values()].filter((c) => c.tenantId === tenantId && c.mergedInto === id).map((c) => c.id).sort();
    const ids = new Set([id, ...merged]);
    const convIds = [...this.db.s.conversations.values()].filter((c) => ids.has(c.contactId)).map((c) => c.id).sort();
    const turns = [...this.db.s.turns.values()].filter((t) => convIds.includes(t.conversationId)).sort((a, b) => (a.id < b.id ? -1 : 1));
    const refs = turns.filter((t) => (t.direction === 'INBOUND' || t.direction === 'ECHO') && (t.gatewayRefKind === 'inbound_item' || t.gatewayRefKind === 'observed_message') && t.gatewayRefId !== null)
      .map((t) => ({ kind: t.gatewayRefKind as 'inbound_item' | 'observed_message', id: t.gatewayRefId as string }));
    for (const t of turns) this.db.s.turns.delete(t.id);
    for (const p of [...this.db.s.proposals.values()]) if (convIds.includes(p.conversationId)) this.db.s.proposals.delete(p.attemptId);
    for (const c of convIds) this.db.s.conversations.delete(c);
    for (const c of ids) this.db.s.contacts.delete(c);
    return Promise.resolve({ conversationIds: convIds, mergedContactIds: merged, inboundLedgerRefs: refs, turns: turns.length });
  }
}

export class InMemoryConversationRepository implements ConversationRepository {
  constructor(private readonly db: MemoryDb) {}
  private row(tenantId: string, id: string): ConversationRow | undefined {
    const r = this.db.s.conversations.get(id); return r && r.tenantId === tenantId ? r : undefined;
  }
  private viewOf(r: ConversationRow): ConversationView | null {
    const contact = this.db.s.contacts.get(r.contactId);
    if (!contact) return null;
    const unconfirmed = [...this.db.s.turns.values()].filter((t) => t.conversationId === r.id && t.direction === 'OUTBOUND' && t.status === 'UNCONFIRMED').length;
    return toConversationView(r, contact, unconfirmed);
  }
  dbNow(): Promise<Date> { return Promise.resolve(this.db.clock.wallNow()); }
  openOrLock(_tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; contactId: string; channel: ChannelKind; isProbe: boolean; subject: string | null; gatewayThreadKey: string | null; at: Date }): Promise<{ conversation: ConversationRecord; created: boolean }> {
    const open = [...this.db.s.conversations.values()].find((r) => r.tenantId === c.tenantId && r.channelAccountId === c.channelAccountId && r.contactId === c.contactId && r.status === 'OPEN');
    if (open) return Promise.resolve({ conversation: toConversationRecord(open), created: false });
    const row: ConversationRow = { id: c.id, tenantId: c.tenantId, channelAccountId: c.channelAccountId, contactId: c.contactId, channel: c.channel,
      status: 'OPEN', isProbe: c.isProbe, subject: c.subject, gatewayThreadKey: c.gatewayThreadKey, aiPaused: false, pausedBy: null,
      pausedAt: null, pauseReason: null, aiGeneration: 0, aiNoticeOwed: false, attentionKind: null, attentionCode: null,
      attentionSince: null, lastInboundTurnId: null, lastInboundAt: null, lastAnswerTurnId: null, lastMessageAt: null, openedAt: c.at,
      closedAt: null, closedBy: null, createdAt: c.at, updatedAt: c.at };
    this.db.s.conversations.set(row.id, row);
    return Promise.resolve({ conversation: toConversationRecord(row), created: true });
  }
  get(_tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationRecord | null> {
    const r = this.row(tenantId, id); return Promise.resolve(r ? toConversationRecord(r) : null);
  }
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null> { return this.get(tx, tenantId, id); }
  lockForShare(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null> { return this.get(tx, tenantId, id); }
  view(_tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationView | null> {
    const r = this.row(tenantId, id); return Promise.resolve(r ? this.viewOf(r) : null);
  }
  list(f: { tenantId: string; status: 'OPEN' | 'CLOSED' | null; channelAccountId: string | null; awaitingReply: boolean | null; attention: boolean | null; aiPaused: boolean | null; includeProbe: boolean; cursor: string | null; limit: number }): Promise<{ items: ConversationView[]; nextCursor: string | null }> {
    const attentionList = f.attention === true;
    const key = (r: ConversationRow): number => (attentionList ? (r.attentionSince?.getTime() ?? 0) : (r.lastMessageAt ?? r.openedAt).getTime());
    const cur = decodeListCursor(f.cursor);
    const rows = [...this.db.s.conversations.values()].filter((r) => r.tenantId === f.tenantId
      && (f.status === null || r.status === f.status) && (f.channelAccountId === null || r.channelAccountId === f.channelAccountId)
      && (f.aiPaused === null || r.aiPaused === f.aiPaused) && (f.includeProbe || !r.isProbe)
      && (f.attention === null || (r.attentionKind !== null) === f.attention)
      && (f.awaitingReply === null || (r.lastInboundTurnId !== null && (r.lastAnswerTurnId === null || r.lastAnswerTurnId < r.lastInboundTurnId)) === f.awaitingReply))
      .sort((a, b) => (attentionList ? key(a) - key(b) || (a.id < b.id ? -1 : 1) : key(b) - key(a) || (a.id < b.id ? 1 : -1)))
      .filter((r) => cur === null || (attentionList
        ? key(r) > cur.at.getTime() || (key(r) === cur.at.getTime() && r.id > cur.id)
        : key(r) < cur.at.getTime() || (key(r) === cur.at.getTime() && r.id < cur.id)));
    const page = rows.slice(0, f.limit);
    const last = page[page.length - 1];
    return Promise.resolve({
      items: page.flatMap((r) => { const v = this.viewOf(r); return v ? [v] : []; }),
      nextCursor: rows.length > f.limit && last ? encodeListCursor(new Date(key(last)), last.id) : null,
    });
  }
  setPause(_tx: TxHandle, tenantId: string, id: string, p: { paused: true; by: Actor; at: Date; reason: PauseReason } | { paused: false; noticeOwed: boolean }): Promise<boolean> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve(false);
    if (p.paused) Object.assign(r, { aiPaused: true, pausedBy: p.by, pausedAt: p.at, pauseReason: p.reason });
    else Object.assign(r, { aiPaused: false, pausedBy: null, pausedAt: null, pauseReason: null, aiNoticeOwed: p.noticeOwed });
    return Promise.resolve(true);
  }
  setAttention(_tx: TxHandle, tenantId: string, id: string, a: { kind: AttentionKind; code: string | null; at: Date } | null): Promise<void> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve();
    if (a === null) Object.assign(r, { attentionKind: null, attentionCode: null, attentionSince: null });
    else Object.assign(r, { attentionKind: a.kind, attentionCode: a.code, attentionSince: r.attentionSince ?? a.at });
    return Promise.resolve();
  }
  recordInbound(_tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<void> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve();
    Object.assign(r, { lastInboundTurnId: turnId, lastInboundAt: at, lastMessageAt: r.lastMessageAt && r.lastMessageAt > at ? r.lastMessageAt : at });
    return Promise.resolve();
  }
  recomputeAnswer(_tx: TxHandle, tenantId: string, id: string): Promise<string | null> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve(null);
    const ids = [...this.db.s.turns.values()].filter((t) => t.conversationId === id && (t.direction === 'OUTBOUND' || t.direction === 'ECHO') && live(t.status)).map((t) => t.id).sort();
    r.lastAnswerTurnId = ids[ids.length - 1] ?? null;
    return Promise.resolve(r.lastAnswerTurnId);
  }
  recomputeInbound(_tx: TxHandle, tenantId: string, id: string): Promise<void> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve();
    const inbound = [...this.db.s.turns.values()].filter((t) => t.conversationId === id && t.direction === 'INBOUND').sort((a, b) => (a.id < b.id ? -1 : 1));
    const last = inbound[inbound.length - 1];
    Object.assign(r, { lastInboundTurnId: last?.id ?? null, lastInboundAt: last?.observedAt ?? null });
    return Promise.resolve();
  }
  bumpGeneration(_tx: TxHandle, tenantId: string, id: string): Promise<number> {
    const r = this.row(tenantId, id); if (!r) return Promise.resolve(0);
    r.aiGeneration += 1; return Promise.resolve(r.aiGeneration);
  }
  clearNoticeOwed(_tx: TxHandle, tenantId: string, id: string): Promise<void> {
    const r = this.row(tenantId, id); if (r) r.aiNoticeOwed = false; return Promise.resolve();
  }
  close(_tx: TxHandle, tenantId: string, id: string, by: Actor, at: Date): Promise<boolean> {
    const r = this.row(tenantId, id); if (!r || r.status !== 'OPEN') return Promise.resolve(false);
    Object.assign(r, { status: 'CLOSED', closedAt: at, closedBy: by, attentionKind: null, attentionCode: null, attentionSince: null });
    return Promise.resolve(true);
  }
  retriggerCandidates(tenantId: string, cause: 'PAUSED' | 'SENDS_HALTED' | 'AI_OFF', afterId: string, limit: number): Promise<string[]> {
    return Promise.resolve([...this.db.s.conversations.values()].filter((c) => {
      const t = c.lastInboundTurnId ? this.db.s.turns.get(c.lastInboundTurnId) : undefined;
      return c.tenantId === tenantId && c.status === 'OPEN' && c.id > afterId && t !== undefined
        && (t.noReplyReason === cause || ((t.noReplyReason === 'CANCELLED' || t.noReplyReason === 'DECLINE') && t.noReplyCode === cause))
        && (c.lastAnswerTurnId === null || c.lastAnswerTurnId < t.id);
    }).map((c) => c.id).sort().slice(0, limit));
  }
  stats(tenantId: string): Promise<{ pausedConversations: number; attentionOpen: number }> {
    const open = [...this.db.s.conversations.values()].filter((c) => c.tenantId === tenantId && c.status === 'OPEN');
    return Promise.resolve({ pausedConversations: open.filter((c) => c.aiPaused).length, attentionOpen: open.filter((c) => c.attentionKind !== null).length });
  }
  openOfContact(_tx: TxHandle, tenantId: string, accountId: string, contactId: string): Promise<ConversationRecord | null> {
    const r = [...this.db.s.conversations.values()].find((c) => c.tenantId === tenantId && c.channelAccountId === accountId && c.contactId === contactId && c.status === 'OPEN');
    return Promise.resolve(r ? toConversationRecord(r) : null);
  }
  repointContact(_tx: TxHandle, tenantId: string, from: string, to: string): Promise<number> {
    let n = 0;
    for (const c of this.db.s.conversations.values()) if (c.tenantId === tenantId && c.contactId === from) { c.contactId = to; n++; }
    return Promise.resolve(n);
  }
}

export class InMemoryTurnRepository implements TurnRepository {
  constructor(private readonly db: MemoryDb, private readonly delays: Delays) {}
  private conv(t: TurnRow): ConversationRow | undefined { return this.db.s.conversations.get(t.conversationId); }
  private view(t: TurnRow): TurnView {
    const c = this.conv(t);
    return toTurnView(t, { lastAnswerTurnId: c?.lastAnswerTurnId ?? null, maxReplyDelayMs: this.delays[(c?.channel ?? 'EMAIL') as ChannelKind] });
  }
  private all(tenantId: string): TurnRow[] {
    return [...this.db.s.turns.values()].filter((t) => t.tenantId === tenantId).sort((a, b) => (a.id < b.id ? -1 : 1));
  }
  private row(tenantId: string, id: string): TurnRow | undefined { const t = this.db.s.turns.get(id); return t && t.tenantId === tenantId ? t : undefined; }

  insert(_tx: TxHandle, t: NewTurn): Promise<{ turn: TurnView; outcome: 'inserted' | 'duplicate' }> {
    const dup = this.all(t.tenantId).find((x) => x.channelAccountId === t.channelAccountId && x.externalMessageId === t.externalMessageId);
    if (dup) return Promise.resolve({ turn: this.view(dup), outcome: 'duplicate' });
    if (t.author === 'AI' && live(t.status)) {                     // the partial unique index turns_one_ai_reply
      const clash = this.all(t.tenantId).find((x) => x.conversationId === t.conversationId && x.replyToTurnId === t.replyToTurnId && x.author === 'AI' && live(x.status));
      if (clash) throw new Error('duplicate key value violates unique constraint "turns_one_ai_reply"');
    }
    const row: TurnRow = {
      id: t.id, tenantId: t.tenantId, conversationId: t.conversationId, channelAccountId: t.channelAccountId, direction: t.direction,
      author: t.author, status: t.status, text: t.text, textTruncated: t.textTruncated, subject: t.subject, attachments: t.attachments,
      externalMessageId: t.externalMessageId, replyToTurnId: t.replyToTurnId, aiGeneration: t.aiGeneration, replyAttemptId: t.replyAttemptId,
      policyException: t.policyException, attemptNo: 1, retryAt: null, cancelReason: null, permitGrantedAt: null, outcomeCode: null,
      outcomeRetriable: null, outcomeDetail: null, gatewayRefKind: t.gatewayRef?.kind ?? null, gatewayRefId: t.gatewayRef?.id ?? null,
      noReplyReason: null, noReplyCode: null, noReplyAt: null, pendingReason: null, pendingSince: null, pendingAttemptId: null,
      automationAllowed: t.automationAllowed, automationReason: t.automationReason, aiTriggeredAt: null, isProbe: t.isProbe,
      probeRunId: t.probe?.runId ?? null, probeTurn: t.probe?.turn ?? null, probeDepth: t.probe?.depth ?? null,
      relatedConversationId: t.relatedConversationId, emailMessageId: t.email?.messageId ?? null, emailInReplyTo: t.email?.inReplyTo ?? null,
      emailReferences: t.email?.references ?? [], actor: t.actor, correlationId: t.correlationId, observedAt: t.observedAt,
      ingestedAt: t.ingestedAt, decidedAt: t.decidedAt, sendRequestedAt: null, settledAt: null, createdAt: this.db.clock.wallNow(),
    };
    this.db.s.turns.set(row.id, row);
    return Promise.resolve({ turn: this.view(row), outcome: 'inserted' });
  }
  findByExternalMessageId(_tx: TxHandle | null, tenantId: string, accountId: string, ext: string): Promise<TurnView | null> {
    const t = this.all(tenantId).find((x) => x.channelAccountId === accountId && x.externalMessageId === ext);
    return Promise.resolve(t ? this.view(t) : null);
  }
  get(_tx: TxHandle | null, tenantId: string, id: string): Promise<TurnView | null> {
    const t = this.row(tenantId, id); return Promise.resolve(t ? this.view(t) : null);
  }
  lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<TurnView | null> { return this.get(tx, tenantId, id); }
  history(tenantId: string, conversationId: string, q: { beforeTurnId: string | null; limit: number; turnIds: string[] | null }): Promise<{ turns: TurnView[]; hasMore: boolean }> {
    const rows = this.all(tenantId).filter((t) => t.conversationId === conversationId);
    if (q.turnIds !== null) { const ids = q.turnIds; return Promise.resolve({ turns: rows.filter((t) => ids.includes(t.id)).map((t) => this.view(t)), hasMore: false }); }
    const before = rows.filter((t) => q.beforeTurnId === null || t.id < q.beforeTurnId);
    const page = before.slice(-q.limit);
    return Promise.resolve({ turns: page.map((t) => this.view(t)), hasMore: before.length > q.limit });
  }
  loopWindow(_tx: TxHandle, tenantId: string, conversationId: string, limit: number): Promise<LoopTurn[]> {
    return Promise.resolve(this.all(tenantId).filter((t) => t.conversationId === conversationId && !(t.direction === 'OUTBOUND' && (t.status === 'FAILED' || t.status === 'DELIVERY_FAILED')))
      .slice(-limit).map((t) => ({
        direction: t.direction as LoopTurn['direction'], author: t.author as LoopTurn['author'], status: t.status as LoopTurn['status'],
        atMs: (t.direction === 'OUTBOUND' ? (t.settledAt ?? t.sendRequestedAt ?? t.createdAt) : (t.observedAt ?? t.createdAt)).getTime(),
        text: t.direction === 'INBOUND' ? t.text.trim() : null,
      })));
  }
  aiCounts(_tx: TxHandle, tenantId: string, accountId: string, conversationId: string, dbNow: Date, exclude: string | null): Promise<{ convHour: number; convDay: number; accountHour: number; accountDay: number }> {
    const now = dbNow.getTime();
    const ai = this.all(tenantId).filter((t) => t.channelAccountId === accountId && t.author === 'AI' && !t.isProbe && live(t.status)
      && t.createdAt.getTime() > now - DAY && t.id !== exclude);
    const hour = (t: TurnRow): boolean => t.createdAt.getTime() > now - HOUR;
    return Promise.resolve({
      convHour: ai.filter((t) => t.conversationId === conversationId && hour(t)).length, convDay: ai.filter((t) => t.conversationId === conversationId).length,
      accountHour: ai.filter(hour).length, accountDay: ai.length,
    });
  }
  writeNoReply(_tx: TxHandle, tenantId: string, id: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<boolean> {
    const t = this.row(tenantId, id); const c = t ? this.conv(t) : undefined;
    if (!t || !c || !unanswered(t, c)) return Promise.resolve(false);
    Object.assign(t, { noReplyReason: r.reason, noReplyCode: r.code, noReplyAt: r.at, pendingReason: null, pendingSince: null, pendingAttemptId: null });
    return Promise.resolve(true);
  }
  markWaiting(_tx: TxHandle, tenantId: string, id: string, r: { reason: PendingReason; attemptId: string; at: Date }): Promise<boolean> {
    const t = this.row(tenantId, id); const c = t ? this.conv(t) : undefined;
    if (!t || !c || !unanswered(t, c)) return Promise.resolve(false);
    Object.assign(t, { pendingReason: r.reason, pendingSince: t.pendingSince ?? r.at, pendingAttemptId: r.attemptId });
    return Promise.resolve(true);
  }
  markAiTriggered(_tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void> {
    const t = this.row(tenantId, id); if (t) t.aiTriggeredAt = at; return Promise.resolve();
  }
  clearNoReply(_tx: TxHandle, tenantId: string, id: string): Promise<void> {
    const t = this.row(tenantId, id); if (t) Object.assign(t, { noReplyReason: null, noReplyCode: null, noReplyAt: null }); return Promise.resolve();
  }
  markDispatched(_tx: TxHandle, tenantId: string, id: string, attemptNo: number, r: { gatewayRef: { kind: string; id: string }; externalMessageId: string | null; at: Date }): Promise<boolean> {
    const t = this.row(tenantId, id);
    if (!t || t.attemptNo !== attemptNo) return Promise.resolve(false);           // a settled turn keeps the stamp too (see turn.pg.ts)
    Object.assign(t, { sendRequestedAt: r.at, gatewayRefKind: r.gatewayRef.kind, gatewayRefId: r.gatewayRef.id,
      externalMessageId: t.status === 'PENDING' ? (r.externalMessageId ?? t.externalMessageId) : t.externalMessageId });
    return Promise.resolve(true);
  }
  scheduleRetry(_tx: TxHandle, tenantId: string, id: string, next: number, retryAt: Date): Promise<boolean> {
    const t = this.row(tenantId, id); if (!t || t.status !== 'PENDING') return Promise.resolve(false);
    Object.assign(t, { attemptNo: next, retryAt }); return Promise.resolve(true);
  }
  clearRetry(_tx: TxHandle, tenantId: string, id: string): Promise<void> {
    const t = this.row(tenantId, id); if (t) t.retryAt = null; return Promise.resolve();
  }
  settleFinal(_tx: TxHandle, tenantId: string, id: string, s: { status: 'SENT' | 'UNCONFIRMED' | 'FAILED'; code: string | null; retriable: boolean | null; detail: string | null; externalMessageId: string | null; at: Date }): Promise<boolean> {
    const t = this.row(tenantId, id); if (!t || t.status !== 'PENDING') return Promise.resolve(false);
    Object.assign(t, { status: s.status, outcomeCode: s.code, outcomeRetriable: s.retriable, outcomeDetail: s.detail,
      externalMessageId: s.externalMessageId ?? t.externalMessageId, settledAt: s.at, retryAt: null });
    const c = this.conv(t);
    if (c && s.status !== 'FAILED' && (c.lastMessageAt === null || c.lastMessageAt < s.at)) c.lastMessageAt = s.at;
    return Promise.resolve(true);
  }
  markDeliveryFailed(_tx: TxHandle, tenantId: string, id: string, code: string, at: Date): Promise<boolean> {
    const t = this.row(tenantId, id);
    if (!t || t.direction !== 'OUTBOUND' || (t.status !== 'SENT' && t.status !== 'UNCONFIRMED')) return Promise.resolve(false);
    Object.assign(t, { status: 'DELIVERY_FAILED', outcomeCode: code, outcomeRetriable: false, settledAt: t.settledAt ?? at });
    return Promise.resolve(true);
  }
  promoteUnconfirmed(_tx: TxHandle, tenantId: string, accountId: string, ext: string[], at: Date): Promise<string[]> {
    const hit = this.all(tenantId).filter((t) => t.channelAccountId === accountId && t.direction === 'OUTBOUND' && t.status === 'UNCONFIRMED' && ext.includes(t.externalMessageId));
    for (const t of hit) Object.assign(t, { status: 'SENT', settledAt: t.settledAt ?? at });
    return Promise.resolve(hit.map((t) => t.id));
  }
  setCancelReason(_tx: TxHandle, tenantId: string, ids: string[], reason: CancelReason): Promise<void> {
    for (const id of ids) { const t = this.row(tenantId, id); if (t) t.cancelReason = reason; }
    return Promise.resolve();
  }
  markPermitGranted(_tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void> {
    const t = this.row(tenantId, id); if (t) t.permitGrantedAt = at; return Promise.resolve();
  }
  pendingAi(_tx: TxHandle | null, tenantId: string, scope: { conversationId: string } | { contactId: string } | { channelAccountId: string } | 'all', limit: number): Promise<TurnView[]> {
    const inScope = (t: TurnRow): boolean => scope === 'all' ? true : 'conversationId' in scope ? t.conversationId === scope.conversationId
      : 'channelAccountId' in scope ? t.channelAccountId === scope.channelAccountId : this.conv(t)?.contactId === scope.contactId;
    return Promise.resolve(this.all(tenantId).filter((t) => t.direction === 'OUTBOUND' && t.author === 'AI' && t.status === 'PENDING' && inScope(t)).slice(0, limit).map((t) => this.view(t)));
  }
  pendingOutboundOlderThan(tenantId: string, before: Date, limit: number): Promise<PendingOutbound[]> {
    return Promise.resolve(this.all(tenantId).filter((t) => t.direction === 'OUTBOUND' && t.status === 'PENDING' && t.retryAt === null && (t.sendRequestedAt ?? t.createdAt) < before)
      .slice(0, limit).flatMap((t) => {
        const a = this.db.s.accounts.get(t.channelAccountId);
        return a ? [{ turnId: t.id, conversationId: t.conversationId, channelAccountId: t.channelAccountId, attemptNo: t.attemptNo,
          lastDispatchAt: t.sendRequestedAt ?? t.createdAt, kind: a.kind as ChannelKind, transport: a.transport as PendingOutbound['transport'] }] : [];
      }));
  }
  moveToConversation(_tx: TxHandle, tenantId: string, from: string, to: string): Promise<number> {
    let n = 0;
    for (const t of this.all(tenantId)) if (t.conversationId === from) { t.conversationId = to; n++; }
    return Promise.resolve(n);
  }
  unanswered(tenantId: string, dbNow: Date, limit: number): Promise<UnansweredTurn[]> {
    return Promise.resolve(this.all(tenantId).flatMap((t) => {
      const c = this.conv(t);
      if (!c || c.status !== 'OPEN' || !unanswered(t, c) || t.aiTriggeredAt === null || t.observedAt === null || t.observedAt.getTime() <= dbNow.getTime() - 7 * DAY) return [];
      const channel = c.channel as ChannelKind;
      return [{ turnId: t.id, conversationId: c.id, channelAccountId: c.channelAccountId, channel, aiGeneration: c.aiGeneration,
        observedAt: t.observedAt.toISOString(), replyDeadlineAt: new Date(t.observedAt.getTime() + this.delays[channel]).toISOString(),
        pendingReason: t.pendingReason as PendingReason | null, isProbe: c.isProbe,
        probe: t.probeRunId !== null && t.probeTurn !== null && t.probeDepth !== null ? { runId: t.probeRunId, turn: t.probeTurn, depth: t.probeDepth as 'transport' | 'full' } : null }];
    }).sort((a, b) => a.observedAt.localeCompare(b.observedAt) || (a.turnId < b.turnId ? -1 : 1)).slice(0, limit));
  }
  b5Stats(tenantId: string, d: Record<ChannelKind, number>): Promise<{ oldestUnansweredInboundAgeMs: number | null; inboundPendingCount: number; inboundPendingOldestAgeMs: number | null; inboundWithoutReason: number; inboundWithoutReasonOldestAgeMs: number | null }> {
    const now = this.db.clock.wallNow().getTime();
    const open = this.all(tenantId).flatMap((t) => {
      const c = this.conv(t);
      return c && unanswered(t, c) && t.observedAt !== null && t.observedAt.getTime() > now - 7 * DAY ? [{ t, delay: d[c.channel as ChannelKind] }] : [];
    });
    const age = (t: TurnRow): number => now - (t.observedAt as Date).getTime();
    const violation = (x: { t: TurnRow; delay: number }): boolean => age(x.t) >= 300_000 && (x.t.pendingReason === null || age(x.t) >= x.delay + 300_000);
    const oldest = (xs: Array<{ t: TurnRow }>): number | null => (xs.length ? Math.max(...xs.map((x) => age(x.t))) : null);
    const pending = open.filter((x) => x.t.pendingReason !== null && !violation(x));
    const bad = open.filter(violation);
    return Promise.resolve({ oldestUnansweredInboundAgeMs: oldest(open), inboundPendingCount: pending.length, inboundPendingOldestAgeMs: oldest(pending),
      inboundWithoutReason: bad.length, inboundWithoutReasonOldestAgeMs: oldest(bad) });
  }
  firstContactCapHits1h(tenantId: string, dbNow: Date): Promise<number> {
    return Promise.resolve(this.all(tenantId).filter((t) => t.direction === 'INBOUND' && t.noReplyReason === 'AUTOMATION_SUPPRESSED' && t.noReplyCode === 'FIRST_CONTACT_CAP'
      && t.noReplyAt !== null && t.noReplyAt.getTime() > dbNow.getTime() - HOUR).length);
  }
  outboundStats(tenantId: string): Promise<{ oldestPendingOutboundAgeMs: number | null; unconfirmedOutbound: number }> {
    const now = this.db.clock.wallNow().getTime();
    const out = this.all(tenantId).filter((t) => t.direction === 'OUTBOUND');
    const pend = out.filter((t) => t.status === 'PENDING' && t.retryAt === null).map((t) => now - (t.sendRequestedAt ?? t.createdAt).getTime());
    return Promise.resolve({ oldestPendingOutboundAgeMs: pend.length ? Math.max(...pend) : null, unconfirmedOutbound: out.filter((t) => t.status === 'UNCONFIRMED').length });
  }
  sweepMode(_tx: TxHandle, tenantId: string, reason: 'AI_OFF' | 'RESTORE_HOLD', dbNow: Date): Promise<number> {
    let n = 0;
    for (const t of this.all(tenantId)) {
      const c = this.conv(t);
      if (c && c.status === 'OPEN' && unanswered(t, c) && t.observedAt !== null && t.observedAt.getTime() > dbNow.getTime() - 7 * DAY) {
        Object.assign(t, { noReplyReason: reason, noReplyCode: null, noReplyAt: dbNow, pendingReason: null, pendingSince: null, pendingAttemptId: null }); n++;
      }
    }
    return Promise.resolve(n);
  }
  cancelReasonOf(_tx: TxHandle, tenantId: string, id: string): Promise<CancelReason | null> {
    return Promise.resolve((this.row(tenantId, id)?.cancelReason ?? null) as CancelReason | null);
  }
  noticeFacts(_tx: TxHandle, tenantId: string, conversationId: string, triggerTurnId: string | null): Promise<NoticeFacts> {
    const rows = this.all(tenantId).filter((t) => t.conversationId === conversationId);
    const outOk = rows.filter((t) => t.direction === 'OUTBOUND' && t.status !== 'FAILED');
    const at = (t: TurnRow): number => (t.observedAt ?? t.createdAt).getTime();
    const before = rows.filter((t) => triggerTurnId !== null && t.id < triggerTurnId && !(t.direction === 'OUTBOUND' && t.status === 'FAILED'));
    const trigger = rows.find((t) => t.id === triggerTurnId);
    return Promise.resolve({ priorOutbound: outOk.length > 0, priorAiReply: outOk.some((t) => t.author === 'AI'),
      previousTurnAtMs: before.length ? Math.max(...before.map(at)) : null, triggerAtMs: trigger ? at(trigger) : null });
  }
  permitFacts(_tx: TxHandle, tenantId: string, turnId: string): Promise<SendPermitInput | null> {
    const t = this.row(tenantId, turnId); const c = t ? this.conv(t) : undefined;
    const a = c ? this.db.s.accounts.get(c.channelAccountId) : undefined; const s = this.db.s.settings.get(tenantId);
    if (!t || !c || !a || !s || t.direction !== 'OUTBOUND') return Promise.resolve(null);
    return Promise.resolve({
      turn: { status: t.status as SendPermitInput['turn']['status'], author: t.author as SendPermitInput['turn']['author'], replyToTurnId: t.replyToTurnId,
        policyException: t.policyException as 'OPT_OUT_ACK' | null, retryPending: t.retryAt !== null },
      conversation: { open: c.status === 'OPEN', aiPaused: c.aiPaused, isProbe: c.isProbe, lastInboundTurnId: c.lastInboundTurnId },
      accountAiEnabled: a.aiEnabled, contactOptedOut: this.db.s.contacts.get(c.contactId)?.optedOutAt != null,
      aiMode: s.aiMode as AiMode, sendsHalted: s.sendsHalted, kvkkConfirmed: kvkkGateOpen(s),
    });
  }
  retryOverdue(tenantId: string, before: Date, limit: number): Promise<Array<{ turnId: string; retryAt: Date }>> {
    return Promise.resolve(this.all(tenantId).filter((t) => t.direction === 'OUTBOUND' && t.status === 'PENDING' && t.retryAt !== null && t.retryAt < before)
      .slice(0, limit).map((t) => ({ turnId: t.id, retryAt: t.retryAt as Date })));
  }
  markUnansweredInConversation(_tx: TxHandle, tenantId: string, conversationId: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<number> {
    let n = 0;
    for (const t of this.all(tenantId)) {
      const c = this.conv(t);
      if (t.conversationId === conversationId && c && unanswered(t, c)) { Object.assign(t, { noReplyReason: r.reason, noReplyCode: r.code, noReplyAt: r.at, pendingReason: null, pendingSince: null, pendingAttemptId: null }); n++; }
    }
    return Promise.resolve(n);
  }
  pendingOutboundOfContact(_tx: TxHandle | null, tenantId: string, contactId: string): Promise<TurnView[]> {
    const ids = new Set([contactId, ...[...this.db.s.contacts.values()].filter((c) => c.mergedInto === contactId).map((c) => c.id)]);
    return Promise.resolve(this.all(tenantId).filter((t) => t.direction === 'OUTBOUND' && t.status === 'PENDING' && ids.has(this.conv(t)?.contactId ?? '')).map((t) => this.view(t)));
  }
}

export class InMemoryReplyProposalRepository implements ReplyProposalRepository {
  constructor(private readonly db: MemoryDb) {}
  lock(_tx: TxHandle, tenantId: string, attemptId: string): Promise<ReplyProposalRecord | null> {
    const r = this.db.s.proposals.get(attemptId);
    if (!r || r.tenantId !== tenantId) return Promise.resolve(null);
    return Promise.resolve(toProposalRecord(r, r.turnId ? (this.db.s.turns.get(r.turnId)?.text ?? null) : null));
  }
  insert(_tx: TxHandle, tenantId: string, r: ReplyProposalRecord & { decidedAt: Date }): Promise<void> {
    const now = this.db.clock.wallNow();
    this.db.s.proposals.set(r.attemptId, {
      attemptId: r.attemptId, tenantId, conversationId: r.conversationId, triggerTurnId: r.triggerTurnId, aiGeneration: r.aiGeneration, epoch: r.epoch,
      decisionKind: r.decision.kind, decisionCode: r.decision.kind === 'DECLINE' ? r.decision.code : r.decision.kind === 'HANDOFF' ? r.decision.reason : null,
      verdictKind: r.verdict.verdict, verdictCode: r.verdict.verdict === 'REJECTED' ? r.verdict.code : null,
      turnId: r.verdict.verdict === 'ACCEPTED' ? r.verdict.turnId : null, decidedAt: r.decidedAt, createdAt: now, updatedAt: now,
    });
    return Promise.resolve();
  }
  raiseEpoch(_tx: TxHandle, tenantId: string, attemptId: string, epoch: number): Promise<void> {
    const r = this.db.s.proposals.get(attemptId); if (r && r.tenantId === tenantId && r.epoch < epoch) r.epoch = epoch; return Promise.resolve();
  }
}

export class InMemorySettingsRepository implements SettingsRepository {
  constructor(private readonly db: MemoryDb) {}
  private row(tenantId: string) {
    const r = this.db.s.settings.get(tenantId);
    if (!r) throw new Error('settings row missing: run the conversation migrations (seed_settings)');
    return r;
  }
  read(_tx: TxHandle | null, tenantId: string): Promise<SettingsRecord> { return Promise.resolve(toSettingsRecord(this.row(tenantId))); }
  setAiMode(_tx: TxHandle, tenantId: string, mode: AiMode, by: Actor, at: Date, reason: string | null): Promise<AiMode> {
    const r = this.row(tenantId); const prev = r.aiMode as AiMode;
    Object.assign(r, { aiMode: mode, aiModeChangedAt: at, aiModeChangedBy: by, aiModeReason: reason });
    return Promise.resolve(prev);
  }
  setHalted(_tx: TxHandle, tenantId: string, halted: boolean, by: Actor, at: Date, reason: string | null): Promise<boolean> {
    const r = this.row(tenantId); if (r.sendsHalted === halted) return Promise.resolve(false);
    Object.assign(r, { sendsHalted: halted, sendsHaltedAt: at, sendsHaltedBy: by, haltReason: reason });
    return Promise.resolve(true);
  }
  setNotice(_tx: TxHandle, tenantId: string, aiNoticeText: string, privacyNoticeUrl: string | null): Promise<SettingsRecord> {
    const r = this.row(tenantId); Object.assign(r, { aiNoticeText, privacyNoticeUrl }); return Promise.resolve(toSettingsRecord(r));
  }
  setKvkkTransferConfirmed(_tx: TxHandle, tenantId: string, confirmed: { at: Date; by: Actor } | null): Promise<SettingsRecord> {
    const r = this.row(tenantId);
    Object.assign(r, { kvkkTransferConfirmedAt: confirmed?.at ?? null, kvkkTransferConfirmedBy: confirmed?.by ?? null });
    return Promise.resolve(toSettingsRecord(r));
  }
}

export class InMemoryErasureLogRepository implements ErasureLogRepository {
  constructor(private readonly db: MemoryDb) {}
  insert(_tx: TxHandle, r: ErasureFileRecord & { requestedBy: Actor; conversationsDeleted: number; turnsDeleted: number; reapplied: boolean }): Promise<void> {
    if (this.db.s.erasures.has(r.erasureId)) return Promise.resolve();
    this.db.s.erasures.set(r.erasureId, { id: r.erasureId, tenantId: r.tenantId, channelAccountId: r.channelAccountId, contactId: r.contactId,
      mergedContactIds: r.mergedContactIds, conversationIds: r.conversationIds, channel: r.channel, addressKind: r.addressKind,
      addressHmac: r.addressHmac, requestedAt: new Date(r.requestedAt), requestedByKind: r.requestedBy.kind, requestedById: r.requestedBy.id,
      conversationsDeleted: r.conversationsDeleted, turnsDeleted: r.turnsDeleted, reapplied: r.reapplied, fileWrittenAt: null,
      mailConfirmedAt: null, phoneConfirmedAt: null, agentConfirmedAt: null, createdAt: this.db.clock.wallNow() });
    return Promise.resolve();
  }
  has(tenantId: string, erasureId: string): Promise<boolean> { return Promise.resolve(this.db.s.erasures.get(erasureId)?.tenantId === tenantId); }
  markFileWritten(_t: string, erasureId: string, at: Date): Promise<void> {
    const r = this.db.s.erasures.get(erasureId); if (r && r.fileWrittenAt === null) r.fileWrittenAt = at; return Promise.resolve();
  }
  markConfirmed(_tx: TxHandle, _t: string, erasureId: string, service: 'mail' | 'phone' | 'agent', at: Date): Promise<boolean> {
    const r = this.db.s.erasures.get(erasureId); if (!r) return Promise.resolve(false);
    const k = `${service}ConfirmedAt` as const;
    if (r[k] === null) r[k] = at;
    return Promise.resolve(true);
  }
  markAllConfirmed(_tx: TxHandle, _t: string, erasureId: string, at: Date): Promise<void> {
    const r = this.db.s.erasures.get(erasureId);
    if (r) { r.mailConfirmedAt ??= at; r.phoneConfirmedAt ??= at; r.agentConfirmedAt ??= at; }
    return Promise.resolve();
  }
  unwritten(tenantId: string, limit: number): Promise<ErasureFileRecord[]> {
    return Promise.resolve([...this.db.s.erasures.values()].filter((r) => r.tenantId === tenantId && r.fileWrittenAt === null).slice(0, limit).map((r) => ({
      v: 1 as const, erasureId: r.id, tenantId: r.tenantId, channelAccountId: r.channelAccountId, contactId: r.contactId,
      mergedContactIds: r.mergedContactIds, conversationIds: r.conversationIds, channel: r.channel as ErasureFileRecord['channel'],
      addressKind: r.addressKind as ErasureFileRecord['addressKind'], addressHmac: r.addressHmac, requestedAt: r.requestedAt.toISOString() })));
  }
  unconfirmedStats(tenantId: string): Promise<{ count: number; oldestAgeMs: number | null }> {
    const now = this.db.clock.wallNow().getTime();
    const open = [...this.db.s.erasures.values()].filter((r) => r.tenantId === tenantId && (r.mailConfirmedAt === null || r.phoneConfirmedAt === null || r.agentConfirmedAt === null));
    return Promise.resolve({ count: open.length, oldestAgeMs: open.length ? Math.max(...open.map((r) => now - r.requestedAt.getTime())) : null });
  }
}
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs test/contracts/repositories.memory.spec.ts`
Expected: PASS, 13 tests.

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/application/ports v2/services/conversation/src/adapters/outbound/persistence/rows.ts \
  v2/services/conversation/test/fakes/memory-db.fake.ts v2/services/conversation/test/fakes/memory-repositories.fake.ts \
  v2/services/conversation/test/contracts
git commit -m "feat(v2-conversation): ports, in-memory store and the repository contract suite"
```

### Task 6: Postgres repositories (raw SQL S1–S13) and the Postgres run of the contract suite

**Files:**
- Create: `v2/services/conversation/src/adapters/outbound/persistence/sql.ts`, `prisma-client.ts`
- Create: `v2/services/conversation/src/adapters/outbound/persistence/{channel-account,contact,conversation,turn,reply-proposal,settings,erasure-log}.pg.ts`
- Test: `v2/services/conversation/test/contracts/repositories.pg.contract.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01b, `v2/libs/persistence-pg/src/index.ts` (contracts §3.4): `interface SqlClient` (`$queryRawUnsafe`, `$executeRawUnsafe`), `interface PrismaLike extends SqlClient`, `txOf<T>(tx: TxHandle): T`, `class PrismaUnitOfWork(prisma, { consumed, processed, clock })`, `class PgConsumedEvents(prisma)`, `class PgProcessedCommands(prisma)`.
  - plans 01a/01b, `@jeeta/test-kit`: `startPostgres`, `createTestSchema` (its `runtimeUrl` carries `search_path` of the suite's schema), `describeRepositoryContract`.
  - this plan, Task 5: the port interfaces, `rows.ts`, `repositoryCases`, `memoryKit`, `DELAYS`, `memoryClock`.
  - the generated client `./generated/client` (Task 1).
- Produces:
  - `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` and `type PrismaClient` (contracts §9.2, D82: `schema` binds Prisma model queries to a per-suite test schema; production passes none);
  - `sqlOf(db, tx)`, `json(v)`, `num(v)`, `dbNowOf(q): Promise<Date>` (S1, the one raw statement without tenantId);
  - `PgChannelAccountRepository(db)`, `PgContactRepository(db)`, `PgConversationRepository(db)`, `PgTurnRepository(db, delays: Record<ChannelKind, number>)`, `PgReplyProposalRepository(db)`, `PgSettingsRepository(db)`, `PgErasureLogRepository(db)`, each implementing its Task 5 port.

These SQL facts were verified while this plan was written, against PostgreSQL 16.15 with Prisma 7.10.0 and `@prisma/adapter-pg` 7.10.0:
- A `Date` parameter needs an explicit `::timestamptz`.
- `timestamptz` columns come back as `Date`.
- `jsonb` comes back parsed, and is written as `JSON.stringify(v)` with `::jsonb`.
- `text[]` takes `::text[]`.
- `count(*)` without a cast returns `bigint`, so every count is cast `::int`, and other bigint expressions go through `num()`.
- A `null` parameter with a cast is fine.
- `$transaction` with `FOR UPDATE` and `SET LOCAL lock_timeout` works; `SELECT set_config('lock_timeout', '1000ms', true) …` is the same transaction-local setting (checked on 16.15 while this plan was reviewed: `SHOW lock_timeout` is `1s` inside the transaction and `0` after it).

Every raw statement names `"tenantId"` in its own text (fitness rule 6, Task 16: the detector of plan 01c reads the literal of each `$queryRawUnsafe` / `$executeRawUnsafe` call). So the shared turn-view reader puts `t."tenantId" = $1` into its statement itself, `list` writes `"tenantId" = $1` before its built conditions, and S13's `SET LOCAL lock_timeout` is folded into its first, tenant-scoped read as `set_config(…, true)`. The single statement without `tenantId` is S1 `SELECT now()`, which lives once in `sql.ts` (`dbNowOf`); it names no table, so the detector does not flag it and the fitness test pins no exemption (C07-9). The lock order is the S2 order of contracts §6.3(b): conversations in ascending id, then the account, then contacts in ascending id, then settings. `global-stop`, `global-resume`, `enable-ai` and `disable-ai` lock settings alone. `permitFacts` is S13 in its exact order:
1. the turn's conversation id, with no lock;
2. the conversation, `FOR SHARE`;
3. the account, `FOR SHARE`;
4. the turn, `FOR UPDATE`;
5. the contact;
6. the settings, `FOR SHARE`, with `privacyNoticeUrl` and `kvkkTransferConfirmedAt` for the KVKK gate (C07-10; the conversation read returns `isProbe` for its probe exemption);

all under `lock_timeout = '1000ms'`, set transaction-locally by the first read. A newly projected phone account starts `HUMAN_ONLY`; an e-mail account starts `AUTO` (contracts §6.3(c) projection, D163).

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/test/contracts/repositories.pg.contract.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, describeRepositoryContract, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { PgChannelAccountRepository } from '../../src/adapters/outbound/persistence/channel-account.pg';
import { PgContactRepository } from '../../src/adapters/outbound/persistence/contact.pg';
import { PgConversationRepository } from '../../src/adapters/outbound/persistence/conversation.pg';
import { PgErasureLogRepository } from '../../src/adapters/outbound/persistence/erasure-log.pg';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgReplyProposalRepository } from '../../src/adapters/outbound/persistence/reply-proposal.pg';
import { PgSettingsRepository } from '../../src/adapters/outbound/persistence/settings.pg';
import { PgTurnRepository } from '../../src/adapters/outbound/persistence/turn.pg';
import { DELAYS, memoryClock, memoryKit } from './memory-kit';
import { repositoryCases, type RepoKit } from './repositories.contract';

// Contract lane (contracts §11.4 step 7): a real PostgreSQL 16.15 container, the migrated baseline + seed.
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;
beforeAll(async () => {
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'conversation', serviceDir: `${__dirname}/../..`, migrate: true });
  db = createPrismaClient(schema.runtimeUrl, { max: 4, schema: schema.schema });
}, 120_000);
afterAll(async () => { await db.$disconnect(); await schema.drop(); await pg.stop(); });

const TABLES = ['turns', 'reply_proposals', 'conversations', 'contacts', 'channel_accounts', 'erasure_log', 'settings', 'outbox',
  'consumed_events', 'processed_commands', 'jobs', 'audit_log'].map((t) => `"${t}"`).join(', ');

/** Every case starts from the state of a fresh migration: empty tables plus the seeded settings row. */
async function pgKit(): Promise<{ subject: RepoKit; dispose(): Promise<void> }> {
  // erasure_log refuses DELETE (trigger); TRUNCATE does not fire row triggers, so the case reset still works.
  await db.$executeRawUnsafe(`TRUNCATE ${TABLES} CASCADE`);
  await db.$executeRawUnsafe(`INSERT INTO "settings" ("tenantId", "aiMode", "aiModeChangedAt", "aiModeChangedBy", "sendsHalted", "aiNoticeText", "updatedAt")
    VALUES ($1, 'ON', now(), '{"kind":"system","id":"conversation:seed"}'::jsonb, false, 'AI yazdı.', now())`, DEFAULT_TENANT_ID);
  const clock = new FakeClock(new Date().toISOString());
  const uow = new PrismaUnitOfWork(db, { consumed: new PgConsumedEvents(db), processed: new PgProcessedCommands(db), clock });
  return {
    subject: {
      uow, accounts: new PgChannelAccountRepository(db), contacts: new PgContactRepository(db), conversations: new PgConversationRepository(db),
      turns: new PgTurnRepository(db, DELAYS), proposals: new PgReplyProposalRepository(db), settings: new PgSettingsRepository(db),
      erasures: new PgErasureLogRepository(db),
    },
    dispose: () => Promise.resolve(),
  };
}

describeRepositoryContract<RepoKit>('conversation repositories (PostgreSQL)', { memory: () => Promise.resolve(memoryKit()), postgres: pgKit },
  (subject) => repositoryCases(subject, () => (subject().uow instanceof PrismaUnitOfWork ? new Date() : memoryClock.wallNow())));
```


- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/contracts/repositories.pg.contract.spec.ts`
Expected: FAIL with `Cannot find module '../../src/adapters/outbound/persistence/channel-account.pg' from 'test/contracts/repositories.pg.contract.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/adapters/outbound/persistence/sql.ts`:

```ts
import { txOf, type PrismaLike, type SqlClient } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';

/** The caller's transaction when given, else the pooled client (a single statement). */
export const sqlOf = (db: PrismaLike, tx: TxHandle | null): SqlClient => (tx ? txOf<SqlClient>(tx) : db);
export const json = (v: unknown): string => JSON.stringify(v);
/** bigint results (count(*) and epoch arithmetic cast to bigint) → number; null stays null. */
export const num = (v: unknown): number | null => (v === null || v === undefined ? null : Number(v));
/** S1 (contracts §6.3(b)): the database clock, read once per transaction. It is the one raw statement of this service
 *  without tenantId; it names no table, so plan 01c's rule-6 detector does not flag it and needs no exemption (C07-9). */
export async function dbNowOf(q: SqlClient): Promise<Date> {
  const rows = await q.$queryRawUnsafe<Array<{ dbNow: Date }>>(`SELECT now() AS "dbNow"`);
  const now = rows[0]?.dbNow;
  if (now === undefined) throw new Error('SELECT now() returned no row');
  return now;
}
```


`v2/services/conversation/src/adapters/outbound/persistence/prisma-client.ts`:

```ts
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';

/** Prisma 7: the driver adapter is mandatory; the URL is passed in, never read from env here (contracts §11 b.6).
 *  `schema` is the second argument of PrismaPg (contracts §9.2, D82): Prisma 7.10.0 qualifies MODEL queries with the
 *  adapter's schema (default `public`), and the search_path of TestSchema.runtimeUrl reaches raw SQL only. Tests pass
 *  the suite's schema; production passes none. */
export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  return new PrismaClient({ adapter: new PrismaPg({ connectionString, max: opts.max }, opts.schema ? { schema: opts.schema } : undefined) });
}
```


`v2/services/conversation/src/adapters/outbound/persistence/channel-account.pg.ts`:

```ts
import { channelImplementation, type Actor, type AutomationMode, type ChannelAccountRegistered } from '@jeeta/contracts';
import type { PrismaLike } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ChannelAccountRecord, ChannelAccountRepository } from '../../../application/ports';
import { toAccountRecord, type ChannelAccountRow } from './rows';
import { json, sqlOf } from './sql';

export class PgChannelAccountRepository implements ChannelAccountRepository {
  constructor(private readonly db: PrismaLike) {}

  async get(tx: TxHandle | null, tenantId: string, id: string): Promise<ChannelAccountRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ChannelAccountRow[]>(
      `SELECT * FROM "channel_accounts" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
    return rows[0] ? toAccountRecord(rows[0]) : null;
  }

  async lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ChannelAccountRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ChannelAccountRow[]>(
      `SELECT * FROM "channel_accounts" WHERE "tenantId" = $1 AND "id" = $2 FOR UPDATE`, tenantId, id);
    return rows[0] ? toAccountRecord(rows[0]) : null;
  }

  async list(tenantId: string): Promise<ChannelAccountRecord[]> {
    const rows = await this.db.$queryRawUnsafe<ChannelAccountRow[]>(
      `SELECT * FROM "channel_accounts" WHERE "tenantId" = $1 ORDER BY "kind", "role", "id"`, tenantId);
    return rows.map(toAccountRecord);
  }

  /** A new observe-inbound (phone) account starts HUMAN_ONLY until phone.app-state-changed says otherwise. */
  async project(tx: TxHandle, tenantId: string, d: ChannelAccountRegistered, observedAt: Date): Promise<'inserted' | 'updated' | 'stale'> {
    const impl = channelImplementation(d.account.kind, d.account.transport);
    if (impl === null) throw new Error(`no channel implementation ${d.account.kind}/${d.account.transport}`);
    const mode: AutomationMode = impl.capabilities.inbound === 'push' ? 'AUTO' : 'HUMAN_ONLY';
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ inserted: boolean }>>(
      `INSERT INTO "channel_accounts" ("id", "tenantId", "kind", "transport", "role", "addressKind", "addressValue", "displayName",
         "probeCounterpartKind", "probeCounterpartValue", "status", "automationMode", "capabilities", "sourceObservedAt", "updatedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'ACTIVE', $11, $12::jsonb, $13::timestamptz, now())
       ON CONFLICT ("id") DO UPDATE SET "kind" = EXCLUDED."kind", "transport" = EXCLUDED."transport", "role" = EXCLUDED."role",
         "addressKind" = EXCLUDED."addressKind", "addressValue" = EXCLUDED."addressValue", "displayName" = EXCLUDED."displayName",
         "probeCounterpartKind" = EXCLUDED."probeCounterpartKind", "probeCounterpartValue" = EXCLUDED."probeCounterpartValue",
         "status" = 'ACTIVE', "removedAt" = NULL, "capabilities" = EXCLUDED."capabilities",
         "sourceObservedAt" = EXCLUDED."sourceObservedAt", "updatedAt" = now()
       WHERE "channel_accounts"."tenantId" = EXCLUDED."tenantId" AND "channel_accounts"."sourceObservedAt" <= EXCLUDED."sourceObservedAt"
       RETURNING (xmax = 0) AS "inserted"`,
      d.account.id, tenantId, d.account.kind, d.account.transport, d.account.role, d.address.kind, d.address.value,
      d.displayName ?? d.address.value, d.probeCounterpart?.kind ?? null, d.probeCounterpart?.value ?? null, mode,
      json(impl.capabilities), observedAt);
    if (rows.length === 0) return 'stale';
    return rows[0]?.inserted ? 'inserted' : 'updated';
  }

  async applyMode(tx: TxHandle, tenantId: string, id: string, s: { automationMode: AutomationMode; observedAt: Date }): Promise<boolean> {
    const n = await sqlOf(this.db, tx).$executeRawUnsafe(
      `UPDATE "channel_accounts" SET "automationMode" = $3, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, id, s.automationMode);
    return n > 0;
  }

  async markRemoved(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean> {
    const n = await sqlOf(this.db, tx).$executeRawUnsafe(
      `UPDATE "channel_accounts" SET "status" = 'REMOVED', "removedAt" = $3::timestamptz, "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2 AND "status" = 'ACTIVE'`, tenantId, id, at);
    return n > 0;
  }

  async setAiEnabled(tx: TxHandle, tenantId: string, id: string, enabled: boolean, by: Actor, at: Date): Promise<ChannelAccountRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ChannelAccountRow[]>(
      `UPDATE "channel_accounts" SET "aiEnabled" = $3, "aiEnabledAt" = $5::timestamptz, "aiEnabledBy" = $4::jsonb, "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2 RETURNING *`, tenantId, id, enabled, json(by), at);
    return rows[0] ? toAccountRecord(rows[0]) : null;
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/contact.pg.ts`:

```ts
import { addressStrength, type ContactAddress } from '@jeeta/contracts';
import type { PrismaLike } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ContactRecord, ContactRepository } from '../../../application/ports';
import { toContactRecord, type ContactRow } from './rows';
import { sqlOf } from './sql';

export class PgContactRepository implements ContactRepository {
  constructor(private readonly db: PrismaLike) {}

  async findOrCreate(tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; address: ContactAddress; isProbe: boolean; at: Date }): Promise<{ contact: ContactRecord; created: boolean }> {
    const q = sqlOf(this.db, tx);
    const inserted = await q.$queryRawUnsafe<ContactRow[]>(
      `INSERT INTO "contacts" ("id", "tenantId", "channelAccountId", "addressKind", "addressValue", "strength", "isProbe", "createdAt", "updatedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8::timestamptz, $8::timestamptz)
       ON CONFLICT ("tenantId", "channelAccountId", "addressKind", "addressValue") DO NOTHING RETURNING *`,
      c.id, c.tenantId, c.channelAccountId, c.address.kind, c.address.value, addressStrength(c.address), c.isProbe, c.at);
    if (inserted[0]) return { contact: toContactRecord(inserted[0]), created: true };
    let row = (await q.$queryRawUnsafe<ContactRow[]>(
      `SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "addressKind" = $3 AND "addressValue" = $4`,
      c.tenantId, c.channelAccountId, c.address.kind, c.address.value))[0];
    for (let hops = 0; row && row.mergedInto !== null && hops < 5; hops++) {                  // follow mergedInto to the survivor
      row = (await q.$queryRawUnsafe<ContactRow[]>(`SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "id" = $2`, c.tenantId, row.mergedInto))[0];
    }
    if (!row) throw new Error('contact vanished during findOrCreate');
    return { contact: toContactRecord(row), created: false };
  }

  async get(tx: TxHandle | null, tenantId: string, id: string): Promise<ContactRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ContactRow[]>(`SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
    return rows[0] ? toContactRecord(rows[0]) : null;
  }

  async lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ContactRow[]>(`SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "id" = $2 FOR UPDATE`, tenantId, id);
    return rows[0] ? toContactRecord(rows[0]) : null;
  }

  async findByAddress(tx: TxHandle, tenantId: string, channelAccountId: string, a: ContactAddress): Promise<ContactRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ContactRow[]>(
      `SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "addressKind" = $3 AND "addressValue" = $4`,
      tenantId, channelAccountId, a.kind, a.value);
    return rows[0] ? toContactRecord(rows[0]) : null;
  }

  async countFirstContactsSince(tx: TxHandle, tenantId: string, channelAccountId: string, dbNow: Date): Promise<number> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ n: number }>>(               // S5
      `SELECT count(*)::int AS "n" FROM "contacts" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "isProbe" = false
         AND "firstContactAiAt" > $3::timestamptz - interval '1 hour'`, tenantId, channelAccountId, dbNow);
    return rows[0]?.n ?? 0;
  }

  async markFirstContactAi(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(
      `UPDATE "contacts" SET "firstContactAiAt" = $3::timestamptz, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, at);
  }

  async markOptedOut(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<boolean> {
    const n = await sqlOf(this.db, tx).$executeRawUnsafe(
      `UPDATE "contacts" SET "optedOutAt" = $4::timestamptz, "optOutTurnId" = $3, "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2 AND "optedOutAt" IS NULL`, tenantId, id, turnId, at);
    return n > 0;
  }

  async clearOptOut(tx: TxHandle, tenantId: string, id: string): Promise<ContactRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ContactRow[]>(
      `UPDATE "contacts" SET "optedOutAt" = NULL, "optOutTurnId" = NULL, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2 RETURNING *`, tenantId, id);
    return rows[0] ? toContactRecord(rows[0]) : null;
  }

  async upgradeInPlace(tx: TxHandle, tenantId: string, id: string, strong: ContactAddress): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(
      `UPDATE "contacts" SET "addressKind" = $3, "addressValue" = $4, "strength" = 'strong', "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, id, strong.kind, strong.value);
  }

  async markMerged(tx: TxHandle, tenantId: string, weakId: string, strongId: string, optedOutAt: Date | null): Promise<void> {
    const q = sqlOf(this.db, tx);
    await q.$executeRawUnsafe(`UPDATE "contacts" SET "mergedInto" = $3, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, weakId, strongId);
    await q.$executeRawUnsafe(
      `UPDATE "contacts" SET "optedOutAt" = COALESCE("optedOutAt", $3::timestamptz), "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, strongId, optedOutAt);
  }

  async listForErasure(tx: TxHandle, tenantId: string, channelAccountId: string): Promise<ContactRecord[]> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ContactRow[]>(
      `SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "mergedInto" IS NULL ORDER BY "id"`, tenantId, channelAccountId);
    return rows.map(toContactRecord);
  }

  /** Lock order of S2: the contacts' conversations first, then the contact rows; the DELETE cascades to
   *  conversations, turns and reply_proposals (FKs of contracts §6.3(b)). */
  async deleteWithMerged(tx: TxHandle, tenantId: string, id: string): Promise<{ conversationIds: string[]; mergedContactIds: string[]; inboundLedgerRefs: Array<{ kind: 'inbound_item' | 'observed_message'; id: string }>; turns: number }> {
    const q = sqlOf(this.db, tx);
    const merged = (await q.$queryRawUnsafe<Array<{ id: string }>>(
      `SELECT "id" FROM "contacts" WHERE "tenantId" = $1 AND "mergedInto" = $2 ORDER BY "id"`, tenantId, id)).map((r) => r.id);
    const ids = [id, ...merged];
    const conversationIds = (await q.$queryRawUnsafe<Array<{ id: string }>>(
      `SELECT "id" FROM "conversations" WHERE "tenantId" = $1 AND "contactId" = ANY($2::text[]) ORDER BY "id" FOR UPDATE`, tenantId, ids)).map((r) => r.id);
    await q.$queryRawUnsafe(`SELECT "id" FROM "contacts" WHERE "tenantId" = $1 AND "id" = ANY($2::text[]) ORDER BY "id" FOR UPDATE`, tenantId, ids);
    const refs = await q.$queryRawUnsafe<Array<{ kind: 'inbound_item' | 'observed_message'; id: string }>>(
      `SELECT "gatewayRefKind" AS "kind", "gatewayRefId" AS "id" FROM "turns"
       WHERE "tenantId" = $1 AND "conversationId" = ANY($2::text[]) AND "direction" IN ('INBOUND', 'ECHO')
         AND "gatewayRefKind" IN ('inbound_item', 'observed_message') AND "gatewayRefId" IS NOT NULL ORDER BY "id"`, tenantId, conversationIds);
    const counted = await q.$queryRawUnsafe<Array<{ n: number }>>(
      `SELECT count(*)::int AS "n" FROM "turns" WHERE "tenantId" = $1 AND "conversationId" = ANY($2::text[])`, tenantId, conversationIds);
    await q.$executeRawUnsafe(`DELETE FROM "contacts" WHERE "tenantId" = $1 AND "id" = ANY($2::text[])`, tenantId, ids);
    return { conversationIds, mergedContactIds: merged, inboundLedgerRefs: refs, turns: counted[0]?.n ?? 0 };
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/conversation.pg.ts`:

```ts
import type { Actor, AttentionKind, ChannelKind, ConversationView, PauseReason } from '@jeeta/contracts';
import type { PrismaLike, SqlClient } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ConversationRecord, ConversationRepository } from '../../../application/ports';
import { decodeListCursor, encodeListCursor } from '../../../domain/views/list-cursor';
import { toConversationRecord, toConversationView, type ContactRow, type ConversationRow } from './rows';
import { dbNowOf, json, sqlOf } from './sql';

const ROW = `SELECT * FROM "conversations" WHERE "tenantId" = $1 AND "id" = $2`;

export class PgConversationRepository implements ConversationRepository {
  constructor(private readonly db: PrismaLike) {}

  async dbNow(tx: TxHandle): Promise<Date> {                                                        // S1
    return dbNowOf(sqlOf(this.db, tx));
  }

  async openOrLock(tx: TxHandle, c: { id: string; tenantId: string; channelAccountId: string; contactId: string; channel: ChannelKind; isProbe: boolean; subject: string | null; gatewayThreadKey: string | null; at: Date }): Promise<{ conversation: ConversationRecord; created: boolean }> {
    const q = sqlOf(this.db, tx);
    const ins = await q.$queryRawUnsafe<Array<{ id: string }>>(                                 // S3
      `INSERT INTO "conversations" ("id", "tenantId", "channelAccountId", "contactId", "channel", "isProbe", "subject",
                                    "gatewayThreadKey", "openedAt", "createdAt", "updatedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::timestamptz, $9::timestamptz, $9::timestamptz)
       ON CONFLICT ("tenantId", "channelAccountId", "contactId") WHERE "status" = 'OPEN' DO NOTHING RETURNING "id"`,
      c.id, c.tenantId, c.channelAccountId, c.contactId, c.channel, c.isProbe, c.subject, c.gatewayThreadKey, c.at);
    const rows = await q.$queryRawUnsafe<ConversationRow[]>(
      `SELECT * FROM "conversations" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "contactId" = $3 AND "status" = 'OPEN' FOR UPDATE`,
      c.tenantId, c.channelAccountId, c.contactId);
    if (!rows[0]) throw new Error('open conversation vanished');
    return { conversation: toConversationRecord(rows[0]), created: ins.length > 0 };
  }

  async lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null> {
    return this.one(sqlOf(this.db, tx), `${ROW} FOR UPDATE`, tenantId, id);
  }
  async lockForShare(tx: TxHandle, tenantId: string, id: string): Promise<ConversationRecord | null> {
    return this.one(sqlOf(this.db, tx), `${ROW} FOR SHARE`, tenantId, id);
  }
  async get(tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationRecord | null> {
    return this.one(sqlOf(this.db, tx), ROW, tenantId, id);
  }

  async view(tx: TxHandle | null, tenantId: string, id: string): Promise<ConversationView | null> {
    const q = sqlOf(this.db, tx);
    const rows = await q.$queryRawUnsafe<ConversationRow[]>(ROW, tenantId, id);
    return rows[0] ? (await this.views(q, tenantId, rows))[0] ?? null : null;
  }

  async list(f: { tenantId: string; status: 'OPEN' | 'CLOSED' | null; channelAccountId: string | null; awaitingReply: boolean | null; attention: boolean | null; aiPaused: boolean | null; includeProbe: boolean; cursor: string | null; limit: number }): Promise<{ items: ConversationView[]; nextCursor: string | null }> {
    const where: string[] = [];                                    // conditions after the statement's own tenant filter
    const args: unknown[] = [f.tenantId];                          // $1 = tenantId
    const add = (cond: string, v?: unknown): void => { if (v !== undefined) args.push(v); where.push(cond.replace('?', `$${args.length}`)); };
    if (f.status !== null) add('"status" = ?', f.status);
    if (f.channelAccountId !== null) add('"channelAccountId" = ?', f.channelAccountId);
    if (f.aiPaused !== null) add('"aiPaused" = ?', f.aiPaused);
    if (!f.includeProbe) add('"isProbe" = false');
    const awaiting = `("lastInboundTurnId" IS NOT NULL AND ("lastAnswerTurnId" IS NULL OR "lastAnswerTurnId" < "lastInboundTurnId"))`;
    if (f.awaitingReply !== null) add(f.awaitingReply ? awaiting : `NOT ${awaiting}`);
    const attentionList = f.attention === true;
    if (f.attention !== null) add(f.attention ? '"attentionKind" IS NOT NULL' : '"attentionKind" IS NULL');
    const sortKey = attentionList ? '"attentionSince"' : 'COALESCE("lastMessageAt", "openedAt")';
    const cur = decodeListCursor(f.cursor);
    if (cur !== null) {
      args.push(cur.at, cur.id);
      where.push(`(${sortKey}, "id") ${attentionList ? '>' : '<'} ($${args.length - 1}::timestamptz, $${args.length})`);
    }
    args.push(f.limit + 1);
    const order = attentionList ? `${sortKey} ASC, "id" ASC` : `${sortKey} DESC, "id" DESC`;
    const rows = await this.db.$queryRawUnsafe<ConversationRow[]>(
      `SELECT * FROM "conversations" WHERE "tenantId" = $1${where.map((w) => ` AND ${w}`).join('')} ORDER BY ${order} LIMIT $${args.length}`, ...args);
    const page = rows.slice(0, f.limit);
    const last = page[page.length - 1];
    const lastKey = last ? (attentionList ? last.attentionSince : (last.lastMessageAt ?? last.openedAt)) : null;
    return {
      items: await this.views(this.db, f.tenantId, page),
      nextCursor: rows.length > f.limit && last && lastKey ? encodeListCursor(lastKey, last.id) : null,
    };
  }

  async setPause(tx: TxHandle, tenantId: string, id: string, p: { paused: true; by: Actor; at: Date; reason: PauseReason } | { paused: false; noticeOwed: boolean }): Promise<boolean> {
    const q = sqlOf(this.db, tx);
    const n = p.paused
      ? await q.$executeRawUnsafe(`UPDATE "conversations" SET "aiPaused" = true, "pausedBy" = $3::jsonb, "pausedAt" = $4::timestamptz,
          "pauseReason" = $5, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, json(p.by), p.at, p.reason)
      : await q.$executeRawUnsafe(`UPDATE "conversations" SET "aiPaused" = false, "pausedBy" = NULL, "pausedAt" = NULL, "pauseReason" = NULL,
          "aiNoticeOwed" = $3, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, p.noticeOwed);
    return n > 0;
  }

  async setAttention(tx: TxHandle, tenantId: string, id: string, a: { kind: AttentionKind; code: string | null; at: Date } | null): Promise<void> {
    const q = sqlOf(this.db, tx);
    if (a === null) {
      await q.$executeRawUnsafe(`UPDATE "conversations" SET "attentionKind" = NULL, "attentionCode" = NULL, "attentionSince" = NULL,
        "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
      return;
    }
    await q.$executeRawUnsafe(`UPDATE "conversations" SET "attentionKind" = $3, "attentionCode" = $4,
      "attentionSince" = COALESCE("attentionSince", $5::timestamptz), "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, id, a.kind, a.code, a.at);
  }

  async recordInbound(tx: TxHandle, tenantId: string, id: string, turnId: string, at: Date): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "conversations" SET "lastInboundTurnId" = $3, "lastInboundAt" = $4::timestamptz,
      "lastMessageAt" = GREATEST(COALESCE("lastMessageAt", $4::timestamptz), $4::timestamptz), "updatedAt" = now()
      WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, turnId, at);
  }

  async recomputeAnswer(tx: TxHandle, tenantId: string, id: string): Promise<string | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ lastAnswerTurnId: string | null }>>(   // S6
      `UPDATE "conversations" c SET "lastAnswerTurnId" = (
          SELECT max(t."id") FROM "turns" t
          WHERE t."tenantId" = $1 AND t."conversationId" = c."id"
            AND t."direction" IN ('OUTBOUND', 'ECHO') AND t."status" IN ('PENDING', 'SENT', 'UNCONFIRMED')),
        "updatedAt" = now()
       WHERE c."tenantId" = $1 AND c."id" = $2 RETURNING c."lastAnswerTurnId"`, tenantId, id);
    return rows[0]?.lastAnswerTurnId ?? null;
  }

  async recomputeInbound(tx: TxHandle, tenantId: string, id: string): Promise<void> {
    const newest = `FROM "turns" t WHERE t."tenantId" = $1 AND t."conversationId" = $2 AND t."direction" = 'INBOUND' ORDER BY t."id" DESC LIMIT 1`;
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "conversations" SET
        "lastInboundTurnId" = (SELECT t."id" ${newest}), "lastInboundAt" = (SELECT t."observedAt" ${newest}), "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
  }

  async bumpGeneration(tx: TxHandle, tenantId: string, id: string): Promise<number> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ aiGeneration: number }>>(
      `UPDATE "conversations" SET "aiGeneration" = "aiGeneration" + 1, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2 RETURNING "aiGeneration"`,
      tenantId, id);
    return rows[0]?.aiGeneration ?? 0;
  }

  async clearNoticeOwed(tx: TxHandle, tenantId: string, id: string): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "conversations" SET "aiNoticeOwed" = false, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
  }

  async close(tx: TxHandle, tenantId: string, id: string, by: Actor, at: Date): Promise<boolean> {
    const n = await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "conversations" SET "status" = 'CLOSED', "closedAt" = $4::timestamptz,
      "closedBy" = $3::jsonb, "attentionKind" = NULL, "attentionCode" = NULL, "attentionSince" = NULL, "updatedAt" = now()
      WHERE "tenantId" = $1 AND "id" = $2 AND "status" = 'OPEN'`, tenantId, id, json(by), at);
    return n > 0;
  }

  async retriggerCandidates(tenantId: string, cause: 'PAUSED' | 'SENDS_HALTED' | 'AI_OFF', afterId: string, limit: number): Promise<string[]> {
    const rows = await this.db.$queryRawUnsafe<Array<{ id: string }>>(                                 // S11
      `SELECT c."id" FROM "conversations" c JOIN "turns" t ON t."id" = c."lastInboundTurnId"
       WHERE c."tenantId" = $1 AND c."status" = 'OPEN' AND c."id" > $3
         AND (t."noReplyReason" = $2 OR (t."noReplyReason" IN ('CANCELLED', 'DECLINE') AND t."noReplyCode" = $2))
         AND (c."lastAnswerTurnId" IS NULL OR c."lastAnswerTurnId" < t."id")
       ORDER BY c."id" LIMIT $4`, tenantId, cause, afterId, limit);
    return rows.map((r) => r.id);
  }

  async stats(tenantId: string): Promise<{ pausedConversations: number; attentionOpen: number }> {
    const rows = await this.db.$queryRawUnsafe<Array<{ pausedConversations: number; attentionOpen: number }>>(
      `SELECT count(*) FILTER (WHERE "aiPaused")::int AS "pausedConversations",
              count(*) FILTER (WHERE "attentionKind" IS NOT NULL)::int AS "attentionOpen"
       FROM "conversations" WHERE "tenantId" = $1 AND "status" = 'OPEN'`, tenantId);
    return rows[0] ?? { pausedConversations: 0, attentionOpen: 0 };
  }

  async openOfContact(tx: TxHandle, tenantId: string, channelAccountId: string, contactId: string): Promise<ConversationRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<ConversationRow[]>(
      `SELECT * FROM "conversations" WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "contactId" = $3 AND "status" = 'OPEN' FOR UPDATE`,
      tenantId, channelAccountId, contactId);
    return rows[0] ? toConversationRecord(rows[0]) : null;
  }

  async repointContact(tx: TxHandle, tenantId: string, fromContactId: string, toContactId: string): Promise<number> {
    return sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "conversations" SET "contactId" = $3, "updatedAt" = now()
      WHERE "tenantId" = $1 AND "contactId" = $2`, tenantId, fromContactId, toContactId);
  }

  private async one(q: SqlClient, sql: string, tenantId: string, id: string): Promise<ConversationRecord | null> {
    const rows = await q.$queryRawUnsafe<ConversationRow[]>(sql, tenantId, id);
    return rows[0] ? toConversationRecord(rows[0]) : null;
  }

  private async views(q: SqlClient, tenantId: string, rows: ConversationRow[]): Promise<ConversationView[]> {
    if (rows.length === 0) return [];
    const contacts = await q.$queryRawUnsafe<ContactRow[]>(`SELECT * FROM "contacts" WHERE "tenantId" = $1 AND "id" = ANY($2::text[])`,
      tenantId, rows.map((r) => r.contactId));
    const counts = await q.$queryRawUnsafe<Array<{ conversationId: string; n: number }>>(
      `SELECT "conversationId", count(*)::int AS "n" FROM "turns" WHERE "tenantId" = $1 AND "conversationId" = ANY($2::text[])
         AND "direction" = 'OUTBOUND' AND "status" = 'UNCONFIRMED' GROUP BY "conversationId"`, tenantId, rows.map((r) => r.id));
    const byId = new Map(contacts.map((c) => [c.id, c]));
    const n = new Map(counts.map((c) => [c.conversationId, c.n]));
    return rows.flatMap((r) => { const c = byId.get(r.contactId); return c ? [toConversationView(r, c, n.get(r.id) ?? 0)] : []; });
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/turn.pg.ts`:

```ts
import type {
  CancelReason, ChannelKind, LoopTurn, NoReplyReason, PendingReason, SendPermitInput, Transport, TurnView, UnansweredTurn,
} from '@jeeta/contracts';
import type { PrismaLike, SqlClient } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { NewTurn, NoticeFacts, PendingOutbound, TurnRepository } from '../../../application/ports';
import { kvkkGateOpen } from '../../../domain/ingest/automation-decision';
import { toTurnView, type TurnRow } from './rows';
import { dbNowOf, json, num, sqlOf } from './sql';

type Delays = Readonly<Record<ChannelKind, number>>;
type ViewRow = TurnRow & { convLastAnswerTurnId: string | null; convChannel: ChannelKind };
const VIEW = `SELECT t.*, c."lastAnswerTurnId" AS "convLastAnswerTurnId", c."channel" AS "convChannel"
  FROM "turns" t JOIN "conversations" c ON c."id" = t."conversationId"`;
/** S7's "still unanswered and reason-less" guard (spec §7.3 "Alan yalnız tur yanıtsızken yazılır"). */
const UNANSWERED = `t."direction" = 'INBOUND' AND t."noReplyReason" IS NULL
  AND c."id" = t."conversationId" AND (c."lastAnswerTurnId" IS NULL OR c."lastAnswerTurnId" < t."id")`;

export class PgTurnRepository implements TurnRepository {
  constructor(private readonly db: PrismaLike, private readonly delays: Delays) {}

  private view(r: ViewRow): TurnView {
    return toTurnView(r, { lastAnswerTurnId: r.convLastAnswerTurnId, maxReplyDelayMs: this.delays[r.convChannel] });
  }
  /** Every read of turn views is tenant-scoped here: `$1` is always tenantId, `where` adds the rest ($2…). */
  private async views(q: SqlClient, where: string, tenantId: string, ...args: unknown[]): Promise<TurnView[]> {
    return (await q.$queryRawUnsafe<ViewRow[]>(`${VIEW} WHERE t."tenantId" = $1 AND ${where}`, tenantId, ...args)).map((r) => this.view(r));
  }

  async insert(tx: TxHandle, t: NewTurn): Promise<{ turn: TurnView; outcome: 'inserted' | 'duplicate' }> {
    const q = sqlOf(this.db, tx);
    const ins = await q.$queryRawUnsafe<Array<{ id: string }>>(
      `INSERT INTO "turns" ("id", "tenantId", "conversationId", "channelAccountId", "direction", "author", "status", "text",
         "textTruncated", "subject", "attachments", "externalMessageId", "replyToTurnId", "aiGeneration", "replyAttemptId",
         "policyException", "automationAllowed", "automationReason", "isProbe", "probeRunId", "probeTurn", "probeDepth",
         "relatedConversationId", "emailMessageId", "emailInReplyTo", "emailReferences", "actor", "correlationId",
         "gatewayRefKind", "gatewayRefId", "observedAt", "ingestedAt", "decidedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::jsonb, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23,
               $24, $25, $26::text[], $27::jsonb, $28, $29, $30, $31::timestamptz, $32::timestamptz, $33::timestamptz)
       ON CONFLICT ("tenantId", "channelAccountId", "externalMessageId") DO NOTHING RETURNING "id"`,
      t.id, t.tenantId, t.conversationId, t.channelAccountId, t.direction, t.author, t.status, t.text, t.textTruncated,
      t.subject, json(t.attachments), t.externalMessageId, t.replyToTurnId, t.aiGeneration, t.replyAttemptId, t.policyException,
      t.automationAllowed, t.automationReason, t.isProbe, t.probe?.runId ?? null, t.probe?.turn ?? null, t.probe?.depth ?? null,
      t.relatedConversationId, t.email?.messageId ?? null, t.email?.inReplyTo ?? null, t.email?.references ?? [], json(t.actor),
      t.correlationId, t.gatewayRef?.kind ?? null, t.gatewayRef?.id ?? null, t.observedAt, t.ingestedAt, t.decidedAt);
    const turn = ins.length > 0
      ? await this.get(tx, t.tenantId, t.id)
      : await this.findByExternalMessageId(tx, t.tenantId, t.channelAccountId, t.externalMessageId);
    if (turn === null) throw new Error('turn vanished after insert');
    return { turn, outcome: ins.length > 0 ? 'inserted' : 'duplicate' };
  }

  async findByExternalMessageId(tx: TxHandle | null, tenantId: string, channelAccountId: string, externalMessageId: string): Promise<TurnView | null> {
    return (await this.views(sqlOf(this.db, tx), `t."channelAccountId" = $2 AND t."externalMessageId" = $3`,
      tenantId, channelAccountId, externalMessageId))[0] ?? null;
  }
  async get(tx: TxHandle | null, tenantId: string, id: string): Promise<TurnView | null> {
    return (await this.views(sqlOf(this.db, tx), `t."id" = $2`, tenantId, id))[0] ?? null;
  }
  async lockForUpdate(tx: TxHandle, tenantId: string, id: string): Promise<TurnView | null> {
    return (await this.views(sqlOf(this.db, tx), `t."id" = $2 FOR UPDATE OF t`, tenantId, id))[0] ?? null;
  }

  async history(tenantId: string, conversationId: string, q: { beforeTurnId: string | null; limit: number; turnIds: string[] | null }): Promise<{ turns: TurnView[]; hasMore: boolean }> {
    if (q.turnIds !== null) {
      return { turns: await this.views(this.db, `t."conversationId" = $2 AND t."id" = ANY($3::text[]) ORDER BY t."id"`,
        tenantId, conversationId, q.turnIds), hasMore: false };
    }
    const rows = await this.views(this.db, `t."conversationId" = $2 AND ($3::text IS NULL OR t."id" < $3)
      ORDER BY t."id" DESC LIMIT $4`, tenantId, conversationId, q.beforeTurnId, q.limit + 1);
    return { turns: rows.slice(0, q.limit).reverse(), hasMore: rows.length > q.limit };
  }

  async loopWindow(tx: TxHandle, tenantId: string, conversationId: string, limit: number): Promise<LoopTurn[]> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ direction: LoopTurn['direction']; author: LoopTurn['author']; status: LoopTurn['status']; at: Date; text: string }>>(
      `SELECT "direction", "author", "status", "text",
              CASE WHEN "direction" = 'OUTBOUND' THEN COALESCE("settledAt", "sendRequestedAt", "createdAt") ELSE COALESCE("observedAt", "createdAt") END AS "at"
       FROM "turns" WHERE "tenantId" = $1 AND "conversationId" = $2
         AND NOT ("direction" = 'OUTBOUND' AND "status" IN ('FAILED', 'DELIVERY_FAILED'))
       ORDER BY "id" DESC LIMIT $3`, tenantId, conversationId, limit);
    return rows.reverse().map((r) => ({
      direction: r.direction, author: r.author, status: r.status, atMs: r.at.getTime(),
      text: r.direction === 'INBOUND' ? r.text.trim() : null,
    }));
  }

  async aiCounts(tx: TxHandle, tenantId: string, channelAccountId: string, conversationId: string, dbNow: Date, excludeTurnId: string | null): Promise<{ convHour: number; convDay: number; accountHour: number; accountDay: number }> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ convHour: number; convDay: number; accountHour: number; accountDay: number }>>(  // S4
      `SELECT
         count(*) FILTER (WHERE "conversationId" = $3 AND "createdAt" > $4::timestamptz - interval '1 hour')::int AS "convHour",
         count(*) FILTER (WHERE "conversationId" = $3)::int                                                    AS "convDay",
         count(*) FILTER (WHERE "createdAt" > $4::timestamptz - interval '1 hour')::int                         AS "accountHour",
         count(*)::int                                                                                         AS "accountDay"
       FROM "turns"
       WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "author" = 'AI' AND "isProbe" = false
         AND "status" IN ('PENDING', 'SENT', 'UNCONFIRMED')
         AND "createdAt" > $4::timestamptz - interval '1 day'
         AND "id" IS DISTINCT FROM $5::text`, tenantId, channelAccountId, conversationId, dbNow, excludeTurnId);
    return rows[0] ?? { convHour: 0, convDay: 0, accountHour: 0, accountDay: 0 };
  }

  async writeNoReply(tx: TxHandle, tenantId: string, inboundTurnId: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(                                                  // S7
      `UPDATE "turns" t SET "noReplyReason" = $3, "noReplyCode" = $4::text, "noReplyAt" = $5::timestamptz,
         "pendingReason" = NULL, "pendingSince" = NULL, "pendingAttemptId" = NULL
       FROM "conversations" c WHERE t."tenantId" = $1 AND t."id" = $2 AND ${UNANSWERED}`,
      tenantId, inboundTurnId, r.reason, r.code, r.at)) === 1;
  }

  async markWaiting(tx: TxHandle, tenantId: string, triggerTurnId: string, r: { reason: PendingReason; attemptId: string; at: Date }): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(                                                  // S8
      `UPDATE "turns" t SET "pendingReason" = $3, "pendingSince" = COALESCE(t."pendingSince", $5::timestamptz), "pendingAttemptId" = $4
       FROM "conversations" c WHERE t."tenantId" = $1 AND t."id" = $2 AND ${UNANSWERED}`,
      tenantId, triggerTurnId, r.reason, r.attemptId, r.at)) === 1;
  }

  async markAiTriggered(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "aiTriggeredAt" = $3::timestamptz WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, at);
  }
  async clearNoReply(tx: TxHandle, tenantId: string, id: string): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "noReplyReason" = NULL, "noReplyCode" = NULL, "noReplyAt" = NULL
      WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
  }

  /** The channel's reply to this attempt's command. Its send-settled may have been applied first (the channel publishes
   *  it before or while replying), so the hop stamp and the ledger ref are kept on a settled turn too; the
   *  externalMessageId only changes while the turn is PENDING (a SENT outcome already set it). */
  async markDispatched(tx: TxHandle, tenantId: string, id: string, attemptNo: number, r: { gatewayRef: { kind: string; id: string }; externalMessageId: string | null; at: Date }): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "sendRequestedAt" = $4::timestamptz, "gatewayRefKind" = $5,
        "gatewayRefId" = $6,
        "externalMessageId" = CASE WHEN "status" = 'PENDING' THEN COALESCE($7::text, "externalMessageId") ELSE "externalMessageId" END
      WHERE "tenantId" = $1 AND "id" = $2 AND "attemptNo" = $3`,
      tenantId, id, attemptNo, r.at, r.gatewayRef.kind, r.gatewayRef.id, r.externalMessageId)) === 1;
  }

  async scheduleRetry(tx: TxHandle, tenantId: string, id: string, nextAttemptNo: number, retryAt: Date): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "attemptNo" = $3, "retryAt" = $4::timestamptz
      WHERE "tenantId" = $1 AND "id" = $2 AND "status" = 'PENDING'`, tenantId, id, nextAttemptNo, retryAt)) === 1;
  }
  async clearRetry(tx: TxHandle, tenantId: string, id: string): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "retryAt" = NULL WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
  }

  /** FAILED does not move the conversation's clock (spec §7.3 step 6). */
  async settleFinal(tx: TxHandle, tenantId: string, id: string, s: { status: 'SENT' | 'UNCONFIRMED' | 'FAILED'; code: string | null; retriable: boolean | null; detail: string | null; externalMessageId: string | null; at: Date }): Promise<boolean> {
    const q = sqlOf(this.db, tx);
    const rows = await q.$queryRawUnsafe<Array<{ conversationId: string }>>(`UPDATE "turns" SET "status" = $3, "outcomeCode" = $4,
        "outcomeRetriable" = $5, "outcomeDetail" = $6, "externalMessageId" = COALESCE($7::text, "externalMessageId"),
        "settledAt" = $8::timestamptz, "retryAt" = NULL
      WHERE "tenantId" = $1 AND "id" = $2 AND "status" = 'PENDING' RETURNING "conversationId"`,
      tenantId, id, s.status, s.code, s.retriable, s.detail, s.externalMessageId, s.at);
    const conv = rows[0]?.conversationId;
    if (conv !== undefined && s.status !== 'FAILED') {
      await q.$executeRawUnsafe(`UPDATE "conversations" SET "lastMessageAt" = GREATEST(COALESCE("lastMessageAt", $3::timestamptz), $3::timestamptz)
        WHERE "tenantId" = $1 AND "id" = $2`, tenantId, conv, s.at);
    }
    return conv !== undefined;
  }

  async markDeliveryFailed(tx: TxHandle, tenantId: string, id: string, code: string, at: Date): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "status" = 'DELIVERY_FAILED', "outcomeCode" = $3,
        "outcomeRetriable" = false, "settledAt" = COALESCE("settledAt", $4::timestamptz)
      WHERE "tenantId" = $1 AND "id" = $2 AND "direction" = 'OUTBOUND' AND "status" IN ('SENT', 'UNCONFIRMED')`, tenantId, id, code, at)) === 1;
  }

  async promoteUnconfirmed(tx: TxHandle, tenantId: string, channelAccountId: string, externalMessageIds: string[], at: Date): Promise<string[]> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ id: string }>>(`UPDATE "turns" SET "status" = 'SENT',
        "settledAt" = COALESCE("settledAt", $4::timestamptz)
      WHERE "tenantId" = $1 AND "channelAccountId" = $2 AND "direction" = 'OUTBOUND' AND "status" = 'UNCONFIRMED'
        AND "externalMessageId" = ANY($3::text[]) RETURNING "id"`, tenantId, channelAccountId, externalMessageIds, at);
    return rows.map((r) => r.id);
  }

  async setCancelReason(tx: TxHandle, tenantId: string, ids: string[], reason: CancelReason): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "cancelReason" = $3 WHERE "tenantId" = $1 AND "id" = ANY($2::text[])`, tenantId, ids, reason);
  }
  async markPermitGranted(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "permitGrantedAt" = $3::timestamptz WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id, at);
  }

  async pendingAi(tx: TxHandle | null, tenantId: string, scope: { conversationId: string } | { contactId: string } | { channelAccountId: string } | 'all', limit: number): Promise<TurnView[]> {
    const base = `t."direction" = 'OUTBOUND' AND t."author" = 'AI' AND t."status" = 'PENDING'`;
    const q = sqlOf(this.db, tx);
    if (scope === 'all') return this.views(q, `${base} ORDER BY t."id" LIMIT $2`, tenantId, limit);
    if ('conversationId' in scope) return this.views(q, `${base} AND t."conversationId" = $2 ORDER BY t."id" LIMIT $3`, tenantId, scope.conversationId, limit);
    if ('channelAccountId' in scope) return this.views(q, `${base} AND t."channelAccountId" = $2 ORDER BY t."id" LIMIT $3`, tenantId, scope.channelAccountId, limit);
    return this.views(q, `${base} AND c."contactId" = $2 ORDER BY t."id" LIMIT $3`, tenantId, scope.contactId, limit);
  }

  async pendingOutboundOlderThan(tenantId: string, before: Date, limit: number): Promise<PendingOutbound[]> {
    const rows = await this.db.$queryRawUnsafe<Array<{ turnId: string; conversationId: string; channelAccountId: string; attemptNo: number; lastDispatchAt: Date; kind: ChannelKind; transport: Transport }>>(
      `SELECT t."id" AS "turnId", t."conversationId", t."channelAccountId", t."attemptNo",
              COALESCE(t."sendRequestedAt", t."createdAt") AS "lastDispatchAt", a."kind", a."transport"
       FROM "turns" t JOIN "channel_accounts" a ON a."id" = t."channelAccountId"
       WHERE t."tenantId" = $1 AND t."direction" = 'OUTBOUND' AND t."status" = 'PENDING' AND t."retryAt" IS NULL
         AND COALESCE(t."sendRequestedAt", t."createdAt") < $2::timestamptz
       ORDER BY 5 LIMIT $3`, tenantId, before, limit);
    return rows;
  }

  async moveToConversation(tx: TxHandle, tenantId: string, fromConversationId: string, toConversationId: string): Promise<number> {
    return sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" SET "conversationId" = $3 WHERE "tenantId" = $1 AND "conversationId" = $2`,
      tenantId, fromConversationId, toConversationId);
  }

  async unanswered(tenantId: string, dbNow: Date, limit: number): Promise<UnansweredTurn[]> {
    const rows = await this.db.$queryRawUnsafe<Array<{ turnId: string; conversationId: string; channelAccountId: string; channel: ChannelKind; aiGeneration: number; isProbe: boolean; observedAt: Date; pendingReason: PendingReason | null; probeRunId: string | null; probeTurn: number | null; probeDepth: 'transport' | 'full' | null }>>(  // S10
      `SELECT t."id" AS "turnId", t."conversationId", c."channelAccountId", c."channel", c."aiGeneration", c."isProbe",
              t."observedAt", t."pendingReason", t."probeRunId", t."probeTurn", t."probeDepth"
       FROM "turns" t JOIN "conversations" c ON c."id" = t."conversationId"
       WHERE t."tenantId" = $1 AND t."direction" = 'INBOUND' AND t."noReplyReason" IS NULL AND t."aiTriggeredAt" IS NOT NULL
         AND c."status" = 'OPEN'
         AND t."observedAt" > $2::timestamptz - interval '7 days'
         AND (c."lastAnswerTurnId" IS NULL OR c."lastAnswerTurnId" < t."id")
       ORDER BY t."observedAt", t."id"
       LIMIT $3`, tenantId, dbNow, limit);
    return rows.map((r) => ({
      turnId: r.turnId, conversationId: r.conversationId, channelAccountId: r.channelAccountId, channel: r.channel,
      aiGeneration: r.aiGeneration, observedAt: r.observedAt.toISOString(),
      replyDeadlineAt: new Date(r.observedAt.getTime() + this.delays[r.channel]).toISOString(), pendingReason: r.pendingReason,
      isProbe: r.isProbe,
      probe: r.probeRunId !== null && r.probeTurn !== null && r.probeDepth !== null ? { runId: r.probeRunId, turn: r.probeTurn, depth: r.probeDepth } : null,
    }));
  }

  async b5Stats(tenantId: string, d: Record<ChannelKind, number>): Promise<{ oldestUnansweredInboundAgeMs: number | null; inboundPendingCount: number; inboundPendingOldestAgeMs: number | null; inboundWithoutReason: number; inboundWithoutReasonOldestAgeMs: number | null }> {
    const dbNow = await dbNowOf(this.db);                                                                // S1
    const rows = await this.db.$queryRawUnsafe<Array<Record<string, unknown>>>(                          // S9
      `WITH open_inbound AS (
         SELECT t."observedAt", t."pendingReason",
                (CASE c."channel" WHEN 'EMAIL' THEN $3::bigint WHEN 'WHATSAPP' THEN $4::bigint ELSE $5::bigint END) AS "delayMs"
         FROM "turns" t JOIN "conversations" c ON c."id" = t."conversationId"
         WHERE t."tenantId" = $1 AND t."direction" = 'INBOUND' AND t."noReplyReason" IS NULL
           AND t."observedAt" > $2::timestamptz - interval '7 days'
           AND (c."lastAnswerTurnId" IS NULL OR c."lastAnswerTurnId" < t."id")
       ), flagged AS (
         SELECT *, ("observedAt" <= $2::timestamptz - interval '5 minutes'
                    AND ("pendingReason" IS NULL
                         OR "observedAt" <= $2::timestamptz - (("delayMs" + 300000) * interval '1 millisecond'))) AS "violation"
         FROM open_inbound
       )
       SELECT
         (extract(epoch FROM $2::timestamptz - min("observedAt")) * 1000)::bigint AS "oldestUnansweredInboundAgeMs",
         count(*) FILTER (WHERE "pendingReason" IS NOT NULL AND NOT "violation")::int AS "inboundPendingCount",
         (extract(epoch FROM $2::timestamptz - min("observedAt") FILTER (WHERE "pendingReason" IS NOT NULL AND NOT "violation")) * 1000)::bigint
                                                                                  AS "inboundPendingOldestAgeMs",
         count(*) FILTER (WHERE "violation")::int AS "inboundWithoutReason",
         (extract(epoch FROM $2::timestamptz - min("observedAt") FILTER (WHERE "violation")) * 1000)::bigint AS "inboundWithoutReasonOldestAgeMs"
       FROM flagged`, tenantId, dbNow, d.EMAIL, d.WHATSAPP, d.INSTAGRAM);
    const r = rows[0] ?? {};
    return {
      oldestUnansweredInboundAgeMs: num(r['oldestUnansweredInboundAgeMs']), inboundPendingCount: num(r['inboundPendingCount']) ?? 0,
      inboundPendingOldestAgeMs: num(r['inboundPendingOldestAgeMs']), inboundWithoutReason: num(r['inboundWithoutReason']) ?? 0,
      inboundWithoutReasonOldestAgeMs: num(r['inboundWithoutReasonOldestAgeMs']),
    };
  }

  async firstContactCapHits1h(tenantId: string, dbNow: Date): Promise<number> {
    const rows = await this.db.$queryRawUnsafe<Array<{ n: number }>>(                                    // S9b
      `SELECT count(*)::int AS "n" FROM "turns" WHERE "tenantId" = $1 AND "direction" = 'INBOUND'
         AND "noReplyReason" = 'AUTOMATION_SUPPRESSED' AND "noReplyCode" = 'FIRST_CONTACT_CAP'
         AND "noReplyAt" > $2::timestamptz - interval '1 hour'`, tenantId, dbNow);
    return rows[0]?.n ?? 0;
  }

  async outboundStats(tenantId: string): Promise<{ oldestPendingOutboundAgeMs: number | null; unconfirmedOutbound: number }> {
    const rows = await this.db.$queryRawUnsafe<Array<Record<string, unknown>>>(
      `SELECT (extract(epoch FROM now() - min(COALESCE("sendRequestedAt", "createdAt")) FILTER (WHERE "status" = 'PENDING' AND "retryAt" IS NULL)) * 1000)::bigint AS "oldest",
              count(*) FILTER (WHERE "status" = 'UNCONFIRMED')::int AS "unconfirmed"
       FROM "turns" WHERE "tenantId" = $1 AND "direction" = 'OUTBOUND' AND "status" IN ('PENDING', 'UNCONFIRMED')`, tenantId);
    return { oldestPendingOutboundAgeMs: num(rows[0]?.['oldest']), unconfirmedOutbound: num(rows[0]?.['unconfirmed']) ?? 0 };
  }

  async sweepMode(tx: TxHandle, tenantId: string, reason: 'AI_OFF' | 'RESTORE_HOLD', dbNow: Date): Promise<number> {
    return sqlOf(this.db, tx).$executeRawUnsafe(                                                          // S12
      `UPDATE "turns" t SET "noReplyReason" = $2, "noReplyCode" = NULL, "noReplyAt" = $3::timestamptz,
         "pendingReason" = NULL, "pendingSince" = NULL, "pendingAttemptId" = NULL
       FROM "conversations" c
       WHERE t."tenantId" = $1 AND c."status" = 'OPEN' AND t."observedAt" > $3::timestamptz - interval '7 days' AND ${UNANSWERED}`,
      tenantId, reason, dbNow);
  }

  async cancelReasonOf(tx: TxHandle, tenantId: string, id: string): Promise<CancelReason | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ cancelReason: CancelReason | null }>>(
      `SELECT "cancelReason" FROM "turns" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
    return rows[0]?.cancelReason ?? null;
  }

  async noticeFacts(tx: TxHandle, tenantId: string, conversationId: string, triggerTurnId: string | null): Promise<NoticeFacts> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<{ priorOutbound: boolean | null; priorAiReply: boolean | null; previousTurnAt: Date | null; triggerAt: Date | null }>>(
      `SELECT bool_or("direction" = 'OUTBOUND' AND "status" <> 'FAILED') AS "priorOutbound",
              bool_or("direction" = 'OUTBOUND' AND "author" = 'AI' AND "status" <> 'FAILED') AS "priorAiReply",
              max(COALESCE("observedAt", "createdAt")) FILTER (WHERE "id" < $3::text AND NOT ("direction" = 'OUTBOUND' AND "status" = 'FAILED')) AS "previousTurnAt",
              max(COALESCE("observedAt", "createdAt")) FILTER (WHERE "id" = $3::text) AS "triggerAt"
       FROM "turns" WHERE "tenantId" = $1 AND "conversationId" = $2`, tenantId, conversationId, triggerTurnId);
    const r = rows[0];
    return {
      priorOutbound: r?.priorOutbound === true, priorAiReply: r?.priorAiReply === true,
      previousTurnAtMs: r?.previousTurnAt?.getTime() ?? null, triggerAtMs: r?.triggerAt?.getTime() ?? null,
    };
  }

  /** S13, statement by statement, in the lock order conversation → account → turn (spec §7.3 "Gönderim çiti"). */
  async permitFacts(tx: TxHandle, tenantId: string, turnId: string): Promise<SendPermitInput | null> {
    const q = sqlOf(this.db, tx);
    // set_config(…, true) is SET LOCAL lock_timeout = '1000ms' (transaction-local), folded into S13's first read so that
    // every statement here names tenantId; it takes effect for the locking reads below.
    const head = (await q.$queryRawUnsafe<Array<{ conversationId: string }>>(
      `SELECT set_config('lock_timeout', '1000ms', true) AS "lockTimeout", "conversationId" FROM "turns" WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, turnId))[0];
    if (!head) return null;
    const conv = (await q.$queryRawUnsafe<Array<{ status: string; aiPaused: boolean; isProbe: boolean; lastInboundTurnId: string | null; contactId: string; channelAccountId: string }>>(
      `SELECT "status", "aiPaused", "isProbe", "lastInboundTurnId", "contactId", "channelAccountId" FROM "conversations" WHERE "tenantId" = $1 AND "id" = $2 FOR SHARE`,
      tenantId, head.conversationId))[0];
    if (!conv) return null;
    const account = (await q.$queryRawUnsafe<Array<{ aiEnabled: boolean }>>(
      `SELECT "aiEnabled" FROM "channel_accounts" WHERE "tenantId" = $1 AND "id" = $2 FOR SHARE`, tenantId, conv.channelAccountId))[0];
    const turn = (await q.$queryRawUnsafe<Array<{ direction: string; author: SendPermitInput['turn']['author']; status: SendPermitInput['turn']['status']; replyToTurnId: string | null; policyException: 'OPT_OUT_ACK' | null; retryAt: Date | null }>>(
      `SELECT "direction", "author", "status", "replyToTurnId", "policyException", "retryAt" FROM "turns" WHERE "tenantId" = $1 AND "id" = $2 FOR UPDATE`,
      tenantId, turnId))[0];
    const contact = (await q.$queryRawUnsafe<Array<{ optedOutAt: Date | null }>>(`SELECT "optedOutAt" FROM "contacts" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, conv.contactId))[0];
    const settings = (await q.$queryRawUnsafe<Array<{ aiMode: SendPermitInput['aiMode']; sendsHalted: boolean; privacyNoticeUrl: string | null; kvkkTransferConfirmedAt: Date | null }>>(
      `SELECT "aiMode", "sendsHalted", "privacyNoticeUrl", "kvkkTransferConfirmedAt" FROM "settings" WHERE "tenantId" = $1 FOR SHARE`, tenantId))[0];
    if (!turn || turn.direction !== 'OUTBOUND' || !account || !settings) return null;
    return {
      turn: { status: turn.status, author: turn.author, replyToTurnId: turn.replyToTurnId, policyException: turn.policyException, retryPending: turn.retryAt !== null },
      conversation: { open: conv.status === 'OPEN', aiPaused: conv.aiPaused, isProbe: conv.isProbe, lastInboundTurnId: conv.lastInboundTurnId },
      accountAiEnabled: account.aiEnabled, contactOptedOut: contact?.optedOutAt != null, aiMode: settings.aiMode, sendsHalted: settings.sendsHalted,
      kvkkConfirmed: kvkkGateOpen(settings),
    };
  }

  async retryOverdue(tenantId: string, before: Date, limit: number): Promise<Array<{ turnId: string; retryAt: Date }>> {
    return this.db.$queryRawUnsafe<Array<{ turnId: string; retryAt: Date }>>(`SELECT "id" AS "turnId", "retryAt" FROM "turns"
      WHERE "tenantId" = $1 AND "direction" = 'OUTBOUND' AND "status" = 'PENDING' AND "retryAt" < $2::timestamptz ORDER BY "retryAt" LIMIT $3`,
      tenantId, before, limit);
  }

  async markUnansweredInConversation(tx: TxHandle, tenantId: string, conversationId: string, r: { reason: NoReplyReason; code: string | null; at: Date }): Promise<number> {
    return sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "turns" t SET "noReplyReason" = $3, "noReplyCode" = $4::text, "noReplyAt" = $5::timestamptz,
        "pendingReason" = NULL, "pendingSince" = NULL, "pendingAttemptId" = NULL
      FROM "conversations" c WHERE t."tenantId" = $1 AND t."conversationId" = $2 AND ${UNANSWERED}`,
      tenantId, conversationId, r.reason, r.code, r.at);
  }

  async pendingOutboundOfContact(tx: TxHandle | null, tenantId: string, contactId: string): Promise<TurnView[]> {
    return this.views(sqlOf(this.db, tx), `t."direction" = 'OUTBOUND' AND t."status" = 'PENDING'
      AND c."contactId" IN (SELECT "id" FROM "contacts" WHERE "tenantId" = $1 AND ("id" = $2 OR "mergedInto" = $2)) ORDER BY t."id"`, tenantId, contactId);
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/reply-proposal.pg.ts`:

```ts
import type { PrismaLike } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ReplyProposalRecord, ReplyProposalRepository } from '../../../application/ports';
import { toProposalRecord, type ReplyProposalRow } from './rows';
import { sqlOf } from './sql';

export class PgReplyProposalRepository implements ReplyProposalRepository {
  constructor(private readonly db: PrismaLike) {}

  async lock(tx: TxHandle, tenantId: string, attemptId: string): Promise<ReplyProposalRecord | null> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<Array<ReplyProposalRow & { replyText: string | null }>>(
      `SELECT p.*, t."text" AS "replyText" FROM "reply_proposals" p LEFT JOIN "turns" t ON t."id" = p."turnId"
       WHERE p."tenantId" = $1 AND p."attemptId" = $2 FOR UPDATE OF p`, tenantId, attemptId);
    return rows[0] ? toProposalRecord(rows[0], rows[0].replyText) : null;
  }

  async insert(tx: TxHandle, tenantId: string, r: ReplyProposalRecord & { decidedAt: Date }): Promise<void> {
    const code = r.decision.kind === 'DECLINE' ? r.decision.code : r.decision.kind === 'HANDOFF' ? r.decision.reason : null;
    await sqlOf(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "reply_proposals" ("attemptId", "tenantId", "conversationId", "triggerTurnId", "aiGeneration", "epoch",
         "decisionKind", "decisionCode", "verdictKind", "verdictCode", "turnId", "decidedAt", "updatedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::timestamptz, now())`,
      r.attemptId, tenantId, r.conversationId, r.triggerTurnId, r.aiGeneration, r.epoch, r.decision.kind, code, r.verdict.verdict,
      r.verdict.verdict === 'REJECTED' ? r.verdict.code : null, r.verdict.verdict === 'ACCEPTED' ? r.verdict.turnId : null, r.decidedAt);
  }

  async raiseEpoch(tx: TxHandle, tenantId: string, attemptId: string, epoch: number): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "reply_proposals" SET "epoch" = $3, "updatedAt" = now()
      WHERE "tenantId" = $1 AND "attemptId" = $2 AND "epoch" < $3`, tenantId, attemptId, epoch);
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/settings.pg.ts`:

```ts
import type { Actor, AiMode } from '@jeeta/contracts';
import type { PrismaLike } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { SettingsRecord, SettingsRepository } from '../../../application/ports';
import { toSettingsRecord, type SettingsRow } from './rows';
import { json, sqlOf } from './sql';

const LOCKS = { share: ' FOR SHARE', update: ' FOR UPDATE', none: '' } as const;

/** One row per tenant, seeded by 20261002000100_seed_settings; v2-control mirrors it. */
export class PgSettingsRepository implements SettingsRepository {
  constructor(private readonly db: PrismaLike) {}

  async read(tx: TxHandle | null, tenantId: string, lock: 'share' | 'update' | 'none'): Promise<SettingsRecord> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<SettingsRow[]>(`SELECT * FROM "settings" WHERE "tenantId" = $1${LOCKS[lock]}`, tenantId);
    if (!rows[0]) throw new Error('settings row missing: run the conversation migrations (seed_settings)');
    return toSettingsRecord(rows[0]);
  }

  async setAiMode(tx: TxHandle, tenantId: string, mode: AiMode, by: Actor, at: Date, reason: string | null): Promise<AiMode> {
    const q = sqlOf(this.db, tx);
    const prev = await q.$queryRawUnsafe<Array<{ aiMode: AiMode }>>(`SELECT "aiMode" FROM "settings" WHERE "tenantId" = $1 FOR UPDATE`, tenantId);
    await q.$executeRawUnsafe(`UPDATE "settings" SET "aiMode" = $2, "aiModeChangedAt" = $3::timestamptz, "aiModeChangedBy" = $4::jsonb,
      "aiModeReason" = $5, "updatedAt" = now() WHERE "tenantId" = $1`, tenantId, mode, at, json(by), reason);
    return prev[0]?.aiMode ?? mode;
  }

  async setHalted(tx: TxHandle, tenantId: string, halted: boolean, by: Actor, at: Date, reason: string | null): Promise<boolean> {
    return (await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "settings" SET "sendsHalted" = $2, "sendsHaltedAt" = $3::timestamptz,
      "sendsHaltedBy" = $4::jsonb, "haltReason" = $5, "updatedAt" = now() WHERE "tenantId" = $1 AND "sendsHalted" <> $2`,
      tenantId, halted, at, json(by), reason)) === 1;
  }

  async setNotice(tx: TxHandle, tenantId: string, aiNoticeText: string, privacyNoticeUrl: string | null): Promise<SettingsRecord> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<SettingsRow[]>(`UPDATE "settings" SET "aiNoticeText" = $2, "privacyNoticeUrl" = $3,
      "updatedAt" = now() WHERE "tenantId" = $1 RETURNING *`, tenantId, aiNoticeText, privacyNoticeUrl);
    if (!rows[0]) throw new Error('settings row missing');
    return toSettingsRecord(rows[0]);
  }

  async setKvkkTransferConfirmed(tx: TxHandle, tenantId: string, confirmed: { at: Date; by: Actor } | null): Promise<SettingsRecord> {
    const rows = await sqlOf(this.db, tx).$queryRawUnsafe<SettingsRow[]>(`UPDATE "settings" SET "kvkkTransferConfirmedAt" = $2::timestamptz,
      "kvkkTransferConfirmedBy" = $3::jsonb, "updatedAt" = now() WHERE "tenantId" = $1 RETURNING *`,
      tenantId, confirmed?.at ?? null, confirmed ? json(confirmed.by) : null);
    if (!rows[0]) throw new Error('settings row missing');
    return toSettingsRecord(rows[0]);
  }
}
```


`v2/services/conversation/src/adapters/outbound/persistence/erasure-log.pg.ts`:

```ts
import type { Actor, ErasureFileRecord } from '@jeeta/contracts';
import type { PrismaLike } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ErasureLogRepository } from '../../../application/ports';
import type { ErasureRow } from './rows';
import { num, sqlOf } from './sql';

const CONFIRM_COLUMN = { mail: '"mailConfirmedAt"', phone: '"phoneConfirmedAt"', agent: '"agentConfirmedAt"' } as const;
const toRecord = (r: ErasureRow): ErasureFileRecord => ({
  v: 1, erasureId: r.id, tenantId: r.tenantId, channelAccountId: r.channelAccountId, contactId: r.contactId,
  mergedContactIds: r.mergedContactIds, conversationIds: r.conversationIds, channel: r.channel as ErasureFileRecord['channel'],
  addressKind: r.addressKind as ErasureFileRecord['addressKind'], addressHmac: r.addressHmac, requestedAt: r.requestedAt.toISOString(),
});

/** erasure_log is never deleted (trigger erasure_log_no_delete, spec §10.4 "süresiz"). */
export class PgErasureLogRepository implements ErasureLogRepository {
  constructor(private readonly db: PrismaLike) {}

  async insert(tx: TxHandle, r: ErasureFileRecord & { requestedBy: Actor; conversationsDeleted: number; turnsDeleted: number; reapplied: boolean }): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "erasure_log" ("id", "tenantId", "channelAccountId", "contactId", "mergedContactIds", "conversationIds", "channel",
         "addressKind", "addressHmac", "requestedAt", "requestedByKind", "requestedById", "conversationsDeleted", "turnsDeleted", "reapplied")
       VALUES ($1, $2, $3, $4, $5::text[], $6::text[], $7, $8, $9, $10::timestamptz, $11, $12, $13, $14, $15) ON CONFLICT ("id") DO NOTHING`,
      r.erasureId, r.tenantId, r.channelAccountId, r.contactId, r.mergedContactIds, r.conversationIds, r.channel, r.addressKind,
      r.addressHmac, new Date(r.requestedAt), r.requestedBy.kind, r.requestedBy.id, r.conversationsDeleted, r.turnsDeleted, r.reapplied);
  }

  async has(tenantId: string, erasureId: string): Promise<boolean> {
    return (await this.db.$queryRawUnsafe<unknown[]>(`SELECT 1 FROM "erasure_log" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, erasureId)).length > 0;
  }

  async markFileWritten(tenantId: string, erasureId: string, at: Date): Promise<void> {
    await this.db.$executeRawUnsafe(`UPDATE "erasure_log" SET "fileWrittenAt" = COALESCE("fileWrittenAt", $3::timestamptz)
      WHERE "tenantId" = $1 AND "id" = $2`, tenantId, erasureId, at);
  }

  async markConfirmed(tx: TxHandle, tenantId: string, erasureId: string, service: 'mail' | 'phone' | 'agent', at: Date): Promise<boolean> {
    const col = CONFIRM_COLUMN[service];
    return (await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "erasure_log" SET ${col} = COALESCE(${col}, $3::timestamptz)
      WHERE "tenantId" = $1 AND "id" = $2`, tenantId, erasureId, at)) === 1;
  }

  async markAllConfirmed(tx: TxHandle, tenantId: string, erasureId: string, at: Date): Promise<void> {
    await sqlOf(this.db, tx).$executeRawUnsafe(`UPDATE "erasure_log" SET "mailConfirmedAt" = COALESCE("mailConfirmedAt", $3::timestamptz),
      "phoneConfirmedAt" = COALESCE("phoneConfirmedAt", $3::timestamptz), "agentConfirmedAt" = COALESCE("agentConfirmedAt", $3::timestamptz)
      WHERE "tenantId" = $1 AND "id" = $2`, tenantId, erasureId, at);
  }

  async unwritten(tenantId: string, limit: number): Promise<ErasureFileRecord[]> {
    const rows = await this.db.$queryRawUnsafe<ErasureRow[]>(`SELECT * FROM "erasure_log" WHERE "tenantId" = $1 AND "fileWrittenAt" IS NULL
      ORDER BY "requestedAt" LIMIT $2`, tenantId, limit);
    return rows.map(toRecord);
  }

  async unconfirmedStats(tenantId: string): Promise<{ count: number; oldestAgeMs: number | null }> {
    const rows = await this.db.$queryRawUnsafe<Array<Record<string, unknown>>>(`SELECT count(*)::int AS "n",
        (extract(epoch FROM now() - min("requestedAt")) * 1000)::bigint AS "oldest"
      FROM "erasure_log" WHERE "tenantId" = $1 AND ("mailConfirmedAt" IS NULL OR "phoneConfirmedAt" IS NULL OR "agentConfirmedAt" IS NULL)`, tenantId);
    return { count: num(rows[0]?.['n']) ?? 0, oldestAgeMs: num(rows[0]?.['oldest']) };
  }
}
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.contract.config.cjs test/contracts/repositories.pg.contract.spec.ts`
Expected: PASS, 26 tests: the 13 cases once on the in-memory kit and once on Postgres.

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs test/contracts`
Expected: PASS, 13 tests (the unit lane still needs no database).

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/adapters/outbound/persistence v2/services/conversation/test/contracts/repositories.pg.contract.spec.ts
git commit -m "feat(v2-conversation): Postgres repositories for S1-S13, contract suite on Postgres"
```

### Task 7: Application core, IngestInboundTurn, the account projection and the samplers

**Files:**
- Create: `v2/services/conversation/src/application/{use-case-context,app-error,deps,uow,emit,conversation-ops}.ts`
- Create: `v2/services/conversation/src/application/use-cases/{write-outbound-turn,project-channel-account,ingest-inbound-turn,collect-stats}.use-case.ts`, `v2/services/conversation/src/application/use-cases/index.ts`
- Create: `v2/services/conversation/test/fakes/world.fake.ts`, `v2/services/conversation/test/support/memory-world.ts`
- Test: `v2/services/conversation/src/application/use-cases/ingest-inbound-turn.use-case.spec.ts`, `v2/services/conversation/src/application/use-cases/collect-stats.use-case.spec.ts`

**Interfaces:**
- Consumes:
  - plan 01a, `@jeeta/kernel` (§3.1): `Result`, `ok`, `err`, `Clock`, `IdGenerator`, `FakeClock`, `SequenceIdGenerator(clock, n)`.
  - plan 01a, `@jeeta/contracts` (§2, §6.3(c)): `makeEvent`, `EventType`, `EventData`, `EventEnvelope`, `AppError`, `ErrorCode`, `isRetriableCode`, `ChannelInboundEnvelope`, `ChannelAccountRegistered`, `ChannelAccountRef`, `AutomationMode`, `TurnView`, `LOOP_GUARD`, `evaluateLoopGuard`, `evaluateReplyPolicy`, `decideNotice`, `noticeAppendix`, `normalizeOutboundText`, `textLength`, `OPT_OUT_ACK_TEXT`, `HopName`, `HopMark`, `CHANNEL_IMPLEMENTATIONS`, `channelImplementation`, `DEFAULT_TENANT_ID`, `ReplyPolicyCode`, `ReplyPolicyResult`.
  - plan 01b, `@jeeta/persistence` (§3.4): `UnitOfWork.run(fn, { dedupe?, command? })` returning `UowOutcome` (`ran | duplicate-event | replayed-command | idempotency-mismatch | aborted`), `AbortUnitOfWork`, `DedupeKey`, `CommandKey` (`CommandCall & { tenantId }`, the `UseCaseContext.command` type of D292).
  - plan 01b, `@jeeta/bus` (§3.3): `MessageBus['publishHop']`.
  - Tasks 3–5: `detectOptOut`, `decideAutomation`, the ports, the in-memory store and repositories.
- Produces:
  - `interface UseCaseContext` (C07-3);
  - `appError(code, message, details?)`;
  - `interface ConversationRules { tenantId; maxReplyDelayMs: Record<ChannelKind, number>; firstContactCapPerHour }` and `interface ConversationDeps` (every port; a use case declares its subset as `<Name>Deps`);
  - `runCommand(uow, ctx, fn): Promise<Result<T, AppError>>`, `runEvent(uow, ctx, fn): Promise<Result<T | 'duplicate', AppError>>`;
  - `emit(deps, tx, ctx, type, data)`, `audit(deps, tx, ctx, at, action, target, detail)`;
  - `JOB` (the five job kind names of contracts §6.3(c)), `type CancelScope`, `raiseAttention`, `clearAttention`, `pauseConversation`, `enqueueCancel`, `enqueueRetrigger`, `enqueueDispatch`, `hop`;
  - `class WriteOutboundTurn { policy(tx, ctx, c: PolicyCall); write(tx, ctx, f: LockedFacts, n: NewOutbound): Promise<WriteResult>; applyAiRefusal(...); aiRefusalSideEffects(...) }`, `refusalNoReply(code: ReplyPolicyCode, detail: string | null): { reason: NoReplyReason; code: string | null }` (the S7 write of an AI refusal; `KVKK_NOT_CONFIRMED` → `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}`, C07-10);
  - `ProjectChannelAccountUseCase { register(a, observedAt, ctx); remove(ref, observedAt, ctx); applyMode(accountId, mode, observedAt, ctx); refreshFromChannels(ctx) }`, `type ProjectionOutcome`;
  - `IngestInboundTurnUseCase { execute(envelope: ChannelInboundEnvelope, ctx): Promise<Result<IngestResult, AppError>> }` with `IngestResult { turnId; duplicate; triggered }`;
  - `CollectStatsUseCase { control(t); outbound(t); inbound(t); consumerLag(); erasure(t) }`;
  - `buildUseCases(deps, lag)` and `type ConversationUseCases`; this task's version returns `{ project, ingest, stats }`, and Tasks 8–11 extend it;
  - test support: `FakeChannelGateway`, `FakeGatewayRegistry`, `FakeControlKv`, `FakeAccountReader`, `FakeAddressHasher`, `MemoryErasureFile`, `FakeConsumerLag`, `HopRecorder`, `memoryWorld(opts?: { kvkk?: boolean })` (default: the KVKK declaration and `PRIVACY_URL` recorded, so the AI answers customers; `{ kvkk: false }` = the seeded row as the migration leaves it), `type MemoryWorld`, `T`, `RULES`, `EMAIL_ACCOUNT`, `WA_ACCOUNT`, `PROBE_ADDRESS`, `PRIVACY_URL`, `OPERATOR_ACTOR`, `triggered`, `proposal`, `agentCtx`, `runJobs`.

*IngestInboundTurn* (contracts §6.3(c), spec §7.3 "Giriş") in order:
1. **Fast-path dedupe.** Look the turn up by `(account, externalMessageId)`. A duplicate is answered with `turn-ingested{duplicate:true}`.
2. **One transaction** with `UnitOfWork.run({ dedupe })`:
   - find or create the contact; open or lock the OPEN conversation (S3, then S2);
   - insert the turn with `ON CONFLICT DO NOTHING`, so the race partner gets a duplicate;
   - run the opt-out check. The first opt-out sends one SYSTEM acknowledgement `OPT_OUT_ACK`, only when the channel allowed automation and the contact is not a probe;
   - run `LoopGuard` (skipped for probe conversations; an `ECHO` pauses with `EXTERNAL_REPLY` and cancels pending AI sends);
   - make the automation decision (Task 4) with the S5 first-contact count and the KVKK gate of the settings row read under the S2 locks (C07-10: a non-probe customer turn is held for a human as `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` while the gate is closed);
   - append `turn-received` (only when triggered) and `turn-ingested` to the outbox.
3. **Redelivery.** A second delivery of the same event id is `duplicate-event`. A second short transaction then re-appends `turn-ingested{duplicate:true}`, because the channel's source-ledger republish needs its acknowledgement.
4. **Unknown account.** One `refreshFromChannels`, then a permanent `CONV_ACCOUNT_NOT_FOUND`, which becomes a dead letter in Task 13.

The projection uses `sourceObservedAt`, so data older than the stored row is ignored. A PROBE account is projected but never opens conversations.

- [ ] **Step 1: Write the failing tests**

`v2/services/conversation/src/application/use-cases/ingest-inbound-turn.use-case.spec.ts`:

```ts
import { OPT_OUT_ACK_TEXT } from '@jeeta/contracts';
import { EMAIL_ACCOUNT, PRIVACY_URL, PROBE_ADDRESS, T, WA_ACCOUNT, memoryWorld, type MemoryWorld } from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' }, PROBE_ADDRESS);
  await w.account(WA_ACCOUNT, 'WHATSAPP', 'phone', { kind: 'PHONE_E164', value: '+447700900999' });
});
const turns = () => [...w.db.s.turns.values()];
const inbound = () => turns().filter((t) => t.direction === 'INBOUND');

describe('IngestInboundTurn (spec §7.3 "Giriş")', () => {
  it('stores contact, conversation and turn, triggers the AI and acknowledges the channel in one transaction', async () => {
    const e = w.emailIn('Merhaba, fiyat alabilir miyim?');
    const r = await w.uc.ingest.execute(e, w.eventCtx());
    expect(r).toMatchObject({ ok: true, value: { duplicate: false, triggered: true } });
    expect(w.db.s.contacts.size).toBe(1);
    expect(w.db.ofType('conversation.conversation-opened')).toHaveLength(1);
    const received = w.db.ofType('conversation.turn-received');
    expect(received).toHaveLength(1);
    expect(received[0]?.data).toMatchObject({ channel: 'EMAIL', aiGeneration: 0, isProbe: false, retrigger: null });
    expect(Date.parse(received[0]!.data.replyDeadlineAt) - Date.parse(e.observedAt)).toBe(14_400_000);
    expect(w.db.ofType('conversation.turn-ingested')[0]?.data).toMatchObject({ ledgerRef: e.ledgerRef, duplicate: false });
    expect(w.hops.marks.map((m) => m.hop)).toEqual(['conversation.turn-ingested']);
  });

  it('answers a duplicate externalMessageId with turn-ingested{duplicate:true} and stores nothing new', async () => {
    const e = w.emailIn('Merhaba');
    await w.uc.ingest.execute(e, w.eventCtx());
    const again = await w.uc.ingest.execute({ ...e, ledgerRef: { kind: 'inbound_item', id: w.ids.next() } }, w.eventCtx());
    expect(again).toMatchObject({ ok: true, value: { duplicate: true, triggered: false } });
    expect(inbound()).toHaveLength(1);
    expect(w.db.ofType('conversation.turn-ingested').map((x) => x.data.duplicate)).toEqual([false, true]);
  });

  it('re-acknowledges a redelivered envelope (same event id: the source-ledger republish) without a second turn', async () => {
    const e = w.emailIn('Merhaba');
    const ctx = w.eventCtx();                                 // one event id for all three deliveries
    await w.uc.ingest.execute(e, ctx);
    expect(await w.uc.ingest.execute(e, ctx)).toMatchObject({ ok: true, value: { duplicate: true, triggered: false } });   // fast path
    // A concurrent delivery that missed the fast path: the consumed_events claim decides, and the ack is still sent.
    jest.spyOn(w.deps.turns, 'findByExternalMessageId').mockResolvedValueOnce(null);
    expect(await w.uc.ingest.execute(e, ctx)).toMatchObject({ ok: true, value: { duplicate: true, triggered: false } });
    expect(inbound()).toHaveLength(1);
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);
    expect(w.db.ofType('conversation.turn-ingested').map((x) => x.data.duplicate)).toEqual([false, true, true]);
  });

  it('opts out on the whole-message "DUR", sends one fixed acknowledgement and never a second one', async () => {
    await w.uc.ingest.execute(w.emailIn('DUR'), w.eventCtx());
    const contact = [...w.db.s.contacts.values()][0]!;
    expect(contact.optedOutAt).not.toBeNull();
    const ack = turns().filter((t) => t.author === 'SYSTEM');
    expect(ack).toHaveLength(1);
    expect(ack[0]).toMatchObject({ status: 'PENDING', policyException: 'OPT_OUT_ACK' });
    expect(ack[0]!.text.startsWith(OPT_OUT_ACK_TEXT)).toBe(true);
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(0);
    expect(w.db.pendingJobs('conversation.cancel-pending-ai')).toHaveLength(1);
    await w.uc.ingest.execute(w.emailIn('DUR'), w.eventCtx());
    expect(turns().filter((t) => t.author === 'SYSTEM')).toHaveLength(1);
    expect(inbound()[1]).toMatchObject({ noReplyReason: 'OPTED_OUT' });
  });

  it('never acknowledges an opt-out from an unauthenticated sender (D168) but still records it', async () => {
    await w.uc.ingest.execute(w.emailIn('unsubscribe', 'customer@example.com', { automation: { state: 'suppressed', code: 'UNAUTHENTICATED_SENDER' } }), w.eventCtx());
    expect(turns().filter((t) => t.author === 'SYSTEM')).toHaveLength(0);
    expect(inbound()[0]).toMatchObject({ noReplyReason: 'OPTED_OUT' });
  });

  it('stores a channel-suppressed turn with its code and puts it in front of the operator', async () => {
    await w.uc.ingest.execute(w.emailIn('Merhaba', 'customer@example.com', { automation: { state: 'suppressed', code: 'REPLY_TO_UNVERIFIED' } }), w.eventCtx());
    expect(inbound()[0]).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'REPLY_TO_UNVERIFIED' });
    expect(w.db.ofType('conversation.attention-requested')[0]?.data).toMatchObject({ kind: 'SUPPRESSED_INBOUND', code: 'REPLY_TO_UNVERIFIED' });
  });

  it('caps first contacts at CONV_FIRST_CONTACT_CAP_PER_HOUR per account and hour', async () => {
    for (let i = 0; i < 10; i++) await w.uc.ingest.execute(w.emailIn('Merhaba', `c${i}@example.com`), w.eventCtx());
    await w.uc.ingest.execute(w.emailIn('Merhaba', 'c10@example.com'), w.eventCtx());
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(10);
    expect(inbound()[10]).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'FIRST_CONTACT_CAP' });
    await w.clock.advance(3_600_001);
    await w.uc.ingest.execute(w.emailIn('Merhaba', 'c11@example.com'), w.eventCtx());
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(11);
  });

  it('never caps the probe counterparty and marks its turns as probe turns', async () => {
    const probe = { runId: w.ids.next(), turn: 1, depth: 'transport' as const };
    for (let i = 0; i < 10; i++) await w.uc.ingest.execute(w.emailIn('Merhaba', `c${i}@example.com`), w.eventCtx());
    await w.uc.ingest.execute(w.emailIn('PROBE', PROBE_ADDRESS.value, { probe }), w.eventCtx());
    const last = w.db.ofType('conversation.turn-received').at(-1)!;
    expect(last.data).toMatchObject({ isProbe: true, probe });
  });

  it('pauses on three identical inbound texts (LoopGuard rule a, every channel)', async () => {
    for (let i = 0; i < 3; i++) { await w.uc.ingest.execute(w.waIn('Otomatik: mesajınız alındı'), w.eventCtx('conversation--phone')); await w.clock.advance(60_000); }
    const conv = [...w.db.s.conversations.values()][0]!;
    expect(conv).toMatchObject({ aiPaused: true, pauseReason: 'LOOP_SUSPECTED', attentionKind: 'LOOP_SUSPECTED', attentionCode: 'IDENTICAL_INBOUND' });
    expect(inbound()[2]).toMatchObject({ noReplyReason: 'LOOP_SUSPECTED', noReplyCode: 'IDENTICAL_INBOUND' });
  });

  it('pauses with EXTERNAL_REPLY when the owner wrote from the phone (ECHO) and cancels pending AI sends', async () => {
    await w.uc.ingest.execute(w.waIn('Merhaba'), w.eventCtx('conversation--phone'));
    await w.uc.ingest.execute(w.waIn('Sahibi yazdı', '+447700900001', { direction: 'ECHO' }), w.eventCtx('conversation--phone'));
    const conv = [...w.db.s.conversations.values()][0]!;
    expect(conv).toMatchObject({ aiPaused: true, pauseReason: 'EXTERNAL_REPLY', attentionKind: 'EXTERNAL_REPLY' });
    expect(turns().find((t) => t.direction === 'ECHO')).toMatchObject({ author: 'EXTERNAL', status: 'SENT' });
    expect(w.db.pendingJobs('conversation.cancel-pending-ai')[0]?.payload).toEqual({ scope: 'conversation', id: conv.id, cause: 'PAUSED' });
  });

  it('records PAUSED and raises PAUSED_INBOUND for a message into a taken-over conversation', async () => {
    await w.uc.ingest.execute(w.emailIn('Merhaba'), w.eventCtx());
    const conv = [...w.db.s.conversations.values()][0]!;
    conv.aiPaused = true;
    await w.uc.ingest.execute(w.emailIn('Orada mısınız?'), w.eventCtx());
    expect(inbound()[1]).toMatchObject({ noReplyReason: 'PAUSED' });
    expect(w.db.ofType('conversation.attention-requested').at(-1)?.data.kind).toBe('PAUSED_INBOUND');
  });

  it('KVKK gate (spec §7.3 "KVKK kapısı", C07-10): without the declaration a customer turn is held for a human, AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}', async () => {
    w = memoryWorld({ kvkk: false });
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' }, PROBE_ADDRESS);
    expect(await w.uc.ingest.execute(w.emailIn('Merhaba, fiyat alabilir miyim?'), w.eventCtx())).toMatchObject({ ok: true, value: { triggered: false } });
    expect(inbound()[0]).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'KVKK_NOT_CONFIRMED', aiTriggeredAt: null });
    expect(w.db.ofType('conversation.attention-requested')[0]?.data).toMatchObject({ kind: 'SUPPRESSED_INBOUND', code: 'KVKK_NOT_CONFIRMED' });
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(0);
    expect([...w.db.s.contacts.values()][0]!.firstContactAiAt).toBeNull();          // a held turn never uses the first-contact cap
    Object.assign(w.db.s.settings.get(T)!, { privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmedAt: w.clock.wallNow() });
    await w.uc.ingest.execute(w.emailIn('Orada mısınız?'), w.eventCtx());            // the next message, after the declaration
    expect(w.db.ofType('conversation.turn-received')).toHaveLength(1);
  });

  it('KVKK gate: a probe conversation is exempt (synthetic traffic only) and is answered before the declaration', async () => {
    w = memoryWorld({ kvkk: false });
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' }, PROBE_ADDRESS);
    const probe = { runId: w.ids.next(), turn: 1, depth: 'full' as const };
    expect(await w.uc.ingest.execute(w.emailIn('PROBE', PROBE_ADDRESS.value, { probe }), w.eventCtx())).toMatchObject({ ok: true, value: { triggered: true } });
    expect(w.db.ofType('conversation.turn-received')[0]?.data).toMatchObject({ isProbe: true, probe });
  });

  it('refreshes the projection once for an unknown account, then refuses (permanent → DLQ, P1)', async () => {
    const r = await w.uc.ingest.execute(w.emailIn('x', 'a@example.com', { account: { id: w.ids.next(), kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' } }), w.eventCtx());
    expect(r).toMatchObject({ ok: false, error: { code: 'CONV_ACCOUNT_NOT_FOUND' } });
  });

  it('keeps every new inbound turn of the tenant explainable: a reason, a trigger or an answer', async () => {
    await w.uc.ingest.execute(w.emailIn('Merhaba'), w.eventCtx());
    await w.uc.ingest.execute(w.emailIn('', 'b@example.com'), w.eventCtx());
    for (const t of inbound()) expect(t.aiTriggeredAt !== null || t.noReplyReason !== null).toBe(true);
    expect(inbound().every((t) => t.tenantId === T)).toBe(true);
  });
});
```


`v2/services/conversation/src/application/use-cases/collect-stats.use-case.spec.ts`:

```ts
import { EMAIL_ACCOUNT, memoryWorld, triggered, type MemoryWorld } from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
});

describe('CollectStats (the samplers of contracts §6.3(f))', () => {
  it('conversation.control reports the settings row', async () => {
    expect(await w.uc.stats.control(w.deps.rules.tenantId)).toEqual({ aiMode: 'ON', sendsHalted: false });
  });
  it('conversation.inbound: an AI-triggered turn is not a B5 violation for 5 minutes, then it is', async () => {
    await triggered(w);
    expect(await w.uc.stats.inbound(w.deps.rules.tenantId)).toMatchObject({ inboundWithoutReason: 0, pausedConversations: 0, attentionOpen: 0, firstContactCapHits1h: 0 });
    await w.clock.advance(300_001);
    expect(await w.uc.stats.inbound(w.deps.rules.tenantId)).toMatchObject({ inboundWithoutReason: 1 });
  });
  it('conversation.consumers passes the consumer lag through, null while it is unknown', async () => {
    w.lag.value = 7;
    expect(await w.uc.stats.consumerLag()).toBe(7);
    w.lag.value = null;
    expect(await w.uc.stats.consumerLag()).toBeNull();
  });
  it('conversation.outbound and conversation.erasure start at zero', async () => {
    expect(await w.uc.stats.outbound(w.deps.rules.tenantId)).toEqual({ oldestPendingOutboundAgeMs: null, unconfirmedOutbound: 0 });
    expect(await w.uc.stats.erasure(w.deps.rules.tenantId)).toEqual({ count: 0, oldestAgeMs: null });
  });
});
```


- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application`
Expected: FAIL with `Cannot find module '../../../test/support/memory-world'` (both suites).

- [ ] **Step 3: Implement the application core**

`v2/services/conversation/src/application/use-case-context.ts`:

```ts
import type { Actor } from '@jeeta/contracts';
import type { CommandKey, DedupeKey } from '@jeeta/persistence';

/** contracts §9.3 (D292), with `command` and `stepUpAt` (C07-3): a cmd handler passes RpcCall.command + tenantId through. */
export interface UseCaseContext {
  tenantId: string;
  actor: Actor;
  correlationId: string;
  causationId: string | null;
  dedupe?: DedupeKey;
  /** processed_commands key of the request (RpcCall.command + tenantId); absent for queries, events, jobs and tickers. */
  command?: CommandKey;
  /** The checked step-up time (RpcCall.stepUpAt) of a step-up command, written into its audit row (spec §7.1). */
  stepUpAt?: number | null;
}
```


`v2/services/conversation/src/application/app-error.ts`:

```ts
import type { AppError, ErrorCode } from '@jeeta/contracts';
import { isRetriableCode } from '@jeeta/contracts';

/** A DomainError with a code of the fixed list (contracts §1.7); never message text or addresses in details. */
export function appError(code: ErrorCode, message: string, details?: Record<string, unknown>): AppError {
  return { code, message, retriable: isRetriableCode(code), ...(details ? { details } : {}) };
}
```


`v2/services/conversation/src/application/deps.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import type { AuditLog, EventSink, JobQueue, UnitOfWork } from '@jeeta/persistence';
import type { ChannelKind } from '@jeeta/contracts';
import type {
  AddressHasher, ChannelAccountRepository, ChannelGatewayRegistry, ContactRepository, ControlKv, ConversationRepository,
  ErasureFile, ErasureLogRepository, GatewayAccountReader, ReplyProposalRepository, SettingsRepository, TurnRepository,
} from './ports';

/** The env-tunable numbers of spec §7.3 ("ayarlanabilir"); every fixed number is a constant of conversation/rules.ts. */
export interface ConversationRules {
  tenantId: string;
  maxReplyDelayMs: Readonly<Record<ChannelKind, number>>;
  firstContactCapPerHour: number;
}

/** Every port a use case may need; each use case declares the subset it uses as `<Name>Deps`. */
export interface ConversationDeps {
  clock: Clock;
  ids: IdGenerator;
  uow: UnitOfWork;
  events: EventSink;
  jobs: JobQueue;
  audit: AuditLog;
  accounts: ChannelAccountRepository;
  contacts: ContactRepository;
  conversations: ConversationRepository;
  turns: TurnRepository;
  proposals: ReplyProposalRepository;
  settings: SettingsRepository;
  erasures: ErasureLogRepository;
  erasureFile: ErasureFile;
  hasher: AddressHasher;
  control: ControlKv;
  gateways: ChannelGatewayRegistry;
  accountReader: GatewayAccountReader;
  hops: Pick<MessageBus, 'publishHop'>;
  rules: ConversationRules;
}
```


`v2/services/conversation/src/application/uow.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { TxHandle, UnitOfWork } from '@jeeta/persistence';
import { appError } from './app-error';
import type { UseCaseContext } from './use-case-context';

/** A command's effect and its processed_commands record in ONE transaction (spec §6.3 "Komutlar", contracts §3.4).
 *  Every conversation command replays 'stored' (contracts §5.8), so a repeat returns the stored reply. */
export async function runCommand<T>(uow: UnitOfWork, ctx: UseCaseContext, fn: (tx: TxHandle) => Promise<T>): Promise<Result<T, AppError>> {
  const out = await uow.run(fn, ctx.command ? { command: { ...ctx.command, responseOf: (v: T) => v } } : {});
  switch (out.kind) {
    case 'ran': return ok(out.value);
    case 'replayed-command': return ok(out.response as T);
    case 'idempotency-mismatch': return err(appError('COMMON_IDEMPOTENCY_MISMATCH', 'same idempotency key, different request'));
    case 'aborted': return err(out.error as AppError);
    case 'duplicate-event': return err(appError('COMMON_INTERNAL', 'unexpected duplicate-event outcome for a command'));
  }
}

/** An event consumer's work with its consumed_events claim in ONE transaction; 'duplicate' = already applied. */
export async function runEvent<T>(uow: UnitOfWork, ctx: UseCaseContext, fn: (tx: TxHandle) => Promise<T>): Promise<Result<T | 'duplicate', AppError>> {
  const out = await uow.run(fn, ctx.dedupe ? { dedupe: ctx.dedupe } : {});
  switch (out.kind) {
    case 'ran': return ok(out.value);
    case 'duplicate-event': return ok('duplicate');
    case 'aborted': return err(out.error as AppError);
    case 'replayed-command':
    case 'idempotency-mismatch': return err(appError('COMMON_INTERNAL', 'unexpected command outcome for an event'));
  }
}
```


`v2/services/conversation/src/application/emit.ts`:

```ts
import { makeEvent, type EventData, type EventType } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import type { ConversationDeps } from './deps';
import type { UseCaseContext } from './use-case-context';

/** Appends one conversation event to the outbox inside the caller's transaction (spec §6.3 "Outbox"). */
export async function emit<T extends EventType>(deps: Pick<ConversationDeps, 'events' | 'ids' | 'clock'>, tx: TxHandle,
  ctx: UseCaseContext, type: T, data: EventData<T>): Promise<void> {
  const event = makeEvent(type, data, {
    id: deps.ids.next(), occurredAt: deps.clock.wallNowIso(), tenantId: ctx.tenantId,
    correlationId: ctx.correlationId, causationId: ctx.causationId, actor: ctx.actor,
  });
  await deps.events.emit(tx, [event]);
}

/** Audit row (spec §10.1): ids and codes only. */
export async function audit(deps: Pick<ConversationDeps, 'audit' | 'ids'>, tx: TxHandle, ctx: UseCaseContext, at: Date,
  action: string, target: { kind: string; id: string | null },
  detail: Readonly<Record<string, string | number | boolean | null>> | null = null): Promise<void> {
  await deps.audit.append(tx, {
    id: deps.ids.next(), tenantId: ctx.tenantId, at, actor: ctx.actor, action, targetKind: target.kind,
    targetId: target.id, correlationId: ctx.correlationId, detail,
  });
}
```


`v2/services/conversation/src/application/conversation-ops.ts`:

```ts
import type { AttentionKind, CancelReason, HopName, PauseReason, RetriggerCause, TurnView } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import type { ConversationDeps } from './deps';
import { audit, emit } from './emit';
import type { ConversationRecord } from './ports';
import type { UseCaseContext } from './use-case-context';

export type CancelScope =
  | { scope: 'conversation'; id: string } | { scope: 'contact'; id: string } | { scope: 'account'; id: string }
  | { scope: 'all'; id: null };

export const JOB = {
  dispatch: 'conversation.dispatch-send',
  retry: 'conversation.retry-send',
  cancel: 'conversation.cancel-pending-ai',
  retrigger: 'conversation.retrigger',
  modeSweep: 'conversation.mode-sweep',
} as const;

type OpsDeps = Pick<ConversationDeps, 'conversations' | 'events' | 'ids' | 'clock' | 'audit' | 'jobs'>;

/** One attention slot per conversation (D169): overwrite kind/code, keep `since`, announce it (ids and code only). */
export async function raiseAttention(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord,
  kind: AttentionKind, code: string | null, at: Date): Promise<void> {
  await deps.conversations.setAttention(tx, ctx.tenantId, conv.id, { kind, code, at });
  const since = conv.attention?.since ?? at;
  conv.attention = { kind, code, since };
  await emit(deps, tx, ctx, 'conversation.attention-requested', {
    conversationId: conv.id, channelAccountId: conv.channelAccountId, channel: conv.channel, kind, code,
    since: since.toISOString(), isProbe: conv.isProbe,
  });
}

export async function clearAttention(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord): Promise<void> {
  if (conv.attention === null) return;
  await deps.conversations.setAttention(tx, ctx.tenantId, conv.id, null);
  conv.attention = null;
}

/** Pause unless paused (spec §7.3 "Devralma"): who, when, why; audit and ai-paused. Returns true when it paused now. */
export async function pauseConversation(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord,
  reason: PauseReason, at: Date): Promise<boolean> {
  if (conv.aiPaused) return false;
  await deps.conversations.setPause(tx, ctx.tenantId, conv.id, { paused: true, by: ctx.actor, at, reason });
  Object.assign(conv, { aiPaused: true, pausedBy: ctx.actor, pausedAt: at, pauseReason: reason });
  await audit(deps, tx, ctx, at, 'AI_PAUSED', { kind: 'conversation', id: conv.id }, { reason });
  await emit(deps, tx, ctx, 'conversation.ai-paused', {
    conversationId: conv.id, channelAccountId: conv.channelAccountId, reason, by: ctx.actor, at: at.toISOString(),
  });
  return true;
}

export async function enqueueCancel(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, s: CancelScope, cause: CancelReason,
  at: Date): Promise<void> {
  await deps.jobs.enqueue(tx, {
    tenantId: ctx.tenantId, kind: JOB.cancel, runAt: at, dedupKey: `cancel:${s.scope}:${s.id ?? 'all'}:${cause}`,
    payload: { scope: s.scope, id: s.id, cause }, correlationId: ctx.correlationId, maxAttempts: 20,
  });
}

export async function enqueueRetrigger(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, cause: RetriggerCause, at: Date): Promise<void> {
  await deps.jobs.enqueue(tx, {
    tenantId: ctx.tenantId, kind: JOB.retrigger, runAt: at, dedupKey: `retrigger:${cause}`,
    payload: { cause, afterConversationId: '' }, correlationId: ctx.correlationId,
  });
}

export async function enqueueDispatch(deps: OpsDeps, tx: TxHandle, ctx: UseCaseContext, turnId: string, attemptNo: number,
  at: Date): Promise<void> {
  await deps.jobs.enqueue(tx, {
    tenantId: ctx.tenantId, kind: JOB.dispatch, runAt: at, dedupKey: `dispatch:${turnId}:${attemptNo}`,
    payload: { turnId, attemptNo }, correlationId: ctx.correlationId, maxAttempts: 30,
  });
}

/** Metadata-only hop mark after commit (contracts §2.7); fire-and-forget. */
export function hop(deps: Pick<ConversationDeps, 'hops' | 'clock'>, name: HopName, turn: TurnView): void {
  deps.hops.publishHop({
    correlationId: turn.correlationId, hop: name, service: 'conversation', at: deps.clock.wallNowIso(), turnId: turn.id,
    probeRunId: turn.probe?.runId ?? null, probeTurn: turn.probe?.turn ?? null, sourceAt: null,
  });
}
```


- [ ] **Step 4: Implement the use cases of this task**

`WriteOutboundTurn` is SendTurn steps 1–2. It is shared by `propose-reply`, `operator-send`, the opt-out acknowledgement and the retry job; ingest needs it here for the acknowledgement. It applies C07-4.

`v2/services/conversation/src/application/use-cases/write-outbound-turn.use-case.ts`:

```ts
import {
  LOOP_GUARD, decideNotice, evaluateLoopGuard, evaluateReplyPolicy, noticeAppendix, normalizeOutboundText, textLength,
  type NoReplyReason, type ReplyPolicyCode, type ReplyPolicyResult, type TurnView,
} from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { kvkkGateOpen } from '../../domain/ingest/automation-decision';
import { enqueueDispatch, pauseConversation, raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit } from '../emit';
import type { ChannelAccountRecord, ContactRecord, ConversationRecord, SettingsRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';

export type WriteOutboundTurnDeps = Pick<ConversationDeps,
  'turns' | 'conversations' | 'jobs' | 'audit' | 'events' | 'ids' | 'clock' | 'rules'>;

/** The S2-locked facts every SendTurn entry has read (contracts §6.3(c) SendTurn step 1). */
export interface LockedFacts {
  conv: ConversationRecord; account: ChannelAccountRecord; contact: ContactRecord; settings: SettingsRecord; dbNow: Date;
}
export interface PolicyCall extends LockedFacts {
  author: 'AI' | 'OPERATOR' | 'SYSTEM';
  policyException: 'OPT_OUT_ACK' | null;
  trigger: TurnView | null;
  bodyLength: number;
  finalLength: number;
  /** The turn being retried (S4 excludes it), or null for a new turn. */
  excludeTurnId: string | null;
}
export interface NewOutbound {
  author: 'AI' | 'OPERATOR' | 'SYSTEM';
  body: string;
  trigger: TurnView;
  policyException: 'OPT_OUT_ACK' | null;
  replyAttemptId: string | null;
  aiGeneration: number | null;
  decidedAt: Date | null;
}
export type WriteResult = { ok: true; turn: TurnView } | { ok: false; code: ReplyPolicyCode; detail: string | null };

/** SendTurn steps 1–2 (spec §7.3 "Çıkış"), shared by propose-reply, operator-send, the opt-out acknowledgement and
 *  the retry job. Runs inside the caller's transaction, under the caller's S2 locks. */
export class WriteOutboundTurn {
  constructor(private readonly deps: WriteOutboundTurnDeps) {}

  /** ReplyPolicy with LoopGuard, S4 and the KVKK gate (C07-10) for AI turns; a trigger that is already answered is
   *  STALE for the AI. */
  async policy(tx: TxHandle, ctx: UseCaseContext, c: PolicyCall): Promise<ReplyPolicyResult> {
    const ai = c.author === 'AI';
    const answered = c.trigger !== null && c.conv.lastAnswerTurnId !== null && c.conv.lastAnswerTurnId > c.trigger.id
      && c.excludeTurnId === null;
    if (ai && answered) return { allowed: false, code: 'STALE', detail: 'ALREADY_ANSWERED' };
    const loop = ai && !c.conv.isProbe
      ? evaluateLoopGuard(await this.deps.turns.loopWindow(tx, ctx.tenantId, c.conv.id, LOOP_GUARD.windowTurns), null, c.account.kind)
      : { suspected: false as const };
    const aiCounts = ai
      ? await this.deps.turns.aiCounts(tx, ctx.tenantId, c.account.id, c.conv.id, c.dbNow, c.excludeTurnId)
      : { convHour: 0, convDay: 0, accountHour: 0, accountDay: 0 };
    const observedAt = c.trigger?.hops.observedAt ?? null;
    return evaluateReplyPolicy({
      author: c.author, policyException: c.policyException, nowMs: c.dbNow.getTime(),
      aiMode: c.settings.aiMode, sendsHalted: c.settings.sendsHalted,
      conversation: { open: c.conv.status === 'OPEN', aiPaused: c.conv.aiPaused, isProbe: c.conv.isProbe, lastInboundTurnId: c.conv.lastInboundTurnId },
      account: {
        aiEnabled: c.account.aiEnabled, automationMode: c.account.automationMode,
        canInitiate: c.account.capabilities.canInitiate, maxTextLength: c.account.capabilities.maxTextLength,
      },
      contactOptedOut: c.contact.optedOutAt !== null,
      trigger: c.trigger && observedAt ? { turnId: c.trigger.id, observedAtMs: Date.parse(observedAt) } : null,
      maxReplyDelayMs: this.deps.rules.maxReplyDelayMs[c.account.kind],
      lastCustomerMessageAtMs: c.conv.lastInboundAt?.getTime() ?? null,
      aiCounts, loop, bodyLength: c.bodyLength, finalLength: c.finalLength,
      kvkkConfirmed: kvkkGateOpen(c.settings),
    });
  }

  async write(tx: TxHandle, ctx: UseCaseContext, f: LockedFacts, n: NewOutbound): Promise<WriteResult> {
    const facts = await this.deps.turns.noticeFacts(tx, ctx.tenantId, f.conv.id, n.trigger.id);
    const kind = decideNotice({ author: n.author, ...facts, aiNoticeOwed: f.conv.aiNoticeOwed, privacyNoticeUrl: f.settings.privacyNoticeUrl });
    const body = normalizeOutboundText(n.body);
    const text = body + noticeAppendix(kind, f.settings);
    const verdict = await this.policy(tx, ctx, {
      ...f, author: n.author, policyException: n.policyException, trigger: n.trigger,
      bodyLength: textLength(body), finalLength: textLength(text), excludeTurnId: null,
    });
    if (!verdict.allowed) return { ok: false, code: verdict.code, detail: verdict.detail };
    const id = this.deps.ids.next();
    const { turn } = await this.deps.turns.insert(tx, {
      id, tenantId: ctx.tenantId, conversationId: f.conv.id, channelAccountId: f.account.id, direction: 'OUTBOUND',
      author: n.author, status: 'PENDING', text, textTruncated: false, subject: null, attachments: [],
      externalMessageId: `out:${id}`, replyToTurnId: n.trigger.id, aiGeneration: n.aiGeneration,
      replyAttemptId: n.replyAttemptId, policyException: n.policyException, automationAllowed: true, automationReason: null,
      isProbe: f.conv.isProbe, probe: n.trigger.probe, relatedConversationId: null, email: null, actor: ctx.actor,
      correlationId: ctx.correlationId, gatewayRef: null, observedAt: null, ingestedAt: null, decidedAt: n.decidedAt,
    });
    f.conv.lastAnswerTurnId = await this.deps.conversations.recomputeAnswer(tx, ctx.tenantId, f.conv.id);
    if (n.author === 'AI' && f.conv.aiNoticeOwed) {
      await this.deps.conversations.clearNoticeOwed(tx, ctx.tenantId, f.conv.id);
      f.conv.aiNoticeOwed = false;
    }
    await enqueueDispatch(this.deps, tx, ctx, turn.id, 1, f.dbNow);
    const action = n.author === 'AI' ? 'AI_SEND' : n.author === 'OPERATOR' ? 'OPERATOR_SEND' : 'SYSTEM_SEND';
    await audit(this.deps, tx, ctx, f.dbNow, action, { kind: 'turn', id: turn.id }, { conversationId: f.conv.id, notice: kind });
    return { ok: true, turn };
  }

  /** An AI proposal refused by ReplyPolicy: the refusal goes to the trigger (S7, refusalNoReply), then the side
   *  effects of aiRefusalSideEffects. */
  async applyAiRefusal(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, triggerTurnId: string,
    code: ReplyPolicyCode, detail: string | null, at: Date): Promise<void> {
    await this.deps.turns.writeNoReply(tx, ctx.tenantId, triggerTurnId, { ...refusalNoReply(code, detail), at });
    await this.aiRefusalSideEffects(tx, ctx, conv, code, detail, at);
  }

  /** LOOP_SUSPECTED pauses; RATE_LIMITED and LOOP_SUSPECTED put the conversation in front of the operator (D242); a
   *  KVKK refusal does too (spec §7.3 "KVKK kapısı": the held customer turn falls to the operator's attention). */
  async aiRefusalSideEffects(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, code: ReplyPolicyCode,
    detail: string | null, at: Date): Promise<void> {
    const sub = refusalNoReply(code, detail).code;
    if (code === 'LOOP_SUSPECTED') {
      await pauseConversation(this.deps, tx, ctx, conv, 'LOOP_SUSPECTED', at);
      await raiseAttention(this.deps, tx, ctx, conv, 'LOOP_SUSPECTED', sub, at);
    }
    if (code === 'RATE_LIMITED') await raiseAttention(this.deps, tx, ctx, conv, 'RATE_LIMITED', sub, at);
    if (code === 'KVKK_NOT_CONFIRMED') await raiseAttention(this.deps, tx, ctx, conv, 'SUPPRESSED_INBOUND', 'KVKK_NOT_CONFIRMED', at);
  }
}

/** The S7 write of an AI refusal: the policy code verbatim, RATE_LIMITED{scope} and LOOP_SUSPECTED{rule} with their
 *  sub-code (NO_REPLY_REASONS_WITH_CODE), every other code without one — except KVKK_NOT_CONFIRMED, which the trigger
 *  gets as AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}, the reason the ingest gate writes (C07-10). */
export function refusalNoReply(code: ReplyPolicyCode, detail: string | null): { reason: NoReplyReason; code: string | null } {
  if (code === 'KVKK_NOT_CONFIRMED') return { reason: 'AUTOMATION_SUPPRESSED', code: 'KVKK_NOT_CONFIRMED' };
  return { reason: code, code: code === 'RATE_LIMITED' || code === 'LOOP_SUSPECTED' ? detail : null };
}
```


`v2/services/conversation/src/application/use-cases/project-channel-account.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, AutomationMode, ChannelAccountRef, ChannelAccountRegistered } from '@jeeta/contracts';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { runEvent } from '../uow';

export type ProjectChannelAccountDeps = Pick<ConversationDeps, 'uow' | 'accounts' | 'accountReader'>;
export type ProjectionOutcome = 'inserted' | 'updated' | 'stale' | 'duplicate' | 'unknown-account';

/** The channel_accounts projection (spec §7.3 "Sahip olduğu veri"; contracts §6.3(c) "Account projection"): from
 *  mail.mailbox-registered / phone.account-registered, *-removed, phone.app-state-changed, and at start-up and every
 *  CONV_ACCOUNTS_SYNC_INTERVAL_MS from v2.mail.q.mailboxes + v2.phone.q.accounts. Older data never wins. */
export class ProjectChannelAccountUseCase {
  constructor(private readonly deps: ProjectChannelAccountDeps) {}

  async register(d: ChannelAccountRegistered, observedAt: Date, ctx: UseCaseContext): Promise<Result<ProjectionOutcome, AppError>> {
    return runEvent(this.deps.uow, ctx, (tx) => this.deps.accounts.project(tx, ctx.tenantId, d, observedAt));
  }

  async remove(ref: ChannelAccountRef, at: Date, ctx: UseCaseContext): Promise<Result<ProjectionOutcome, AppError>> {
    return runEvent(this.deps.uow, ctx, async (tx) =>
      ((await this.deps.accounts.markRemoved(tx, ctx.tenantId, ref.id, at)) ? 'updated' : 'unknown-account'));
  }

  /** phone.app-state-changed → automationMode (D182); an e-mail account is always AUTO. */
  async applyMode(accountId: string, automationMode: AutomationMode, observedAt: Date, ctx: UseCaseContext): Promise<Result<ProjectionOutcome, AppError>> {
    return runEvent(this.deps.uow, ctx, async (tx) =>
      ((await this.deps.accounts.applyMode(tx, ctx.tenantId, accountId, { automationMode, observedAt })) ? 'updated' : 'stale'));
  }

  /** Ticker conversation.accounts-sync (and the ingest's one-time refresh of an unknown account). */
  async refreshFromChannels(ctx: UseCaseContext): Promise<Result<number, AppError>> {
    const listed = await this.deps.accountReader.listAccounts();
    if (!listed.ok) return err(listed.error);
    let applied = 0;
    for (const a of listed.value) {
      // The reader gives every account its mode (a mailbox is always AUTO), so the core never branches on the
      // transport (spec §13.2 rule 9; the fitness test of Task 16 pins it).
      await this.deps.uow.run(async (tx) => {
        const r = await this.deps.accounts.project(tx, ctx.tenantId, a.account, a.observedAt);
        if (r !== 'stale') applied++;
        await this.deps.accounts.applyMode(tx, ctx.tenantId, a.account.account.id, { automationMode: a.automationMode, observedAt: a.observedAt });
      });
    }
    return ok(applied);
  }
}
```


`v2/services/conversation/src/application/use-cases/ingest-inbound-turn.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import {
  LOOP_GUARD, OPT_OUT_ACK_TEXT, evaluateLoopGuard, type AppError, type ChannelInboundEnvelope, type TurnView,
} from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { decideAutomation, kvkkGateOpen } from '../../domain/ingest/automation-decision';
import { detectOptOut } from '../../domain/optout/optout-keywords';
import { appError } from '../app-error';
import { enqueueCancel, hop, pauseConversation, raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { audit, emit } from '../emit';
import type { ChannelAccountRecord, ConversationRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { runEvent } from '../uow';
import type { ProjectChannelAccountUseCase } from './project-channel-account.use-case';
import { WriteOutboundTurn, type LockedFacts } from './write-outbound-turn.use-case';

export type IngestInboundTurnDeps = Pick<ConversationDeps,
  'uow' | 'accounts' | 'contacts' | 'conversations' | 'turns' | 'settings' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'
  | 'rules' | 'hops'>;
export interface IngestResult { turnId: string; duplicate: boolean; triggered: boolean }

const sameAddress = (a: { kind: string; value: string } | null, b: { kind: string; value: string }): boolean =>
  a !== null && a.kind === b.kind && a.value === b.value;

/** IngestInboundTurn (spec §7.3 "Giriş", contracts §6.3(c)): consumers conversation--mail and conversation--phone.
 *  v1 order kept (conversation-ingress.service.ts:122-228: fast-path dedupe, one transaction, unique-index race),
 *  Lead/credit/quota removed; opt-out, LoopGuard and the automation decision added. */
export class IngestInboundTurnUseCase {
  private readonly writer: WriteOutboundTurn;
  constructor(private readonly deps: IngestInboundTurnDeps, private readonly projector: ProjectChannelAccountUseCase) {
    this.writer = new WriteOutboundTurn(deps);
  }

  async execute(e: ChannelInboundEnvelope, ctx: UseCaseContext): Promise<Result<IngestResult, AppError>> {
    const account = await this.resolveAccount(ctx, e.account.id);
    if (account === null) return err(appError('CONV_ACCOUNT_NOT_FOUND', 'inbound envelope for an unknown channel account'));
    const known = await this.deps.turns.findByExternalMessageId(null, ctx.tenantId, account.id, e.externalMessageId);
    if (known !== null) return this.acknowledgeDuplicate(e, known, ctx);
    let posted: TurnView | null = null;
    const out = await runEvent(this.deps.uow, ctx, async (tx) => {
      const r = await this.ingestInTx(tx, e, account, ctx);
      posted = r.turn;
      return r.result;
    });
    if (!out.ok) return out;
    if (out.value === 'duplicate') {                        // republished envelope (same id): re-acknowledge it
      const again = await this.deps.turns.findByExternalMessageId(null, ctx.tenantId, account.id, e.externalMessageId);
      return again ? this.acknowledgeDuplicate(e, again, ctx) : err(appError('CONV_TURN_NOT_FOUND', 'duplicate event without its turn'));
    }
    if (posted !== null && !out.value.duplicate) hop(this.deps, 'conversation.turn-ingested', posted);
    return ok(out.value);
  }

  private async resolveAccount(ctx: UseCaseContext, id: string): Promise<ChannelAccountRecord | null> {
    const first = await this.deps.accounts.get(null, ctx.tenantId, id);
    if (first !== null) return first;
    await this.projector.refreshFromChannels(ctx);           // step 1: refresh the projection once
    return this.deps.accounts.get(null, ctx.tenantId, id);
  }

  /** Step 2: every envelope gets its ack, duplicates included (a lost ack would end in FORWARD_FAILED). */
  private async acknowledgeDuplicate(e: ChannelInboundEnvelope, t: TurnView, ctx: UseCaseContext): Promise<Result<IngestResult, AppError>> {
    const out = await this.deps.uow.run(async (tx) => {
      const conv = await this.deps.conversations.get(tx, ctx.tenantId, t.conversationId);
      if (conv === null) return false;
      await emit(this.deps, tx, ctx, 'conversation.turn-ingested', {
        channelAccountId: t.channelAccountId, ledgerRef: e.ledgerRef, externalMessageId: e.externalMessageId,
        turnId: t.id, conversationId: t.conversationId, contactId: conv.contactId, duplicate: true,
      });
      return true;
    });
    if (out.kind !== 'ran') return err(appError('COMMON_INTERNAL', `duplicate acknowledgement: ${out.kind}`));
    return out.value ? ok({ turnId: t.id, duplicate: true, triggered: false })
      : err(appError('CONV_CONVERSATION_NOT_FOUND', 'duplicate turn without its conversation'));
  }

  private async ingestInTx(tx: TxHandle, e: ChannelInboundEnvelope, account: ChannelAccountRecord, ctx: UseCaseContext):
    Promise<{ turn: TurnView; result: IngestResult }> {
    const d = this.deps;
    const dbNow = await d.conversations.dbNow(tx);
    const isProbe = sameAddress(account.probeCounterpart, e.counterparty);
    const { contact, created: newContact } = await d.contacts.findOrCreate(tx, {
      id: d.ids.next(), tenantId: ctx.tenantId, channelAccountId: account.id, address: e.counterparty, isProbe, at: dbNow,
    });
    const { conversation: conv, created } = await d.conversations.openOrLock(tx, {
      id: d.ids.next(), tenantId: ctx.tenantId, channelAccountId: account.id, contactId: contact.id, channel: account.kind,
      isProbe: contact.isProbe, subject: e.subject, gatewayThreadKey: e.phone?.threadKey ?? null, at: dbNow,
    });
    if (created) {
      await emit(d, tx, ctx, 'conversation.conversation-opened', {
        conversationId: conv.id, channelAccountId: account.id, channel: account.kind, contactId: contact.id,
        isProbe: conv.isProbe, openedAt: dbNow.toISOString(),
      });
    }
    const locked = (await d.accounts.lockForUpdate(tx, ctx.tenantId, account.id)) ?? account;
    const settings = await d.settings.read(tx, ctx.tenantId, 'share');
    const refs = e.email ? [e.email.inReplyTo, ...e.email.references].filter((r): r is string => r !== null).slice(0, 20) : [];
    const related = await this.relatedConversation(tx, ctx, account.id, conv.id, refs);
    const { turn, outcome } = await d.turns.insert(tx, {
      id: d.ids.next(), tenantId: ctx.tenantId, conversationId: conv.id, channelAccountId: account.id,
      direction: e.direction, author: e.direction === 'INBOUND' ? 'CUSTOMER' : 'EXTERNAL',
      status: e.direction === 'INBOUND' ? 'RECEIVED' : 'SENT', text: e.text, textTruncated: false, subject: e.subject,
      attachments: e.media, externalMessageId: e.externalMessageId, replyToTurnId: null, aiGeneration: null,
      replyAttemptId: null, policyException: null, automationAllowed: e.automation.state === 'allowed',
      automationReason: e.automation.state === 'suppressed' ? e.automation.code : null, isProbe: contact.isProbe,
      probe: contact.isProbe ? e.probe : null, relatedConversationId: related,
      email: e.email ? { messageId: e.email.messageId, inReplyTo: e.email.inReplyTo, references: e.email.references } : null,
      actor: ctx.actor, correlationId: ctx.correlationId, gatewayRef: e.ledgerRef, observedAt: new Date(e.observedAt),
      ingestedAt: dbNow, decidedAt: null,
    });
    const ack = async (duplicate: boolean): Promise<void> => emit(d, tx, ctx, 'conversation.turn-ingested', {
      channelAccountId: account.id, ledgerRef: e.ledgerRef, externalMessageId: e.externalMessageId, turnId: turn.id,
      conversationId: turn.conversationId, contactId: contact.id, duplicate,
    });
    if (outcome === 'duplicate') {                           // lost the unique-index race (step 2)
      await ack(true);
      return { turn, result: { turnId: turn.id, duplicate: true, triggered: false } };
    }
    if (refs.length > 0) await this.promoteUnconfirmed(tx, ctx, conv, account.id, refs, dbNow);
    if (e.direction === 'ECHO') {                            // step 6: the owner wrote from the phone
      conv.lastAnswerTurnId = await d.conversations.recomputeAnswer(tx, ctx.tenantId, conv.id);
      await pauseConversation(d, tx, ctx, conv, 'EXTERNAL_REPLY', dbNow);
      await raiseAttention(d, tx, ctx, conv, 'EXTERNAL_REPLY', null, dbNow);
      await enqueueCancel(d, tx, ctx, { scope: 'conversation', id: conv.id }, 'PAUSED', dbNow);
      await audit(d, tx, ctx, dbNow, 'FOREIGN_ECHO', { kind: 'turn', id: turn.id });
      await ack(false);
      return { turn, result: { turnId: turn.id, duplicate: false, triggered: false } };
    }
    await d.conversations.recordInbound(tx, ctx.tenantId, conv.id, turn.id, new Date(e.observedAt));
    conv.lastInboundTurnId = turn.id;
    conv.lastInboundAt = new Date(e.observedAt);
    const triggered = await this.decide(tx, ctx, e, { conv, account: locked, contact, settings, dbNow }, turn, newContact);
    await ack(false);
    return { turn, result: { turnId: turn.id, duplicate: false, triggered } };
  }

  /** Steps 8–11 (step 10 with the KVKK row of C07-10). Returns true when turn-received was emitted. */
  private async decide(tx: TxHandle, ctx: UseCaseContext, e: ChannelInboundEnvelope,
    f: LockedFacts, turn: TurnView, newContact: boolean): Promise<boolean> {
    const d = this.deps;
    const { conv, account, contact, settings, dbNow } = f;
    const optOut = detectOptOut(e.text);                       // quote-stripped text, never the subject
    if (optOut.matched && contact.optedOutAt === null) {
      await d.contacts.markOptedOut(tx, ctx.tenantId, contact.id, turn.id, dbNow);
      contact.optedOutAt = dbNow;
      await emit(d, tx, ctx, 'conversation.contact-opted-out', {
        contactId: contact.id, channelAccountId: account.id, conversationId: conv.id, turnId: turn.id, at: dbNow.toISOString(),
      });
      await audit(d, tx, ctx, dbNow, 'CONTACT_OPTED_OUT', { kind: 'contact', id: contact.id }, { turnId: turn.id });
      await enqueueCancel(d, tx, ctx, { scope: 'contact', id: contact.id }, 'OPTED_OUT', dbNow);
      let acknowledged = false;
      if (e.automation.state === 'allowed' && !contact.isProbe) {   // D168: never answer an unproven sender
        const w = await this.writer.write(tx, ctx, f, {
          author: 'SYSTEM', body: OPT_OUT_ACK_TEXT, trigger: turn, policyException: 'OPT_OUT_ACK',
          replyAttemptId: null, aiGeneration: null, decidedAt: null,
        });
        acknowledged = w.ok;
      }
      if (!acknowledged) await d.turns.writeNoReply(tx, ctx.tenantId, turn.id, { reason: 'OPTED_OUT', code: null, at: dbNow });
      return false;
    }
    if (!conv.isProbe) {                                      // step 9: LoopGuard
      const window = await d.turns.loopWindow(tx, ctx.tenantId, conv.id, LOOP_GUARD.windowTurns);
      const loop = evaluateLoopGuard(window, e.subject, account.kind);
      if (loop.suspected) {
        await pauseConversation(d, tx, ctx, conv, 'LOOP_SUSPECTED', dbNow);
        await raiseAttention(d, tx, ctx, conv, 'LOOP_SUSPECTED', loop.rule, dbNow);
        await d.turns.writeNoReply(tx, ctx.tenantId, turn.id, { reason: 'LOOP_SUSPECTED', code: loop.rule, at: dbNow });
        return false;
      }
    }
    const firstContacts = newContact && !contact.isProbe
      ? await d.contacts.countFirstContactsSince(tx, ctx.tenantId, account.id, dbNow) : 0;
    const decision = decideAutomation({
      automation: e.automation, channelMode: e.channelMode,
      hasText: e.text.trim() !== '' || e.media.some((m) => (m.caption ?? '').trim() !== ''),
      contactOptedOut: contact.optedOutAt !== null, accountAiEnabled: account.aiEnabled,
      accountAutomationMode: account.automationMode, isProbe: contact.isProbe, aiMode: settings.aiMode,
      conversationPaused: conv.aiPaused, sendsHalted: settings.sendsHalted, kvkkConfirmed: kvkkGateOpen(settings), newContact,
      firstContactsLastHour: firstContacts, firstContactCapPerHour: d.rules.firstContactCapPerHour,
    });
    if (!decision.trigger) {
      await d.turns.writeNoReply(tx, ctx.tenantId, turn.id, { reason: decision.reason, code: decision.code, at: dbNow });
      if (decision.attention) await raiseAttention(d, tx, ctx, conv, decision.attention.kind, decision.attention.code, dbNow);
      return false;
    }
    if (newContact && !contact.isProbe) await d.contacts.markFirstContactAi(tx, ctx.tenantId, contact.id, dbNow);
    await d.turns.markAiTriggered(tx, ctx.tenantId, turn.id, dbNow);
    await emit(d, tx, ctx, 'conversation.turn-received', {
      turnId: turn.id, conversationId: conv.id, channelAccountId: account.id, channel: account.kind,
      aiGeneration: conv.aiGeneration, isProbe: conv.isProbe, probe: turn.probe, observedAt: e.observedAt,
      replyDeadlineAt: new Date(Date.parse(e.observedAt) + d.rules.maxReplyDelayMs[account.kind]).toISOString(), retrigger: null,
    });
    return true;
  }

  /** Step 5: an In-Reply-To/References value naming a turn of ANOTHER conversation is only a pointer (spec §7.2). */
  private async relatedConversation(tx: TxHandle, ctx: UseCaseContext, accountId: string, convId: string, refs: string[]): Promise<string | null> {
    for (const ref of refs) {
      const t = await this.deps.turns.findByExternalMessageId(tx, ctx.tenantId, accountId, ref);
      if (t !== null && t.conversationId !== convId) return t.conversationId;
    }
    return null;
  }

  /** Step 5: a reply citing our UNCONFIRMED outbound mail proves it arrived (spec §7.2 step 8). */
  private async promoteUnconfirmed(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, accountId: string,
    refs: string[], at: Date): Promise<void> {
    const promoted = await this.deps.turns.promoteUnconfirmed(tx, ctx.tenantId, accountId, refs, at);
    if (promoted.length === 0) return;
    conv.lastAnswerTurnId = await this.deps.conversations.recomputeAnswer(tx, ctx.tenantId, conv.id);
    if (conv.attention?.kind === 'UNCONFIRMED') {
      await this.deps.conversations.setAttention(tx, ctx.tenantId, conv.id, null);
      conv.attention = null;
    }
  }
}
```


`v2/services/conversation/src/application/use-cases/collect-stats.use-case.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';

export type CollectStatsDeps = Pick<ConversationDeps, 'turns' | 'conversations' | 'erasures' | 'settings' | 'clock' | 'rules'>;

/** The samplers behind conversation.{control,outbound,inbound,consumers,erasure} (contracts §6.3(f)); each runs at the
 *  K1 catalog cadence of 1 s under the HealthRegistry, which keeps the result in memory for the heartbeat. */
export class CollectStatsUseCase {
  constructor(private readonly deps: CollectStatsDeps, private readonly lag: ConsumerLag) {}

  async control(tenantId: string): Promise<{ aiMode: string; sendsHalted: boolean }> {
    const s = await this.deps.settings.read(null, tenantId, 'none');
    return { aiMode: s.aiMode, sendsHalted: s.sendsHalted };
  }

  outbound(tenantId: string): ReturnType<ConversationDeps['turns']['outboundStats']> {
    return this.deps.turns.outboundStats(tenantId);
  }

  async inbound(tenantId: string): Promise<{
    oldestUnansweredInboundAgeMs: number | null; inboundPendingCount: number; inboundPendingOldestAgeMs: number | null;
    inboundWithoutReason: number; inboundWithoutReasonOldestAgeMs: number | null; pausedConversations: number;
    attentionOpen: number; firstContactCapHits1h: number;
  }> {
    const b5 = await this.deps.turns.b5Stats(tenantId, this.deps.rules.maxReplyDelayMs);
    const conv = await this.deps.conversations.stats(tenantId);
    const firstContactCapHits1h = await this.deps.turns.firstContactCapHits1h(tenantId, this.deps.clock.wallNow());
    return { ...b5, ...conv, firstContactCapHits1h };
  }

  consumerLag(): Promise<number | null> { return this.lag.pending(); }

  erasure(tenantId: string): ReturnType<ConversationDeps['erasures']['unconfirmedStats']> {
    return this.deps.erasures.unconfirmedStats(tenantId);
  }
}
```


This task's `index.ts`. Tasks 8–11 replace it with longer versions; the shape stays the same.

`v2/services/conversation/src/application/use-cases/index.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';
import { CollectStatsUseCase } from './collect-stats.use-case';
import { IngestInboundTurnUseCase } from './ingest-inbound-turn.use-case';
import { ProjectChannelAccountUseCase } from './project-channel-account.use-case';

/** Every use case of the service, built from one ConversationDeps (composition and tests share this). */
export function buildUseCases(deps: ConversationDeps, lag: ConsumerLag) {
  const project = new ProjectChannelAccountUseCase(deps);
  return {
    // Task 7: ingest, account projection, samplers
    project,
    ingest: new IngestInboundTurnUseCase(deps, project),
    stats: new CollectStatsUseCase(deps, lag),
  };
}
export type ConversationUseCases = ReturnType<typeof buildUseCases>;
```


- [ ] **Step 5: Implement the fakes and the in-memory world**

`v2/services/conversation/test/fakes/world.fake.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import {
  CHANNEL_IMPLEMENTATIONS, channelImplementation, type AiModeValue, type AppError, type AutomationMode, type CapabilityDescriptor,
  type ChannelAccountRef, type ChannelAccountRegistered, type ChannelCancelSendResponse, type ChannelGateway,
  type ChannelGatewayRegistry, type ChannelHealth, type ChannelKind, type ChannelSendCommand, type ChannelSendStatus,
  type ChannelSendStatusResponse, type ContactAddress, type ErasureFileRecord, type HopMark, type SendsHaltedValue, type Transport,
} from '@jeeta/contracts';
import type { AddressHasher, ConsumerLag, ControlKv, ErasureFile, GatewayAccountReader, RingHashes } from '../../src/application/ports';

const busDown = (): AppError => ({ code: 'BUS_UNAVAILABLE', message: 'fake bus down', retriable: true });

/** A channel that records every command; `next*` decide the reply (default: accepted, QUEUED). */
export class FakeChannelGateway implements ChannelGateway {
  readonly sends: ChannelSendCommand[] = [];
  readonly cancels: string[] = [];
  readonly statusQueries: string[] = [];
  nextSend: (c: ChannelSendCommand) => Result<ChannelSendStatus, AppError> = (c) => ok({
    turnId: c.turnId, attemptNo: c.attemptNo, ledgerRef: { kind: c.account.kind === 'EMAIL' ? 'outbound_mail' : 'intent', id: c.turnId },
    phase: 'QUEUED', tombstoned: false, outcome: null, externalMessageId: c.account.kind === 'EMAIL' ? `${c.turnId}@example.com` : null,
  });
  nextCancel: (turnId: string) => Result<ChannelCancelSendResponse, AppError> = (turnId) => ok({
    cancelled: true, status: { turnId, attemptNo: 1, ledgerRef: { kind: 'outbound_mail', id: turnId }, phase: 'SETTLED', tombstoned: false,
      outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, externalMessageId: null },
  });
  nextStatus: (turnId: string) => Result<ChannelSendStatusResponse, AppError> = () => ok({ found: false });
  constructor(readonly kind: ChannelKind, readonly transport: Transport) {}
  capabilities(): CapabilityDescriptor { return (channelImplementation(this.kind, this.transport) ?? CHANNEL_IMPLEMENTATIONS['EMAIL/smtp-imap']).capabilities; }
  send(command: ChannelSendCommand): Promise<Result<ChannelSendStatus, AppError>> { this.sends.push(command); return Promise.resolve(this.nextSend(command)); }
  cancel(turnId: string): Promise<Result<ChannelCancelSendResponse, AppError>> { this.cancels.push(turnId); return Promise.resolve(this.nextCancel(turnId)); }
  sendStatus(turnId: string): Promise<Result<ChannelSendStatusResponse, AppError>> { this.statusQueries.push(turnId); return Promise.resolve(this.nextStatus(turnId)); }
  health(account: ChannelAccountRef): Promise<ChannelHealth> {
    return Promise.resolve({ account, send: 'unknown', receive: 'unknown', detail: 'NO_EVIDENCE', observedAt: new Date(0).toISOString() });
  }
  failBus(): void { this.nextSend = () => err(busDown()); this.nextCancel = () => err(busDown()); this.nextStatus = () => err(busDown()); }
}

export class FakeGatewayRegistry implements ChannelGatewayRegistry {
  readonly email = new FakeChannelGateway('EMAIL', 'smtp-imap');
  readonly whatsapp = new FakeChannelGateway('WHATSAPP', 'phone');
  readonly instagram = new FakeChannelGateway('INSTAGRAM', 'phone');
  get(kind: ChannelKind, transport: Transport): ChannelGateway | null {
    return [this.email, this.whatsapp, this.instagram].find((g) => g.kind === kind && g.transport === transport) ?? null;
  }
}

/** v2-control with real revisions: `previousRevision` is a compare-and-set (0 = must not exist), like kvPut (§3.3). */
export class FakeControlKv implements ControlKv {
  aiMode: AiModeValue | null = null;
  down = false;
  private halted: { value: SendsHaltedValue; revision: number } | null = null;
  private rev = 0;
  /** The stored sendsHalted value. A test that assigns it plays another writer (breakglass): a new revision. */
  get sendsHalted(): SendsHaltedValue | null { return this.halted?.value ?? null; }
  set sendsHalted(v: SendsHaltedValue | null) { this.halted = v === null ? null : { value: v, revision: ++this.rev }; }
  putSendsHalted(v: SendsHaltedValue, opts: { previousRevision?: number } = {}): Promise<Result<{ revision: number }, AppError>> {
    if (this.down) return Promise.resolve(err(busDown()));
    if (opts.previousRevision !== undefined && opts.previousRevision !== (this.halted?.revision ?? 0)) {
      return Promise.resolve(err({ code: 'BUS_UNAVAILABLE', message: 'compare-and-set: wrong last sequence', retriable: true }));
    }
    this.halted = { value: v, revision: ++this.rev };
    return Promise.resolve(ok({ revision: this.rev }));
  }
  getSendsHalted(): Promise<Result<{ value: SendsHaltedValue; revision: number } | null, AppError>> {
    return Promise.resolve(this.down ? err(busDown()) : ok(this.halted === null ? null : { ...this.halted }));
  }
  putAiMode(v: AiModeValue): Promise<Result<{ revision: number }, AppError>> { if (this.down) return Promise.resolve(err(busDown())); this.aiMode = v; return Promise.resolve(ok({ revision: ++this.rev })); }
}

export class FakeAccountReader implements GatewayAccountReader {
  accounts: Array<{ account: ChannelAccountRegistered; automationMode: AutomationMode; observedAt: Date }> = [];
  listAccounts(): Promise<Result<Array<{ account: ChannelAccountRegistered; automationMode: AutomationMode; observedAt: Date }>, AppError>> { return Promise.resolve(ok(this.accounts)); }
}

/** Deterministic stand-in for HMAC-SHA256 under a two-key ring (`k2` current, `k1` previous). */
export class FakeAddressHasher implements AddressHasher {
  erasureHmacs(tenantId: string, accountId: string, a: ContactAddress): RingHashes {
    const h = (kid: string): string => [...`${kid}|${tenantId}|${accountId}|${a.kind}|${a.value}`]
      .reduce((acc, ch) => (acc * 31 + ch.charCodeAt(0)) % 0xffffffff, 7).toString(16).padStart(8, '0').repeat(8);
    return { current: h('k2'), all: [h('k2'), h('k1')] };
  }
}

export class MemoryErasureFile implements ErasureFile {
  lines: ErasureFileRecord[] = [];
  failNext = false;
  append(r: ErasureFileRecord): Promise<void> {
    if (this.failNext) { this.failNext = false; return Promise.reject(new Error('disk full')); }
    this.lines.push(r); return Promise.resolve();
  }
  readAll(): Promise<ErasureFileRecord[]> { return Promise.resolve([...this.lines]); }
}

export class FakeConsumerLag implements ConsumerLag { value: number | null = 0; pending(): Promise<number | null> { return Promise.resolve(this.value); } }

export class HopRecorder { readonly marks: HopMark[] = []; publishHop(m: HopMark): void { this.marks.push(m); } }
```


`v2/services/conversation/test/support/memory-world.ts`:

```ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import {
  DEFAULT_TENANT_ID, type ChannelInboundEnvelope, type ChannelKind, type ContactAddress, type Transport,
} from '@jeeta/contracts';
import type { ConversationDeps, ConversationRules } from '../../src/application/deps';
import { buildUseCases } from '../../src/application/use-cases';
import type { UseCaseContext } from '../../src/application/use-case-context';
import { MemoryAuditLog, MemoryDb, MemoryEventSink, MemoryJobQueue, MemoryUnitOfWork } from '../fakes/memory-db.fake';
import {
  InMemoryChannelAccountRepository, InMemoryContactRepository, InMemoryConversationRepository, InMemoryErasureLogRepository,
  InMemoryReplyProposalRepository, InMemorySettingsRepository, InMemoryTurnRepository,
} from '../fakes/memory-repositories.fake';
import {
  FakeAccountReader, FakeAddressHasher, FakeConsumerLag, FakeControlKv, FakeGatewayRegistry, HopRecorder, MemoryErasureFile,
} from '../fakes/world.fake';

export const T = DEFAULT_TENANT_ID;
export const RULES: ConversationRules = {
  tenantId: T, maxReplyDelayMs: { EMAIL: 14_400_000, WHATSAPP: 3_600_000, INSTAGRAM: 3_600_000 }, firstContactCapPerHour: 10,
};
export const EMAIL_ACCOUNT = '0199a000-0000-7000-8000-00000000a001';
export const WA_ACCOUNT = '0199a000-0000-7000-8000-00000000a002';
export const PROBE_ADDRESS: ContactAddress = { kind: 'EMAIL', value: 'probe@example.org' };
/** The privacy-notice link of the default world (synthetic: example.com). */
export const PRIVACY_URL = 'https://example.com/aydinlatma';
/** The console's operator as the gateway forwards it (the actor of w.operator()). */
export const OPERATOR_ACTOR = { kind: 'operator' as const, id: '0199a000-0000-7000-8000-0000000000ff', stepUpAt: 0 };

/** The whole service over in-memory adapters (spec §13.1 layer 2), with a fake clock and fake channels.
 *  By default the KVKK gate is open (C07-10: PRIVACY_URL and the operator's declaration recorded), because most cases
 *  test what happens after the go-live; `{ kvkk: false }` leaves the settings row exactly as the seed migration does. */
export function memoryWorld(opts: { kvkk?: boolean } = {}) {
  const clock = new FakeClock('2026-10-02T09:00:00.000Z');
  const ids = new SequenceIdGenerator(clock, 3);
  const db = new MemoryDb(clock);
  db.seedSettings(T);
  if (opts.kvkk !== false) {
    Object.assign(db.s.settings.get(T)!, { privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmedAt: clock.wallNow(), kvkkTransferConfirmedBy: OPERATOR_ACTOR });
  }
  const gateways = new FakeGatewayRegistry();
  const control = new FakeControlKv();
  const accountReader = new FakeAccountReader();
  const erasureFile = new MemoryErasureFile();
  const hops = new HopRecorder();
  const lag = new FakeConsumerLag();
  const deps: ConversationDeps = {
    clock, ids, uow: new MemoryUnitOfWork(db), events: new MemoryEventSink(db), jobs: new MemoryJobQueue(db), audit: new MemoryAuditLog(db),
    accounts: new InMemoryChannelAccountRepository(db), contacts: new InMemoryContactRepository(db),
    conversations: new InMemoryConversationRepository(db), turns: new InMemoryTurnRepository(db, RULES.maxReplyDelayMs),
    proposals: new InMemoryReplyProposalRepository(db), settings: new InMemorySettingsRepository(db),
    erasures: new InMemoryErasureLogRepository(db), erasureFile, hasher: new FakeAddressHasher(), control, gateways, accountReader,
    hops, rules: RULES,
  };
  const uc = buildUseCases(deps, lag);
  let n = 0;
  const ctx = (patch: Partial<UseCaseContext> = {}): UseCaseContext => ({
    tenantId: T, actor: { kind: 'service', id: 'mail' }, correlationId: ids.next(), causationId: null, ...patch,
  });
  const eventCtx = (consumer = 'conversation--mail'): UseCaseContext => ctx({ dedupe: { tenantId: T, consumer, eventId: ids.next(), eventType: 'test' } });
  const operator = (patch: Partial<UseCaseContext> = {}): UseCaseContext => ctx({
    actor: OPERATOR_ACTOR,
    command: { tenantId: T, subject: 'v2.conversation.cmd.test', idempotencyKey: `key-${++n}`, requestHash: `hash-${n}` }, ...patch,
  });

  /** Register an account through the projection, AI on. */
  async function account(id: string, kind: ChannelKind, transport: Transport, address: ContactAddress, probe: ContactAddress | null = null): Promise<void> {
    await uc.project.register({ account: { id, kind, transport, role: 'BUSINESS' }, address, displayName: null, probeCounterpart: probe }, clock.wallNow(), eventCtx());
    await deps.uow.run((tx) => deps.accounts.setAiEnabled(tx, T, id, true, { kind: 'system', id: 'conversation:test' }, clock.wallNow()));
    if (transport === 'phone') await uc.project.applyMode(id, 'AUTO', clock.wallNow(), eventCtx('conversation--phone'));
  }

  /** A valid inbound e-mail envelope from `from` (synthetic data only: example.com addresses). */
  function emailIn(text: string, from = 'customer@example.com', patch: Partial<ChannelInboundEnvelope> = {}): ChannelInboundEnvelope {
    const msgId = `${ids.next()}@example.com`;
    return {
      account: { id: EMAIL_ACCOUNT, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS' }, ledgerRef: { kind: 'inbound_item', id: ids.next() },
      direction: 'INBOUND', externalMessageId: msgId, counterparty: { kind: 'EMAIL', value: from }, counterpartyDisplayName: null,
      subject: 'Fiyat', text, media: [], sentAt: null, observedAt: clock.wallNowIso(), automation: { state: 'allowed' }, channelMode: 'AUTO',
      authVerdict: 'pass', probe: null, email: { messageId: msgId, inReplyTo: null, references: [] }, phone: null, ...patch,
    };
  }

  /** A valid WhatsApp observation from `e164` (reserved fiction range +44 7700 900xxx). */
  function waIn(text: string, e164 = '+447700900001', patch: Partial<ChannelInboundEnvelope> = {}): ChannelInboundEnvelope {
    return {
      account: { id: WA_ACCOUNT, kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' }, ledgerRef: { kind: 'observed_message', id: ids.next() },
      direction: 'INBOUND', externalMessageId: `obs:${ids.next()}`, counterparty: { kind: 'PHONE_E164', value: e164 }, counterpartyDisplayName: null,
      subject: null, text, media: [], sentAt: null, observedAt: clock.wallNowIso(), automation: { state: 'allowed' }, channelMode: 'AUTO',
      authVerdict: null, probe: null, email: null, phone: { threadKey: `thread:${e164}` }, ...patch,
    };
  }

  return { clock, ids, db, deps, uc, gateways, control, accountReader, erasureFile, hops, lag, ctx, eventCtx, operator, account, emailIn, waIn };
}
export type MemoryWorld = ReturnType<typeof memoryWorld>;

/** Ingest one e-mail and return its trigger turn id plus the conversation (AI triggered). */
export async function triggered(w: MemoryWorld, text = 'Merhaba, fiyat alabilir miyim?', from = 'customer@example.com') {
  const r = await w.uc.ingest.execute(w.emailIn(text, from), w.eventCtx());
  if (!r.ok) throw new Error(r.error.code);
  const conv = [...w.db.s.conversations.values()].find((c) => c.lastInboundTurnId === r.value.turnId)!;
  return { turnId: r.value.turnId, conversationId: conv.id };
}

/** The agent's propose-reply for a trigger (attempt id and epoch as the agent would send them). */
export function proposal(w: MemoryWorld, t: { turnId: string; conversationId: string }, text: string, epoch = 1, attemptId = w.ids.next()) {
  return {
    attemptId, epoch, conversationId: t.conversationId, triggerTurnId: t.turnId, aiGeneration: w.db.s.conversations.get(t.conversationId)!.aiGeneration,
    decision: { kind: 'REPLY' as const, text }, decidedAt: w.clock.wallNowIso(),
  };
}
export const agentCtx = (w: MemoryWorld) => w.ctx({ actor: { kind: 'service', id: 'agent' } });
/** Run every due job of `kind` once through `run` (the JobRunner's role in a unit test). */
export async function runJobs(w: MemoryWorld, kind: string, run: (payload: Record<string, unknown>) => Promise<unknown>): Promise<number> {
  const due = w.db.pendingJobs(kind).filter((j) => j.runAt <= w.clock.wallNow());
  for (const j of due) { j.status = 'CANCELLED'; await run(j.payload); }
  return due.length;
}
```


- [ ] **Step 6: Run them and see them pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application`
Expected: PASS, 2 suites: ingest 15 tests, stats 4 tests.

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 7: Commit**

```bash
git add v2/services/conversation/src/application v2/services/conversation/test/fakes/world.fake.ts v2/services/conversation/test/support/memory-world.ts
git commit -m "feat(v2-conversation): ingest with opt-out, loop guard and automation decision; account projection"
```

### Task 8: The send lane — propose-reply, operator-send, dispatch, settle, retry, delivery failure, reconciler

**Files:**
- Create: `v2/services/conversation/src/application/use-cases/{settle-outbound-turn,dispatch-send,retry-send,record-delivery-failure,reconcile-sends,propose-reply,operator-send}.use-case.ts`
- Modify: `v2/services/conversation/src/application/use-cases/index.ts` (replace it with the version below)
- Modify: `v2/services/conversation/test/support/memory-world.ts` (append `dispatchAll`)
- Test: `v2/services/conversation/src/application/use-cases/send-turn.use-case.spec.ts`

**Interfaces:**
- Consumes:
  - from `@jeeta/contracts`: `classifySettlement`, `sendAttemptKey`, `SEND_NOT_AFTER_MS`, `channelImplementation`, `ChannelSendCommand`, `ChannelSendStatus`, `SendOutcome`, `ReplyVerdict`, `ConvProposeReplyRequest`, `RpcRequest`, `RpcResponse`, `EventData<'mail.bounce-recorded'>`. `classifySettlement` carries the retry schedule (`SEND_RETRY_DELAYS_MS` of `conversation/rules.ts`, §6.3(c)), so the use case never restates it.
  - from plan 01b, `@jeeta/persistence`: `JobResult` (`{ kind: 'done' } | { kind: 'retry'; error; delayMs? }`), `AbortUnitOfWork`.
  - Task 7: `WriteOutboundTurn`, `runCommand`, `emit`, `audit`, the `conversation-ops` helpers, `memoryWorld`, `triggered`, `proposal`, `agentCtx`, `runJobs`.
- Produces:
  - `SettleOutboundTurnUseCase`: `execute(input: SettleInput, ctx): Promise<Result<SettleResult | 'duplicate', AppError>>` (event path, with dedupe) and `applyInTx(tx, ctx, input): Promise<SettleResult>` (inside a transaction opened on `uow`), `readonly uow: UnitOfWork` (the unit of work every settling caller uses: after a commit it publishes one `conversation.turn-settled` hop mark per turn `finalize` settled; `finalize` throws in any other transaction); with `SettleInput { turnId; attemptNo; outcome: SendOutcome; promotedFrom: 'UNCONFIRMED' | null }`, `SettleResult = { kind: 'settled'; turn } | { kind: 'retry' } | { kind: 'ignored' }`, and `localFailure(code: 'CANCELLED' | 'NEVER_ARRIVED' | 'GATEWAY_REJECTED'): SendOutcome`.
  - `DispatchSendUseCase.execute(job: DispatchJob, ctx): Promise<JobResult>`, with `DispatchJob { turnId; attemptNo; attempts; firstTriedAt }`.
  - `RetrySendUseCase.execute(turnId: string, ctx): Promise<JobResult>`.
  - `RecordDeliveryFailureUseCase.execute(b: EventData<'mail.bounce-recorded'>, ctx): Promise<Result<boolean | 'duplicate', AppError>>`.
  - `ReconcileSendsUseCase.execute(ctx): Promise<ReconcileReport>`, with `ReconcileReport { asked; settled; neverArrived; retriesRequeued }`.
  - `ProposeReplyUseCase.execute(req: ConvProposeReplyRequest, ctx): Promise<Result<ReplyVerdict, AppError>>`.
  - `OperatorSendUseCase.execute(req: RpcRequest<'v2.conversation.cmd.operator-send'>, ctx): Promise<Result<RpcResponse<'v2.conversation.cmd.operator-send'>, AppError>>`.
  - `buildUseCases` gains `settle`, `proposeReply`, `operatorSend`, `dispatch`, `retry`, `deliveryFailure`, `reconcile`.
  - `dispatchAll(w)` (test support).

The rules this task implements (spec §7.3 "Çıkış" steps 1–7, contracts §6.3(c) *SendTurn*):

- **`propose-reply`**:
  - it is idempotent on `attemptId`, with the verdict stored in `reply_proposals`;
  - a lower `epoch` is refused with `STALE_EPOCH`;
  - `REPLY` runs `WriteOutboundTurn` under the S2 locks;
  - a policy refusal writes its code to the trigger (S7); `RATE_LIMITED` and `LOOP_SUSPECTED` also put the conversation in front of the operator, and `LOOP_SUSPECTED` pauses it;
  - `DECLINE{code}` and `HANDOFF{reason}` are recorded; `HANDOFF` pauses with the handoff reason and raises `HANDOFF` attention.
- **`operator-send`**:
  - it pauses the conversation first (`OPERATOR_REPLY`, and a cancel job for the pending AI turns), then writes the OPERATOR turn;
  - a refusal aborts the whole unit of work, so nothing is written (`CONV_POLICY_REFUSED`).
- **Dispatch (job)**:
  - it sends `ChannelSendCommand` with key `<turnId>:<attemptNo>` and `notAfter = now + SEND_NOT_AFTER_MS[kind]`;
  - when the bus is unreachable it retries the same key (2 s doubling to 30 s) for as long as the job is younger than the channel's `maxSettleMs`; after that the reconciler takes over;
  - a non-retriable bus error settles the turn `FAILED{GATEWAY_REJECTED}`;
  - the reply's ledger ref and the `sendRequestedAt` hop stamp are recorded for this attempt even when the channel's `send-settled` was applied first (a channel may publish it before its reply arrives).
- **Settle**:
  - `classifySettlement` maps the channel outcome;
  - `FAILED{retriable:true}` keeps the turn `PENDING` with `attemptNo + 1` and `retryAt = dbNow + max(SEND_RETRY_DELAYS_MS[attemptNo - 1], retryAfterMs)` (job `conversation.retry-send`, dedupe key `retry:<turnId>`, `onDuplicate: 'replace'`);
  - after 3 retries, or on a non-retriable failure, the turn is final `FAILED`: `SEND_FAILED{code}` on the trigger and `SEND_FAILED` attention;
  - `UNCONFIRMED` is final, never retried, with attention `UNCONFIRMED`;
  - `turn-settled` is published only for a final outcome;
  - the `conversation.turn-settled` hop mark (spec §6.3 "Hop işaretleri", §8.4) is produced by `finalize`, the one function that writes a turn's final outcome, and published after that transaction commits. Every settle path (the `send-settled` event, the dispatch reply, a gateway rejection, a refused retry, the reconciler, `cancel-pending-ai`) opens its transaction on `SettleOutboundTurnUseCase.uow`, and `finalize` throws in any other transaction, so no path can skip the mark.
- **Retry (job)**: it re-runs SendTurn step 1 under the locks; the policy is evaluated again. The finalize happens first, so a refused retry ends the turn `FAILED{<policy code>}` before the side effects run.
- **Delivery failure**: `SENT → DELIVERY_FAILED` on a hard bounce, `DELIVERY_FAILED{code}` on the trigger, attention, and no second `turn-settled`.
- **Reconciler (ticker)**:
  - for each `PENDING` attempt older than its channel's `maxSettleMs` it asks `sendStatus`;
  - it applies a settled answer;
  - for a turn the channel never saw, it sends `cancel(turnId)` first and fails the turn `NEVER_ARRIVED` only when the channel answered that it dropped or tombstoned it; a cancel with no answer leaves the turn `PENDING` for the next tick (the command may still land and run), and a command that landed in between is settled from the cancel reply's status;
  - it re-enqueues overdue retries (C07-1 `retryOverdue`);
  - it never decides on its own.

- [ ] **Step 1: Write the failing test**

`v2/services/conversation/src/application/use-cases/send-turn.use-case.spec.ts`:

```ts
import { err, ok } from '@jeeta/kernel';
import { DEFAULT_AI_NOTICE_TEXT, sendAttemptKey, type AppError } from '@jeeta/contracts';
import {
  EMAIL_ACCOUNT, PRIVACY_URL, PROBE_ADDRESS, T, WA_ACCOUNT, agentCtx, dispatchAll, memoryWorld, proposal, runJobs, triggered, type MemoryWorld,
} from '../../../test/support/memory-world';

let w: MemoryWorld;
beforeEach(async () => {
  w = memoryWorld();
  await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' });
});
const outbound = () => [...w.db.s.turns.values()].filter((t) => t.direction === 'OUTBOUND');
const settle = (turnId: string, attemptNo: number, outcome: Parameters<MemoryWorld['uc']['settle']['execute']>[0]['outcome']) =>
  w.uc.settle.execute({ turnId, attemptNo, outcome, promotedFrom: null }, w.eventCtx());

describe('SendTurn — propose-reply → dispatch → settle (spec §7.3 "Çıkış", §7.4)', () => {
  it('accepts a REPLY: PENDING turn with the AI notice, dispatch job, command with <turnId>:<attemptNo> and notAfter', async () => {
    const t = await triggered(w);
    const v = await w.uc.proposeReply.execute(proposal(w, t, 'Fiyat listemiz ekte.  \n'), agentCtx(w));
    expect(v).toMatchObject({ ok: true, value: { verdict: 'ACCEPTED' } });
    const turn = outbound()[0]!;
    expect(turn).toMatchObject({ author: 'AI', status: 'PENDING', attemptNo: 1, replyToTurnId: t.turnId, externalMessageId: `out:${turn.id}` });
    expect(turn.text).toBe(`Fiyat listemiz ekte.\n\n${DEFAULT_AI_NOTICE_TEXT}\n${PRIVACY_URL}`);   // trailing space trimmed, notice (with the privacy link) once
    expect(await dispatchAll(w)).toBe(1);
    const cmd = w.gateways.email.sends[0]!;
    expect(cmd).toMatchObject({ turnId: turn.id, attemptNo: 1, author: 'AI', recipient: { kind: 'EMAIL', value: 'customer@example.com' } });
    expect(Date.parse(cmd.notAfter) - w.clock.wallNow().getTime()).toBe(120_000);
    expect(sendAttemptKey(cmd.turnId, cmd.attemptNo)).toBe(`${turn.id}:1`);
    expect(w.db.s.turns.get(turn.id)).toMatchObject({ gatewayRefKind: 'outbound_mail', externalMessageId: `${turn.id}@example.com` });
    expect(w.hops.marks.map((m) => m.hop)).toContain('conversation.send-requested');
  });

  it('returns the stored verdict for the same attemptId and rejects a lower epoch with STALE_EPOCH', async () => {
    const t = await triggered(w);
    const p = proposal(w, t, 'Merhaba', 2);
    const first = await w.uc.proposeReply.execute(p, agentCtx(w));
    expect(await w.uc.proposeReply.execute(p, agentCtx(w))).toEqual(first);
    expect(await w.uc.proposeReply.execute({ ...p, epoch: 1 }, agentCtx(w))).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'STALE_EPOCH' } });
    expect(outbound()).toHaveLength(1);
  });

  it('rejects a proposal for an older trigger with STALE and records the reason on that trigger', async () => {
    const a = await triggered(w, 'Birinci');
    await triggered(w, 'İkinci');
    expect(await w.uc.proposeReply.execute(proposal(w, a, 'Yanıt'), agentCtx(w))).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'STALE' } });
    expect(w.db.s.turns.get(a.turnId)).toMatchObject({ noReplyReason: 'STALE' });
  });

  it('records DECLINE{code} and HANDOFF{reason} (pause + attention) as RECORDED', async () => {
    const t = await triggered(w);
    const r = await w.uc.proposeReply.execute({ ...proposal(w, t, 'x'), decision: { kind: 'HANDOFF', reason: 'MODEL_HANDOFF' } }, agentCtx(w));
    expect(r).toEqual({ ok: true, value: { verdict: 'RECORDED' } });
    expect(w.db.s.conversations.get(t.conversationId)).toMatchObject({ aiPaused: true, pauseReason: 'MODEL_HANDOFF', attentionKind: 'HANDOFF' });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'HANDOFF', noReplyCode: 'MODEL_HANDOFF' });
  });

  it('settles SENT once and publishes turn-settled only for the final outcome', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    await dispatchAll(w);
    const id = outbound()[0]!.id;
    await settle(id, 1, { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() });
    await settle(id, 1, { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() });
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'SENT' });
    expect(w.db.ofType('conversation.turn-settled')).toHaveLength(1);
    expect(w.db.ofType('conversation.turn-settled')[0]?.data).toMatchObject({ status: 'SENT', author: 'AI', attemptNo: 1 });
  });

  it('retries a retriable failure itself: PENDING, attempt 2 after max(30 s, retryAfterMs), same ledger row', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    await dispatchAll(w);
    const id = outbound()[0]!.id;
    await settle(id, 1, { status: 'FAILED', retriable: true, code: 'RATE_LIMITED', retryAfterMs: 45_000, detail: null });
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'PENDING', attemptNo: 2 });
    expect(w.db.ofType('conversation.turn-settled')).toHaveLength(0);
    const retry = w.db.pendingJobs('conversation.retry-send')[0]!;
    expect(retry.runAt.getTime() - w.clock.wallNow().getTime()).toBe(45_000);
    await w.clock.advance(45_000);
    await runJobs(w, 'conversation.retry-send', (p) => w.uc.retry.execute(p['turnId'] as string, w.ctx()));
    await dispatchAll(w);
    expect(w.gateways.email.sends.map((s) => [s.turnId, s.attemptNo])).toEqual([[id, 1], [id, 2]]);
  });

  it('gives up after 3 retries with a final FAILED, SEND_FAILED on the trigger and attention', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    for (let n = 1; n <= 4; n++) {
      await settle(id, n, { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null });
      await w.clock.advance(600_000);
      await runJobs(w, 'conversation.retry-send', (p) => w.uc.retry.execute(p['turnId'] as string, w.ctx()));
    }
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', attemptNo: 4, outcomeCode: 'TRANSIENT' });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'SEND_FAILED', noReplyCode: 'TRANSIENT' });
    expect(w.db.s.conversations.get(t.conversationId)).toMatchObject({ attentionKind: 'SEND_FAILED' });
  });

  it('re-evaluates the policy before a retry: a takeover during the wait ends it FAILED{PAUSED}', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    await settle(id, 1, { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null });
    w.db.s.conversations.get(t.conversationId)!.aiPaused = true;
    await w.clock.advance(30_000);
    await runJobs(w, 'conversation.retry-send', (p) => w.uc.retry.execute(p['turnId'] as string, w.ctx()));
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'PAUSED' });
    expect(w.gateways.email.sends).toHaveLength(0);
  });

  it('records a HARD bounce as DELIVERY_FAILED without a second turn-settled', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    await settle(id, 1, { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() });
    await w.uc.deliveryFailure.execute({ mailboxId: EMAIL_ACCOUNT, reportItemId: w.ids.next(), outboundMailId: id, conversationId: t.conversationId, turnId: id, kind: 'HARD', dsnStatus: '5.1.1', suppressed: true }, w.eventCtx());
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'DELIVERY_FAILED' });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'DELIVERY_FAILED', noReplyCode: '5.1.1' });
    expect(w.db.ofType('conversation.turn-settled')).toHaveLength(1);
  });

  it('the reconciler asks send-status after maxSettleMs, cancels a turn the channel never saw and fails it NEVER_ARRIVED', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    await w.clock.advance(119_000);
    expect((await w.uc.reconcile.execute(w.ctx())).asked).toBe(0);
    await w.clock.advance(2_000);
    expect(await w.uc.reconcile.execute(w.ctx())).toMatchObject({ asked: 1, neverArrived: 1 });
    expect(w.gateways.email.cancels).toEqual([id]);
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'NEVER_ARRIVED' });
    expect(w.gateways.email.sends).toHaveLength(0);                                      // it never re-dispatches
  });

  it('the operator reply pauses first, needs an inbound turn, and a refusal writes nothing', async () => {
    const t = await triggered(w);
    const ok1 = await w.uc.operatorSend.execute({ conversationId: t.conversationId, text: 'Ben yazıyorum' }, w.operator());
    expect(ok1).toMatchObject({ ok: true, value: { pausedNow: true, turn: { author: 'OPERATOR', status: 'PENDING' } } });
    expect(w.db.s.conversations.get(t.conversationId)).toMatchObject({ aiPaused: true, pauseReason: 'OPERATOR_REPLY' });
    const before = w.db.snapshot();
    const tooLong = await w.uc.operatorSend.execute({ conversationId: t.conversationId, text: 'x'.repeat(20_001) }, w.operator());
    expect(tooLong).toMatchObject({ ok: false, error: { code: 'CONV_POLICY_REFUSED', details: { code: 'TEXT_TOO_LONG' } } });
    expect(w.db.s.turns.size).toBe(before.turns.size);
  });

  it('keeps the dispatch stamp and ledger ref when the channel settles before its reply arrives', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    const queued = w.gateways.email.nextSend;
    w.gateways.email.send = async (c) => {                           // send-settled is applied before the command's reply
      await settle(c.turnId, c.attemptNo, { status: 'SENT', externalMessageId: `${c.turnId}@example.com`, sentAt: w.clock.wallNowIso() });
      return queued(c);
    };
    await dispatchAll(w);
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'SENT', gatewayRefKind: 'outbound_mail', externalMessageId: `${id}@example.com` });
    expect(w.db.s.turns.get(id)!.sendRequestedAt).not.toBeNull();
  });

  it('the reconciler never fails a turn whose cancel-send got no answer: no tombstone, no NEVER_ARRIVED', async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    w.gateways.email.nextCancel = () => err<AppError>({ code: 'COMMON_TIMEOUT', message: 'no reply', retriable: true });
    await w.clock.advance(121_000);
    expect(await w.uc.reconcile.execute(w.ctx())).toMatchObject({ asked: 1, neverArrived: 0 });
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'PENDING' });               // the command may still land and run
    w.gateways.email.nextCancel = (turnId) => ok({ cancelled: true, status: { turnId, attemptNo: null, ledgerRef: null, phase: 'SETTLED', tombstoned: true,
      outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, externalMessageId: null } });
    expect(await w.uc.reconcile.execute(w.ctx())).toMatchObject({ asked: 1, neverArrived: 1 });
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'NEVER_ARRIVED' });
  });
});

/** spec §6.3 "Hop işaretleri", §8.4: one conversation.turn-settled mark per final settle, whichever path settled it. */
describe('SendTurn — the turn-settled hop mark on every settle path (spec §6.3, §8.4)', () => {
  const settledMarks = () => w.hops.marks.filter((m) => m.hop === 'conversation.turn-settled');
  const pendingAi = async () => {
    const t = await triggered(w);
    await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w));
    const id = outbound()[0]!.id;
    return { t, id, correlationId: w.db.s.turns.get(id)!.correlationId };
  };

  it('the send-settled event: one mark with the turn\'s correlationId, none for the duplicate', async () => {
    const { id, correlationId } = await pendingAi();
    await dispatchAll(w);
    await settle(id, 1, { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() });
    await settle(id, 1, { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() });
    expect(settledMarks()).toEqual([expect.objectContaining({ hop: 'conversation.turn-settled', turnId: id, correlationId, service: 'conversation' })]);
  });

  it('the reconciler\'s NEVER_ARRIVED: one mark with the turn\'s correlationId', async () => {
    const { id, correlationId } = await pendingAi();
    await w.clock.advance(121_000);
    expect(await w.uc.reconcile.execute(w.ctx())).toMatchObject({ neverArrived: 1 });
    expect(settledMarks()).toEqual([expect.objectContaining({ turnId: id, correlationId })]);
  });

  it('the dispatch reply that is already SETTLED (a channel gate refusal): one mark, beside the send-requested mark', async () => {
    const { id, correlationId } = await pendingAi();
    w.gateways.email.nextSend = (c) => ok({ turnId: c.turnId, attemptNo: c.attemptNo, ledgerRef: { kind: 'outbound_mail', id: c.turnId }, phase: 'SETTLED',
      tombstoned: false, outcome: { status: 'FAILED', retriable: false, code: 'SUPPRESSED', retryAfterMs: null, detail: null }, externalMessageId: null });
    await dispatchAll(w);
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'SUPPRESSED' });
    expect(settledMarks()).toEqual([expect.objectContaining({ turnId: id, correlationId })]);
    expect(w.hops.marks.filter((m) => m.turnId === id).map((m) => m.hop).sort()).toEqual(['conversation.send-requested', 'conversation.turn-settled']);
  });

  it('a non-retriable bus error (GATEWAY_REJECTED): one mark', async () => {
    const { id, correlationId } = await pendingAi();
    w.gateways.email.nextSend = () => err<AppError>({ code: 'COMMON_VALIDATION_FAILED', message: 'refused', retriable: false });
    await dispatchAll(w);
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'GATEWAY_REJECTED' });
    expect(settledMarks()).toEqual([expect.objectContaining({ turnId: id, correlationId })]);
  });

  it('a retry refused by the policy (FAILED{PAUSED}): no mark for the retriable failure, one for the final one', async () => {
    const { t, id, correlationId } = await pendingAi();
    await settle(id, 1, { status: 'FAILED', retriable: true, code: 'TRANSIENT', retryAfterMs: null, detail: null });
    expect(settledMarks()).toHaveLength(0);
    w.db.s.conversations.get(t.conversationId)!.aiPaused = true;
    await w.clock.advance(30_000);
    await runJobs(w, 'conversation.retry-send', (p) => w.uc.retry.execute(p['turnId'] as string, w.ctx()));
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'FAILED', outcomeCode: 'PAUSED' });
    expect(settledMarks()).toEqual([expect.objectContaining({ turnId: id, correlationId })]);
  });

  it('finalize refuses a transaction that was not opened on SettleOutboundTurnUseCase.uow', async () => {
    const { id } = await pendingAi();
    const out = w.deps.uow.run((tx) => w.uc.settle.applyInTx(tx, w.ctx(), { turnId: id, attemptNo: 1, outcome: { status: 'SENT', externalMessageId: `${id}@example.com`, sentAt: w.clock.wallNowIso() }, promotedFrom: null }));
    await expect(out).rejects.toThrow('finalize outside SettleOutboundTurnUseCase.uow');
    expect(w.db.s.turns.get(id)).toMatchObject({ status: 'PENDING' });
    expect(settledMarks()).toHaveLength(0);
  });
});

/** The guard rails ReplyPolicy applies on the way out (spec §7.3 step 2, §10.3), through the real entries. */
describe('SendTurn — ReplyPolicy guard rails (spec §7.3, §10.3)', () => {
  const waTrigger = async (text: string) => {
    const r = await w.uc.ingest.execute(w.waIn(text), w.eventCtx('conversation--phone'));
    if (!r.ok) throw new Error(r.error.code);
    const conv = [...w.db.s.conversations.values()].find((c) => c.lastInboundTurnId === r.value.turnId)!;
    return { turnId: r.value.turnId, conversationId: conv.id };
  };

  it('hard caps: the 7th AI reply within an hour of one conversation is REJECTED{RATE_LIMITED}, CONV_HOUR on the trigger, attention', async () => {
    await w.account(WA_ACCOUNT, 'WHATSAPP', 'phone', { kind: 'PHONE_E164', value: '+447700900999' });
    const verdicts: string[] = [];
    let last = { turnId: '', conversationId: '' };
    for (let i = 0; i < 7; i++) {                              // distinct texts: LoopGuard rule (a) stays quiet
      last = await waTrigger(`Soru ${i}`);
      const v = await w.uc.proposeReply.execute(proposal(w, last, `Yanıt ${i}`), agentCtx(w));
      if (!v.ok) throw new Error(v.error.code);
      verdicts.push(v.value.verdict === 'REJECTED' ? `REJECTED:${v.value.code}` : v.value.verdict);
      await w.clock.advance(60_000);
    }
    expect(verdicts).toEqual([...Array<string>(6).fill('ACCEPTED'), 'REJECTED:RATE_LIMITED']);
    expect(w.db.s.turns.get(last.turnId)).toMatchObject({ noReplyReason: 'RATE_LIMITED', noReplyCode: 'CONV_HOUR' });
    expect(w.db.s.conversations.get(last.conversationId)).toMatchObject({ attentionKind: 'RATE_LIMITED', attentionCode: 'CONV_HOUR', aiPaused: false });
  });

  it('TOO_LATE for the AI after the channel\'s max reply delay; reply-first closes the operator too 24 h after the customer wrote', async () => {
    await w.account(WA_ACCOUNT, 'WHATSAPP', 'phone', { kind: 'PHONE_E164', value: '+447700900999' });
    const t = await waTrigger('Merhaba');
    await w.clock.advance(3_600_000);                          // WhatsApp max reply delay (1 h)
    expect(await w.uc.proposeReply.execute(proposal(w, t, 'Geç yanıt'), agentCtx(w))).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'TOO_LATE' } });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'TOO_LATE' });
    await w.clock.advance(82_800_001);                         // 24 h + 1 ms after the customer's message
    expect(await w.uc.operatorSend.execute({ conversationId: t.conversationId, text: 'Merhaba' }, w.operator()))
      .toMatchObject({ ok: false, error: { code: 'CONV_POLICY_REFUSED', details: { code: 'REPLY_WINDOW_CLOSED' } } });
  });

  it('notice appendix: on the first AI reply, again after 24 h of silence, not in between; an operator-first conversation gets the privacy link only', async () => {
    Object.assign(w.db.s.settings.get(T)!, { aiNoticeText: 'AI yazdı.', privacyNoticeUrl: 'https://example.com/kvkk' });
    const a = await triggered(w, 'Birinci soru');
    await w.uc.proposeReply.execute(proposal(w, a, 'Yanıt 1'), agentCtx(w));
    await w.clock.advance(60_000);
    const b = await triggered(w, 'İkinci soru');
    await w.uc.proposeReply.execute(proposal(w, b, 'Yanıt 2'), agentCtx(w));
    await w.clock.advance(86_400_001);
    const c = await triggered(w, 'Üçüncü soru');
    await w.uc.proposeReply.execute(proposal(w, c, 'Yanıt 3'), agentCtx(w));
    expect([...w.db.s.turns.values()].filter((x) => x.author === 'AI').map((x) => x.text)).toEqual([
      'Yanıt 1\n\nAI yazdı.\nhttps://example.com/kvkk', 'Yanıt 2', 'Yanıt 3\n\nAI yazdı.\nhttps://example.com/kvkk',
    ]);
    const o = await triggered(w, 'Merhaba', 'other@example.com');
    expect(await w.uc.operatorSend.execute({ conversationId: o.conversationId, text: 'Ben yazıyorum' }, w.operator()))
      .toMatchObject({ ok: true, value: { turn: { text: 'Ben yazıyorum\n\nhttps://example.com/kvkk' } } });
  });

  it('a second proposal for a trigger that already has a live answer is REJECTED{STALE} and leaves the trigger alone (C07-4)', async () => {
    const t = await triggered(w);
    expect(await w.uc.proposeReply.execute(proposal(w, t, 'Bir'), agentCtx(w))).toMatchObject({ ok: true, value: { verdict: 'ACCEPTED' } });
    expect(await w.uc.proposeReply.execute(proposal(w, t, 'İki'), agentCtx(w))).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'STALE' } });
    expect(outbound()).toHaveLength(1);                         // without C07-4 the second insert hits turns_one_ai_reply
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: null });
  });

  it('KVKK gate (spec §7.3 "KVKK kapısı", C07-10): a declaration cleared after ingest refuses the AI reply; a probe and the operator are not gated', async () => {
    w = memoryWorld();                                          // the default world: the gate is open at ingest
    await w.account(EMAIL_ACCOUNT, 'EMAIL', 'smtp-imap', { kind: 'EMAIL', value: 'biz@example.com' }, PROBE_ADDRESS);
    const t = await triggered(w);
    const p = await triggered(w, 'PROBE', PROBE_ADDRESS.value);
    Object.assign(w.db.s.settings.get(T)!, { kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });   // set-notice-settings {kvkkTransferConfirmed:false}
    expect(await w.uc.proposeReply.execute(proposal(w, t, 'Yanıt'), agentCtx(w))).toEqual({ ok: true, value: { verdict: 'REJECTED', code: 'KVKK_NOT_CONFIRMED' } });
    expect(w.db.s.turns.get(t.turnId)).toMatchObject({ noReplyReason: 'AUTOMATION_SUPPRESSED', noReplyCode: 'KVKK_NOT_CONFIRMED' });
    expect(w.db.s.conversations.get(t.conversationId)).toMatchObject({ attentionKind: 'SUPPRESSED_INBOUND', attentionCode: 'KVKK_NOT_CONFIRMED', aiPaused: false });
    expect(await w.uc.proposeReply.execute(proposal(w, p, 'PROBE yanıt'), agentCtx(w))).toMatchObject({ ok: true, value: { verdict: 'ACCEPTED' } });
    expect(await w.uc.operatorSend.execute({ conversationId: t.conversationId, text: 'Ben yazıyorum' }, w.operator()))
      .toMatchObject({ ok: true, value: { turn: { author: 'OPERATOR', status: 'PENDING' } } });
  });
});
```


- [ ] **Step 2: Run it and see it fail**

Append this to `v2/services/conversation/test/support/memory-world.ts`, below `runJobs`:

```ts
export const dispatchAll = (w: MemoryWorld) => runJobs(w, 'conversation.dispatch-send', (p) =>
  w.uc.dispatch.execute({ turnId: p['turnId'] as string, attemptNo: p['attemptNo'] as number, attempts: 1, firstTriedAt: w.clock.wallNow() }, w.ctx()));
```

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application/use-cases/send-turn`
Expected: FAIL. `Property 'dispatch' does not exist on type` is reported by `pnpm typecheck`; Jest itself fails with `TypeError: Cannot read properties of undefined (reading 'execute')` in the first test.

- [ ] **Step 3: Implement**

`v2/services/conversation/src/application/use-cases/settle-outbound-turn.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import {
  classifySettlement, type AppError, type NoReplyReason, type SendOutcome, type SettleOutcome, type TurnView,
} from '@jeeta/contracts';
import type { CommandKey, DedupeKey, TxHandle, UnitOfWork, UowOutcome } from '@jeeta/persistence';
import { JOB, hop, raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import { emit } from '../emit';
import type { ConversationRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { runEvent } from '../uow';

export type SettleOutboundTurnDeps = Pick<ConversationDeps,
  'uow' | 'turns' | 'conversations' | 'jobs' | 'events' | 'audit' | 'ids' | 'clock' | 'hops'>;
export interface SettleInput { turnId: string; attemptNo: number; outcome: SendOutcome; promotedFrom: 'UNCONFIRMED' | null }
export type SettleResult = { kind: 'settled'; turn: TurnView } | { kind: 'retry' } | { kind: 'ignored' };

/** The unit of work of every transaction that can settle a turn (spec §6.3 "Hop işaretleri", §8.4): it opens the
 *  transaction through the service's UnitOfWork and, only after a commit, publishes one conversation.turn-settled hop
 *  mark per turn that `finalize` settled inside it. A rolled-back or deduplicated transaction publishes none; a
 *  transaction the database retries starts with an empty list. */
class HopAfterCommitUnitOfWork implements UnitOfWork {
  constructor(private readonly inner: UnitOfWork, private readonly settledIn: WeakMap<TxHandle, TurnView[]>,
    private readonly publish: (turn: TurnView) => void) {}

  async run<T>(fn: (tx: TxHandle) => Promise<T>, opts?: {
    dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown };
  }): Promise<UowOutcome<T>> {
    let settled: TurnView[] = [];
    const out = await this.inner.run((tx) => {
      settled = [];
      this.settledIn.set(tx, settled);
      return fn(tx);
    }, opts);
    if (out.kind === 'ran') for (const turn of settled) this.publish(turn);
    return out;
  }
}

/** A final state decided inside the conversation (cancellation, NEVER_ARRIVED, GATEWAY_REJECTED): never retriable. */
export const localFailure = (code: 'CANCELLED' | 'NEVER_ARRIVED' | 'GATEWAY_REJECTED'): SendOutcome =>
  ({ status: 'FAILED', retriable: false, code, retryAfterMs: null, detail: null });

const toSettle = (o: SendOutcome): SettleOutcome =>
  o.status === 'SENT' ? { status: 'SENT' }
    : o.status === 'UNCONFIRMED' ? { status: 'UNCONFIRMED', code: o.code }
      : { status: 'FAILED', retriable: o.retriable, code: o.code, retryAfterMs: o.retryAfterMs };

/** SendTurn step 4 (spec §7.3): the channel's three-valued result for the turn's CURRENT attempt; retry is ours. */
export class SettleOutboundTurnUseCase {
  private readonly settledIn = new WeakMap<TxHandle, TurnView[]>();
  /** Every caller that can settle a turn (the send-settled consumer, the dispatch reply, the retry refusal, the
   *  reconciler, cancel-pending-ai) opens its transaction here, never on deps.uow: `finalize` refuses to run in any
   *  other transaction, so no settle path can skip the turn-settled hop mark. */
  readonly uow: UnitOfWork;
  constructor(private readonly deps: SettleOutboundTurnDeps) {
    this.uow = new HopAfterCommitUnitOfWork(deps.uow, this.settledIn, (turn) => hop(deps, 'conversation.turn-settled', turn));
  }

  /** mail.send-settled / phone.im-send-settled (consumer path, with the inbox claim). */
  async execute(input: SettleInput, ctx: UseCaseContext): Promise<Result<SettleResult | 'duplicate', AppError>> {
    const r = await runEvent(this.uow, ctx, (tx) => this.applyInTx(tx, ctx, input));
    return r.ok ? ok(r.value) : r;
  }

  async applyInTx(tx: TxHandle, ctx: UseCaseContext, input: SettleInput): Promise<SettleResult> {
    const d = this.deps;
    const first = await d.turns.get(tx, ctx.tenantId, input.turnId);
    if (first === null || first.direction !== 'OUTBOUND') return { kind: 'ignored' };
    const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, first.conversationId);   // S2: conversation first
    const turn = await d.turns.lockForUpdate(tx, ctx.tenantId, input.turnId);
    if (conv === null || turn === null) return { kind: 'ignored' };
    const dbNow = await d.conversations.dbNow(tx);
    if (input.promotedFrom === 'UNCONFIRMED') return this.promote(tx, ctx, conv, turn, input.outcome, dbNow);
    if (turn.status !== 'PENDING' || turn.attemptNo !== input.attemptNo) return { kind: 'ignored' };
    const cancelReason = await d.turns.cancelReasonOf(tx, ctx.tenantId, turn.id);
    const action = classifySettlement(toSettle(input.outcome), turn.attemptNo, cancelReason);
    if (action.kind === 'ignore') return { kind: 'ignored' };
    if (action.kind === 'retry') {
      const retryAt = new Date(dbNow.getTime() + action.delayMs);
      await d.turns.scheduleRetry(tx, ctx.tenantId, turn.id, action.nextAttemptNo, retryAt);
      await d.jobs.enqueue(tx, {
        tenantId: ctx.tenantId, kind: JOB.retry, runAt: retryAt, dedupKey: `retry:${turn.id}`, onDuplicate: 'replace',
        payload: { turnId: turn.id }, correlationId: turn.correlationId,
      });
      return { kind: 'retry' };
    }
    const o = input.outcome;
    const settled = await this.finalize(tx, ctx, conv, turn, {
      status: action.status, code: o.status === 'SENT' ? null : o.code, retriable: o.status === 'FAILED' ? o.retriable : null,
      detail: o.status === 'SENT' ? null : o.detail, externalMessageId: o.status === 'SENT' ? o.externalMessageId : null,
      noReply: action.noReply, attention: action.attention, at: dbNow,
    });
    return { kind: 'settled', turn: settled };
  }

  /** Step 6: the final outcome — the turn-settled event and the turn-settled hop mark are produced here only, once per
   *  turn; the mark is queued on this transaction and published by `this.uow` after the commit. */
  async finalize(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, turn: TurnView, f: {
    status: 'SENT' | 'UNCONFIRMED' | 'FAILED'; code: string | null; retriable: boolean | null; detail: string | null;
    externalMessageId: string | null; noReply: { reason: NoReplyReason; code: string | null } | null;
    attention: { kind: 'SEND_FAILED' | 'UNCONFIRMED'; code: string | null } | null; at: Date;
  }): Promise<TurnView> {
    const d = this.deps;
    const marks = this.settledIn.get(tx);
    if (marks === undefined) throw new Error('SettleOutboundTurnUseCase.finalize outside SettleOutboundTurnUseCase.uow (no hop mark)');
    await d.turns.settleFinal(tx, ctx.tenantId, turn.id, {
      status: f.status, code: f.code, retriable: f.retriable, detail: f.detail, externalMessageId: f.externalMessageId, at: f.at,
    });
    conv.lastAnswerTurnId = await d.conversations.recomputeAnswer(tx, ctx.tenantId, conv.id);
    if (f.noReply !== null && turn.replyToTurnId !== null) {
      await d.turns.writeNoReply(tx, ctx.tenantId, turn.replyToTurnId, { reason: f.noReply.reason, code: f.noReply.code, at: f.at });
    }
    if (f.attention !== null) await raiseAttention(d, tx, ctx, conv, f.attention.kind, f.attention.code, f.at);
    await emit(d, tx, ctx, 'conversation.turn-settled', {
      turnId: turn.id, conversationId: conv.id, channelAccountId: conv.channelAccountId, replyToTurnId: turn.replyToTurnId,
      author: turn.author as 'AI' | 'OPERATOR' | 'SYSTEM', status: f.status, code: f.code, attemptNo: turn.attemptNo,
      replyAttemptId: turn.replyAttemptId, settledAt: f.at.toISOString(), isProbe: conv.isProbe, probe: turn.probe,
    });
    marks.push(turn);
    return turn;
  }

  /** mail's single UNCONFIRMED → SENT promotion (contracts §4.3 "Settled"); no second turn-settled. */
  private async promote(tx: TxHandle, ctx: UseCaseContext, conv: ConversationRecord, turn: TurnView, o: SendOutcome,
    at: Date): Promise<SettleResult> {
    if (turn.status !== 'UNCONFIRMED' || o.status !== 'SENT') return { kind: 'ignored' };
    await this.deps.turns.promoteUnconfirmed(tx, ctx.tenantId, conv.channelAccountId, [turn.externalMessageId, o.externalMessageId], at);
    conv.lastAnswerTurnId = await this.deps.conversations.recomputeAnswer(tx, ctx.tenantId, conv.id);
    if (conv.attention?.kind === 'UNCONFIRMED') {
      await this.deps.conversations.setAttention(tx, ctx.tenantId, conv.id, null);
      conv.attention = null;
    }
    return { kind: 'ignored' };
  }
}
```


`v2/services/conversation/src/application/use-cases/dispatch-send.use-case.ts`:

```ts
import {
  SEND_NOT_AFTER_MS, channelImplementation, type ChannelSendCommand, type ChannelSendStatus, type TurnView,
} from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { hop } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { ChannelAccountRecord } from '../ports';
import type { UseCaseContext } from '../use-case-context';
import { localFailure, type SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

export type DispatchSendDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'conversations' | 'contacts' | 'accounts' | 'gateways' | 'clock' | 'hops'>;
export interface DispatchJob { turnId: string; attemptNo: number; attempts: number; firstTriedAt: Date }

/** Job conversation.dispatch-send — SendTurn step 3 (spec §7.3): the channel command with turnId, attemptNo,
 *  idempotencyKey <turnId>:<attemptNo> and notAfter; the reply is the ledger's current state. */
export class DispatchSendUseCase {
  constructor(private readonly deps: DispatchSendDeps, private readonly settle: SettleOutboundTurnUseCase) {}

  async execute(job: DispatchJob, ctx: UseCaseContext): Promise<JobResult> {
    const d = this.deps;
    const prep = await d.uow.run(async (tx) => {
      const turn = await d.turns.get(tx, ctx.tenantId, job.turnId);
      if (turn === null || turn.status !== 'PENDING' || turn.attemptNo !== job.attemptNo || turn.retryAt !== null) return null;
      const conv = await d.conversations.get(tx, ctx.tenantId, turn.conversationId);
      const account = await d.accounts.get(tx, ctx.tenantId, turn.channelAccountId);
      const contact = conv ? await d.contacts.get(tx, ctx.tenantId, conv.contactId) : null;
      const repliedTo = turn.replyToTurnId ? await d.turns.get(tx, ctx.tenantId, turn.replyToTurnId) : null;
      if (conv === null || account === null || contact === null || repliedTo === null) return null;
      const command: ChannelSendCommand = {
        account: { id: account.id, kind: account.kind, transport: account.transport, role: account.role },
        conversationId: conv.id, turnId: turn.id, attemptNo: turn.attemptNo, author: turn.author as 'AI' | 'OPERATOR' | 'SYSTEM',
        policyException: turn.policyException, recipient: contact.address, text: turn.text,
        replyToExternalMessageId: repliedTo.externalMessageId,
        notAfter: new Date(d.clock.wallNow().getTime() + SEND_NOT_AFTER_MS[account.kind]).toISOString(), probe: turn.probe,
      };
      return { turn, account, command };
    });
    if (prep.kind !== 'ran') return { kind: 'retry', error: `prepare: ${prep.kind}`, delayMs: 2000 };
    if (prep.value === null) return { kind: 'done' };
    const { turn, account, command } = prep.value;
    const gateway = d.gateways.get(account.kind, account.transport);
    if (gateway === null) return this.fail(turn, ctx);
    const res = await gateway.send(command, { correlationId: turn.correlationId, causationId: ctx.causationId });
    if (res.ok) {
      await this.applyReply(turn, res.value, ctx);
      hop(d, 'conversation.send-requested', turn);
      return { kind: 'done' };
    }
    if (res.error.code === 'COMMON_TIMEOUT' || res.error.code === 'BUS_UNAVAILABLE' || res.error.code === 'COMMON_DB_UNAVAILABLE') {
      return this.retryOrHandOver(job, account);
    }
    return this.fail(turn, ctx);                                   // a non-retriable bus error: final FAILED{GATEWAY_REJECTED}
  }

  /** "the same key (D50: 2 s doubling to 30 s) while younger than capabilities.maxSettleMs, then the reconciler". */
  private retryOrHandOver(job: DispatchJob, account: ChannelAccountRecord): JobResult {
    const budget = channelImplementation(account.kind, account.transport)?.capabilities.maxSettleMs ?? account.capabilities.maxSettleMs;
    if (this.deps.clock.wallNow().getTime() - job.firstTriedAt.getTime() >= budget) return { kind: 'done' };
    return { kind: 'retry', error: 'channel unreachable', delayMs: Math.min(2000 * 2 ** Math.max(0, job.attempts - 1), 30_000) };
  }

  private async applyReply(turn: TurnView, s: ChannelSendStatus, ctx: UseCaseContext): Promise<void> {
    const d = this.deps;
    await this.settle.uow.run(async (tx) => {                      // may settle: the hop mark follows the commit
      const at = await d.conversations.dbNow(tx);
      if (s.ledgerRef !== null) {
        await d.turns.markDispatched(tx, ctx.tenantId, turn.id, turn.attemptNo, { gatewayRef: s.ledgerRef, externalMessageId: s.externalMessageId, at });
      }
      if (s.phase === 'SETTLED' && s.outcome !== null) {              // a tombstone or a gate refusal publishes nothing later
        await this.settle.applyInTx(tx, ctx, { turnId: turn.id, attemptNo: s.attemptNo ?? turn.attemptNo, outcome: s.outcome, promotedFrom: null });
      }
    });
  }

  private async fail(turn: TurnView, ctx: UseCaseContext): Promise<JobResult> {
    await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, {
      turnId: turn.id, attemptNo: turn.attemptNo, outcome: localFailure('GATEWAY_REJECTED'), promotedFrom: null,
    }));
    return { kind: 'done' };
  }
}
```


`v2/services/conversation/src/application/use-cases/retry-send.use-case.ts`:

```ts
import { textLength } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { enqueueDispatch } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import type { SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';
import { WriteOutboundTurn, refusalNoReply } from './write-outbound-turn.use-case';

export type RetrySendDeps = Pick<ConversationDeps,
  'uow' | 'turns' | 'conversations' | 'contacts' | 'accounts' | 'settings' | 'jobs' | 'audit' | 'events' | 'ids' | 'clock' | 'rules'>;

/** Job conversation.retry-send at retryAt — SendTurn step 5: step 1 runs again (policy re-evaluated, S4 excludes this
 *  turn, the body is not rebuilt); the channel reuses its ledger row, so e-mail keeps one Message-ID. */
export class RetrySendUseCase {
  private readonly writer: WriteOutboundTurn;
  constructor(private readonly deps: RetrySendDeps, private readonly settle: SettleOutboundTurnUseCase) {
    this.writer = new WriteOutboundTurn(deps);
  }

  async execute(turnId: string, ctx: UseCaseContext): Promise<JobResult> {
    const d = this.deps;
    const out = await this.settle.uow.run(async (tx) => {          // a refusal finalizes: the hop mark follows the commit
      const first = await d.turns.get(tx, ctx.tenantId, turnId);
      if (first === null) return 'gone';
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, first.conversationId);
      const account = await d.accounts.lockForUpdate(tx, ctx.tenantId, first.channelAccountId);
      const turn = await d.turns.lockForUpdate(tx, ctx.tenantId, turnId);
      if (conv === null || account === null || turn === null || turn.status !== 'PENDING' || turn.retryAt === null) return 'gone';
      const contact = await d.contacts.get(tx, ctx.tenantId, conv.contactId);
      const trigger = turn.replyToTurnId ? await d.turns.get(tx, ctx.tenantId, turn.replyToTurnId) : null;
      if (contact === null) return 'gone';
      const settings = await d.settings.read(tx, ctx.tenantId, 'share');
      const dbNow = await d.conversations.dbNow(tx);
      const author = turn.author as 'AI' | 'OPERATOR' | 'SYSTEM';
      const length = textLength(turn.text);
      const verdict = await this.writer.policy(tx, ctx, {
        conv, account, contact, settings, dbNow, author, policyException: turn.policyException, trigger,
        bodyLength: length, finalLength: length, excludeTurnId: turn.id,
      });
      if (verdict.allowed) {
        await d.turns.clearRetry(tx, ctx.tenantId, turn.id);
        await enqueueDispatch(d, tx, ctx, turn.id, turn.attemptNo, dbNow);
        return 'dispatched';
      }
      // final FAILED first: while this turn is PENDING it answers the trigger and S7 would not write
      await this.settle.finalize(tx, ctx, conv, turn, {
        status: 'FAILED', code: verdict.code, retriable: false, detail: verdict.detail, externalMessageId: null,
        noReply: refusalNoReply(verdict.code, verdict.detail),
        attention: { kind: 'SEND_FAILED', code: verdict.code }, at: dbNow,
      });
      if (author === 'AI') await this.writer.aiRefusalSideEffects(tx, ctx, conv, verdict.code, verdict.detail, dbNow);
      return 'refused';
    });
    return out.kind === 'ran' ? { kind: 'done' } : { kind: 'retry', error: `retry-send: ${out.kind}` };
  }
}
```


`v2/services/conversation/src/application/use-cases/record-delivery-failure.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, EventData } from '@jeeta/contracts';
import { raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { runEvent } from '../uow';

export type RecordDeliveryFailureDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'conversations' | 'events' | 'jobs' | 'audit' | 'ids' | 'clock'>;

/** mail.bounce-recorded — SendTurn step 6: a HARD bounce of a SENT|UNCONFIRMED turn makes it DELIVERY_FAILED (no
 *  turn-settled; the trigger gets DELIVERY_FAILED{code}; the operator is told). A COMPLAINT changes no turn. */
export class RecordDeliveryFailureUseCase {
  constructor(private readonly deps: RecordDeliveryFailureDeps) {}

  async execute(b: EventData<'mail.bounce-recorded'>, ctx: UseCaseContext): Promise<Result<boolean | 'duplicate', AppError>> {
    const d = this.deps;
    return runEvent(d.uow, ctx, async (tx) => {
      if (b.kind !== 'HARD') return false;
      const first = await d.turns.get(tx, ctx.tenantId, b.turnId);
      if (first === null) return false;
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, first.conversationId);
      if (conv === null) return false;
      const at = await d.conversations.dbNow(tx);
      const code = b.dsnStatus ?? 'HARD_BOUNCE';
      if (!(await d.turns.markDeliveryFailed(tx, ctx.tenantId, b.turnId, code, at))) return false;
      conv.lastAnswerTurnId = await d.conversations.recomputeAnswer(tx, ctx.tenantId, conv.id);
      if (first.replyToTurnId) await d.turns.writeNoReply(tx, ctx.tenantId, first.replyToTurnId, { reason: 'DELIVERY_FAILED', code, at });
      await raiseAttention(d, tx, ctx, conv, 'DELIVERY_FAILED', code, at);
      return true;
    });
  }
}
```


`v2/services/conversation/src/application/use-cases/reconcile-sends.use-case.ts`:

```ts
import { channelImplementation } from '@jeeta/contracts';
import { JOB } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { localFailure, type SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

export type ReconcileSendsDeps = Pick<ConversationDeps, 'uow' | 'turns' | 'gateways' | 'jobs' | 'clock'>;
export interface ReconcileReport { asked: number; settled: number; neverArrived: number; retriesRequeued: number }

/** Ticker conversation.reconcile-sends — SendTurn step 7: it never decides alone and never re-dispatches. */
export class ReconcileSendsUseCase {
  constructor(private readonly deps: ReconcileSendsDeps, private readonly settle: SettleOutboundTurnUseCase) {}

  async execute(ctx: UseCaseContext): Promise<ReconcileReport> {
    const d = this.deps;
    const now = d.clock.wallNow();
    const report: ReconcileReport = { asked: 0, settled: 0, neverArrived: 0, retriesRequeued: 0 };
    const pending = await d.turns.pendingOutboundOlderThan(ctx.tenantId, new Date(now.getTime() - 120_000), 100);
    for (const p of pending) {
      const budget = channelImplementation(p.kind, p.transport)?.capabilities.maxSettleMs ?? 420_000;
      if (now.getTime() - p.lastDispatchAt.getTime() < budget) continue;
      const gateway = d.gateways.get(p.kind, p.transport);
      if (gateway === null) continue;
      report.asked++;
      const call = { correlationId: ctx.correlationId, causationId: null };
      const status = await gateway.sendStatus(p.turnId, call);
      if (!status.ok) continue;                                     // asked again next tick
      if (!status.value.found) {
        // Tombstone first (spec §7.3 step 7): only a channel that answered cancel-send can no longer send the turn.
        const c = await gateway.cancel(p.turnId, call);
        if (!c.ok) continue;                                        // no answer, outcome unknown: asked again next tick
        const cs = c.value.status;
        if (c.value.cancelled || cs.tombstoned) {
          await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, { turnId: p.turnId, attemptNo: p.attemptNo, outcome: localFailure('NEVER_ARRIVED'), promotedFrom: null }));
          report.neverArrived++;
        } else if (cs.phase === 'SETTLED' && cs.outcome !== null && (cs.attemptNo ?? p.attemptNo) === p.attemptNo) {
          const landed = cs.outcome;                                // the command arrived between the two calls and settled
          await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, { turnId: p.turnId, attemptNo: p.attemptNo, outcome: landed, promotedFrom: null }));
          report.settled++;
        }                                                           // arrived and past QUEUED: its own settlement decides
        continue;
      }
      const s = status.value.status;
      if (s.phase === 'SETTLED' && s.outcome !== null && (s.attemptNo ?? p.attemptNo) === p.attemptNo) {
        const outcome = s.outcome;
        await this.settle.uow.run((tx) => this.settle.applyInTx(tx, ctx, { turnId: p.turnId, attemptNo: p.attemptNo, outcome, promotedFrom: null }));
        report.settled++;
      }
    }
    for (const o of await d.turns.retryOverdue(ctx.tenantId, new Date(now.getTime() - 60_000), 100)) {
      const r = await d.jobs.enqueue(null, {
        tenantId: ctx.tenantId, kind: JOB.retry, runAt: now, dedupKey: `retry:${o.turnId}`, payload: { turnId: o.turnId },
      });
      if (!r.deduplicated) report.retriesRequeued++;
    }
    return report;
  }
}
```


`v2/services/conversation/src/application/use-cases/propose-reply.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, ConvProposeReplyRequest, ReplyVerdict } from '@jeeta/contracts';
import { appError } from '../app-error';
import { pauseConversation, raiseAttention } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { WriteOutboundTurn } from './write-outbound-turn.use-case';

export type ProposeReplyDeps = Pick<ConversationDeps,
  'uow' | 'turns' | 'conversations' | 'contacts' | 'accounts' | 'settings' | 'proposals' | 'jobs' | 'audit' | 'events' | 'ids'
  | 'clock' | 'rules' | 'hops'>;

/** v2.conversation.cmd.propose-reply (spec §7.4 "Karar tek komutla iletilir"; contracts §6.3(c) "propose-reply"):
 *  idempotency is the reply_proposals row (owning-row, D64), so a re-proposal with a higher epoch still reaches here. */
export class ProposeReplyUseCase {
  private readonly writer: WriteOutboundTurn;
  constructor(private readonly deps: ProposeReplyDeps) { this.writer = new WriteOutboundTurn(deps); }

  /** The hop mark conversation.send-requested is the dispatch job's (contracts §2.7: "channel command sent"), not this one's. */
  async execute(req: ConvProposeReplyRequest, ctx: UseCaseContext): Promise<Result<ReplyVerdict, AppError>> {
    const d = this.deps;
    const out = await d.uow.run(async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'propose-reply for an unknown conversation'));
      const account = await d.accounts.lockForUpdate(tx, ctx.tenantId, conv.channelAccountId);
      const settings = await d.settings.read(tx, ctx.tenantId, 'share');
      const stored = await d.proposals.lock(tx, ctx.tenantId, req.attemptId);
      if (stored !== null) {
        if (stored.conversationId !== req.conversationId || stored.triggerTurnId !== req.triggerTurnId || stored.aiGeneration !== req.aiGeneration) {
          throw new AbortUnitOfWork(appError('COMMON_IDEMPOTENCY_MISMATCH', 'same attemptId, another conversation, trigger or generation'));
        }
        if (req.epoch < stored.epoch) return { verdict: 'REJECTED', code: 'STALE_EPOCH' } satisfies ReplyVerdict;
        if (req.epoch > stored.epoch) await d.proposals.raiseEpoch(tx, ctx.tenantId, req.attemptId, req.epoch);
        return stored.verdict;
      }
      const trigger = await d.turns.get(tx, ctx.tenantId, req.triggerTurnId);
      const contact = await d.contacts.get(tx, ctx.tenantId, conv.contactId);
      if (trigger === null || trigger.conversationId !== conv.id || account === null || contact === null) {
        throw new AbortUnitOfWork(appError('CONV_TURN_NOT_FOUND', 'propose-reply for an unknown trigger turn'));
      }
      const dbNow = await d.conversations.dbNow(tx);
      let verdict: ReplyVerdict;
      const decision = req.decision;
      if (decision.kind === 'REPLY') {
        const w = await this.writer.write(tx, ctx, { conv, account, contact, settings, dbNow }, {
          author: 'AI', body: decision.text, trigger, policyException: null, replyAttemptId: req.attemptId,
          aiGeneration: req.aiGeneration, decidedAt: new Date(req.decidedAt),
        });
        if (w.ok) verdict = { verdict: 'ACCEPTED', turnId: w.turn.id };
        else {
          verdict = { verdict: 'REJECTED', code: w.code };
          await this.writer.applyAiRefusal(tx, ctx, conv, trigger.id, w.code, w.detail, dbNow);
        }
      } else if (decision.kind === 'DECLINE') {
        await d.turns.writeNoReply(tx, ctx.tenantId, trigger.id, { reason: 'DECLINE', code: decision.code, at: dbNow });
        verdict = { verdict: 'RECORDED' };
      } else {
        await pauseConversation(d, tx, ctx, conv, decision.reason, dbNow);
        await raiseAttention(d, tx, ctx, conv, 'HANDOFF', decision.reason, dbNow);
        await d.turns.writeNoReply(tx, ctx.tenantId, trigger.id, { reason: 'HANDOFF', code: decision.reason, at: dbNow });
        verdict = { verdict: 'RECORDED' };
      }
      await d.proposals.insert(tx, ctx.tenantId, {
        attemptId: req.attemptId, conversationId: conv.id, triggerTurnId: trigger.id, aiGeneration: req.aiGeneration,
        epoch: req.epoch, decision, verdict, decidedAt: new Date(req.decidedAt),
      });
      return verdict;
    });
    if (out.kind === 'aborted') return err(out.error as AppError);
    if (out.kind !== 'ran') return err(appError('COMMON_INTERNAL', `propose-reply: ${out.kind}`));
    return ok(out.value);
  }
}
```


`v2/services/conversation/src/application/use-cases/operator-send.use-case.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import { AbortUnitOfWork } from '@jeeta/persistence';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { appError } from '../app-error';
import { clearAttention, enqueueCancel, pauseConversation } from '../conversation-ops';
import type { ConversationDeps } from '../deps';
import type { UseCaseContext } from '../use-case-context';
import { runCommand } from '../uow';
import { WriteOutboundTurn } from './write-outbound-turn.use-case';

export type OperatorSendDeps = Pick<ConversationDeps,
  'uow' | 'turns' | 'conversations' | 'contacts' | 'accounts' | 'settings' | 'jobs' | 'audit' | 'events' | 'ids' | 'clock' | 'rules'>;
type Req = RpcRequest<'v2.conversation.cmd.operator-send'>;
type Res = RpcResponse<'v2.conversation.cmd.operator-send'>;

/** v2.conversation.cmd.operator-send: the operator's reply takes the same send lane; it pauses the AI first
 *  ("önce duraklatır, sonra gönderir"), clears attention, and never starts a conversation (spec §7.3, §8.3). */
export class OperatorSendUseCase {
  private readonly writer: WriteOutboundTurn;
  constructor(private readonly deps: OperatorSendDeps) { this.writer = new WriteOutboundTurn(deps); }

  async execute(req: Req, ctx: UseCaseContext): Promise<Result<Res, AppError>> {
    const d = this.deps;
    return runCommand(d.uow, ctx, async (tx) => {
      const conv = await d.conversations.lockForUpdate(tx, ctx.tenantId, req.conversationId);
      if (conv === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'operator-send for an unknown conversation'));
      if (conv.lastInboundTurnId === null) throw new AbortUnitOfWork(appError('CONV_NOTHING_TO_ANSWER', 'no inbound turn to answer'));
      const account = await d.accounts.lockForUpdate(tx, ctx.tenantId, conv.channelAccountId);
      const contact = await d.contacts.get(tx, ctx.tenantId, conv.contactId);
      const trigger = await d.turns.get(tx, ctx.tenantId, conv.lastInboundTurnId);
      if (account === null || contact === null || trigger === null) throw new AbortUnitOfWork(appError('CONV_CONVERSATION_NOT_FOUND', 'conversation rows missing'));
      const settings = await d.settings.read(tx, ctx.tenantId, 'share');
      const dbNow = await d.conversations.dbNow(tx);
      const pausedNow = await pauseConversation(d, tx, ctx, conv, 'OPERATOR_REPLY', dbNow);
      const w = await this.writer.write(tx, ctx, { conv, account, contact, settings, dbNow }, {
        author: 'OPERATOR', body: req.text, trigger, policyException: null, replyAttemptId: null, aiGeneration: null, decidedAt: null,
      });
      if (!w.ok) throw new AbortUnitOfWork(appError('CONV_POLICY_REFUSED', 'ReplyPolicy refused the operator reply', { code: w.code }));
      if (pausedNow) await enqueueCancel(d, tx, ctx, { scope: 'conversation', id: conv.id }, 'PAUSED', dbNow);
      await clearAttention(d, tx, ctx, conv);
      return { turn: w.turn, pausedNow };
    });
  }
}
```


Replace `index.ts` with:

`v2/services/conversation/src/application/use-cases/index.ts`:

```ts
import type { ConversationDeps } from '../deps';
import type { ConsumerLag } from '../ports';
import { CollectStatsUseCase } from './collect-stats.use-case';
import { DispatchSendUseCase } from './dispatch-send.use-case';
import { IngestInboundTurnUseCase } from './ingest-inbound-turn.use-case';
import { OperatorSendUseCase } from './operator-send.use-case';
import { ProjectChannelAccountUseCase } from './project-channel-account.use-case';
import { ProposeReplyUseCase } from './propose-reply.use-case';
import { ReconcileSendsUseCase } from './reconcile-sends.use-case';
import { RecordDeliveryFailureUseCase } from './record-delivery-failure.use-case';
import { RetrySendUseCase } from './retry-send.use-case';
import { SettleOutboundTurnUseCase } from './settle-outbound-turn.use-case';

/** Every use case of the service, built from one ConversationDeps (composition and tests share this). */
export function buildUseCases(deps: ConversationDeps, lag: ConsumerLag) {
  const project = new ProjectChannelAccountUseCase(deps);
  const settle = new SettleOutboundTurnUseCase(deps);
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
  };
}
export type ConversationUseCases = ReturnType<typeof buildUseCases>;
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/conversation exec jest --config jest.config.cjs src/application`
Expected: PASS, 3 suites (send-turn 24, ingest 15, stats 4 tests).

Run: `pnpm typecheck`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/conversation/src/application/use-cases v2/services/conversation/test/support/memory-world.ts
git commit -m "feat(v2-conversation): SendTurn lane with conversation-owned retries and the reconciler"
```
