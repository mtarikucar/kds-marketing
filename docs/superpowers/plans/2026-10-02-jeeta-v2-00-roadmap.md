# Jeeta v2 — Roadmap and Plan Index

> **For agentic workers:** this file is the index. It contains no tasks. Pick the next unfinished plan
> below, open it, and execute it with superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans. Finish a plan — including its final verification task — before starting
> a plan that depends on it.

**Goal:** build Jeeta v2 — seven hexagonal microservices on one always-on machine that hold e-mail,
Instagram DM and WhatsApp conversations end to end, supervise every hop each second, and prove the
loop with synthetic probes — without touching v1.

**Sources of truth**

| Document | Role |
|---|---|
| `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` | The design (Turkish). Decisions live here. It wins every conflict. |
| `docs/v2/contracts.md` | Exact shapes: subjects, payloads, tables, env vars, TCP ports, proven tool versions. Plans copy from it and never invent a contract. |
| `docs/v2/device-experiments.md` | Created by plan 05. Results of the on-device experiments; plans 11–13 branch on it. |
| `docs/v2/coverage-matrix.md` | Spec requirement → owning plan and task (465 rows); read it to find where a rule is implemented. |
| `docs/v2/executor-notes.md` | Residual cross-plan checks per plan; read the section for the plan you are about to execute. |
| `docs/reports/v2-reference/` | Local background only (v1 maps, research notes). **Never commit it**: the repository is public and the maps list unfixed weaknesses of the live v1 system. No plan requires it. |

## Plans

Thirty-seven plan files, 387 tasks, about 162,000 lines. Every plan was written by one agent and then reviewed and corrected in place by an independent agent; every writer built its plan's code in a scratch workspace and ran the tests it names, and every reviewer rebuilt it from the plan text. Plans longer than about 6,500 lines are split into part files that repeat the header; execute the parts in order. A plan's `Depends on` header names what must be finished first; its "Contract additions" section is historical — the shapes are already merged into `docs/v2/contracts.md`, and the executor verifies presence (`pnpm contracts:check`) instead of re-inserting them.

| # | Plan file(s) (`docs/superpowers/plans/2026-10-02-jeeta-v2-…`) | Tasks | Lines | Goal |
|---|---|---|---|---|
| 01a | `01a-foundation-workspace-libs.md` | 12 | 6,003 | Create the `v2/` pnpm workspace on the proven toolchain and build the five libraries every later plan imports — `@jeeta/kernel`, the complete `@jeeta/contracts` (generated from `docs/v2/contracts.md` and held to it by a parity… |
| 01b | `01b-foundation-bus-persistence-infra.md`<br>`01b-foundation-bus-persistence-infra-part-2.md`<br>`01b-foundation-bus-persistence-infra-part-3.md` | 19 | 12,331 | Build the libraries every v2 service stands on — the `MessageBus` port and its NATS adapter, the persistence ports and their Postgres adapters with reversible-migration tools, the platform (configuration, JSON logging,… |
| 01c | `01c-foundation-arch-testkit-ci.md` | 16 | 6,574 | Give every later v2 plan its test rigs (GreenMail, scripted LLM, scripted device doubles, the channel-gateway contract kit), the architecture-fitness detectors of the fourteen rules of spec §13.2 — each proven by a… |
| 02 | `02-auth-service.md`<br>`02-auth-service-part-2.md` | 22 | 8,207 | Build `v2/services/auth` — the hexagonal operator identity service: e-mail + password then mandatory TOTP through an opaque single-use challenge, EdDSA access tokens with every claim (`stepUpAt` included), rotating refresh… |
| 03 | `03-monitor-service.md`<br>`03-monitor-service-part-2.md`<br>`03-monitor-service-part-3.md` | 30 | 13,654 | Build `v2/services/monitor`, the always-on supervisor that knows every link's state each second, turns breakage into one incident instead of an alarm storm, alerts the operator memory-first through Telegram → ntfy →… |
| 04 | `04-gateway-console.md`<br>`04-gateway-console-part-2.md` | 24 | 11,274 | Build the only public edge of v2 — the `gateway` service (cookies, CSRF triple, Cloudflare Access check, local token verification, step-up enforcement, revocation set, REST → bus mapping, the one multiplexed SSE stream, the… |
| 05 | `05-phone-liveness-device-experiments.md`<br>`05-phone-liveness-device-experiments-part-2.md` | 29 | 10,088 | The USB phone is supervised from the host: three sandboxed systemd units run as user `jeeta-phone` (adb server, Appium, the `phone` service), and the `phone` service reports every second — on its NATS heartbeat and on… |
| 06 | `06-mail-service.md`<br>`06-mail-service-part-2.md`<br>`06-mail-service-part-3.md` | 23 | 13,315 | Build the `mail` service — mailbox connect/verify/pause/recover, the inbound line (one held IMAP connection per business mailbox, watcher state machine, NOOP proof, 60 s sweep, `SyncFolder`, `ExamineMessage`, dedup, identity… |
| 07 | `07-conversation-service.md`<br>`07-conversation-service-part-2.md` | 19 | 11,547 | Build `v2/services/conversation` — the single record of contacts, conversations and turns that ingests every channel's inbound turn, decides whether the AI may answer, owns `ReplyPolicy`, the send fence, the send retries,… |
| 08 | `08-agent-service.md`<br>`08-agent-service-part-2.md` | 21 | 10,178 | Build `services/agent`, the AI replier that turns every `conversation.turn-received` into exactly one leased, epoch-fenced `ReplyAttempt` and proposes a `REPLY`, `DECLINE{code}` or `HANDOFF{reason}` to the conversation service… |
| 09 | `09-email-end-to-end.md`<br>`09-email-end-to-end-part-2.md` | 20 | 8,919 | Make the e-mail conversation work and be proven end to end: the monitor's e-mail probe (its own SMTP/IMAP client as the customer, the signed marker, single- and three-turn runs, failure classes, the per-channel dead-man ping),… |
| 10 | `10-operations-baseline.md`<br>`10-operations-baseline-part-2.md` | 23 | 9,377 | Make the one always-on machine installable, releasable, updatable and recoverable without guesswork: a machine set-up runbook, the secrets layout with an age-encrypted offline package, a release job that builds every v2 image… |
| 11 | `11-phone-messaging-core.md`<br>`11-phone-messaging-core-part-2.md`<br>`11-phone-messaging-core-part-3.md`<br>`11-phone-messaging-core-part-4.md` | 48 | 19,102 | The `phone` service becomes a channel gateway: it reads every customer message of a logged-in messaging app from the notification dump once a second (outside the device lease), keeps them in the observation ledger with stable… |
| 12 | `12-instagram-dm.md`<br>`12-instagram-dm-part-2.md`<br>`12-instagram-dm-part-3.md` | 32 | 8,625 | The phone service answers Instagram direct messages on the owner's phone — customer messages read from the notification dump, replies typed after `TAP_INTENDED` into the chat opened from the inbox row that carried the message… |
| 13 | `13-whatsapp.md`<br>`13-whatsapp-part-2.md` | 23 | 6,472 | A customer's WhatsApp Business message is read from the phone's notifications, answered through WhatsApp Business by a fenced `wa.me` flow whose recipient is proven by number and whose delivery is proven by the bubble's tick,… |
| 14 | `14-hardening.md`<br>`14-hardening-part-2.md`<br>`14-hardening-part-3.md` | 26 | 6,636 | Make v2 survive a month alone: the phone's full recovery ladder (adb server restart, USB re-authorisation, USB port power cycle through the switchable hub, device reboot at most 3 a day) running by itself, a key rotation that… |

Dependencies (M1 = plans 01a–05, M2 = 06–10, M3 = 11–12, M4 = 13, M5 = 14):

```mermaid
flowchart LR
  P01a[01a workspace + libs] --> P01b[01b bus + persistence + infra]
  P01a --> P01c[01c arch + test rigs + CI]
  P01b --> P02[02 auth]
  P01b --> P03[03 monitor]
  P01c --> P02
  P01c --> P03
  P02 --> P04[04 gateway + console]
  P03 --> P04
  P03 --> P05[05 phone liveness + experiments]
  P04 -. risk acceptance .-> P05
  P01b --> P06[06 mail]
  P01c --> P06
  P06 --> P07[07 conversation]
  P07 --> P08[08 agent]
  P04 --> P09[09 e-mail end to end]
  P08 --> P09
  P09 --> P10[10 operations baseline]
  P05 --> P11[11 phone messaging core]
  P07 --> P11
  P11 --> P12[12 Instagram DM]
  P08 --> P12
  P11 --> P13[13 WhatsApp]
  P08 --> P13
  P10 --> P14[14 hardening]
  P12 --> P14
  P13 --> P14
```

Plans 02, 03 and 06 only need the foundation and may be executed in any order (or in parallel
worktrees). The table order is the recommended serial order: it follows the owner's priorities —
supervision backbone first, then e-mail, then Instagram, then WhatsApp.

## Milestones and their acceptance

| Milestone | After plans | Accepted when |
|---|---|---|
| **M1 — supervision backbone live** | 01a–05 | The console shows every hop and the phone each second. Stopping a container (without restart) turns it red in the console within 8 s. Killing a process 3 times in 10 minutes raises a Telegram `P1` within 60 s. Pulling the USB cable turns the phone red within 6 s. Powering the machine off makes the external heartbeat service alert within 2 minutes. |
| **M2 — e-mail conversation end to end** (owner's first priority) | 06–10 | A customer writes; the AI replies in the same thread with correct `In-Reply-To` / `References`; the operator takes over and in each of the three race conditions zero AI messages leave over 100 runs; the e-mail probe proves the loop on its cadence; at least one knowledge document was uploaded from the console; a backup was restored. **Before real customer traffic:** the KVKK items of the owner's list below. |
| **M3 — Instagram DM** (second priority) | 11–12 | Inbound DM detected (median ≤ 5 s), reply sent from the app with screen evidence, never twice and never to the wrong person; canary passed (100 probe turns, ≥ 99 %, zero wrong sends); probe proves the loop. |
| **M4 — WhatsApp** (third priority) | 13 | Same criteria on WhatsApp Business. |
| **M5 — ready for 24/7 operation** | 14 | Power-loss drill: everything healthy and a phone probe answered within 3 minutes with no human. Clean-machine drill from the external backup and the offline key. 72-hour soak test with no manual intervention. |

Success criteria B1–B8 of the spec (§3) are the detailed form of these rows; each plan's final
verification task names the criteria it proves.

## Rules for every plan execution

1. **v1 is untouched.** No file under `backend/`, `frontend/`, `desktop/`, no v1 workflow
   (`.github/workflows/{ci,deploy,cutover,release-desktop}.yml`) and no `docker-compose*.yml` of v1 is
   modified or deleted. Code taken from v1 is copied. Check before every merge:
   `git diff --stat main -- backend frontend desktop docker-compose.yml docker-compose.prod.yml` prints nothing.
2. **One branch per plan:** `feat/v2-<plan-slug>` (for example `feat/v2-06-mail-service`). Never commit
   on `main`.
3. **Commits:** plain conventional commits, scope `v2-<service>` (`feat(v2-mail): …`). No AI or Claude
   trailer, marker or co-author line — in commits, PR titles, PR bodies or branch names.
4. **Release tags never start with `v`.** v1's production deploy fires on `v*.*.*`. v2 tags are
   `jeeta2-<version>`.
5. **Migrations and seeds are reversible pairs** (`migration.sql` + `down.sql`), idempotent both ways,
   verified up → down → up against a real Postgres.
6. **The repository is public.** No secret, real phone number, real e-mail address, real customer
   message, real screenshot, UI dump or notification dump is ever committed or uploaded as a CI
   artefact. `docs/reports/v2-reference/` stays uncommitted.
7. **Exact version pins only**, as recorded in `docs/v2/contracts.md` ("Toolchain"). npm's `latest`
   tags point at versions this stack does not support.
8. **When reality disagrees with a plan:** stop, check the spec. If the spec is right, fix the code. If
   the spec is silent or wrong, bring it to the owner; after the decision update the spec first, then
   `contracts.md`, then the plan. A plan never quietly diverges.

## Decision gates

| Gate | When | What happens |
|---|---|---|
| Device experiments recorded | end of plan 05 | `docs/v2/device-experiments.md` states, per experiment, the result and the branch plans 11–13 take (for example: notification dump carries message text → primary inbound adapter; otherwise the contingency task). |
| Meta risk acceptance (spec §10.3) | before experiments 2–6 of plan 05 | Recorded by the owner in the console with step-up. Without it the phone service only reports device liveness. If the owner defers it, those experiments move to the start of plan 11 and M1 completes without them. |
| KVKK cross-border transfer + privacy notice (spec §10.4) | before the first real customer message (also for e-mail) | Owner's legal task. Until then only the probe accounts and test mailboxes talk to the AI. |
| Instagram ↔ WhatsApp order | after experiment 6 | If Instagram Lite cannot be driven, plans 12 and 13 swap; nothing else changes. |
| Official Meta API (spec §10.3) | any time | A recommendation that reopens an owner decision. Not part of these plans; if accepted, a separate plan is written. |

## What the owner provides

| What | Needed by |
|---|---|
| Always-on Linux machine (TPM), UPS | M1 |
| Android phone (Pixel 8a or newer recommended) and a USB hub with per-port power switching | M1 (plan 05) |
| Telegram bot, ntfy topic, healthchecks.io account, an independent account for alert e-mail | M1 |
| A domain (or sub-domain) separate from v1, Cloudflare Tunnel and Access | M1 (plan 04) |
| Written acceptance of the Meta terms risk | before the device experiments that touch the Meta apps |
| External backup repository (S3-compatible) and an encryption key kept offline | before M2 (plan 10) |
| Anthropic API key | M2 |
| Business mailbox (SMTP + IMAP password, detached from v1) and a probe mailbox at a different provider | M2 |
| KVKK: standard contract with the model provider, notification to the Board, privacy notice text | before the first real customer message |
| Second number for the probe (SIM/eSIM), Instagram probe account, two-step verification on all accounts | before M3 |

## Coverage and consistency

- `docs/v2/coverage-matrix.md` maps 465 requirements of the spec (every section, §1–§16 and Ek A) to the plan and task that owns each. At the time of the check 433 were covered, 26 partial, 2 missing and 4 deliberately deferred by the spec itself; every partial or missing row became a change to the owning plan in the last editing round.
- Every plan's interfaces (`Consumes` / `Produces`) were checked against the plan that produces them in two cross-plan passes; the shared contracts document was re-merged three times with the plans' "Contract additions" and mechanically re-verified after each merge (every TypeScript block type-checks, every Prisma schema validates, every migration set runs up → down → down → up on PostgreSQL 16, the publisher table and registries are consistent).
- `docs/v2/executor-notes.md` lists the residual cross-plan effects that were not folded back into a plan: what to check when a given plan lands. Read the section for the plan you are about to execute.

## How this programme was produced (so you know what to trust)

1. Eleven verified maps of the v1 subsystems and five research notes (local only, `docs/reports/v2-reference/`) grounded the design.
2. The spec was attacked by five independent critics, rewritten, re-checked for closure and consistency, and corrected again from the 81 problems the contracts writers reported.
3. The toolchain (TypeScript 6.0.3, NestJS 11.2.7, Prisma 7.10.0, pnpm 12.8.1, Node 24.21.0, NATS 2.15.0, PostgreSQL 16.15) was proven by building and running a walking skeleton; every version in the plans is an exact pin from that proof.
4. `docs/v2/contracts.md` (about 19,000 lines, 340+ recorded decisions) was reconciled section by section with the spec, then verified mechanically.
5. Each plan: writer → independent reviewer-fixer → cross-plan checks → fix passes. What could not be verified without the real machine, phone, provider accounts or legal paperwork is marked in the plan and in the executor notes.

## Deliberately not planned

Multi-tenant features; operators starting new conversations; CRM, campaigns, ads, social publishing,
telephony, billing, sites, courses, the MCP connector; migration of v1 data; official Meta API adapters;
OAuth (XOAUTH2) mail access; syncing the e-mail "Sent" folder; marketing messages; group chats; media
sending; Kubernetes; Redis; a separate metrics stack; iOS; any detection-evasion technique.
The extension points left open for them are listed in spec §16.
