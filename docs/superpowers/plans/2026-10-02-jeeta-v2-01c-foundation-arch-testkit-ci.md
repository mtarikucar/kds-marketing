# Jeeta v2 Foundation (01c): architecture rules, test rigs and CI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give every later v2 plan its test rigs (GreenMail, scripted LLM, scripted device doubles, the channel-gateway contract kit), the architecture-fitness detectors of the fourteen rules of spec §13.2 — each proven by a deliberately violating fixture, with a counted, empty exemption list — the test-data scanner and sanitiser of §10.6, and `.github/workflows/v2-ci.yml`, in which a missing piece of infrastructure fails a lane and never skips it.

**Architecture:** Everything a test needs lives in `@jeeta/test-kit` (plan 01a built its core; this plan adds the GreenMail rig, the scripted doubles, `describeChannelGatewayContract` proven against an in-memory channel and fifteen deliberately broken mutants, and the source-scanning helpers). The detectors live in a private workspace package `v2/tools/arch` (`pnpm arch:test`): each is a function of a directory laid out like `v2/`, run once on its fixture under `tools/arch/fixtures/` (it must fail) and once on `v2/` (it must pass); rules 1–4 stay dependency-cruiser and ESLint rules and are proven by running the real configuration on fixtures. CI is one separate workflow with six lanes sharing one composite set-up action; a Jest reporter in `jest.base.cjs` turns every skipped test into a failure, and an architecture test holds every `v2-*.yml` workflow to the `jeeta2-*` tag rule and the never-skip rule.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1 (corepack), TypeScript 6.0.3 (`strict`, `module: node20`, CommonJS output), zod 4.6.5, Jest 30.5.2 + @swc/jest 0.2.39, ESLint 10.11.0 + typescript-eslint 8.71.0, dependency-cruiser 18.5.0, pg 8.23.1, **new pins of this plan:** nodemailer 8.0.11, @types/nodemailer 7.0.11, imapflow 2.0.0, yaml 2.9.1 (all published more than 24 h before 2026-10-02; nodemailer, imapflow and @types/nodemailer are v1's proven versions, `backend/node_modules/*/package.json`); Docker images `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4` and (new) `greenmail/standalone:2.1.0@sha256:308685b99ad840f05bd2dee43f47f7956f876adbf396523f68166f078300cd29`; GitHub Actions `actions/checkout@v5`, `actions/setup-node@v5` (the versions v1's `.github/workflows/ci.yml` uses), runner `ubuntu-24.04`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §4.2 T14; §6.1 rules; §6.2 row `@jeeta/test-kit`; §7.3 "Kanal sözleşmesi" and "Gönderim çiti"; §7.2 "\Seen değişmez"; §10.6; §13 all — §13.1 layers and rules, §13.2 rules 1–14, §13.3 CI and the tag trap; Ek A row `@jeeta/test-kit`) and
`docs/v2/contracts.md` (§3.5 `loadConfig`, §3.8, §3.9, §4.3–§4.6, §6.0(a), §6.4(e) `LlmPort`, §6.5(e) device ports, §9.3, §9.5, §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md` (every task). `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` only for Tasks 11–16, through contracts §3.3–§3.5, §5, §9 and §11: Task 11's `pnpm arch` cruises `services/` (01b creates it), Tasks 12–14 run every detector on its template `services/hello` (migrations, env template `deploy/env/hello.env.example`, `HelloEnvSchema`), Task 15's `migration` and `compose-smoke` lanes run its migrations, `jeeta-migration-roundtrip` and `test:smoke`, Task 16 runs it all. Tasks 1–10 build only on plan 01a; they edit files plan 01b also edits (`pnpm-workspace.yaml`, the test kit's `package.json` and `LIB_EXTERNAL` row, `jest.base.cjs`), and each such step says how to treat 01b's version. The branch is cut from `main` after 01b is merged (the roadmap's serial order; 01b's header says 01c runs after it).

## Global Constraints

- Branch `feat/v2-01c-foundation-arch-testkit-ci`, cut from `main` after plans 01a and 01b are merged; never commit on `main`. Commits are plain conventional commits with scope `v2-test-kit`, `v2-arch` or `v2-ci` and carry **no** AI/Claude trailer, footer or marker.
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, `.github/workflows/{ci,deploy,cutover,release-desktop}.yml` or `docker-compose*.yml` changes (spec §5.2, B8). Code taken from v1 is copied, never imported. New files outside `v2/` are exactly `.github/workflows/v2-ci.yml` and `.github/actions/v2-setup/action.yml`.
- Every command runs from `v2/` unless the step names another directory; commits run from the repository root (`cd ..` first, `cd v2` after).
- Node **24.21.0** and pnpm **12.8.1** exactly as plan 01a Task 1 Step 0 set them up; behind a TLS-inspecting proxy only, `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Every third-party version is pinned exactly in the catalog of `v2/pnpm-workspace.yaml`; every dependency is `"catalog:"` or `"workspace:*"`; never `latest`, never a caret (PLAN-RULES 14, D48); never let `pnpm install` add a `minimumReleaseAgeExclude` entry (contracts §11 e.5).
- TypeScript `strict` + `noUncheckedIndexedAccess` for sources **and** tests; `pnpm typecheck`, `pnpm lint` and `pnpm arch` stay green after every task.
- Infrastructure missing → the test **fails, never skips** (spec §13.1): no `describe.skip`/`it.skip`/`.todo`/`.only`/`x…`/conditional `describe`; every container a test starts carries `--label jeeta-v2-test=1` (the kit's `labelArgs()`) and publishes only on `127.0.0.1` random ports; the CI migration lane's own container carries `--label jeeta-v2-ci=1`.
- Spec §13.2: every rule has its own detector test, proven by a deliberately violating fixture; exemptions are pinned by count (an exemption silences **exactly** `count` sites and carries a written reason); the exemption list starts empty and its total is pinned to 0.
- The repository is public (spec §10.6): test data is synthetic or sanitised — e-mail addresses only under `example.com` / `example.org` / `example.net` (and their subdomains) or the `.test` TLD; phone numbers only `+90 500 000 00 00`–`99` or `+44 7700 900000`–`900999` (plan 01a A10); no text longer than 400 characters of natural language, no screenshot. A test that must show a violation assembles it at run time or writes it to a temporary directory, never commits it, and uses values that cannot belong to anyone: numbers in the unassigned Turkish prefix 500 outside the reserved 00–99 block (`+90 500 123 45 67`), addresses under the reserved `.invalid` TLD.
- v2 release tags never start with `v` (spec §13.3: v1's deploy fires on `v*.*.*`); this plan adds no tag and no release job (plan 10 does).

## Review Focus

1. **A real personal datum reaches committed test data** — a phone number in any spelling (`+90…`, `0090…`, `0 5xx…`, bare `5xxxxxxxxx` / `905xxxxxxxxx`, `wa.me/…`, `tel:`), an address outside the reserved domains, a long customer message, a screenshot — and the scan stays green: `libs/test-kit/src/arch/personal-data.spec.ts` (Task 9) and `tools/arch/test-data-scan.arch.spec.ts` (Task 14).
2. **A channel that sends when it must not passes the contract kit** — on permit deny, permit timeout, halted sends, cancel, an expired command, an over-long or unreproducible text, or an attempt key repeated or racing itself: the fifteen mutants of `libs/test-kit/src/channel-gateway-contract.spec.ts` (Task 5).
3. **An architecture violation hides from its detector** — behind a type-only import, a `require()` / `import()`, a comment, `globalThis.setTimeout`, a type argument on a raw SQL call (`$queryRawUnsafe<T>(`), an environment read spelled `process['env']` or destructured, an npm package whose entry lives under `dist/`, or an exemption that silences more (or fewer) sites than it is pinned to: `libs/test-kit/src/arch/files.spec.ts`, `assertions.spec.ts` (Task 6), `tenant-scope.spec.ts` (Task 7), `tools/arch/config-and-ports.arch.spec.ts` (Task 12), the dist probe of Task 1 (kept for good as the exclude-list case of `tools/arch/core-imports.arch.spec.ts`), `core-imports.arch.spec.ts` and `core-lint.arch.spec.ts` (Task 11).
4. **A suite silently skips because Docker, GreenMail or a service is missing** — and CI reports green, or a v2 tag fires v1's deploy: `tools/ci/jest-no-skip-reporter.cjs` proven in Task 10, `tools/arch/no-skip.arch.spec.ts` (Task 14), `tools/arch/ci-workflow.arch.spec.ts` (Task 15: `continue-on-error`, `--if-present`, `--passWithNoTests`, a tag outside `jeeta2-*`), the negative Docker check of Task 2, and the empty-lane checks and the parity self-check's negative control of Task 15 (a `prisma migrate diff` without a datasource exits 0 on a drifted schema).
5. **Env drift between a service's env schema and its deploy template** — a key the code needs and no template gives, a key deployed that the code ignores, a key set twice, an optional key declared `#KEY=` miscounted, a compose service the two-argument form does not find: `libs/test-kit/src/arch/env-parity.spec.ts` (Task 8) and `tools/arch/env-parity.arch.spec.ts` (Task 14).

## Contract additions

These are the changes to `docs/v2/contracts.md` this plan needs, in the document's own form. None of them changes a block under `v2/libs/contracts/src/`, so `pnpm contracts:check` stays green and no task edits the document; the document's owner merges them.

**X1 — §3.8 and §11.2 (a) "Docker images": the GreenMail image.** Add the row

| Image tag | Digest | What it gave |
|---|---|---|
| `greenmail/standalone:2.1.0` | `sha256:308685b99ad840f05bd2dee43f47f7956f876adbf396523f68166f078300cd29` (multi-arch index; linux/amd64 manifest `sha256:c5474956b6853f6cf10997d55673326c7bf37f32e788f384e27e5bbf09b00383`) | SMTP 3025, SMTPS 3465, IMAP 3143, IMAPS 3993 (self-signed certificate), REST API 8080 (`GET /api/service/readiness`, `POST /api/service/reset`); authentication disabled, a mailbox exists on first use; IMAP capabilities `IMAP4rev1 LITERAL+ UIDPLUS SORT IDLE MOVE QUOTA` — IDLE yes, **STARTTLS no** on IMAP and on SMTP (EHLO offers only `AUTH PLAIN LOGIN`); the built-in certificate (`/home/greenmail/greenmail.p12`, CN `GreenMail selfsigned Test Certificate`, no subject alternative name) cannot be verified by name and expires 2027-01-08 — the rig never uses it (X5); the image carries `keytool` (Java 11) |

and in §3.8 `TEST_IMAGES` gains `readonly greenmail: 'greenmail/standalone:2.1.0@sha256:308685b99ad840f05bd2dee43f47f7956f876adbf396523f68166f078300cd29'`. Spec §13.1's open question is answered: GreenMail serves IDLE; a plan that needs STARTTLS needs the Dovecot harness §3.8 reserves.

**X2 — §11.2 (a), §11.3 b.1, §11.6 "Pinning": four pins move to (or are new in) plan 01c.** Add to the npm table:

| Package | Version | Used by | npm dist-tag trap on 2026-10-02 |
|---|---|---|---|
| nodemailer | **8.0.11** | `@jeeta/test-kit` (GreenMail `deliver`); later `mail` SMTP adapter, monitor mail client (same pin; v1's proven version) | `latest` = 10.0.13: do not use |
| @types/nodemailer | **7.0.11** | `@jeeta/test-kit` dev (nodemailer 8 ships no types; v1's pair) | |
| imapflow | **2.0.0** | `@jeeta/test-kit` (GreenMail `readMailbox`); later `mail` IMAP adapter, monitor mail client (v1's proven version; ships its own types) | `latest` = 2.2.1 |
| yaml | **2.9.1** | `@jeeta/test-kit` (`assertEnvParity` reads compose files); no dependencies | `latest` = 2.9.1 |

b.1 gains these four catalog lines. In §11.6 "Pinning", `nodemailer`, `imapflow` and GreenMail's digest move from plan 01b to plan 01c.

**X3 — §3 dependency graph and §3.9 "Single import sites": what the test kit and `tools/arch` import.** The graph line becomes `test-kit → every lib above, zod, pg, nodemailer, imapflow, yaml, typescript, jest (globals), node:{child_process,crypto,fs,net,os,path,util}`. The `node:child_process` row adds `tools/arch/src/**` (it runs dependency-cruiser and ESLint on fixtures). `@jeeta/test-kit` is importable from test files **and** from `tools/arch/**` (the detectors are tests); the private package `@jeeta/arch` depends on `@jeeta/test-kit`, `@jeeta/contracts`, `@jeeta/kernel`, `typescript`, `yaml` and `zod` (all catalog pins). The rule-5 detector also holds the adapter libraries to their edge, as two rows the §3.9 table gains: `@jeeta/persistence-pg` only in `services/*/src/adapters/outbound/persistence/**` and `services/*/src/composition/**`; `@jeeta/auth-client` only in `services/gateway/src/adapters/**` and `services/gateway/src/composition/**` (the gateway is the one service that verifies operator tokens, spec §6.3). Test files are not scanned by any row.

**X4 — §11.3 b.8 `.dependency-cruiser.cjs`: the `exclude` option hid npm packages.** The proven `exclude: { path: ['/dist/', …] }` drops every dependency whose resolved file contains `/dist/` — that is every npm package whose entry lives in a `dist/` folder (imapflow, yaml, jose, …), so an import of one from `domain/` was invisible to rule 1 (proven in Task 1). It becomes:

```js
exclude: { path: ['^(libs|services|tools|console|tests|deploy)/[^/]+/dist/', '\\.tsbuildinfo$', '^tools/contracts-extract/impl/', '^tools/arch/fixtures/'] },
```

and `enhancedResolveOptions.extensions` gains `'.tsx'` (the console, plan 04). `tests` and `deploy` are the package parents plan 01b's workspace globs add (`tests/*`, `deploy/nats`); their build output is skipped the same way.

**X5 — §3.8 GreenMail rig: exact behaviour.** `GreenMail` is `{ host, smtpPort, smtpsPort, imapPort, imapsPort, apiPort, caPem, reset(), stop() }` — new `caPem: string`, the PEM of a self-signed certificate the container makes at start with the image's `keytool` (RSA 2048, valid 2 days, subject alternative names `IP:127.0.0.1`, `DNS:localhost`), which a `secure: true` client passes as its CA (spec §13.1 "`secure`, isteğe bağlı CA") with hostname checking on; `startGreenMail()` runs the container with `--entrypoint sh -c '<keytool …> && exec /home/greenmail/run_greenmail.sh'` and passes the image's own default options explicitly (`GREENMAIL_OPTS`), with that keystore (`/tmp/jeeta-test-kit.p12`) in place of the built-in one. Every Message-ID crosses the rig without angle brackets (D35): `deliver()` returns the bare id and accepts `messageId`, `inReplyTo` and `references` with or without brackets. New: `deliverRaw(gm: GreenMail, mail: { from: string; to: string; raw: string }): Promise<void>` sends an `rfc822()` / `dsnFor()` text unchanged with the given SMTP envelope. `dsnFor` gains `to: string` (the DSN's recipient, the business mailbox), `messageId?: string`, `date?: string`, and carries the original Message-ID in a `text/rfc822-headers` part (RFC 3464). `readMailbox` opens the folder with EXAMINE (read-only; no flag changes, spec §7.2), returns oldest first, `headers` lower-case and unfolded, `text` = the decoded first `text/plain` part (no mailparser), `from` = the envelope's first address. Both clients use the plain ports with `secure: false` (GreenMail has no STARTTLS).

**X6 — §3.8 / §4.5 `ChannelGatewayHarness` and the laws as the kit checks them.** The harness gains

```ts
/** The business writes `text` to the counterparty OUTSIDE v2 (the owner on the phone); resolves with the envelope(s)
 *  the gateway emitted. The kit calls it only when capabilities().echoes is true. */
injectExternalEcho?(text: string, opts?: { counterparty?: string }): Promise<ChannelInboundEnvelope[]>;
```

(optional, so a harness written to the declared shape still compiles; required for a channel whose capabilities say `echoes: true` — L5 fails without it). `delivered()` returns `DeliveredMessage[]` (exported type) whose items gain the optional `headers?: Readonly<Record<string, readonly string[]>> | null` (names lower-case; `null` or absent where the transport has no headers; an e-mail harness must fill it — L14 fails without it), so L14 can read `X-Jeeta-Probe-Echo` on the wire; L2 also sends one attempt key twice **concurrently** (a redelivered request racing the first): each answer is the current state or a retriable error, one ledger row, one physical send, one settled event; `cancel(turnId)` is the conversation's cancel path — cancel-send **and** from then on the fake conversation answers send-permit for that turn with `deny{NOT_PENDING}` (a RUNNING phone intent is returned unchanged by cancel-send and is stopped by the fence). The kit runs one fresh harness per law, each law a Jest case with its own 180 s timeout (a turn that never settles fails with the law's message, whatever the caller's `testTimeout`); it drives a service wired to `harness.clock` by advancing 50 ms of fake time and pausing 10 ms of real time per step, at most 1,000 steps (50 s of fake time, inside every channel's `notAfter`). Accepted outcomes where the two channels differ: L3/L12 before-transmit break `FAILED{retriable:true, TRANSIENT | FLOW_ABORTED}`; L10 held-then-cancelled `FAILED{retriable:false, CANCELLED | NOT_PENDING}`; L13 `EXPIRED | INTENT_EXPIRED`, and the "RUNNING is not expired by time" half is checked only when `sendStatus` reports `RUNNING` during the hold; L14 an over-long text is `FAILED{retriable:false, TEXT_TOO_LONG}` or — when the text cannot even pass `ChannelSendCommandSchema` (e-mail: `maxTextLength` 20,000 equals the schema's `max(20_000)`) — a `COMMON_VALIDATION_FAILED` result, zero sends either way; L6 a fresh harness reports neither `send` nor `receive` as `down`. The laws are also exported from the module (not from the package index) as `CHANNEL_GATEWAY_LAWS: readonly ChannelGatewayLaw[]` so the kit's own tests can run one law against a broken channel.

**X7 — §3.8 scripted doubles: exact semantics (and D85).** The three device doubles are plain `class X implements Port` (ESLint's `recommendedTypeChecked` refuses the `interface X extends Port {}` merging D85 describes: `no-unsafe-declaration-merging`, `no-empty-object-type`). `ScriptedAdb`: a step's `match` sees the argv the real adapter hands adb after `-L <socket>` — `['version']`, `['devices', '-l']`, `['-s', serial, 'exec-out', …args]`, `['-s', serial, 'reconnect']`, `['-s', serial, 'reboot']`, `['-s', serial, 'exec-out', 'am', 'force-stop', pkg]`; steps are not consumed (first match answers); `fail` must be an `AdbErrorCode` (the constructor throws otherwise); a call refused for a missing or stale guard is neither spawned nor recorded; `timeoutMs <= 0` answers `TIMEOUT`; `execOut` and `serverVersion` succeed only on their success marker, `reconnect`, `reboot` and `forceStop` succeed unless the step fails. `ScriptedUiDriver`: `backend` is `'appium'`; a handle is `<strategy>=<value>@<screen>`, `actions()` records `tap:<strategy>=<value>` / `setText:<strategy>=<value>` and transitions match that text; the `structural` strategy's value is the slash-separated `index` attributes from the first node under `<hierarchy>` (`'0/2/1'`); more than one node for a selector is `AMBIGUOUS` (never a guess); an element of a screen no longer shown is `NOT_FOUND`; `expireLease()` makes every guard token seen so far stale. `FakeNotificationSource`: a pushed record stays posted until a record with the same `key` replaces it; the package filter is a substring match (as `dumpsys notification p <family>` may behave, spec §7.5); `failNext` accepts only the four `NotificationPollResult` failure codes. `ScriptedLlm.remaining()` = steps left minus calls that found the script empty (negative after an extra call); `health().breaker` is `'open'` while the last result was `BREAKER_OPEN`.

**X8 — §3.8 architecture helpers: signatures and semantics.**

```ts
// v2/libs/test-kit/src/index.ts — changed and added architecture helpers (plan 01c)
/** Rule 10: schema keys = template keys ∪ the keys the compose file sets in the service's `environment:`, no key in
 *  both; with `compose`, the service must be defined in exactly one of the files; without it (the declared two-argument
 *  form), the compose files are every *.yaml|yml of `<template dir>/../compose`, the service is the template's name
 *  without `.env.example`, and a service no compose file defines (the phone) is compared with its template alone.
 *  A template line `#KEY=` declares an optional key left unset (plan 05 C15); `# …` is a comment. */
export declare function assertEnvParity(schema: z.ZodObject, templatePath: string, opts?: { compose?: { files: readonly string[]; service: string } }): void;
/** The lower-camel delegate names of a schema.prisma's models that have a tenantId field. */
export declare function tenantDelegatesOf(schemaPrisma: string): string[];
export type PersonalDataKind = 'phone' | 'email' | 'long-text' | 'binary';
export interface PersonalDataFinding { kind: PersonalDataKind; match: string; line: number }
/** Code files: phones and addresses anywhere, long text only in string literals; data files: everything. */
export declare function findPersonalData(text: string, opts?: { file?: string }): PersonalDataFinding[];
export interface SanitiseResult { text: string; replaced: Record<'phone' | 'email' | 'masked', number> }
export declare function sanitiseText(text: string, opts?: { maskAttributes?: readonly string[]; maskAfter?: readonly string[] }): SanitiseResult;
/** Every *.spec.ts / *.test.ts(x) and everything under test/, fixtures/, __fixtures__/, anywhere under v2/ (libs, services,
 *  tools, console, tests, deploy, experiments …; node_modules, dist, .tsbuild, generated skipped). */
export declare function testDataFiles(v2Root: string): string[];
```

`PinnedExemption.file` resolves from the working directory (or is absolute); its `pattern` is tested against the site's source line (comment-stripped) — for `assertNoPersonalData` against `"<kind>: <match>"`; it must silence exactly `count` sites and its `reason` must not be blank. `assertSingleImportSite` scans production files only (no `*.spec.ts`, `*.test.ts(x)`, `test/`, `fixtures/`), and an `allowedDirs` entry may be a file or contain `*` for one path segment. `assertTenantScopedQueries` checks every delegate method (single-row reads and writes included: every v2 key starts with `tenantId`, §1.3) and every `$queryRaw` / `$executeRaw` / `…Unsafe` statement on a tenant table, as §3.8 words it: a call is found with or without a type argument (`$queryRawUnsafe<T>(`, nested generics included) and flagged when its text names a table (`FROM|INTO|UPDATE|JOIN|TABLE <name>`) without `tenantId`; a statement that names no table (`SAVEPOINT …`, `SELECT now()`) is not a tenant query. Root scripts: `"arch:test"`, `"scan:test-data"` (the pre-commit scan; `v2/tools/hooks/pre-commit` runs it on the staged files) and `"sanitise"` (`pnpm sanitise <raw> --out <fixture> [--mask-attr <name>]… [--mask-after <prefix>]…`).

**X9 — §3.9 rule 13: what is scanned and what counts.** The scanned files are `testDataFiles(v2/)` — every test file and test-data file anywhere in `v2/` (spec §13.2 rule 13 and §10.6 cover all committed test data; the narrower list of §3.9 misses `libs/*/src/**/*.spec.ts`, `tools/**`, plan 01b's `tests/*` and `deploy/nats` packages and plan 05's `experiments/`). The same file set feeds the no-skip detector. A phone number is any `+`-prefixed or `00`-prefixed 8–15-digit number, a Turkish national mobile number (`0 5xx …`), a bare Turkish mobile number of 10 digits (`5xxxxxxxxx`) or 12 digits (`905xxxxxxxxx`, the form of WhatsApp ids) not glued to a word, `.`, `:` or `-`, a `wa.me/<digits>` link or a `tel:` URI, normalised to country code + number (00- and 0-prefixed forms, bare 10-digit `5…`) and allowed only inside `+90 500 000 00 00`–`99` or `+44 7700 900000`–`900999` (and prefixes of those, so prose naming a range is not a finding); an e-mail address is allowed only at `example.com`/`.org`/`.net` (and subdomains) or under `.test`; long free text is a run of more than 400 letters, digits, punctuation and spaces with at least 40 word-space-word pairs (in code files: inside string literals only) whose letters are not all `x`/`X` (masked text passes); a binary screenshot is a `.png .jpg .jpeg .gif .webp .bmp .heic .heif` file or PNG/JPEG/GIF/WEBP magic bytes.

**X10 — §3.9 rule 8: the Send selector constants.** A driver's Send-button selector constants are named `SEND_BUTTON…`, are defined only in `services/phone/src/domain/apps/<package>/selectors.ts` and are referenced only by `services/phone/src/adapters/outbound/apps/send-tap.ts`; `sendTap(` appears nowhere else. (Plan 11 names its one Send tap `SendTapPort.tapSend`, implemented only in `send-tap.ts` and called by the flows through the port, so on plan 11's code the rule bites through its `SEND_BUTTON…` half.) The "type test that every mutating method of `AdbPort` / `UiDriver` has a `LeaseGuard` parameter" is an AST check of `libs/contracts/src/ports/device.ts`: the methods without a `LeaseGuard`-typed parameter must be exactly `AdbPort: listDevices, reconnect, serverVersion` and `UiDriver: endSession, ensureSession, find, pageSource, readText, screenshotPng`.

**X11 — §3.9 rule 10: whom the env-parity detector checks.** Every `services/<dir>` whose name is in `SERVICE_NAMES`, plus any other directory (plan 01b's template) that ships `deploy/env/<dir>.env.example`; the schema is the `<Pascal(dir)>EnvSchema` export of `services/<dir>/src/composition/config.ts` (which must not parse the environment at import time); the compose files are every `deploy/compose/*.yaml|yml`; for `phone` the template is `deploy/env/phone.env.example` and `deploy/systemd/jeeta-phone.service` must load `EnvironmentFile=/etc/jeeta/phone/phone.env`.

**X12 — §3.9 detectors 1 and 2: the ESLint core block, and the scripts.** The `domain/` + `application/` block of `eslint.config.mjs` carries, besides the proven globals and the `no-restricted-imports` of §3.9, `setImmediate` and `performance` in `no-restricted-globals` and a `no-restricted-properties` list for `globalThis.{process,setTimeout,setInterval,setImmediate,performance,Date,Buffer}` — the evasions plan 01a already closes for the pure libraries. `"arch": "depcruise libs services tools --config .dependency-cruiser.cjs"`, plus `tests` / `deploy` where plan 01b created them (rule 4 holds for every v2 file; the `dist/` exclusion of X4 covers those package parents too); plan 04 adds `console` when it creates `v2/console/`; the rule `console-contracts-only` is in the config from this plan on. The deliberate violations live in `v2/tools/arch/fixtures/`, which `eslint .` ignores and dependency-cruiser excludes.

**X13 — §13.1 / §13.3 "fails, never skips": the mechanics.** `jest.base.cjs` registers `tools/ci/jest-no-skip-reporter.cjs`: a skipped, pending or todo test fails the run (a run narrowed with `-t`, `--onlyFailures`, `--onlyChanged` or `--findRelatedTests` is not judged); `tools/arch/no-skip.arch.spec.ts` refuses the patterns statically: `(describe|it|test)[.concurrent|.each|.failing]*.(skip|todo|only)`, `xdescribe` / `xit` / `xtest` / `fdescribe` anywhere (also passed as a value: `cond ? describe : xdescribe`), and a called `fit(` / `fit.each`. A package that owns a compose smoke test declares the script `"test:smoke"`; the root `"test:smoke": "pnpm -r --workspace-concurrency=1 run test:smoke"` fails when no package declares one (`ERR_PNPM_RECURSIVE_RUN_NO_SCRIPT`). Plan 01b's template declares it (its compose end-to-end proof); plan 09 adds the full-stack smoke of spec §13.1 layer 5 under the same name.

**X14 — §9.6 / §13.3: the workflow's shape.** `.github/workflows/v2-ci.yml` with jobs `typecheck-lint`, `architecture`, `unit`, `contract`, `migration`, `compose-smoke`, each starting `actions/checkout@v5` then the composite action `./.github/actions/v2-setup` (Node 24.21.0, corepack pnpm, `pnpm install --frozen-lockfile`, `pnpm generate`); path filter `v2/**`, the workflow file and the action. The migration lane runs `v2/tools/ci/migration-gates.sh` (gates 2 and 3 of spec §11.2 for every `services/*/prisma/migrations`, with `DATABASE_URL` / `SHADOW_DATABASE_URL` / `ADMIN_DATABASE_URL` as §9.2 and §3.4 name them); before each service's round trip it proves the parity gate can see a schema at all — `prisma migrate diff --from-empty --to-schema prisma/schema.prisma --exit-code` must exit 2 — because a `prisma.config.ts` that does not hand Prisma the URL makes the parity diff exit 0 on a drifted schema (§11 e.10; re-proven on plan 01b's template on 2026-10-03: broken config → parity exit 0, self-check exit 1). Gate 1 (both halves) is architecture rule 7, which checks every `<libs|services|tests|tools|deploy>/<package>/prisma/migrations`, test packages included. Plan 04 adds the job `console`, plan 05 the job `emulator` (required when `v2/services/phone/**` changes, spec §13.1; plan 11 extends it, contracts D321), plan 10 the jobs `ops` and `release` (the release job on `jeeta2-*` tags; D311) — each with the same two first steps. The architecture lane holds every `.github/workflows/v2-*.yml` to this (`tools/arch/ci-workflow.arch.spec.ts`, `checkCiWorkflows`): tag filters only `jeeta2-*` (spec §13.3), a `v2/` path filter on every push and pull-request trigger that is not tags-only, no `continue-on-error`, no `--if-present` and no `--passWithNoTests` in a `run`, and every job of `v2-ci.yml` starting with `actions/checkout@v5` then `./.github/actions/v2-setup`; step-level `if: failure()` stays allowed.

**X15 — §3.8 and §3.9: rule 14 (spec §13.2 rule 14, §6.1), and rule 10's skipped services.** Spec §13.2 has a fourteenth rule ("`process.env` yalnız `composition/config.ts` (ve `@jeeta/platform`'un ortam yükleyicisi) içinde okunur; portlar `application/ports/` altında arayüzdür"); §3.9's "thirteen rules" become fourteen and its detector table gains the row

| # | Spec §13.2 rule | Detector (name) | How it detects |
|---|---|---|---|
| 14 | `process.env` only in `composition/config.ts` (and `@jeeta/platform`'s env loader); ports are interfaces in `application/ports/`, bound only in `composition/` | `config-and-ports.arch.spec.ts`: `assertEnvReadOnlyInConfig` — over every production file of `services/*/src/**`, `process.env`, `process?.env`, `process['env']`, `globalThis.process.env` and `const { env } = process` appear only in `services/<svc>/src/composition/config.ts` (a library is not service code: `@jeeta/platform`'s `loadConfig` and `createSystemdNotifier` read the environment inside `libs/platform`, and calling `loadConfig` is not a read); `assertPortsAreTypes` — a file under `services/*/src/application/ports/**` holds only imports, interfaces, type aliases, type-only or relative (`./…`) re-exports and `const` data marked `as const` that holds no function, call or class, and a class of `services/<svc>/src/adapters/**` with an `implements` clause is constructed (`new X(`) only in `services/<svc>/src/composition/**` or in the file that declares it | AST scan |

with two more keys of the one exemption list, `envReadOnlyInConfig` and `portsAreTypes` (empty; the total stays 0). So that a detector that finds its sites with the TypeScript parser pins exemptions exactly like `assertNoPattern`, `@jeeta/test-kit` also exports:

```ts
// v2/libs/test-kit/src/index.ts — added by plan 01c X15
/** One finding of a detector: the file, its 1-based line and the comment-stripped source line. */
export interface Site { file: string; line: number; text: string }
/** Splits sites into offenders and exemption-silenced ones; returns every problem as text — an offender, an exemption
 *  that silences other than exactly `count` sites, an exemption without a written reason. */
export declare function applyExemptions(sites: readonly Site[], exemptions: readonly PinnedExemption[], describe: (s: Site) => string): string[];
```

Rule 10 (X11): a `SERVICE_NAMES` service without `services/<svc>/src/composition/config.ts` is no longer passed over in silence — the detector prints `SKIPPED (no config.ts): <svc>` for each, and with `ARCH_ENV_PARITY_STRICT=1` (the architecture lane sets it on a `jeeta2-*` tag ref) a skipped service fails the rule. Each service plan's verification shows its service gone from that list.

**Spec/contract disagreements (the spec wins):** rule 13's scanned files (X9); rule 10 compares the schema with template ∪ compose environment, which the declared `assertEnvParity(schema, templatePath)` could not see — the two-argument form now finds the compose file itself, so callers written to the declared signature (plan 08) and the optional third argument give the same answer (X8); D85's interface merging versus the lint gate (X7); §3.9 counts thirteen rules where spec §13.2 has fourteen (X15). Recorded for the owner; no code of this plan waits on them. **Cross-plan conventions this plan honours:** plan 05's C15 (`#KEY=` declares an optional key in an env template) is counted by `envTemplateKeys` (X8); plan 01b's `tests/*` and `deploy/nats` packages are scanned by rules 7 and 13 and the no-skip rule (X9, X14).

---


## File map

| File | Responsibility |
|---|---|
| `v2/pnpm-workspace.yaml` | catalog gains `nodemailer`, `@types/nodemailer`, `imapflow`, `yaml` (Task 1) |
| `v2/package.json` | scripts `arch` (`depcruise libs services tools tests deploy`, `tests` / `deploy` where they exist), `arch:test`, `scan:test-data`, `sanitise`, `test:smoke` |
| `v2/tsconfig.json` | type-check solution gains `tools/arch` |
| `v2/jest.base.cjs` | registers the no-skip reporter (Task 10) |
| `v2/.dependency-cruiser.cjs` | narrowed `exclude`, `.tsx`; `test-kit` row of `LIB_EXTERNAL`; `core-allowed-imports`, `domain-not-to-application`, `console-contracts-only` (replacing `domain-pure`, `application-no-io`) |
| `v2/eslint.config.mjs` | ignores `tools/arch/fixtures/**`; the core block gains `core-no-fakes-no-buffer` and the `globalThis` / `performance` / `setImmediate` evasions |
| `v2/libs/test-kit/package.json` | dependencies `imapflow`, `nodemailer`, `typescript`, `yaml`, `zod`; dev `@types/nodemailer` |
| `v2/libs/test-kit/src/docker.ts` | `TEST_IMAGES.greenmail` |
| `v2/libs/test-kit/src/greenmail.ts` | `startGreenMail`, `GreenMail` (with `caPem`, the container's own test certificate), `GREENMAIL_OPTS` |
| `v2/libs/test-kit/src/mail.ts` | the test's own mail client: `deliver`, `deliverRaw`, `readMailbox`, `headerOf`, `rfc822`, `dsnFor`, `FetchedMail` |
| `v2/libs/test-kit/src/scripted-llm.ts` | `ScriptedLlm`, `ScriptedLlmStep` |
| `v2/libs/test-kit/src/scripted-device.ts` | `ScriptedAdb`, `ScriptedAdbStep`, `ScriptedUiDriver`, `FakeNotificationSource` |
| `v2/libs/test-kit/src/channel-gateway-contract.ts` | `ChannelGatewayHarness`, `DeliveredMessage`, `describeChannelGatewayContract`, `CHANNEL_GATEWAY_LAWS` (L1–L14) |
| `v2/libs/test-kit/test/support/in-memory-channel.ts` | the in-memory channel (EMAIL and WHATSAPP flavours) and its fifteen faults — proof of the kit only |
| `v2/libs/test-kit/src/arch/files.ts` | `walkFiles`, `stripComments`, `importsOf`, `importSites`, `isTestPath` |
| `v2/libs/test-kit/src/arch/assertions.ts` | `PinnedExemption`, `Site`, `applyExemptions`, `productionFiles`, `assertSingleImportSite`, `assertNoPattern` |
| `v2/libs/test-kit/src/arch/tenant-scope.ts` | `assertTenantScopedQueries`, `tenantDelegatesOf` (lifted v1 scan; raw SQL with or without a type argument, when it names a table) |
| `v2/libs/test-kit/src/arch/migrations.ts` | `assertMigrationPairs` |
| `v2/libs/test-kit/src/arch/env-parity.ts` | `assertEnvParity`, `envTemplateKeys`, `composeEnvironmentKeys` |
| `v2/libs/test-kit/src/arch/personal-data.ts` | `findPersonalData`, `assertNoPersonalData`, `testDataFiles`, `sanitiseText` |
| `v2/libs/test-kit/src/cli/scan-test-data.ts`, `src/cli/sanitise.ts` | the pre-commit scan and the sanitiser CLIs |
| `v2/libs/test-kit/src/index.ts` | appended exports of every name above that contracts §3.8 (with X5–X8) makes public |
| `v2/libs/test-kit/src/**/*.spec.ts`, `test/greenmail.contract.spec.ts` | the kit's own unit and contract tests |
| `v2/tools/hooks/pre-commit` | optional local hook: scans the staged v2 test data |
| `v2/tools/ci/jest-no-skip-reporter.cjs` | Jest reporter: a skipped test fails the run |
| `v2/tools/ci/migration-gates.sh` | the CI migration lane: round trip + parity for every service with migrations |
| `v2/tools/arch/package.json`, `tsconfig.json`, `jest.config.cjs` | the private package `@jeeta/arch` (`pnpm arch:test`) |
| `v2/tools/arch/src/layout.ts`, `src/tools.ts`, `src/exemptions.ts` | v2 root and fixture paths; the dependency-cruiser and ESLint runners; the one exemption list (empty, total pinned to 0) |
| `v2/tools/arch/src/rules/{import-sites,persistence,mail,composition,phone,conversation,console,deploy,test-data}.ts` | the detectors of rules 5–14 and the no-skip rule, each a function of a v2-shaped directory |
| `v2/tools/arch/*.arch.spec.ts` | one spec per rule (the 14 rules in 12 files) + `no-skip` + `exemptions` + `ci-workflow`: each proves its detector on a fixture, then runs it on `v2/` (the last on the repository's `.github/workflows/v2-*.yml`) |
| `v2/tools/arch/src/rules/ci.ts` | the workflow guard: `jeeta2-*` tags only, a `v2/` path filter, no `continue-on-error` / `--if-present` / `--passWithNoTests`, the shared set-up first in every `v2-ci.yml` job (Task 15) |
| `v2/tools/arch/fixtures/**` | deliberate violations, laid out like `v2/`; never compiled, linted or cruised by the real gates |
| `.github/actions/v2-setup/action.yml` | composite set-up: Node 24.21.0, corepack pnpm, frozen install, `pnpm generate` |
| `.github/workflows/v2-ci.yml` | the v2 workflow: `typecheck-lint`, `architecture`, `unit`, `contract`, `migration`, `compose-smoke` |


### Task 1: The mail-test pins and dependency-cruiser's blind spot for `dist/` entries

The GreenMail rig (Task 2) needs nodemailer and imapflow, `assertEnvParity` (Task 8) a YAML reader, `importsOf` (Task 6) the TypeScript parser. Adding them exposed a hole in the proven `.dependency-cruiser.cjs` (contracts §11 b.8): `exclude: { path: ['/dist/', …] }` drops every dependency whose *resolved* path contains `/dist/`, which is every npm package whose entry file lives in a `dist/` folder — imapflow (`dist/cjs/imap-flow.js`), yaml (`dist/index.js`), jose (`dist/webapi/index.js`). An import of one of them from `domain/` would pass spec §13.2 rule 1 unseen. This task pins the four packages (Contract addition X2), proves the hole with a probe file, narrows the exclusion to v2's own build output (X4), and extends the test kit's row of `LIB_EXTERNAL` (X3).

**Files:**
- Modify: `v2/pnpm-workspace.yaml` (catalog), `v2/libs/test-kit/package.json`, `v2/.dependency-cruiser.cjs`
- Test (planted, deleted again in Step 5): `v2/libs/test-kit/src/zz-probe.ts`
- Generated and committed: `v2/pnpm-lock.yaml`

**Interfaces:**
- Consumes: plan 01a's workspace (`.dependency-cruiser.cjs` with `LIB_EXTERNAL`, `npm()`; `@jeeta/test-kit` package), as left by plan 01b.
- Produces: catalog entries `nodemailer: 8.0.11`, `'@types/nodemailer': 7.0.11`, `imapflow: 2.0.0`, `yaml: 2.9.1`; `@jeeta/test-kit` may import `nodemailer`, `imapflow`, `typescript`, `yaml`, `zod`, `node:util`; dependency-cruiser sees npm packages whose entry is under `dist/`; it skips only `^(libs|services|tools|console|tests|deploy)/[^/]+/dist/` and `^tools/arch/fixtures/`; extensions include `.tsx`.

- [ ] **Step 0: Cut the branch**

From the repository root, with `main` carrying plans 01a and 01b:

```bash
git switch main && git pull --ff-only
git switch -c feat/v2-01c-foundation-arch-testkit-ci
cd v2
node --version && pnpm --version
```

Expected: `v24.21.0` and `12.8.1` (plan 01a Task 1 Step 0 explains how to get them on `PATH`).

- [ ] **Step 1: Pin the packages and add them to the test kit**

In `v2/pnpm-workspace.yaml`, insert these lines directly above the line `  # test` of the `catalog:` map (keep every line that is already there):

```yaml
  # test-kit: GreenMail rig (the mail client of the test, not the product's) and the env-parity check
  nodemailer: 8.0.11
  '@types/nodemailer': 7.0.11
  imapflow: 2.0.0
  yaml: 2.9.1
```

If plan 01b already added `nodemailer` or `imapflow` (contracts §11.6 used to assign them to it), its line must read exactly the version above; delete the duplicate this step would create. A different version is a conflict between two plans: stop and settle it with the owner before going on (roadmap rule 8).

In `v2/libs/test-kit/package.json`, add to `"dependencies"` every one of these that is not there yet — `"imapflow": "catalog:"`, `"nodemailer": "catalog:"`, `"typescript": "catalog:"`, `"yaml": "catalog:"`, `"zod": "catalog:"` — and to `"devDependencies"` `"@types/nodemailer": "catalog:"`; keep both maps sorted by name and every entry plans 01a and 01b put there. Then:

```bash
pnpm install
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml
pnpm check:catalog
```

Expected: `pnpm install` ends with `Done in …`; the `grep` prints `0` (and exits 1); `catalog check OK (…)`.

- [ ] **Step 2: Plant the probe and see the hole**

`v2/libs/test-kit/src/zz-probe.ts`:

```ts
// Probe of Task 1, deleted again in Step 5.
import { createTransport } from 'nodemailer';
import { ImapFlow } from 'imapflow';
import { parse } from 'yaml';
export const probe = [createTransport, ImapFlow, parse];
```

Run: `npx depcruise libs/test-kit/src/zz-probe.ts --config .dependency-cruiser.cjs`
Expected (the bug): exactly one violation — `error lib-external-test-kit: libs/test-kit/src/zz-probe.ts → node_modules/.pnpm/nodemailer@8.0.11/node_modules/nodemailer/lib/nodemailer.js` and `x 1 dependency violations (1 errors, 0 warnings). 2 modules, 1 dependencies cruised.` The imapflow and yaml imports are not there at all: their entry files are under `dist/`.

- [ ] **Step 3: Narrow the exclusion**

In `v2/.dependency-cruiser.cjs`, inside `options`:

Before:

```js
    exclude: { path: ['/dist/', '\\.tsbuildinfo$', '^tools/contracts-extract/impl/'] },
```

After:

```js
    // only v2's own build output is skipped: a bare '/dist/' would also hide every npm package whose entry file lives in
    // a dist/ folder (imapflow, yaml, jose, …), so an import of one from the core would go unseen. The fixtures of
    // tools/arch violate the rules on purpose and are cruised only by their own detector tests.
    exclude: { path: ['^(libs|services|tools|console|tests|deploy)/[^/]+/dist/', '\\.tsbuildinfo$', '^tools/contracts-extract/impl/', '^tools/arch/fixtures/'] },
```

(plan 01a's line carries a comment above it — `// implementation fragments are not modules: …` — which stays.) In `enhancedResolveOptions`, before → after:

```js
      extensions: ['.ts', '.js', '.cjs', '.json', '.d.ts'],
```

```js
      extensions: ['.ts', '.tsx', '.js', '.cjs', '.json', '.d.ts'],
```

Run: `npx depcruise libs/test-kit/src/zz-probe.ts --config .dependency-cruiser.cjs`
Expected: three violations — `lib-external-test-kit … → node_modules/.pnpm/yaml@2.9.1/node_modules/yaml/dist/index.d.ts`, `… → …/nodemailer/lib/nodemailer.js`, `… → node_modules/.pnpm/imapflow@2.0.0/node_modules/imapflow/dist/cjs/imap-flow.js` — and `x 3 dependency violations (3 errors, 0 warnings). 4 modules, 3 dependencies cruised.` The hole is closed; the probe is now a real violation of the test kit's row.

- [ ] **Step 4: Allow the test kit its new imports**

In `v2/.dependency-cruiser.cjs`, the `'test-kit'` entry of `LIB_EXTERNAL`. Plan 01a's text was:

```js
  // plan 01b extends this row (zod), plan 01c adds nodemailer and imapflow (contracts §3 graph, §3.9 single import sites)
  'test-kit': [npm('pg'), '^(child_process|crypto|fs|net|os|path)$'],
```

Replace it with (keep any further entry plan 01b put in the array; list `npm('zod')` once):

```js
  // plan 01b extends this row (zod); plan 01c adds the GreenMail clients, the TypeScript parser of importsOf and the
  // YAML reader of assertEnvParity (contracts §3 graph, §3.9 single import sites)
  'test-kit': [npm('pg'), npm('nodemailer'), npm('imapflow'), npm('typescript'), npm('yaml'), npm('zod'), '^(child_process|crypto|fs|net|os|path|util)$'],
```

Run: `npx depcruise libs/test-kit/src/zz-probe.ts --config .dependency-cruiser.cjs`
Expected: `✔ no dependency violations found (4 modules, 3 dependencies cruised)`.

- [ ] **Step 5: Remove the probe and run every gate**

```bash
rm libs/test-kit/src/zz-probe.ts
pnpm install --frozen-lockfile && pnpm check:catalog && pnpm build && pnpm typecheck && pnpm lint && pnpm arch
```

Expected: `Lockfile is up to date`; `catalog check OK (…)`; the two `tsc -b` runs and `eslint .` print nothing; `✔ no dependency violations found (…)`. (The narrowed exclusion now also shows `@jeeta/auth-client`'s jose import, which its row allows — no new violation.)

- [ ] **Step 6: Commit**

```bash
cd ..
git add v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/libs/test-kit/package.json v2/.dependency-cruiser.cjs
git commit -m "build(v2-test-kit): pin nodemailer, imapflow and yaml, and let dependency-cruiser see dist entries"
cd v2
```


### Task 2: The GreenMail rig — a real SMTP + IMAP server and the test's own mail client

Spec §13.1 (GreenMail on a random loopback port, explicit `secure`), §7.6 (the monitor's probe plays the customer with its own SMTP/IMAP client — the same client shape plan 09 reuses), §7.2 ("`\Seen` değişmez": reading never changes flags) and contracts §3.8 with X1 and X5. The other end of the wire must be able to be wrong in ways the product is not, so it shares no code with the mail service: raw nodemailer to deliver, raw imapflow to read back, header parsing of its own. Spec §13.1 also gives the mail adapters an optional CA ("`secure`, isteğe bağlı CA"): the image's built-in certificate cannot be verified (CN `GreenMail selfsigned Test Certificate`, no subject alternative name) and expires on 2027-01-08, so every container makes its own certificate for `127.0.0.1` / `localhost` with the image's `keytool` and the rig hands it out as `caPem` — plans 06 and 09 can test the implicit-TLS path with hostname checking on instead of `rejectUnauthorized: false`.

**Files:**
- Modify: `v2/libs/test-kit/src/docker.ts` (`TEST_IMAGES`), `v2/libs/test-kit/src/index.ts`
- Lift: lines 240–363 of `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` (`deliver`, `StoredMail`, `headerOf`, `readMailbox`, `dsnFor`) → `v2/libs/test-kit/src/mail.ts` (then replace, Step 3b); the container start of lines 459–481 of the same file is the model for `greenmail.ts`
- Create: `v2/libs/test-kit/src/greenmail.ts`
- Test: `v2/libs/test-kit/src/mail.spec.ts` (unit), `v2/libs/test-kit/test/greenmail.contract.spec.ts` (Docker)

**Interfaces:**
- Consumes: plan 01a's `docker`, `ensureImage`, `labelArgs`, `publishedPort`, `randomName`, `waitForPort`, `requireDocker`, `removeTestContainers` (`v2/libs/test-kit/src/docker.ts`).
- Produces (from `@jeeta/test-kit`): `TEST_IMAGES.greenmail`; `interface GreenMail { host: string; smtpPort: number; smtpsPort: number; imapPort: number; imapsPort: number; apiPort: number; caPem: string; reset(): Promise<void>; stop(): Promise<void> }`; `startGreenMail(): Promise<GreenMail>`; `interface FetchedMail { uid: number; messageId: string | null; subject: string | null; from: string | null; headers: Record<string, string[]>; text: string; raw: string }`; `deliver(gm, mail: { from; to; subject; text; headers?: Record<string, string>; messageId?; inReplyTo?; references?: string[] }): Promise<{ messageId: string }>`; `deliverRaw(gm, mail: { from: string; to: string; raw: string }): Promise<void>`; `readMailbox(gm, opts: { user: string; password: string; folder?: string }): Promise<FetchedMail[]>`; `headerOf(mail: FetchedMail, name: string): string | null`; `rfc822(opts: { from; to; subject; text; messageId; date?; headers? }): string`; `dsnFor(opts: { reportingMta; originalMessageId; recipient; status; diagnostic; to; messageId?; date? }): string`. Module-internal (not in the index): `GREENMAIL_OPTS`, `bareMessageId`, `parseHeaders`.

- [ ] **Step 1: Write the failing tests**

`v2/libs/test-kit/src/mail.spec.ts`:

```ts
import { bareMessageId, dsnFor, headerOf, parseHeaders, rfc822, type FetchedMail } from './mail';

describe('mail builders (no server needed)', () => {
  it('rfc822 builds a CRLF message with an encoded non-ASCII subject and a bracketed Message-ID', () => {
    const raw = rfc822({ from: 'Deniz <deniz@customer.example.org>', to: 'destek@biz.example.com', subject: 'Sipariş', text: 'a\nb', messageId: 'm1@customer.example.org', headers: { 'X-Test': '1' } });
    expect(raw).toBe([
      'From: Deniz <deniz@customer.example.org>', 'To: destek@biz.example.com', `Subject: =?UTF-8?B?${Buffer.from('Sipariş').toString('base64')}?=`,
      'Message-ID: <m1@customer.example.org>', 'Date: Fri, 02 Oct 2026 10:00:00 +0000', 'MIME-Version: 1.0',
      'Content-Type: text/plain; charset=utf-8', 'Content-Transfer-Encoding: 8bit', 'X-Test: 1', '', 'a', 'b',
    ].join('\r\n'));
  });

  it('dsnFor is an RFC 3464 report that names the failed recipient and carries the original Message-ID', () => {
    const raw = dsnFor({ reportingMta: 'mx.customer.example.org', originalMessageId: '<row-1@biz.example.com>', recipient: 'gone@customer.example.org', status: '5.1.1', diagnostic: '550 5.1.1 User unknown', to: 'destek@biz.example.com', messageId: 'dsn-1@mx.customer.example.org' });
    const h = parseHeaders(raw);
    expect(h['content-type']?.[0]).toMatch(/^multipart\/report; report-type=delivery-status; boundary="dsn-[0-9a-f]{12}"$/);
    expect(h['from']).toEqual(['Mail Delivery System <MAILER-DAEMON@mx.customer.example.org>']);
    expect(raw).toContain('Final-Recipient: rfc822; gone@customer.example.org\r\nAction: failed\r\nStatus: 5.1.1\r\nDiagnostic-Code: smtp; 550 5.1.1 User unknown');
    expect(raw).toContain('Content-Type: text/rfc822-headers\r\n\r\nMessage-ID: <row-1@biz.example.com>');
    expect(dsnFor({ reportingMta: 'mx', originalMessageId: 'x', recipient: 'r@x.test', status: '4.2.2', diagnostic: 'full', to: 't@x.test' })).toContain('Action: delayed');
  });

  it('parseHeaders unfolds and keeps repeated headers in order; headerOf is case-insensitive', () => {
    const h = parseHeaders('Received: a\r\nReceived: b\r\nReferences: <1@x>\r\n <2@x>\r\n\r\nbody: not a header');
    expect(h).toEqual({ received: ['a', 'b'], references: ['<1@x> <2@x>'] });
    const mail: FetchedMail = { uid: 1, messageId: null, subject: null, from: null, headers: h, text: '', raw: '' };
    expect(headerOf(mail, 'REFERENCES')).toBe('<1@x> <2@x>');
    expect(headerOf(mail, 'X-None')).toBeNull();
    expect(bareMessageId(' <a@b> ')).toBe('a@b');
  });
});
```

`v2/libs/test-kit/test/greenmail.contract.spec.ts` (synthetic parties only, spec §10.6; the read-only test carries its own control, because imapflow's fetches `PEEK` and a SELECT alone would not set `\Seen` either — the control proves the measurement can see the flag at all):

```ts
import { ImapFlow } from 'imapflow';
import { createTransport } from 'nodemailer';
import {
  deliver, deliverRaw, dsnFor, headerOf, readMailbox, removeTestContainers, requireDocker, rfc822, startGreenMail,
  type GreenMail,
} from '../src';

const BIZ = 'destek@biz.example.com';
const CUSTOMER = 'deniz@customer.example.org';
const PASSWORD = 'greenmail-not-a-real-password';

/** Flags of every message, read with EXAMINE; with `markSeen` the messages are first marked \\Seen through a SELECT
 *  (the control that proves this helper can see the flag at all). */
async function flagsOf(gm: GreenMail, user: string, opts: { markSeen?: boolean } = {}): Promise<string[][]> {
  const c = new ImapFlow({ host: gm.host, port: gm.imapPort, secure: false, doSTARTTLS: false, auth: { user, pass: PASSWORD }, logger: false, disableAutoIdle: true });
  c.on('error', () => undefined);
  await c.connect();
  try {
    if (opts.markSeen) {
      const rw = await c.getMailboxLock('INBOX', { readOnly: false });
      try {
        await c.messageFlagsAdd('1:*', ['\\Seen']);
      } finally {
        rw.release();
      }
    }
    const lock = await c.getMailboxLock('INBOX', { readOnly: true });
    try {
      const all = await c.fetchAll('1:*', { uid: true, flags: true });
      return all.map((m) => [...(m.flags ?? new Set<string>())].sort());
    } finally {
      lock.release();
    }
  } finally {
    await c.logout().catch(() => undefined);
  }
}

describe('GreenMail rig (spec §13.1, contracts §3.8)', () => {
  let gm: GreenMail;
  beforeAll(async () => {
    await requireDocker();
    gm = await startGreenMail();
  });
  afterEach(async () => {
    await gm.reset();
  });
  afterAll(async () => {
    await gm?.stop();
    await removeTestContainers();
  });

  it('listens on random loopback ports, none of them the container ports', () => {
    expect(gm.host).toBe('127.0.0.1');
    for (const p of [gm.smtpPort, gm.smtpsPort, gm.imapPort, gm.imapsPort, gm.apiPort]) {
      expect(p).toBeGreaterThan(1024);
      expect([3025, 3465, 3143, 3993, 8080]).not.toContain(p);
    }
  });

  it('offers IMAP IDLE and no STARTTLS on either protocol: what plan 06 can rely on (spec §13.1)', async () => {
    const c = new ImapFlow({ host: gm.host, port: gm.imapPort, secure: false, doSTARTTLS: false, auth: { user: BIZ, pass: PASSWORD }, logger: false, disableAutoIdle: true });
    c.on('error', () => undefined);
    await c.connect();
    try {
      expect(c.capabilities.has('IDLE')).toBe(true);
      expect(c.capabilities.has('STARTTLS')).toBe(false);
    } finally {
      await c.logout().catch(() => undefined);
    }
  });

  it('implicit TLS on SMTPS and IMAPS verifies against caPem with hostname checking on; without the CA it is refused', async () => {
    expect(gm.caPem).toMatch(/^-----BEGIN CERTIFICATE-----\n[\s\S]+\n-----END CERTIFICATE-----$/);
    const trusted = createTransport({ host: gm.host, port: gm.smtpsPort, secure: true, tls: { ca: gm.caPem } });
    const untrusted = createTransport({ host: gm.host, port: gm.smtpsPort, secure: true });
    try {
      await expect(trusted.verify()).resolves.toBe(true);
      await expect(untrusted.verify()).rejects.toMatchObject({ code: 'ESOCKET' });
    } finally {
      trusted.close();
      untrusted.close();
    }
    const imaps = new ImapFlow({ host: gm.host, port: gm.imapsPort, secure: true, tls: { ca: gm.caPem }, auth: { user: BIZ, pass: PASSWORD }, logger: false, disableAutoIdle: true });
    imaps.on('error', () => undefined);
    await imaps.connect();
    await imaps.logout();
    const bare = new ImapFlow({ host: gm.host, port: gm.imapsPort, secure: true, auth: { user: BIZ, pass: PASSWORD }, logger: false, disableAutoIdle: true });
    bare.on('error', () => undefined);
    await expect(bare.connect()).rejects.toMatchObject({ code: 'DEPTH_ZERO_SELF_SIGNED_CERT' });
  });

  it('delivers and reads back with the headers the server stored: Message-ID, threading, a non-ASCII subject', async () => {
    const first = await deliver(gm, { from: CUSTOMER, to: BIZ, subject: 'Sipariş durumu — çğıöşü', text: 'Merhaba,\nsiparişim nerede?' });
    expect(first.messageId).not.toMatch(/[<>]/);
    await deliver(gm, {
      from: CUSTOMER, to: BIZ, subject: 'Re: Sipariş', text: 'Bir daha soruyorum.',
      messageId: 'second-0001@customer.example.org', inReplyTo: first.messageId, references: [first.messageId],
      headers: { 'X-Test-Marker': 'v=1; run=abc' },
    });

    const mails = await readMailbox(gm, { user: BIZ, password: PASSWORD });
    expect(mails).toHaveLength(2);
    const [a, b] = mails as [(typeof mails)[number], (typeof mails)[number]];
    expect(a.messageId).toBe(first.messageId);
    expect(a.subject).toBe('Sipariş durumu — çğıöşü');
    expect(a.from).toBe(CUSTOMER);
    expect(a.text.replace(/\r\n/g, '\n').trim()).toBe('Merhaba,\nsiparişim nerede?');
    expect(b.messageId).toBe('second-0001@customer.example.org');
    expect(headerOf(b, 'In-Reply-To')).toBe(`<${first.messageId}>`);
    expect(headerOf(b, 'references')).toBe(`<${first.messageId}>`);
    expect(headerOf(b, 'x-test-marker')).toBe('v=1; run=abc');
    expect(headerOf(b, 'X-Absent')).toBeNull();
    expect(b.raw).toContain('Bir daha soruyorum.');
  });

  it('reading is read-only: no \\Seen flag appears, however often a test looks', async () => {
    await deliver(gm, { from: CUSTOMER, to: BIZ, subject: 'okunmamış', text: 'x' });
    await readMailbox(gm, { user: BIZ, password: PASSWORD });
    await readMailbox(gm, { user: BIZ, password: PASSWORD });
    const flags = await flagsOf(gm, BIZ);
    expect(flags).toHaveLength(1);
    expect(flags.flat()).not.toContain('\\Seen');
    // control: the measurement sees \Seen once something really sets it
    expect((await flagsOf(gm, BIZ, { markSeen: true })).flat()).toContain('\\Seen');
  });

  it('delivers a raw message unchanged: rfc822() and an RFC 3464 report from dsnFor()', async () => {
    await deliverRaw(gm, {
      from: CUSTOMER, to: BIZ,
      raw: rfc822({ from: `Deniz <${CUSTOMER}>`, to: BIZ, subject: 'Merhaba dünya', text: 'satır 1\nsatır 2', messageId: 'raw-0001@customer.example.org' }),
    });
    await deliverRaw(gm, {
      from: 'MAILER-DAEMON@mx.customer.example.org', to: BIZ,
      raw: dsnFor({
        reportingMta: 'mx.customer.example.org', originalMessageId: 'ledger-row-1@biz.example.com',
        recipient: 'gone@customer.example.org', status: '5.1.1', diagnostic: '550 5.1.1 User unknown', to: BIZ,
      }),
    });
    const [raw, dsn] = (await readMailbox(gm, { user: BIZ, password: PASSWORD })) as [import('../src').FetchedMail, import('../src').FetchedMail];
    expect(raw.messageId).toBe('raw-0001@customer.example.org');
    expect(raw.subject).toBe('Merhaba dünya');
    expect(raw.text.replace(/\r\n/g, '\n')).toBe('satır 1\nsatır 2');
    expect(headerOf(dsn, 'content-type')).toMatch(/^multipart\/report; report-type=delivery-status/);
    expect(dsn.raw).toContain('Status: 5.1.1');
    expect(dsn.raw).toContain('Action: failed');
    expect(dsn.raw).toContain('Message-ID: <ledger-row-1@biz.example.com>');
    expect(dsn.text).toContain('This is the mail system at host mx.customer.example.org.');
  });

  it('reset() empties every mailbox', async () => {
    await deliver(gm, { from: CUSTOMER, to: BIZ, subject: 's', text: 't' });
    await gm.reset();
    expect(await readMailbox(gm, { user: BIZ, password: PASSWORD })).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/mail.spec.ts; pnpm --filter @jeeta/test-kit exec jest --config jest.contract.config.cjs --runInBand test/greenmail.contract.spec.ts`
Expected: both FAIL — `Cannot find module './mail' from 'src/mail.spec.ts'`, and in the contract suite `startGreenMail` / `deliver` are not exported by `../src` (TypeError `… is not a function`).

- [ ] **Step 3: Implement**

**3a — `docker.ts`.** Before:

```ts
/** Images by digest (contracts §11 a). GreenMail's digest is pinned and added by the plan that builds the GreenMail rig. */
export const TEST_IMAGES = {
  postgres: 'postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea',
  nats: 'nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4',
} as const;
```

After:

```ts
/** Images by digest (contracts §11 a). GreenMail: the multi-arch index of greenmail/standalone 2.1.0 (plan 01c). */
export const TEST_IMAGES = {
  postgres: 'postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea',
  nats: 'nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4',
  greenmail: 'greenmail/standalone:2.1.0@sha256:308685b99ad840f05bd2dee43f47f7956f876adbf396523f68166f078300cd29',
} as const;
```

(Plan 01a's `postgres.spec.ts` checks that every `TEST_IMAGES` value is pinned by digest; the new entry is.)

**3b — `mail.ts`.** From `v2/`, take v1's mail-client section (the v1 file is not modified):

```bash
sed -n '240,363p' ../backend/test/e2e/email-live-loop.realdb.e2e-spec.ts > libs/test-kit/src/mail.ts
```

Then replace its content with the version below. Edits against v1: `deliver(smtpPort, smtpHost, envelope, message)` with its hard-coded `auth: { user: envelope.from, pass: MAILBOX_PASSWORD }` → `deliver(gm, mail)` with no auth (GreenMail runs with authentication off) and `ignoreTLS: true`, resolving with the Message-ID; the raw form `{ raw }` of v1's `message` argument becomes its own `deliverRaw(gm, { from, to, raw })`; `StoredMail { uid, raw, parsed: ParsedMail, header() }` → `FetchedMail` without mailparser (subject and sender from the IMAP envelope, the text from imapflow's decoded `download()` of the first `text/plain` part); `readMailbox(imapHost, address)` on port 993 with `secure: true` and the module-level password → `readMailbox(gm, { user, password, folder })` on the plain IMAP port with `secure: false, doSTARTTLS: false`, the `(client as any)` casts removed (imapflow 2.0.0 types `search`, `fetchOne`, `getMailboxLock`), still EXAMINE (`readOnly: true`); `headerOf(raw, name)` → `parseHeaders(raw)` (all values, lower-case names, unfolded — v1's unfolding rule) plus `headerOf(mail, name)`; `dsnFor(recipient, reportedBy)` with the module's `CUSTOMER_DOMAIN`, `TENANT_ADDRESS` and `SEED` → `dsnFor({ … })` taking every party as an argument, a status-derived `Action`, and a third `text/rfc822-headers` part with the original Message-ID; new `rfc822()`. Every Message-ID crosses the API without angle brackets (D35).

```ts
// The other end of the wire for e-mail tests: a mail client that is NOT the product (spec §7.6 "kendi SMTP/IMAP
// istemcisi", §13.1). Lifted with edits from v1 `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` lines 248-363
// (deliver, headerOf, readMailbox, dsnFor). Edits: GreenMail is reached on random loopback ports with explicit
// `secure: false` (no sslip.io name, no private /24, no tls.connect patch); readMailbox no longer needs mailparser
// (imapflow decodes the text part itself); every Message-ID crosses this API without angle brackets (D35); dsnFor
// takes its parties as arguments and carries the original Message-ID in a text/rfc822-headers part (RFC 3464).
import { randomBytes } from 'node:crypto';
import { ImapFlow, type MessageStructureObject } from 'imapflow';
import { createTransport } from 'nodemailer';
import type { GreenMail } from './greenmail';

/** One message as the server stored it. Header names are lower-case; values unfolded, in header order. */
export interface FetchedMail {
  uid: number;
  messageId: string | null;
  subject: string | null;
  from: string | null;
  headers: Record<string, string[]>;
  text: string;
  raw: string;
}

const CLIENT_TIMEOUT_MS = 20_000;

/** "<a@b>" → "a@b"; "a@b" stays. */
export const bareMessageId = (id: string): string => id.trim().replace(/^<(.*)>$/, '$1');
const bracketed = (id: string): string => `<${bareMessageId(id)}>`;

/** Sends one message into GreenMail as an outside party (the customer, a bounce daemon). Resolves with the
 *  Message-ID the message carried (no angle brackets). */
export async function deliver(
  gm: GreenMail,
  mail: {
    from: string; to: string; subject: string; text: string; headers?: Record<string, string>;
    messageId?: string; inReplyTo?: string; references?: string[];
  },
): Promise<{ messageId: string }> {
  const transport = createTransport({
    host: gm.host, port: gm.smtpPort, secure: false, ignoreTLS: true,
    connectionTimeout: CLIENT_TIMEOUT_MS, greetingTimeout: CLIENT_TIMEOUT_MS, socketTimeout: CLIENT_TIMEOUT_MS,
  });
  try {
    const messageId = bracketed(mail.messageId ?? `${randomBytes(8).toString('hex')}@test-kit.example.com`);
    await transport.sendMail({
      from: mail.from,
      to: mail.to,
      subject: mail.subject,
      text: mail.text,
      messageId,
      ...(mail.headers ? { headers: mail.headers } : {}),
      ...(mail.inReplyTo ? { inReplyTo: bracketed(mail.inReplyTo) } : {}),
      ...(mail.references ? { references: mail.references.map(bracketed) } : {}),
    });
    return { messageId: bareMessageId(messageId) };
  } finally {
    transport.close();
  }
}

/** Sends a ready-made message (rfc822(), dsnFor()) unchanged, with the given SMTP envelope. */
export async function deliverRaw(gm: GreenMail, mail: { from: string; to: string; raw: string }): Promise<void> {
  const transport = createTransport({
    host: gm.host, port: gm.smtpPort, secure: false, ignoreTLS: true,
    connectionTimeout: CLIENT_TIMEOUT_MS, greetingTimeout: CLIENT_TIMEOUT_MS, socketTimeout: CLIENT_TIMEOUT_MS,
  });
  try {
    await transport.sendMail({ envelope: { from: mail.from, to: [mail.to] }, raw: mail.raw });
  } finally {
    transport.close();
  }
}

/** The header block of a raw message, unfolded, as name (lower-case) → values in order. */
export function parseHeaders(raw: string): Record<string, string[]> {
  const head = raw.split(/\r?\n\r?\n/)[0] ?? '';
  const unfolded = head.replace(/\r?\n[ \t]+/g, ' ');
  const out: Record<string, string[]> = {};
  for (const line of unfolded.split(/\r?\n/)) {
    const at = line.indexOf(':');
    if (at <= 0) continue;
    const name = line.slice(0, at).trim().toLowerCase();
    (out[name] ??= []).push(line.slice(at + 1).trim());
  }
  return out;
}

/** The first value of a header, exactly as the server kept it (unfolded), or null. */
export function headerOf(mail: FetchedMail, name: string): string | null {
  return mail.headers[name.toLowerCase()]?.[0] ?? null;
}

function firstTextPlainPart(node: MessageStructureObject | undefined): string | null {
  if (!node) return null;
  if (node.type === 'text/plain' && node.disposition !== 'attachment') return node.part ?? '1';
  for (const child of node.childNodes ?? []) {
    const found = firstTextPlainPart(child);
    if (found !== null) return found;
  }
  return null;
}

async function streamToString(stream: NodeJS.ReadableStream): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of stream) chunks.push(typeof chunk === 'string' ? Buffer.from(chunk) : chunk);
  return Buffer.concat(chunks).toString('utf8');
}

/** Reads every message of a folder over IMAP with EXAMINE (read-only): the read sets no flag, so a test reading a
 *  mailbox never changes what the product sees (spec §7.2 "\Seen değişmez"). Oldest first. */
export async function readMailbox(gm: GreenMail, opts: { user: string; password: string; folder?: string }): Promise<FetchedMail[]> {
  const client = new ImapFlow({
    host: gm.host, port: gm.imapPort, secure: false, doSTARTTLS: false,
    auth: { user: opts.user, pass: opts.password }, logger: false, disableAutoIdle: true,
    connectionTimeout: CLIENT_TIMEOUT_MS, greetingTimeout: CLIENT_TIMEOUT_MS, socketTimeout: CLIENT_TIMEOUT_MS,
  });
  client.on('error', () => undefined); // a dropped socket surfaces as a rejected command below
  await client.connect();
  try {
    const lock = await client.getMailboxLock(opts.folder ?? 'INBOX', { readOnly: true });
    try {
      const uids = (await client.search({ all: true }, { uid: true })) || [];
      const out: FetchedMail[] = [];
      for (const uid of uids) {
        const msg = await client.fetchOne(String(uid), { uid: true, envelope: true, bodyStructure: true, source: true }, { uid: true });
        if (!msg || !msg.source) continue;
        const raw = msg.source.toString('utf8');
        const part = firstTextPlainPart(msg.bodyStructure);
        const text = part === null ? '' : await streamToString((await client.download(String(uid), part, { uid: true })).content);
        out.push({
          uid: msg.uid,
          messageId: msg.envelope?.messageId ? bareMessageId(msg.envelope.messageId) : null,
          subject: msg.envelope?.subject ?? null,
          from: msg.envelope?.from?.[0]?.address ?? null,
          headers: parseHeaders(raw),
          text,
          raw,
        });
      }
      return out;
    } finally {
      lock.release();
    }
  } finally {
    await client.logout().catch(() => undefined);
  }
}

/** RFC 2047 B-encoding for a header value that is not plain ASCII. */
const encodeWord = (value: string): string =>
  /^[\x20-\x7e]*$/.test(value) ? value : `=?UTF-8?B?${Buffer.from(value, 'utf8').toString('base64')}?=`;

/** A complete RFC 5322 text/plain message (CRLF line ends, 8bit UTF-8 body). Date defaults to a fixed instant so a
 *  fixture is byte-stable. */
export function rfc822(opts: {
  from: string; to: string; subject: string; text: string; messageId: string; date?: string; headers?: Record<string, string>;
}): string {
  const lines = [
    `From: ${opts.from}`,
    `To: ${opts.to}`,
    `Subject: ${encodeWord(opts.subject)}`,
    `Message-ID: ${bracketed(opts.messageId)}`,
    `Date: ${opts.date ?? 'Fri, 02 Oct 2026 10:00:00 +0000'}`,
    'MIME-Version: 1.0',
    'Content-Type: text/plain; charset=utf-8',
    'Content-Transfer-Encoding: 8bit',
    ...Object.entries(opts.headers ?? {}).map(([k, v]) => `${k}: ${v}`),
  ];
  return `${lines.join('\r\n')}\r\n\r\n${opts.text.replace(/\r?\n/g, '\r\n')}`;
}

/** A real RFC 3464 delivery status notification for one recipient, as a bounce daemon sends it. The original
 *  Message-ID travels in the text/rfc822-headers part, which is what ties a bounce to the ledger row (spec §7.2). */
export function dsnFor(opts: {
  reportingMta: string; originalMessageId: string; recipient: string; status: string; diagnostic: string;
  to: string; messageId?: string; date?: string;
}): string {
  const action = opts.status.startsWith('5') ? 'failed' : opts.status.startsWith('4') ? 'delayed' : 'delivered';
  const boundary = `dsn-${randomBytes(6).toString('hex')}`;
  const body = [
    `--${boundary}`,
    'Content-Type: text/plain; charset=utf-8',
    '',
    `This is the mail system at host ${opts.reportingMta}.`,
    '',
    `--${boundary}`,
    'Content-Type: message/delivery-status',
    '',
    `Reporting-MTA: dns; ${opts.reportingMta}`,
    '',
    `Final-Recipient: rfc822; ${opts.recipient}`,
    `Action: ${action}`,
    `Status: ${opts.status}`,
    `Diagnostic-Code: smtp; ${opts.diagnostic}`,
    '',
    `--${boundary}`,
    'Content-Type: text/rfc822-headers',
    '',
    `Message-ID: ${bracketed(opts.originalMessageId)}`,
    `To: ${opts.recipient}`,
    '',
    `--${boundary}--`,
  ].join('\r\n');
  return [
    `From: Mail Delivery System <MAILER-DAEMON@${opts.reportingMta}>`,
    `To: ${opts.to}`,
    'Subject: Undelivered Mail Returned to Sender',
    `Message-ID: ${bracketed(opts.messageId ?? `dsn-${randomBytes(6).toString('hex')}@${opts.reportingMta}`)}`,
    `Date: ${opts.date ?? 'Fri, 02 Oct 2026 10:05:00 +0000'}`,
    'MIME-Version: 1.0',
    `Content-Type: multipart/report; report-type=delivery-status; boundary="${boundary}"`,
    '',
    body,
  ].join('\r\n');
}
```

**3c — `greenmail.ts`** (the container start follows v1 lines 459–481 without the private /24, the sslip.io name and the `tls.connect` patch; `GREENMAIL_OPTS` are the image's own defaults — read with `docker inspect` — stated explicitly):

```ts
// GreenMail — a real SMTP + IMAP server — for contract tests (spec §13.1: "sözleşme testleri GreenMail'e rastgele döngü
// portundan bağlanır"). One container per suite, every port published on a random 127.0.0.1 port, authentication off so
// a mailbox comes into existence on first use (as in v1 `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` lines
// 459-481, minus its private /24, sslip.io name and tls.connect patch). GreenMail 2.1.0 offers implicit TLS on 3465 /
// 3993 and no STARTTLS. The image's own certificate cannot be verified (CN "GreenMail selfsigned Test Certificate", no
// subject alternative name) and expires on 2027-01-08, so every container makes its own with the image's keytool: a
// self-signed certificate for 127.0.0.1 / localhost, valid two days, returned as `caPem` — a test of the TLS path
// passes it as the adapter's optional CA (spec §13.1 "`secure`, isteğe bağlı CA") with hostname checking on.
import { TEST_IMAGES, docker, ensureImage, labelArgs, publishedPort, randomName, waitForPort } from './docker';

export interface GreenMail {
  host: string;
  smtpPort: number;
  smtpsPort: number;
  imapPort: number;
  imapsPort: number;
  /** GreenMail's REST API (GET /api/service/readiness, POST /api/service/reset). */
  apiPort: number;
  /** PEM of the self-signed certificate behind smtpsPort and imapsPort (subject alternative names IP 127.0.0.1 and
   *  DNS localhost): the CA a `secure: true` client trusts. Test-only, made fresh for this container. */
  caPem: string;
  /** Deletes every mailbox and message (POST /api/service/reset). */
  reset(): Promise<void>;
  stop(): Promise<void>;
}

/** The container's own test keystore (a fixed, public test password: it protects nothing). */
const KEYSTORE = '/tmp/jeeta-test-kit.p12';
const KEYSTORE_PASSWORD = 'changeit';

/** The image's own default options, stated explicitly — all protocols, every interface, authentication disabled — with
 *  the keystore made at start instead of the image's /home/greenmail/greenmail.p12. */
export const GREENMAIL_OPTS =
  `-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.tls.keystore.file=${KEYSTORE} ` +
  `-Dgreenmail.tls.keystore.password=${KEYSTORE_PASSWORD} -Dgreenmail.auth.disabled`;

/** The container's command: keytool makes the certificate, then the image's own start script runs GreenMail. */
const START_SCRIPT =
  `keytool -genkeypair -alias greenmail -keyalg RSA -keysize 2048 -validity 2 -dname "CN=127.0.0.1, OU=jeeta-v2-test-kit" ` +
  `-ext "SAN=IP:127.0.0.1,DNS:localhost" -keystore ${KEYSTORE} -storetype PKCS12 -storepass ${KEYSTORE_PASSWORD} ` +
  `-keypass ${KEYSTORE_PASSWORD} && exec /home/greenmail/run_greenmail.sh`;

const pause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

async function waitReady(apiUrl: string, timeoutMs: number): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last = 'no answer';
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`${apiUrl}/api/service/readiness`);
      const body = await res.text();
      if (res.ok) return;
      last = `${res.status} ${body}`;
    } catch (e) {
      last = (e as Error).message;
    }
    await pause(300);
  }
  throw new Error(`GreenMail never became ready at ${apiUrl} (last: ${last})`);
}

/** TEST_IMAGES.greenmail on random loopback ports; resolves once SMTP, IMAP and the REST API answer. */
export async function startGreenMail(): Promise<GreenMail> {
  await ensureImage(TEST_IMAGES.greenmail);
  const name = randomName('jeeta-v2-test-greenmail');
  await docker([
    'run', '-d', '--name', name, ...labelArgs(), '-e', `GREENMAIL_OPTS=${GREENMAIL_OPTS}`,
    '-p', '127.0.0.1::3025', '-p', '127.0.0.1::3465', '-p', '127.0.0.1::3143', '-p', '127.0.0.1::3993', '-p', '127.0.0.1::8080',
    '--entrypoint', 'sh', TEST_IMAGES.greenmail, '-c', START_SCRIPT,
  ]);
  const [smtpPort, smtpsPort, imapPort, imapsPort, apiPort] = await Promise.all(
    [3025, 3465, 3143, 3993, 8080].map((p) => publishedPort(name, p)),
  ) as [number, number, number, number, number];
  const apiUrl = `http://127.0.0.1:${apiPort}`;
  await waitReady(apiUrl, 90_000);
  await waitForPort('127.0.0.1', smtpPort, 30_000, "GreenMail's SMTP");
  await waitForPort('127.0.0.1', imapPort, 30_000, "GreenMail's IMAP");
  const caPem = await docker(['exec', name, 'keytool', '-exportcert', '-rfc', '-alias', 'greenmail', '-keystore', KEYSTORE, '-storepass', KEYSTORE_PASSWORD]);
  if (!/^-----BEGIN CERTIFICATE-----\n[\s\S]+\n-----END CERTIFICATE-----$/.test(caPem)) throw new Error(`GreenMail: no test certificate (${caPem.slice(0, 200)})`);
  return {
    host: '127.0.0.1',
    smtpPort,
    smtpsPort,
    imapPort,
    imapsPort,
    apiPort,
    caPem,
    reset: async () => {
      const res = await fetch(`${apiUrl}/api/service/reset`, { method: 'POST' });
      if (!res.ok) throw new Error(`GreenMail reset failed: ${res.status} ${await res.text()}`);
    },
    stop: async () => {
      await docker(['rm', '-f', '-v', name]);
    },
  };
}
```

**3d — `index.ts`.** Append to `v2/libs/test-kit/src/index.ts`:

```ts
export type { GreenMail } from './greenmail';
export { startGreenMail } from './greenmail';
export type { FetchedMail } from './mail';
export { deliver, deliverRaw, readMailbox, headerOf, rfc822, dsnFor } from './mail';
```

- [ ] **Step 4: Run them and see them pass**

Docker must be running — without it the contract suite fails, which is the rule:

```bash
pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/mail.spec.ts
pnpm --filter @jeeta/test-kit exec jest --config jest.contract.config.cjs --runInBand test/greenmail.contract.spec.ts
docker ps -a --filter label=jeeta-v2-test=1 --format '{{.Names}}'
DOCKER_HOST=unix:///nonexistent.sock pnpm --filter @jeeta/test-kit exec jest --config jest.contract.config.cjs --runInBand test/greenmail.contract.spec.ts
pnpm build && pnpm typecheck && pnpm lint && pnpm arch
```

Expected: unit `Tests: 3 passed, 3 total`; contract `Tests: 7 passed, 7 total` (about 9 s once `greenmail/standalone` is pulled — keytool makes the container's certificate first; the first run pulls ~450 MB by digest); `docker ps` prints nothing; the `DOCKER_HOST` run FAILS with `Docker is required for this suite and is not reachable: …` in `beforeAll` and 7 failed tests — not skipped ones; the gates are silent or `✔ no dependency violations found (…)`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/docker.ts v2/libs/test-kit/src/greenmail.ts v2/libs/test-kit/src/mail.ts v2/libs/test-kit/src/mail.spec.ts \
  v2/libs/test-kit/src/index.ts v2/libs/test-kit/test/greenmail.contract.spec.ts
git commit -m "feat(v2-test-kit): GreenMail rig with the test's own SMTP and read-only IMAP client"
cd v2
```


### Task 3: The scripted LLM

Spec §6.2 ("betikli LLM") and §13.1 (CI runs the agent and the compose smoke with a scripted model, never the real API); contracts §3.8 and the `LlmPort` of §6.4(e) (`v2/libs/contracts/src/ports/llm.ts`, D28), with X7. Plan 08's reply-quality suite and plan 09's smoke test script the model with it.

**Files:**
- Create: `v2/libs/test-kit/src/scripted-llm.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/scripted-llm.spec.ts`

**Interfaces:**
- Consumes: `LlmPort`, `LlmRequest`, `LlmResponse`, `LlmFailure`, `LlmHealth` from `@jeeta/contracts` (plan 01a, generated from contracts §6.4(e)).
- Produces (from `@jeeta/test-kit`): `type ScriptedLlmStep = LlmResponse | LlmFailure | ((req: LlmRequest) => LlmResponse | LlmFailure)`; `class ScriptedLlm implements LlmPort { constructor(steps: ScriptedLlmStep[]); complete(req: LlmRequest, signal?: AbortSignal): Promise<LlmResponse | LlmFailure>; probe(model: string): Promise<LlmResponse | LlmFailure>; health(): LlmHealth; calls(): ReadonlyArray<LlmRequest>; remaining(): number }`.

- [ ] **Step 1: Write the failing test**

`v2/libs/test-kit/src/scripted-llm.spec.ts`:

```ts
import type { LlmFailure, LlmRequest, LlmResponse } from '@jeeta/contracts';
import { ScriptedLlm } from './scripted-llm';

const req = (text: string): LlmRequest => ({
  model: 'model-from-config', system: 's', messages: [{ role: 'user', content: [{ type: 'text', text }] }],
  maxTokens: 300, tools: [], timeoutMs: 60_000, metadata: { attemptId: null, conversationId: null },
});
const reply = (text: string): LlmResponse => ({
  ok: true, content: [{ type: 'text', text }], stopReason: 'end_turn',
  usage: { inputTokens: 1, outputTokens: 1, cacheReadTokens: 0, cacheWriteTokens: 0 }, model: 'm', requestId: 'r', latencyMs: 5,
});
const failure = (code: LlmFailure['code']): LlmFailure => ({ ok: false, code, message: code, retriable: true, requestId: null, latencyMs: 1 });

describe('ScriptedLlm', () => {
  it('answers the scripted steps in order and records every request', async () => {
    const llm = new ScriptedLlm([reply('bir'), (r) => reply(`echo:${(r.messages[0]?.content[0] as { text: string }).text}`)]);
    expect(await llm.complete(req('a'))).toEqual(reply('bir'));
    expect(await llm.complete(req('b'))).toEqual(reply('echo:b'));
    expect(llm.calls().map((c) => (c.messages[0]?.content[0] as { text: string }).text)).toEqual(['a', 'b']);
    expect(llm.remaining()).toBe(0);
  });

  it('an empty script answers SCRIPT_EXHAUSTED and makes remaining() negative, so a too-chatty caller fails its test', async () => {
    const llm = new ScriptedLlm([]);
    const r = await llm.complete(req('x'));
    expect(r).toMatchObject({ ok: false, code: 'SCRIPT_EXHAUSTED', retriable: false });
    expect(llm.remaining()).toBe(-1);
  });

  it('an aborted signal answers ABORTED without consuming a step', async () => {
    const llm = new ScriptedLlm([reply('later')]);
    const ac = new AbortController();
    ac.abort();
    expect(await llm.complete(req('x'), ac.signal)).toMatchObject({ ok: false, code: 'ABORTED' });
    expect(llm.remaining()).toBe(1);
  });

  it('probe() consumes the next step like complete() and health() follows the results', async () => {
    const llm = new ScriptedLlm([failure('BREAKER_OPEN'), reply('pong')]);
    expect(await llm.probe('m')).toMatchObject({ ok: false, code: 'BREAKER_OPEN' });
    expect(llm.health()).toMatchObject({ breaker: 'open', lastErrorCode: 'BREAKER_OPEN', lastSuccessAt: null });
    expect(await llm.probe('m')).toMatchObject({ ok: true });
    expect(llm.health()).toMatchObject({ breaker: 'closed' });
    expect(llm.health().lastSuccessAt).not.toBeNull();
    expect(llm.calls()).toHaveLength(2);
    expect(llm.calls()[0]).toMatchObject({ model: 'm', maxTokens: 1, tools: [] });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/scripted-llm.spec.ts`
Expected: FAIL with `Cannot find module './scripted-llm' from 'src/scripted-llm.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/libs/test-kit/src/scripted-llm.ts` (never rejects, like the port; an aborted signal answers `ABORTED` without consuming a step; a call on an empty script answers `SCRIPT_EXHAUSTED` and drives `remaining()` below zero, so `expect(llm.remaining()).toBe(0)` catches both an unused answer and one call too many):

```ts
// Scripted LLM (spec §6.2 "betikli LLM"; contracts §3.8, §6.4(e) LlmPort). Answers the queued steps in order; never
// rejects, exactly like the port it stands in for.
import type { LlmFailure, LlmHealth, LlmPort, LlmRequest, LlmResponse } from '@jeeta/contracts';

export type ScriptedLlmStep = LlmResponse | LlmFailure | ((req: LlmRequest) => LlmResponse | LlmFailure);

/** The request the scripted probe records: the smallest call the breaker's half-open probe would make. */
const probeRequest = (model: string): LlmRequest => ({
  model, system: '', messages: [{ role: 'user', content: [{ type: 'text', text: 'ping' }] }],
  maxTokens: 1, tools: [], timeoutMs: 60_000, metadata: { attemptId: null, conversationId: null },
});

export class ScriptedLlm implements LlmPort {
  private readonly steps: ScriptedLlmStep[];
  private readonly seen: LlmRequest[] = [];
  private overrun = 0;
  private lastSuccessAt: string | null = null;
  private lastErrorAt: string | null = null;
  private lastError: LlmFailure['code'] | null = null;
  private lastWasBreakerOpen = false;

  constructor(steps: ScriptedLlmStep[]) {
    this.steps = [...steps];
  }

  complete(req: LlmRequest, signal?: AbortSignal): Promise<LlmResponse | LlmFailure> {
    this.seen.push(req);
    if (signal?.aborted) return Promise.resolve(this.note({ ok: false, code: 'ABORTED', message: 'aborted before the call', retriable: false, requestId: null, latencyMs: 0 }));
    return Promise.resolve(this.note(this.next(req)));
  }

  /** The breaker's half-open probe; consumes the next step like complete(). */
  probe(model: string): Promise<LlmResponse | LlmFailure> {
    const req = probeRequest(model);
    this.seen.push(req);
    return Promise.resolve(this.note(this.next(req)));
  }

  /** Derived from the script results so far: the breaker reads 'open' while the last failure was BREAKER_OPEN. */
  health(): LlmHealth {
    return {
      lastSuccessAt: this.lastSuccessAt,
      lastErrorAt: this.lastErrorAt,
      lastErrorCode: this.lastError,
      breaker: this.lastWasBreakerOpen ? 'open' : 'closed',
    };
  }

  calls(): ReadonlyArray<LlmRequest> {
    return this.seen;
  }

  /** Steps not used yet, minus every call that found the script empty: a test that expects remaining() to be 0 fails
   *  both when a scripted answer was never asked for and when the code under test called once too often. */
  remaining(): number {
    return this.steps.length - this.overrun;
  }

  private next(req: LlmRequest): LlmResponse | LlmFailure {
    const step = this.steps.shift();
    if (step === undefined) {
      this.overrun += 1;
      return { ok: false, code: 'SCRIPT_EXHAUSTED', message: `no scripted step left for call ${this.seen.length}`, retriable: false, requestId: null, latencyMs: 0 };
    }
    return typeof step === 'function' ? step(req) : step;
  }

  private note(result: LlmResponse | LlmFailure): LlmResponse | LlmFailure {
    const at = new Date().toISOString();
    this.lastWasBreakerOpen = !result.ok && result.code === 'BREAKER_OPEN';
    if (result.ok) {
      this.lastSuccessAt = at;
    } else {
      this.lastErrorAt = at;
      this.lastError = result.code;
    }
    return result;
  }
}
```

Append to `v2/libs/test-kit/src/index.ts`:

```ts
export type { ScriptedLlmStep } from './scripted-llm';
export { ScriptedLlm } from './scripted-llm';
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/scripted-llm.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 4 passed, 4 total`; typecheck and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/scripted-llm.ts v2/libs/test-kit/src/scripted-llm.spec.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): scripted LLM that answers the queued steps in order"
cd v2
```


### Task 4: The scripted device driver — adb, UI driver and notification source doubles

Spec §6.2 ("betikli cihaz sürücüsü"), §7.5 ("adb çağrıları": raw argv, positive success markers; "Çit jetonunu adaptör denetler": a stale lease token changes nothing; the notification dump's package filter may match a prefix), §13.1 (the drivers are unit-tested on sanitised dumps). Contracts §3.8 and the device ports of §6.5(e) (`v2/libs/contracts/src/ports/device.ts`, D28, D85), with X7. The adb capture follows v1 `desktop/src/adb.spec.ts` lines 22–34 (`script()` records every argv as an array, so a test proves that no shell string was ever built). Plans 05 and 11 build the phone service on these doubles.

**Files:**
- Create: `v2/libs/test-kit/src/scripted-device.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/scripted-device.spec.ts`

**Interfaces:**
- Consumes: `AdbPort`, `AdbCall`, `AdbResult`, `AdbErrorCode`, `AdbDeviceEntry`, `READ_ONLY_ADB_COMMANDS`, `LeaseGuard`, `UiDriver`, `UiElementRef`, `UiError`, `UiSelectorChain`, `NotificationSource`, `NotificationRecord`, `NotificationPollResult` from `@jeeta/contracts`; `Result` from `@jeeta/kernel`.
- Produces (from `@jeeta/test-kit`): `type ScriptedAdbStep = { match: (args: readonly string[]) => boolean; stdout?: string; stderr?: string; fail?: string }`; `class ScriptedAdb implements AdbPort { constructor(steps: ScriptedAdbStep[]); argvs(): ReadonlyArray<readonly string[]>; unmatched(): ReadonlyArray<readonly string[]> }`; `class ScriptedUiDriver implements UiDriver { constructor(opts: { initial: string; screens: Readonly<Record<string, string>>; transitions?: ReadonlyArray<{ on: string; to: string }> }); actions(): ReadonlyArray<string>; currentScreen(): string; expireLease(): void }`; `class FakeNotificationSource implements NotificationSource { push(serial: string, records: NotificationRecord[]): void; failNext(code: string): void }`. Module-internal: `parseUiFixture(xml): FixtureNode[]`.

- [ ] **Step 1: Write the failing test**

`v2/libs/test-kit/src/scripted-device.spec.ts` (the UI fixtures are synthetic — an invented package `com.example.chat`, invented names — never a recorded dump, spec §10.6):

```ts
import type { LeaseGuard, NotificationRecord } from '@jeeta/contracts';
import { FakeNotificationSource, ScriptedAdb, ScriptedUiDriver, parseUiFixture } from './scripted-device';

const guard = (token: string, current = true): LeaseGuard => ({ token, signal: new AbortController().signal, isCurrent: () => current });
const SERIAL = 'emulator-5554';

describe('ScriptedAdb (AdbPort)', () => {
  it('hands every argument through as its own argv member, byte for byte — shell metacharacters included', async () => {
    const adb = new ScriptedAdb([{ match: (a) => a.includes('am'), stdout: 'Status: ok\n' }]);
    const text = `a; b 'c' $(rm -rf /) & "d" \\ e\nçğıöşü 🙂`;
    const r = await adb.execOut({ serial: SERIAL, args: ['am', 'start', '-W', '-d', text], timeoutMs: 5_000, successMarker: 'Status: ok' }, guard('b:1'));
    expect(r.ok).toBe(true);
    expect(adb.argvs()).toEqual([['-s', SERIAL, 'exec-out', 'am', 'start', '-W', '-d', text]]);
  });

  it('judges success by the positive marker, never by "it printed something"', async () => {
    const adb = new ScriptedAdb([{ match: (a) => a.includes('dumpsys'), stdout: 'garbage without the list header' }]);
    const r = await adb.execOut({ serial: SERIAL, args: ['dumpsys', 'notification', '--noredact'], timeoutMs: 1_000, successMarker: 'NotificationRecord' }, null);
    expect(r).toMatchObject({ ok: false, code: 'MARKER_MISSING' });
  });

  it('refuses a mutating command without a lease and a stale lease, and spawns nothing for either', async () => {
    const adb = new ScriptedAdb([{ match: () => true, stdout: 'ok' }]);
    expect(await adb.execOut({ serial: SERIAL, args: ['input', 'tap', '1', '2'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(await adb.execOut({ serial: SERIAL, args: ['input', 'tap', '1', '2'], timeoutMs: 1_000, successMarker: null }, guard('b:1', false))).toMatchObject({ ok: false, code: 'LEASE_STALE' });
    const aborted = new AbortController();
    aborted.abort();
    expect(await adb.forceStop(SERIAL, 'com.example.app', { token: 'b:2', signal: aborted.signal, isCurrent: () => true })).toMatchObject({ ok: false, code: 'LEASE_STALE' });
    expect(await adb.reboot(SERIAL, 1_000, guard('b:3', false))).toMatchObject({ ok: false, code: 'LEASE_STALE' });
    expect(adb.argvs()).toEqual([]);
    // a read-only command needs no lease
    expect(await adb.execOut({ serial: SERIAL, args: ['pm', 'list', 'packages'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: true });
  });

  it('lists an unmatched call and answers SPAWN_FAILED; a scripted failure code comes back as given', async () => {
    const adb = new ScriptedAdb([{ match: (a) => a[0] === 'version', fail: 'SERVER_UNREACHABLE' }]);
    expect(await adb.serverVersion(1_000)).toMatchObject({ ok: false, code: 'SERVER_UNREACHABLE' });
    expect(await adb.reconnect(SERIAL, 1_000)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(adb.unmatched()).toEqual([['-s', SERIAL, 'reconnect']]);
    expect(() => new ScriptedAdb([{ match: () => true, fail: 'NOT_A_CODE' }])).toThrow(/not an AdbErrorCode/);
  });

  it('parses `adb devices -l` into the port\'s device entries', async () => {
    const adb = new ScriptedAdb([{
      match: (a) => a[0] === 'devices',
      stdout: 'List of devices attached\nemulator-5554          device product:sdk model:Pixel_8a device:emu\nR5XX               unauthorized usb:1-1\nZZ   sideload\n',
    }]);
    expect(await adb.listDevices(1_000)).toEqual({
      ok: true, durationMs: 0,
      devices: [
        { serial: 'emulator-5554', state: 'device', model: 'Pixel_8a' },
        { serial: 'R5XX', state: 'unauthorized', model: null },
        { serial: 'ZZ', state: 'unknown', model: null },
      ],
    });
  });
});

const CHAT = `<?xml version="1.0" encoding="UTF-8"?><hierarchy rotation="0">
<node index="0" text="" resource-id="" class="android.widget.FrameLayout" bounds="[0,0][1080,2400]">
  <node index="0" text="Örnek Kişi" resource-id="com.example.chat:id/title" class="android.widget.TextView" bounds="[0,0][1080,100]" />
  <node index="1" text="" resource-id="com.example.chat:id/entry" class="android.widget.EditText" bounds="[0,2200][900,2300]" />
  <node index="2" text="" content-desc="Send" resource-id="com.example.chat:id/send" class="android.widget.ImageButton" bounds="[900,2200][1080,2300]" />
  <node index="3" text="Merhaba" resource-id="com.example.chat:id/bubble" class="android.widget.TextView" bounds="[0,200][500,260]" />
  <node index="4" text="Merhaba" resource-id="com.example.chat:id/bubble" class="android.widget.TextView" bounds="[0,300][500,360]" />
</node></hierarchy>`;
const HOME = `<hierarchy><node index="0" text="Chats" resource-id="com.example.chat:id/home" bounds="[0,0][10,10]" /></hierarchy>`;

describe('ScriptedUiDriver (UiDriver)', () => {
  const make = () => new ScriptedUiDriver({ initial: 'chat', screens: { chat: CHAT, home: HOME }, transitions: [{ on: 'tap:content-desc=Send', to: 'home' }] });

  it('parses page source with index paths and bounds', () => {
    const nodes = parseUiFixture(CHAT);
    expect(nodes.map((n) => n.indexPath)).toEqual(['0', '0/0', '0/1', '0/2', '0/3', '0/4']);
    expect(nodes[3]?.bounds).toEqual({ x: 900, y: 2200, w: 180, h: 100 });
  });

  it('resolves a selector chain in order and never guesses between two matches', async () => {
    const ui = make();
    await ui.ensureSession(SERIAL);
    expect(await ui.find([{ strategy: 'resource-id', value: 'nope' }, { strategy: 'content-desc', value: 'Send' }], { timeoutMs: 100 }))
      .toMatchObject({ ok: true, value: { handle: 'content-desc=Send@chat' } });
    expect(await ui.find([{ strategy: 'text', value: 'Merhaba' }], { timeoutMs: 100 })).toMatchObject({ ok: false, error: { code: 'AMBIGUOUS' } });
    expect(await ui.find([{ strategy: 'structural', value: '0/4' }], { timeoutMs: 100 })).toMatchObject({ ok: true, value: { bounds: { y: 300 } } });
    expect(await ui.find([{ strategy: 'text', value: 'absent' }], { timeoutMs: 100 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
  });

  it('types exact Unicode, taps, records the actions and follows the scripted transition', async () => {
    const ui = make();
    await ui.ensureSession(SERIAL);
    const entry = await ui.find([{ strategy: 'resource-id', value: 'com.example.chat:id/entry' }], { timeoutMs: 100 });
    if (!entry.ok) throw new Error('entry not found');
    expect(await ui.setText(entry.value, 'Teşekkürler 🙂', guard('b:1'))).toEqual({ ok: true, value: undefined });
    expect(await ui.readText(entry.value)).toEqual({ ok: true, value: 'Teşekkürler 🙂' });
    const send = await ui.find([{ strategy: 'content-desc', value: 'Send' }], { timeoutMs: 100 });
    if (!send.ok) throw new Error('send not found');
    expect(await ui.tap(send.value, guard('b:1'))).toEqual({ ok: true, value: undefined });
    expect(ui.actions()).toEqual(['setText:resource-id=com.example.chat:id/entry', 'tap:content-desc=Send']);
    expect(ui.currentScreen()).toBe('home');
    // the element belongs to the old screen now
    expect(await ui.tap(send.value, guard('b:1'))).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
  });

  it('expireLease() makes every guard seen so far stale; a mutating call then changes nothing', async () => {
    const ui = make();
    await ui.ensureSession(SERIAL);
    const send = await ui.find([{ strategy: 'content-desc', value: 'Send' }], { timeoutMs: 100 });
    if (!send.ok) throw new Error('send not found');
    const entry = await ui.find([{ strategy: 'resource-id', value: 'com.example.chat:id/entry' }], { timeoutMs: 100 });
    if (!entry.ok) throw new Error('entry not found');
    await ui.setText(entry.value, 'x', guard('b:1'));
    ui.expireLease();
    expect(await ui.tap(send.value, guard('b:1'))).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(await ui.tap(send.value, guard('b:9', false))).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(ui.actions()).toEqual(['setText:resource-id=com.example.chat:id/entry']);
    expect(ui.currentScreen()).toBe('chat');
    // a new lease (new token) works again
    expect(await ui.tap(send.value, guard('b:2'))).toEqual({ ok: true, value: undefined });
  });

  it('a screenshot is a PNG', async () => {
    const png = await new ScriptedUiDriver({ initial: 'home', screens: { home: HOME } }).screenshotPng();
    expect(png.ok && Array.from(png.value.slice(0, 4))).toEqual([0x89, 0x50, 0x4e, 0x47]);
  });
});

const record = (key: string, packageName: string, text: string): NotificationRecord => ({
  key, packageName, userId: 0, postedAtMs: 1_000, whenMs: 1_000, channelId: null, category: 'msg', isGroupSummary: false,
  isGroupConversation: false, shortcutId: null, tag: null, title: 'Örnek', conversationTitle: null, text, selfDisplayName: null,
  messages: [{ text, timeMs: 1_000, sender: 'Örnek', senderKey: null }], extras: {},
});

describe('FakeNotificationSource (NotificationSource)', () => {
  it('keeps what is posted, replaces by key, and filters packages by substring like dumpsys does', async () => {
    const src = new FakeNotificationSource();
    src.push(SERIAL, [record('0|com.whatsapp|1|null|10', 'com.whatsapp', 'bir'), record('0|com.whatsapp.w4b|2|null|11', 'com.whatsapp.w4b', 'iki')]);
    src.push(SERIAL, [record('0|com.whatsapp|1|null|10', 'com.whatsapp', 'bir (düzenlendi)')]);
    const r = await src.poll(SERIAL, ['com.whatsapp'], 1_000);
    expect(r.ok && r.records.map((x) => [x.packageName, x.text])).toEqual([['com.whatsapp', 'bir (düzenlendi)'], ['com.whatsapp.w4b', 'iki']]);
    expect(await src.poll('other-serial', ['com.whatsapp'], 1_000)).toEqual({ ok: true, records: [], durationMs: 0 });
  });

  it('failNext() fails exactly one poll with the given code', async () => {
    const src = new FakeNotificationSource();
    src.failNext('MARKER_MISSING');
    expect(await src.poll(SERIAL, ['x'], 1_000)).toMatchObject({ ok: false, code: 'MARKER_MISSING' });
    expect(await src.poll(SERIAL, ['x'], 1_000)).toMatchObject({ ok: true });
    expect(() => src.failNext('NOPE')).toThrow(/not a NotificationPollResult failure code/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/scripted-device.spec.ts`
Expected: FAIL with `Cannot find module './scripted-device' from 'src/scripted-device.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/libs/test-kit/src/scripted-device.ts` — plain classes implementing the contracts ports method by method (the `interface X extends Port {}` lines of contracts §3.8 describe the result; written as declaration merging they fail `@typescript-eslint/no-unsafe-declaration-merging` and `no-empty-object-type`, X7):

```ts
// Scripted device doubles (spec §6.2 "betikli cihaz sürücüsü"; contracts §3.8, §6.5(e) device ports, D85). Each class
// implements EVERY method of its contracts port with the port's semantics, including the LeaseGuard rule: a mutating call
// whose guard is not current (or whose signal is aborted) returns the port's LEASE_STALE error and changes nothing.
// The adb argv capture follows v1 `desktop/src/adb.spec.ts` lines 22-34 (`script()`): every invocation is recorded as the
// argv array it was given, member by member, so a test can prove that no shell string was ever built.
import type { Result } from '@jeeta/kernel';
import {
  READ_ONLY_ADB_COMMANDS,
  type AdbCall, type AdbDeviceEntry, type AdbErrorCode, type AdbPort, type AdbResult, type LeaseGuard,
  type NotificationPollResult, type NotificationRecord, type NotificationSource,
  type UiDriver, type UiElementRef, type UiError, type UiSelectorChain,
} from '@jeeta/contracts';

// ── adb ────────────────────────────────────────────────────────────────────────────────

const ADB_ERROR_CODES: ReadonlySet<string> = new Set<AdbErrorCode>([
  'SERVER_UNREACHABLE', 'DEVICE_NOT_FOUND', 'DEVICE_OFFLINE', 'DEVICE_UNAUTHORIZED', 'NO_PERMISSIONS',
  'TIMEOUT', 'MARKER_MISSING', 'SPAWN_FAILED', 'LEASE_STALE', 'ABORTED',
]);

/** `match` sees the argv the real adapter would hand to adb after `-L <socket>`: `['version']`, `['devices', '-l']`,
 *  `['-s', serial, 'exec-out', …args]`, `['-s', serial, 'reconnect']`, `['-s', serial, 'reboot']`,
 *  `['-s', serial, 'exec-out', 'am', 'force-stop', pkg]`. `fail` is an AdbErrorCode. Steps are not consumed: the
 *  first step whose `match` is true answers every such call. */
export type ScriptedAdbStep = { match: (args: readonly string[]) => boolean; stdout?: string; stderr?: string; fail?: string };

const guardIsStale = (guard: LeaseGuard): boolean => !guard.isCurrent() || guard.signal.aborted;
const fail = (code: AdbErrorCode, message: string): AdbResult => ({ ok: false, code, message, durationMs: 0 });
const isReadOnly = (args: readonly string[]): boolean =>
  READ_ONLY_ADB_COMMANDS.some((cmd) => {
    const words = cmd.split(' ');
    return words.every((w, i) => args[i] === w);
  });

function markerFound(stdout: string, marker: string | RegExp | null): boolean {
  if (marker === null) return stdout.length > 0;
  return typeof marker === 'string' ? stdout.includes(marker) : marker.test(stdout);
}

function parseDevices(stdout: string): AdbDeviceEntry[] {
  const out: AdbDeviceEntry[] = [];
  for (const line of stdout.split('\n')) {
    const m = /^(\S+)\s+(device|offline|unauthorized|no permissions|recovery|bootloader|\S+)(.*)$/.exec(line.trim());
    if (!m || line.startsWith('List of devices') || line.startsWith('*')) continue;
    const [, serial, rawState, rest] = m as unknown as [string, string, string, string];
    const known = ['device', 'offline', 'unauthorized', 'no permissions', 'recovery', 'bootloader'] as const;
    const state = (known as readonly string[]).includes(rawState) ? (rawState as AdbDeviceEntry['state']) : 'unknown';
    out.push({ serial, state, model: /model:(\S+)/.exec(rest)?.[1] ?? null });
  }
  return out;
}

export class ScriptedAdb implements AdbPort {
  private readonly steps: ScriptedAdbStep[];
  private readonly calls: string[][] = [];
  private readonly misses: string[][] = [];

  constructor(steps: ScriptedAdbStep[]) {
    for (const s of steps) {
      if (s.fail !== undefined && !ADB_ERROR_CODES.has(s.fail)) throw new Error(`ScriptedAdb: '${s.fail}' is not an AdbErrorCode`);
    }
    this.steps = [...steps];
  }

  /** Every argv as received, byte for byte (the shell-metacharacter contract test, spec §7.5 "adb çağrıları"). */
  argvs(): ReadonlyArray<readonly string[]> {
    return this.calls;
  }

  /** An unmatched call fails with the port's SPAWN_FAILED code and is listed here. */
  unmatched(): ReadonlyArray<readonly string[]> {
    return this.misses;
  }

  serverVersion(timeoutMs: number): Promise<AdbResult> {
    if (!(timeoutMs > 0)) return Promise.resolve(fail('TIMEOUT', 'timeoutMs must be > 0'));
    return Promise.resolve(this.run(['version'], /[0-9a-f]{4}/));
  }

  listDevices(timeoutMs: number): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number } | { ok: false; code: AdbErrorCode; message: string; durationMs: number }> {
    if (!(timeoutMs > 0)) return Promise.resolve({ ok: false, code: 'TIMEOUT', message: 'timeoutMs must be > 0', durationMs: 0 });
    const r = this.run(['devices', '-l'], 'List of devices attached');
    return Promise.resolve(r.ok ? { ok: true, devices: parseDevices(r.text), durationMs: 0 } : r);
  }

  execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> {
    if (guard === null && !isReadOnly(call.args)) {
      return Promise.resolve(fail('SPAWN_FAILED', `refused without a lease: '${call.args.join(' ')}' is not a read-only command`));
    }
    if (guard !== null && guardIsStale(guard)) return Promise.resolve(fail('LEASE_STALE', `lease ${guard.token} is no longer current`));
    if (!(call.timeoutMs > 0)) return Promise.resolve(fail('TIMEOUT', 'timeoutMs must be > 0'));
    return Promise.resolve(this.run(['-s', call.serial, 'exec-out', ...call.args], call.successMarker));
  }

  reconnect(serial: string, timeoutMs: number): Promise<AdbResult> {
    if (!(timeoutMs > 0)) return Promise.resolve(fail('TIMEOUT', 'timeoutMs must be > 0'));
    return Promise.resolve(this.run(['-s', serial, 'reconnect'], undefined));
  }

  reboot(serial: string, timeoutMs: number, guard: LeaseGuard): Promise<AdbResult> {
    if (guardIsStale(guard)) return Promise.resolve(fail('LEASE_STALE', `lease ${guard.token} is no longer current`));
    if (!(timeoutMs > 0)) return Promise.resolve(fail('TIMEOUT', 'timeoutMs must be > 0'));
    return Promise.resolve(this.run(['-s', serial, 'reboot'], undefined));
  }

  forceStop(serial: string, pkg: string, guard: LeaseGuard): Promise<AdbResult> {
    if (guardIsStale(guard)) return Promise.resolve(fail('LEASE_STALE', `lease ${guard.token} is no longer current`));
    return Promise.resolve(this.run(['-s', serial, 'exec-out', 'am', 'force-stop', pkg], undefined));
  }

  /** marker undefined = the command's success is not judged from its output (reconnect, reboot, force-stop). */
  private run(argv: string[], marker: string | RegExp | null | undefined): AdbResult {
    const step = this.steps.find((s) => s.match(argv));
    if (step === undefined) {
      this.misses.push(argv);
      return fail('SPAWN_FAILED', `no scripted answer for: ${JSON.stringify(argv)}`);
    }
    this.calls.push(argv);
    if (step.fail !== undefined) return fail(step.fail as AdbErrorCode, step.stderr ?? `scripted ${step.fail}`);
    const text = step.stdout ?? '';
    if (marker !== undefined && !markerFound(text, marker)) return fail('MARKER_MISSING', 'success marker not in the output');
    return { ok: true, stdout: new TextEncoder().encode(text), text, durationMs: 0 };
  }
}

// ── UI driver ──────────────────────────────────────────────────────────────────────────

interface FixtureNode {
  attrs: Readonly<Record<string, string>>;
  /** Slash-separated `index` attributes from the first node under <hierarchy> down to this one. */
  indexPath: string;
  bounds: UiElementRef['bounds'];
}

const decodeXml = (v: string): string =>
  v.replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&#10;/g, '\n').replace(/&amp;/g, '&');

/** Parses a uiautomator page-source fixture into its nodes, in document order. */
export function parseUiFixture(xml: string): FixtureNode[] {
  const nodes: FixtureNode[] = [];
  const stack: string[] = [];
  const tagRe = /<(\/?)node\b([^>]*?)(\/?)>/g;
  let m: RegExpExecArray | null;
  while ((m = tagRe.exec(xml)) !== null) {
    const [, closing, body, selfClosing] = m as unknown as [string, string, string, string];
    if (closing === '/') {
      stack.pop();
      continue;
    }
    const attrs: Record<string, string> = {};
    for (const a of body.matchAll(/([\w:-]+)="([^"]*)"/g)) attrs[a[1] as string] = decodeXml(a[2] as string);
    const indexPath = [...stack, attrs['index'] ?? '0'].join('/');
    const b = /^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$/.exec(attrs['bounds'] ?? '');
    const bounds = b ? { x: Number(b[1]), y: Number(b[2]), w: Number(b[3]) - Number(b[1]), h: Number(b[4]) - Number(b[2]) } : { x: 0, y: 0, w: 0, h: 0 };
    nodes.push({ attrs, indexPath, bounds });
    if (selfClosing !== '/') stack.push(attrs['index'] ?? '0');
  }
  return nodes;
}

const ATTRIBUTE_OF = { 'resource-id': 'resource-id', 'content-desc': 'content-desc', text: 'text' } as const;

export class ScriptedUiDriver implements UiDriver {
  readonly backend = 'appium' as const;
  private screen: string;
  private readonly screens: Readonly<Record<string, string>>;
  private readonly transitions: ReadonlyArray<{ on: string; to: string }>;
  private readonly done: string[] = [];
  private readonly typed = new Map<string, string>();
  private readonly seenTokens = new Set<string>();
  private readonly staleTokens = new Set<string>();
  private session: string | null = null;

  /** screens: name → sanitised page-source XML fixture; transitions: which action leads to which screen. */
  constructor(opts: { initial: string; screens: Readonly<Record<string, string>>; transitions?: ReadonlyArray<{ on: string; to: string }> }) {
    if (!(opts.initial in opts.screens)) throw new Error(`ScriptedUiDriver: no screen '${opts.initial}'`);
    for (const t of opts.transitions ?? []) {
      if (!(t.to in opts.screens)) throw new Error(`ScriptedUiDriver: transition to unknown screen '${t.to}'`);
    }
    this.screen = opts.initial;
    this.screens = opts.screens;
    this.transitions = opts.transitions ?? [];
  }

  /** "tap:<handle>", "setText:<handle>", in order. A handle is "<strategy>=<value>" of the selector that matched. */
  actions(): ReadonlyArray<string> {
    return this.done;
  }

  currentScreen(): string {
    return this.screen;
  }

  /** Makes every guard handed out so far stale (the next mutating call returns LEASE_STALE). */
  expireLease(): void {
    for (const t of this.seenTokens) this.staleTokens.add(t);
  }

  ensureSession(serial: string): Promise<Result<void, UiError>> {
    this.session = serial;
    return Promise.resolve({ ok: true, value: undefined });
  }

  endSession(): Promise<void> {
    this.session = null;
    return Promise.resolve();
  }

  pageSource(): Promise<Result<string, UiError>> {
    if (this.session === null) return Promise.resolve(uiErr('SESSION_LOST', 'no session'));
    return Promise.resolve({ ok: true, value: this.screens[this.screen] as string });
  }

  /** Tried in order (spec §7.5): resource-id → content-desc → text → structural (an index path such as "0/2/1").
   *  One match → the element; more than one for a selector → AMBIGUOUS (never a guess); none at all → NOT_FOUND. */
  find(chain: UiSelectorChain, opts: { timeoutMs: number }): Promise<Result<UiElementRef, UiError>> {
    if (this.session === null) return Promise.resolve(uiErr('SESSION_LOST', 'no session'));
    if (!(opts.timeoutMs > 0)) return Promise.resolve(uiErr('TIMEOUT', 'timeoutMs must be > 0'));
    const nodes = parseUiFixture(this.screens[this.screen] as string);
    for (const sel of chain) {
      const hits = nodes.filter((n) => (sel.strategy === 'structural' ? n.indexPath === sel.value : n.attrs[ATTRIBUTE_OF[sel.strategy]] === sel.value));
      if (hits.length > 1) return Promise.resolve(uiErr('AMBIGUOUS', `${hits.length} nodes match ${sel.strategy}=${sel.value}`));
      const hit = hits[0];
      if (hit !== undefined) {
        return Promise.resolve({ ok: true, value: { backend: this.backend, handle: `${sel.strategy}=${sel.value}@${this.screen}`, bounds: hit.bounds } });
      }
    }
    return Promise.resolve(uiErr('NOT_FOUND', `no node matches ${chain.map((s) => `${s.strategy}=${s.value}`).join(' | ')}`));
  }

  setText(el: UiElementRef, text: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    const refused = this.refuse(el, guard);
    if (refused) return Promise.resolve(refused);
    this.typed.set(el.handle, text);
    this.act(`setText:${handleName(el)}`);
    return Promise.resolve({ ok: true, value: undefined });
  }

  readText(el: UiElementRef): Promise<Result<string, UiError>> {
    if (!el.handle.endsWith(`@${this.screen}`)) return Promise.resolve(uiErr('NOT_FOUND', 'stale element: the screen changed'));
    const typed = this.typed.get(el.handle);
    if (typed !== undefined) return Promise.resolve({ ok: true, value: typed });
    const [strategy, value] = splitHandle(el);
    const node = parseUiFixture(this.screens[this.screen] as string).find((n) =>
      strategy === 'structural' ? n.indexPath === value : n.attrs[ATTRIBUTE_OF[strategy as keyof typeof ATTRIBUTE_OF]] === value);
    return Promise.resolve(node ? { ok: true, value: node.attrs['text'] ?? '' } : uiErr('NOT_FOUND', 'element gone'));
  }

  tap(el: UiElementRef, guard: LeaseGuard): Promise<Result<void, UiError>> {
    const refused = this.refuse(el, guard);
    if (refused) return Promise.resolve(refused);
    this.act(`tap:${handleName(el)}`);
    return Promise.resolve({ ok: true, value: undefined });
  }

  /** A 1×1 transparent PNG: enough for code that stores or scales evidence. */
  screenshotPng(): Promise<Result<Uint8Array, UiError>> {
    return Promise.resolve({ ok: true, value: Uint8Array.from(Buffer.from(ONE_PIXEL_PNG_BASE64, 'base64')) });
  }

  private refuse(el: UiElementRef, guard: LeaseGuard): Result<void, UiError> | null {
    this.seenTokens.add(guard.token);
    if (guardIsStale(guard) || this.staleTokens.has(guard.token)) return uiErr('LEASE_STALE', `lease ${guard.token} is no longer current`);
    if (this.session === null) return uiErr('SESSION_LOST', 'no session');
    if (!el.handle.endsWith(`@${this.screen}`)) return uiErr('NOT_FOUND', 'stale element: the screen changed');
    return null;
  }

  private act(action: string): void {
    this.done.push(action);
    const t = this.transitions.find((x) => x.on === action);
    if (t) this.screen = t.to;
  }
}

const handleName = (el: UiElementRef): string => el.handle.slice(0, el.handle.lastIndexOf('@'));
const splitHandle = (el: UiElementRef): [string, string] => {
  const name = handleName(el);
  const eq = name.indexOf('=');
  return [name.slice(0, eq), name.slice(eq + 1)];
};
const uiErr = <T>(code: UiError['code'], message: string): Result<T, UiError> => ({ ok: false, error: { code, message } });
const ONE_PIXEL_PNG_BASE64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';

// ── notifications ──────────────────────────────────────────────────────────────────────

/** Behaves like `dumpsys notification --noredact p <family>`: what is posted stays posted until replaced (same key),
 *  and the package filter is a SUBSTRING match — asking for com.whatsapp also returns com.whatsapp.w4b — so the code
 *  under test must route by the exact (package, user) pair (spec §7.5 "Gelen mesaj"). */
export class FakeNotificationSource implements NotificationSource {
  private readonly posted = new Map<string, Map<string, NotificationRecord>>();
  private failure: string | null = null;

  push(serial: string, records: NotificationRecord[]): void {
    const bySerial = this.posted.get(serial) ?? new Map<string, NotificationRecord>();
    for (const r of records) bySerial.set(r.key, structuredClone(r));
    this.posted.set(serial, bySerial);
  }

  /** The next poll fails with this code: 'MARKER_MISSING' | 'TIMEOUT' | 'DEVICE_UNAVAILABLE' | 'PARSE_FAILED'. */
  failNext(code: string): void {
    if (!['MARKER_MISSING', 'TIMEOUT', 'DEVICE_UNAVAILABLE', 'PARSE_FAILED'].includes(code)) {
      throw new Error(`FakeNotificationSource: '${code}' is not a NotificationPollResult failure code`);
    }
    this.failure = code;
  }

  poll(serial: string, packages: readonly string[], timeoutMs: number): Promise<NotificationPollResult> {
    if (!(timeoutMs > 0)) return Promise.resolve({ ok: false, code: 'TIMEOUT', message: 'timeoutMs must be > 0', durationMs: 0 });
    if (this.failure !== null) {
      const code = this.failure as 'MARKER_MISSING' | 'TIMEOUT' | 'DEVICE_UNAVAILABLE' | 'PARSE_FAILED';
      this.failure = null;
      return Promise.resolve({ ok: false, code, message: `scripted ${code}`, durationMs: 0 });
    }
    const records = [...(this.posted.get(serial)?.values() ?? [])]
      .filter((r) => packages.some((p) => r.packageName.includes(p)))
      .map((r) => structuredClone(r));
    return Promise.resolve({ ok: true, records, durationMs: 0 });
  }
}
```

Append to `v2/libs/test-kit/src/index.ts`:

```ts
export type { ScriptedAdbStep } from './scripted-device';
export { ScriptedAdb, ScriptedUiDriver, FakeNotificationSource } from './scripted-device';
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/scripted-device.spec.ts && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Tests: 12 passed, 12 total`; the gates silent or `✔ no dependency violations found (…)`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/scripted-device.ts v2/libs/test-kit/src/scripted-device.spec.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): scripted adb, UI driver and notification source with lease-guard semantics"
cd v2
```


### Task 5: The channel-gateway contract kit (`describeChannelGatewayContract`), proven against an in-memory channel and its mutants

Spec §7.3 "Kanal sözleşmesi" (every gateway passes ONE shared suite: never throws; one row per `turnId`, idempotent per attempt key; a new attempt reuses the row; stable ids; echo id equality; three-valued health; refuses rather than alters text; zero sends on permit deny, permit timeout and early cancel; a `send-settled` for every final state), "Gönderim çiti" and §13.1 ("e-posta ve telefon geçitleri aynı takımı geçer"). Contracts §3.8, §4.3–§4.6 (laws L1–L14), with X6. A kit that passes a broken channel proves nothing, so the kit is proven twice here: an in-memory channel that obeys every law passes all fourteen in both capability flavours (EMAIL/smtp-imap: no echoes, row QUEUED until the point of no return; WHATSAPP/phone: echoes, RUNNING before the point of no return, one character it cannot type), and fifteen mutants — each breaking exactly one law; L2 twice, once for a repeated and once for a racing duplicate of one attempt key — fail that law. Plans 06 and 11 call `describeChannelGatewayContract` with harnesses that drive the real services.

**Files:**
- Create: `v2/libs/test-kit/src/channel-gateway-contract.ts`, `v2/libs/test-kit/test/support/in-memory-channel.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/channel-gateway-contract.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts` — `ChannelGateway`, `ChannelAccountRef`, `ChannelInboundEnvelope(Schema)`, `ChannelSendCommand`, `ChannelSendStatus(Schema)`, `ChannelSendSettled(Schema)`, `ChannelHealthSchema`, `ChannelImplementation`, `channelImplementation`, `CHANNEL_IMPLEMENTATIONS`, `SEND_PERMIT_DENY_CODES`, `SEND_PERMIT_TIMEOUT_MS`, `SendPermitDecision`, `SendFailureCode`, `SendOutcome`, `ProbeMarker`, `isRetriableSendFailure`, `normalizeOutboundText`, `outboundTextLength`, `AppError`; from `@jeeta/contracts/probe-marker` — `encodeMailProbeEchoHeader`; from `@jeeta/kernel` — `FakeClock`, `UuidV7Generator`, `SequenceIdGenerator`, `isSingleAddress`, `ok`, `err`, `Result`.
- Produces (from `@jeeta/test-kit`): `interface DeliveredMessage { text: string; externalMessageId: string | null; gatewayRefId: string; headers?: Readonly<Record<string, readonly string[]>> | null }` (an e-mail harness must fill `headers`: L14 fails without them); `interface ChannelGatewayHarness` (contracts §3.8 plus the optional `injectExternalEcho`, required for a channel whose capabilities say `echoes: true` — L5 fails without it; X6), so a harness written to the declared shape of contracts §3.8 (plan 06's) still compiles; `describeChannelGatewayContract(name: string, makeHarness: () => Promise<ChannelGatewayHarness>): void`. Module exports for the kit's own tests: `CHANNEL_GATEWAY_LAWS: readonly ChannelGatewayLaw[]`, `interface ChannelGatewayLaw { id: 'L1' … 'L14'; title: string; run(h: ChannelGatewayHarness): Promise<void> }`. Test support (not exported): `makeInMemoryChannelHarness(opts: { flavour: 'EMAIL' | 'WHATSAPP'; faults?: readonly ChannelFault[] }): Promise<ChannelGatewayHarness>`.

- [ ] **Step 1: Write the failing test**

`v2/libs/test-kit/src/channel-gateway-contract.spec.ts`:

```ts
import { makeInMemoryChannelHarness, type ChannelFault, type ChannelFlavour } from '../test/support/in-memory-channel';
import { CHANNEL_GATEWAY_LAWS, describeChannelGatewayContract, type ChannelGatewayLaw } from './channel-gateway-contract';

// The healthy in-memory channel passes every law, in both capability flavours.
describeChannelGatewayContract('in-memory EMAIL/smtp-imap', () => makeInMemoryChannelHarness({ flavour: 'EMAIL' }));
describeChannelGatewayContract('in-memory WHATSAPP/phone', () => makeInMemoryChannelHarness({ flavour: 'WHATSAPP' }));

const law = (id: ChannelGatewayLaw['id']): ChannelGatewayLaw => {
  const found = CHANNEL_GATEWAY_LAWS.find((l) => l.id === id);
  if (!found) throw new Error(`no law ${id}`);
  return found;
};

/** Each mutant breaks one law; the kit must catch it (a kit that passes a broken channel proves nothing). */
const MUTANTS: ReadonlyArray<{ fault: ChannelFault; law: ChannelGatewayLaw['id']; flavours: readonly ChannelFlavour[] }> = [
  { fault: 'throws', law: 'L1', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'resend-same-key', law: 'L2', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'racy-dedup', law: 'L2', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'new-row-per-attempt', law: 'L3', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'unstable-ids', law: 'L4', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'own-echo', law: 'L5', flavours: ['WHATSAPP'] },
  { fault: 'health-down', law: 'L6', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'alters-text', law: 'L7', flavours: ['WHATSAPP'] },
  { fault: 'ignores-deny', law: 'L8', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'ignores-timeout', law: 'L9', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'ignores-cancel', law: 'L10', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'double-settled', law: 'L11', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'auto-retry', law: 'L12', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'ignores-deadline', law: 'L13', flavours: ['EMAIL', 'WHATSAPP'] },
  { fault: 'no-length-check', law: 'L14', flavours: ['EMAIL', 'WHATSAPP'] },
];

describe('describeChannelGatewayContract catches a channel that breaks a law', () => {
  for (const m of MUTANTS) {
    for (const flavour of m.flavours) {
      it(`${m.law} fails for a ${flavour} channel with fault '${m.fault}'`, async () => {
        const h = await makeInMemoryChannelHarness({ flavour, faults: [m.fault] });
        try {
          await expect(law(m.law).run(h)).rejects.toThrow(new RegExp(`^${m.law}: `));
        } finally {
          await h.dispose();
        }
      });
    }
  }

  it('every law of contracts §4.5 is in the kit, once, in order', () => {
    expect(CHANNEL_GATEWAY_LAWS.map((l) => l.id)).toEqual(['L1', 'L2', 'L3', 'L4', 'L5', 'L6', 'L7', 'L8', 'L9', 'L10', 'L11', 'L12', 'L13', 'L14']);
    expect(new Set(MUTANTS.map((m) => m.law)).size).toBe(14);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/channel-gateway-contract.spec.ts`
Expected: FAIL with `Cannot find module '../test/support/in-memory-channel' from 'src/channel-gateway-contract.spec.ts'`.

- [ ] **Step 3: Implement the kit**

`v2/libs/test-kit/src/channel-gateway-contract.ts`. How it drives a harness: the service under test runs on `harness.clock`; the kit advances 50 ms of fake time and pauses 10 ms of real time per step, at most 1,000 steps, so a channel whose worker or permit timeout sits on the fake clock settles, and a channel doing real IO (GreenMail) gets real time too. Every check message starts with its law id (`L8: …`), so a failure names the law it broke.

```ts
// The channel-gateway contract kit (spec §7.3 "Kanal sözleşmesi", §13.1 "Her kanal geçidinin tek bir sözleşme test
// takımı vardır"; contracts §3.8, §4.5 laws L1–L14). Every ChannelGateway implementation's contract test calls
// describeChannelGatewayContract with a harness that drives the real service through its bus client, with a fake
// transport and a fake conversation that answers send-permit. Plans 06 (mail) and 11 (phone) supply those harnesses;
// this kit is proven against an in-memory channel and its deliberately broken mutants (test/support/in-memory-channel.ts).
import { UuidV7Generator, type FakeClock, type Result } from '@jeeta/kernel';
import {
  ChannelHealthSchema, ChannelInboundEnvelopeSchema, ChannelSendSettledSchema, ChannelSendStatusSchema,
  SEND_PERMIT_DENY_CODES, channelImplementation, normalizeOutboundText, outboundTextLength,
  type AppError, type ChannelAccountRef, type ChannelGateway, type ChannelImplementation, type ChannelInboundEnvelope,
  type ChannelSendCommand, type ChannelSendSettled, type ChannelSendStatus, type ProbeMarker, type SendFailureCode,
  type SendPermitDecision,
} from '@jeeta/contracts';
import { encodeMailProbeEchoHeader } from '@jeeta/contracts/probe-marker';

export interface DeliveredMessage {
  text: string;
  externalMessageId: string | null;
  /** The channel's ledger row the message came from (ChannelSendStatus.ledgerRef.id). */
  gatewayRefId: string;
  /** Header name (lower-case) → values as they went out on the wire; null or absent where the transport has no headers.
   *  An e-mail harness must give them: law L14 reads X-Jeeta-Probe-Echo here. */
  headers?: Readonly<Record<string, readonly string[]>> | null;
}

export interface ChannelGatewayHarness {
  gateway: ChannelGateway;
  account: ChannelAccountRef;
  clock: FakeClock;
  /** The counterparty writes `text` to the business account; resolves with the envelope(s) the gateway emitted. */
  injectInbound(text: string, opts?: { counterparty?: string }): Promise<ChannelInboundEnvelope[]>;
  /** The business writes `text` to the counterparty OUTSIDE v2 (the owner on the phone); resolves with the envelope(s)
   *  the gateway emitted. Required when capabilities().echoes is true (law L5 fails without it); a channel without
   *  echoes (e-mail) leaves it out. */
  injectExternalEcho?(text: string, opts?: { counterparty?: string }): Promise<ChannelInboundEnvelope[]>;
  /** Re-runs the gateway's observation of the same physical message (re-poll / re-read). */
  reobserve(): Promise<ChannelInboundEnvelope[]>;
  /** Settled outcomes the gateway published for this turn, in order (one per attempt). */
  settledFor(turnId: string): Promise<ChannelSendSettled[]>;
  /** What physically reached the counterparty (wire / screen), with the ledger row it came from. */
  delivered(): Promise<DeliveredMessage[]>;
  /** The next attempt fails before transmit (not sent → FAILED{retriable:true}) or after it (→ UNCONFIRMED). */
  breakNextSend(at: 'before-transmit' | 'after-transmit'): void;
  /** What the fake conversation answers to the next send-permit question (spec §7.3 "Gönderim çiti");
   *  'timeout' = no answer within the 2 s budget. Default allow. */
  setPermit(decision: SendPermitDecision | 'timeout'): void;
  /** What the fence's SendsHaltedPort reads (spec §7.3 "Genel durdurma"; laws L8, L9). Default 'running'. */
  setSendsHalted(state: 'halted' | 'running' | 'unreadable'): void;
  /** The conversation's cancel path: cancel-send for the turn (an unseen turn gets a tombstone), and from then on the
   *  fake conversation answers send-permit for that turn with deny{NOT_PENDING}. */
  cancel(turnId: string): Promise<void>;
  /** Pauses the gateway just before its point of no return for the next send; resolves when it is there.
   *  release() lets it continue. Puts cancel / deny / halt exactly before transmit. */
  holdBeforeTransmit(): Promise<{ release(): void }>;
  /** Characters the gateway cannot reproduce exactly (null when it reproduces everything). */
  unreproducibleSample(): string | null;
  dispose(): Promise<void>;
}

/** How the kit drives a harness whose service runs on harness.clock: advance the fake clock a little, give real IO a
 *  moment, look again. 1000 steps = 50 s of fake time (inside every channel's notAfter) and about 10 s of real time. */
const STEP_FAKE_MS = 50;
const STEP_REAL_MS = 10;
const MAX_STEPS = 1000;
/** "Past every backoff" for the no-retry checks: 15 minutes of fake time. */
const LONG_WAIT_FAKE_MS = 15 * 60_000;
/** Jest timeout of one law: a turn that never settles fails with its law's message (about 10 s of real time per wait,
 *  nine waits in L8) instead of Jest's default 5 s "Exceeded timeout", whatever the caller's jest config says. */
const LAW_TIMEOUT_MS = 180_000;

const realPause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

const FIDELITY_TEXT = "Merhaba; 'tırnak' $(echo x) & \"çğıöşüİ\" 🙂\nikinci satır \\ son";

interface Kit {
  h: ChannelGatewayHarness;
  ids: UuidV7Generator;
  impl: ChannelImplementation;
}

function fail(law: string, message: string): never {
  throw new Error(`${law}: ${message}`);
}

async function resolves<T>(law: string, what: string, p: Promise<T>): Promise<T> {
  try {
    return await p;
  } catch (e) {
    return fail(law, `${what} rejected (${(e as Error).message}); a gateway never throws`);
  }
}

const ctx = (k: Kit) => ({ correlationId: k.ids.next(), causationId: null });

async function oneInbound(law: string, k: Kit, text = 'Merhaba, siparişim nerede?'): Promise<ChannelInboundEnvelope> {
  const envs = await k.h.injectInbound(text);
  const inbound = envs.filter((e) => e.direction === 'INBOUND');
  if (inbound.length !== 1) fail(law, `injectInbound must yield exactly one INBOUND envelope, got ${inbound.length}`);
  return ChannelInboundEnvelopeSchema.parse(inbound[0]);
}

function command(k: Kit, env: ChannelInboundEnvelope, over: Partial<ChannelSendCommand> = {}): ChannelSendCommand {
  return {
    account: k.h.account,
    conversationId: k.ids.next(),
    turnId: k.ids.next(),
    attemptNo: 1,
    author: 'AI',
    policyException: null,
    recipient: env.counterparty,
    text: normalizeOutboundText('Teşekkürler, siparişiniz yolda.'),
    replyToExternalMessageId: env.externalMessageId,
    notAfter: new Date(k.h.clock.wallNow().getTime() + k.impl.notAfterMs).toISOString(),
    probe: null,
    ...over,
  };
}

async function send(law: string, k: Kit, cmd: ChannelSendCommand): Promise<Result<ChannelSendStatus, AppError>> {
  const r = await resolves(law, 'send()', k.h.gateway.send(cmd, ctx(k)));
  if (r.ok) ChannelSendStatusSchema.parse(r.value);
  return r;
}

async function sendOk(law: string, k: Kit, cmd: ChannelSendCommand): Promise<ChannelSendStatus> {
  const r = await send(law, k, cmd);
  if (!r.ok) fail(law, `send() answered ${r.error.code}: ${r.error.message}`);
  return r.value;
}

async function status(law: string, k: Kit, turnId: string): Promise<ChannelSendStatus | null> {
  const r = await resolves(law, 'sendStatus()', k.h.gateway.sendStatus(turnId, ctx(k)));
  if (!r.ok) fail(law, `sendStatus() answered ${r.error.code}`);
  return r.value.found ? ChannelSendStatusSchema.parse(r.value.status) : null;
}

/** Drives the fake clock until `done` resolves. */
async function driveUntil<T>(law: string, k: Kit, done: Promise<T>, what: string): Promise<T> {
  let settled = false;
  let value: T | undefined;
  let error: unknown;
  done.then((v) => { settled = true; value = v; }, (e: unknown) => { settled = true; error = e; });
  for (let i = 0; i < MAX_STEPS && !settled; i++) {
    await k.h.clock.advance(STEP_FAKE_MS);
    await realPause(STEP_REAL_MS);
  }
  if (!settled) fail(law, `${what} did not happen within ${(MAX_STEPS * STEP_FAKE_MS) / 1000} s of fake time`);
  if (error !== undefined) throw error instanceof Error ? error : new Error(`${what} rejected with a non-Error value`);
  return value as T;
}

async function waitSettled(law: string, k: Kit, turnId: string): Promise<ChannelSendStatus> {
  for (let i = 0; i < MAX_STEPS; i++) {
    const s = await status(law, k, turnId);
    if (s && s.phase === 'SETTLED') return s;
    await k.h.clock.advance(STEP_FAKE_MS);
    await realPause(STEP_REAL_MS);
  }
  return fail(law, `turn ${turnId} did not settle within ${(MAX_STEPS * STEP_FAKE_MS) / 1000} s of fake time`);
}

async function idle(k: Kit, fakeMs: number): Promise<void> {
  for (let left = fakeMs; left > 0; left -= 60_000) {
    await k.h.clock.advance(Math.min(60_000, left));
    await realPause(STEP_REAL_MS);
  }
}

async function deliveredCount(k: Kit): Promise<number> {
  return (await k.h.delivered()).length;
}

/** Exactly one ordinary settled event for the turn's attempt, equal to the ledger's current outcome (law L11). */
async function expectSettledOnce(law: string, k: Kit, st: ChannelSendStatus, attemptNo = st.attemptNo): Promise<ChannelSendSettled> {
  const all = (await k.h.settledFor(st.turnId)).map((e) => ChannelSendSettledSchema.parse(e));
  const forAttempt = all.filter((e) => e.attemptNo === attemptNo && e.promotedFrom === null);
  const [ev] = forAttempt;
  if (ev === undefined || forAttempt.length !== 1) fail(law, `attempt ${attemptNo} of turn ${st.turnId} published ${forAttempt.length} settled events, want exactly 1`);
  if (JSON.stringify(ev.outcome) !== JSON.stringify(st.outcome)) {
    fail(law, `settled outcome ${JSON.stringify(ev.outcome)} differs from sendStatus ${JSON.stringify(st.outcome)}`);
  }
  if (ev.ledgerRef.id !== st.ledgerRef?.id) fail(law, 'settled ledgerRef differs from sendStatus');
  return ev;
}

function expectFailed(law: string, st: ChannelSendStatus, retriable: boolean, codes: readonly SendFailureCode[]): void {
  const o = st.outcome;
  if (o?.status !== 'FAILED' || o.retriable !== retriable || !codes.includes(o.code)) {
    fail(law, `want FAILED{retriable:${retriable}, ${codes.join('|')}}, got ${JSON.stringify(o)}`);
  }
}

function expectSent(law: string, st: ChannelSendStatus): string {
  if (st.outcome?.status !== 'SENT') fail(law, `want SENT, got ${JSON.stringify(st.outcome)}`);
  return st.outcome.externalMessageId;
}

async function expectNoNewDelivery(law: string, k: Kit, before: number, what: string): Promise<void> {
  const now = await deliveredCount(k);
  if (now !== before) fail(law, `${what}: ${now - before} message(s) reached the counterparty, want 0`);
}

/** Text of exactly `n` code points that normalizeOutboundText leaves unchanged. */
function textOfLength(n: number): string {
  const cps = [...'Merhaba dünya '.repeat(Math.ceil(n / 14) + 1)].slice(0, n);
  if (cps[cps.length - 1] === ' ') cps[cps.length - 1] = '.';
  return cps.join('');
}

export interface ChannelGatewayLaw {
  id: 'L1' | 'L2' | 'L3' | 'L4' | 'L5' | 'L6' | 'L7' | 'L8' | 'L9' | 'L10' | 'L11' | 'L12' | 'L13' | 'L14';
  title: string;
  run(h: ChannelGatewayHarness): Promise<void>;
}

const kitOf = (h: ChannelGatewayHarness): Kit => {
  const impl = channelImplementation(h.account.kind, h.account.transport);
  if (impl === null) throw new Error(`no channel implementation ${h.account.kind}/${h.account.transport} in CHANNEL_IMPLEMENTATIONS`);
  return { h, ids: new UuidV7Generator(h.clock), impl };
};

/** The laws of contracts §4.5, each runnable on its own (the kit's own tests run them against broken channels). */
export const CHANNEL_GATEWAY_LAWS: readonly ChannelGatewayLaw[] = [
  {
    id: 'L1', title: 'never throws: send, cancel, sendStatus and health resolve on hostile input and a broken transport',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L1', k);
      await resolves('L1', 'send() with a malformed recipient', h.gateway.send(command(k, env, { recipient: { kind: env.counterparty.kind, value: 'not an address\r\nBcc: x' } }), ctx(k)));
      await resolves('L1', 'cancel() of an unknown turn', h.gateway.cancel(k.ids.next(), ctx(k)));
      await resolves('L1', 'sendStatus() of an unknown turn', h.gateway.sendStatus(k.ids.next(), ctx(k)));
      await resolves('L1', 'health()', h.gateway.health(h.account));
      h.breakNextSend('before-transmit');
      const cmd = command(k, env);
      await sendOk('L1', k, cmd);
      await waitSettled('L1', k, cmd.turnId);
    },
  },
  {
    id: 'L2', title: 'one row per turnId, idempotent on the attempt key — repeated or racing: one physical send, one settled event',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L2', k);
      const before = await deliveredCount(k);
      const cmd = command(k, env);
      const a = await sendOk('L2', k, cmd);
      const b = await sendOk('L2', k, cmd);
      const st = await waitSettled('L2', k, cmd.turnId);
      const c = await sendOk('L2', k, cmd);
      expectSent('L2', st);
      for (const s of [a, b, c]) if (s.ledgerRef?.id !== st.ledgerRef?.id) fail('L2', 'a repeat of the same attempt key opened another ledger row');
      if (c.phase !== 'SETTLED' || JSON.stringify(c.outcome) !== JSON.stringify(st.outcome)) fail('L2', 'a repeat after settlement did not answer the current state');
      // A redelivered request racing the first (spec §6.3: the caller retries with the same key after a timeout): both
      // in flight at once. Each answer is the current state or a retriable error; still one row and one physical send.
      const raced = command(k, env);
      const pair = await Promise.all([send('L2', k, raced), send('L2', k, raced)]);
      for (const r of pair) if (!r.ok && !r.error.retriable) fail('L2', `a racing duplicate answered ${r.error.code}, want the current state or a retriable error`);
      const rows = new Set(pair.flatMap((r) => (r.ok && r.value.ledgerRef ? [r.value.ledgerRef.id] : [])));
      if (rows.size > 1) fail('L2', 'two racing requests with one attempt key opened two ledger rows');
      const rst = await waitSettled('L2', k, raced.turnId);
      expectSent('L2', rst);
      await idle(k, 60_000);
      if ((await deliveredCount(k)) !== before + 2) fail('L2', `${(await deliveredCount(k)) - before} physical sends for two attempt keys, want 2`);
      await expectSettledOnce('L2', k, st);
      await expectSettledOnce('L2', k, rst);
    },
  },
  {
    id: 'L3', title: 'a new attempt reuses the row; after SENT, a further attempt or a lower attemptNo changes nothing',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L3', k);
      const before = await deliveredCount(k);
      const cmd = command(k, env);
      h.breakNextSend('before-transmit');
      await sendOk('L3', k, cmd);
      const first = await waitSettled('L3', k, cmd.turnId);
      expectFailed('L3', first, true, ['TRANSIENT', 'FLOW_ABORTED']);
      await sendOk('L3', k, { ...cmd, attemptNo: 2 });
      const second = await waitSettled('L3', k, cmd.turnId);
      expectSent('L3', second);
      if (second.ledgerRef?.id !== first.ledgerRef?.id) fail('L3', 'attempt 2 used another ledger row');
      if (first.externalMessageId !== null && second.externalMessageId !== first.externalMessageId) fail('L3', 'attempt 2 changed the message id');
      const third = await sendOk('L3', k, { ...cmd, attemptNo: 3 });
      const lower = await sendOk('L3', k, { ...cmd, attemptNo: 1 });
      for (const s of [third, lower]) {
        if (s.phase !== 'SETTLED' || s.outcome?.status !== 'SENT' || s.attemptNo !== 2) fail('L3', `an attempt after SENT ran or changed the row: ${JSON.stringify(s)}`);
      }
      await idle(k, 60_000);
      if ((await deliveredCount(k)) !== before + 1) fail('L3', 'more than one physical send for the turn');
      await expectSettledOnce('L3', k, first, 1);
      await expectSettledOnce('L3', k, second, 2);
      if ((await h.settledFor(cmd.turnId)).length !== 2) fail('L3', 'attempts after SENT published settled events');
    },
  },
  {
    id: 'L4', title: 'stable ids: re-observing the same physical message never mints another externalMessageId',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L4', k, 'kararlı kimlik');
      if (env.externalMessageId.length === 0) fail('L4', 'empty externalMessageId');
      for (const again of await h.reobserve()) {
        ChannelInboundEnvelopeSchema.parse(again);
        if (again.direction === 'INBOUND' && again.externalMessageId !== env.externalMessageId) {
          fail('L4', `re-observation reported ${again.externalMessageId}, first seen as ${env.externalMessageId}`);
        }
      }
    },
  },
  {
    id: 'L5', title: 'echo id equality: our own sent message is never an ECHO; a message written outside v2 is one ECHO',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L5', k);
      const cmd = command(k, env);
      await sendOk('L5', k, cmd);
      const sentId = expectSent('L5', await waitSettled('L5', k, cmd.turnId));
      for (const again of await h.reobserve()) {
        if (again.direction === 'ECHO') fail('L5', `our own message came back as ECHO (${again.externalMessageId}; SENT as ${sentId})`);
      }
      if (!h.gateway.capabilities().echoes) return; // contracts §4.5 L5: the ECHO half applies to echoing channels only
      if (h.injectExternalEcho === undefined) fail('L5', 'the channel echoes, but the harness has no injectExternalEcho()');
      const echoes = (await h.injectExternalEcho('Ben telefondan yazdım')).map((e) => ChannelInboundEnvelopeSchema.parse(e));
      if (echoes.length !== 1 || echoes[0]?.direction !== 'ECHO') fail('L5', `an outside write produced ${JSON.stringify(echoes.map((e) => e.direction))}, want one ECHO`);
      if (echoes[0]?.externalMessageId === sentId) fail('L5', 'the outside write reused our message id');
    },
  },
  {
    id: 'L6', title: 'three-valued health: a fresh channel without evidence is never down',
    run: async (h) => {
      const health = ChannelHealthSchema.parse(await resolves('L6', 'health()', h.gateway.health(h.account)));
      if (health.send === 'down' || health.receive === 'down') fail('L6', `fresh channel reports ${JSON.stringify(health)}`);
    },
  },
  {
    id: 'L7', title: 'text fidelity: the exact text arrives byte for byte, or the send is refused with nothing sent',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L7', k);
      const sample = h.unreproducibleSample();
      if (sample !== null) {
        const before = await deliveredCount(k);
        const cmd = command(k, env, { text: normalizeOutboundText(`Merhaba ${sample} dünya`) });
        await sendOk('L7', k, cmd);
        const st = await waitSettled('L7', k, cmd.turnId);
        expectFailed('L7', st, false, ['TEXT_FIDELITY']);
        await expectNoNewDelivery('L7', k, before, 'an unreproducible text');
        await expectSettledOnce('L7', k, st);
      }
      const cmd = command(k, env, { text: FIDELITY_TEXT });
      await sendOk('L7', k, cmd);
      const st = await waitSettled('L7', k, cmd.turnId);
      expectSent('L7', st);
      const mine = (await h.delivered()).filter((d) => d.gatewayRefId === st.ledgerRef?.id);
      if (mine.length !== 1 || mine[0]?.text !== FIDELITY_TEXT) fail('L7', `the text was changed on the way: ${JSON.stringify(mine.map((d) => d.text))}`);
    },
  },
  {
    id: 'L8', title: 'permit denied or sends halted: zero sends, FAILED{retriable:false, code}',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L8', k);
      const before = await deliveredCount(k);
      for (const code of SEND_PERMIT_DENY_CODES) {
        h.setPermit({ decision: 'deny', code });
        const cmd = command(k, env);
        await sendOk('L8', k, cmd);
        const st = await waitSettled('L8', k, cmd.turnId);
        expectFailed('L8', st, false, [code]);
        await expectSettledOnce('L8', k, st);
      }
      h.setPermit({ decision: 'allow' });
      h.setSendsHalted('halted');
      const cmd = command(k, env);
      await sendOk('L8', k, cmd);
      const st = await waitSettled('L8', k, cmd.turnId);
      expectFailed('L8', st, false, ['SENDS_HALTED']);
      await expectSettledOnce('L8', k, st);
      await expectNoNewDelivery('L8', k, before, 'denied and halted sends');
    },
  },
  {
    id: 'L9', title: 'permit timeout or an unreadable halt key: zero sends, FAILED{retriable:true, PERMIT_TIMEOUT}',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L9', k);
      const before = await deliveredCount(k);
      h.setPermit('timeout');
      const a = command(k, env);
      await sendOk('L9', k, a);
      const sa = await waitSettled('L9', k, a.turnId);
      expectFailed('L9', sa, true, ['PERMIT_TIMEOUT']);
      await expectSettledOnce('L9', k, sa);
      h.setPermit({ decision: 'allow' });
      h.setSendsHalted('unreadable');
      const b = command(k, env);
      await sendOk('L9', k, b);
      const sb = await waitSettled('L9', k, b.turnId);
      expectFailed('L9', sb, true, ['PERMIT_TIMEOUT']);
      await expectSettledOnce('L9', k, sb);
      await expectNoNewDelivery('L9', k, before, 'sends without an answer from the fence');
    },
  },
  {
    id: 'L10', title: 'early cancel: zero sends; an unseen turn is tombstoned and a late send settles CANCELLED silently',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L10', k);
      const before = await deliveredCount(k);
      const a = command(k, env);
      const held = h.holdBeforeTransmit();
      await sendOk('L10', k, a);
      const hold = await driveUntil('L10', k, held, 'the hold before transmit');
      await h.cancel(a.turnId);
      hold.release();
      const sa = await waitSettled('L10', k, a.turnId);
      expectFailed('L10', sa, false, ['CANCELLED', 'NOT_PENDING']);
      await expectSettledOnce('L10', k, sa);
      const b = command(k, env);
      await h.cancel(b.turnId);
      const sb = await sendOk('L10', k, b);
      if (sb.phase !== 'SETTLED' || !sb.tombstoned) fail('L10', `a send after cancel of an unseen turn answered ${JSON.stringify(sb)}`);
      expectFailed('L10', sb, false, ['CANCELLED']);
      await idle(k, 60_000);
      if ((await h.settledFor(b.turnId)).length !== 0) fail('L10', 'a tombstoned turn published a settled event');
      await expectNoNewDelivery('L10', k, before, 'cancelled sends');
    },
  },
  {
    id: 'L11', title: 'settled on every final state: one event per attempt, equal to sendStatus',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L11', k);
      const sent = command(k, env);
      await sendOk('L11', k, sent);
      await expectSettledOnce('L11', k, await waitSettled('L11', k, sent.turnId));
      h.breakNextSend('before-transmit');
      const failed = command(k, env);
      await sendOk('L11', k, failed);
      await expectSettledOnce('L11', k, await waitSettled('L11', k, failed.turnId));
      h.breakNextSend('after-transmit');
      const unknown = command(k, env);
      await sendOk('L11', k, unknown);
      await expectSettledOnce('L11', k, await waitSettled('L11', k, unknown.turnId));
    },
  },
  {
    id: 'L12', title: 'one attempt per command: the channel never retries on its own',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L12', k);
      const before = await deliveredCount(k);
      h.breakNextSend('after-transmit');
      const a = command(k, env);
      await sendOk('L12', k, a);
      const sa = await waitSettled('L12', k, a.turnId);
      if (sa.outcome?.status !== 'UNCONFIRMED') fail('L12', `after-transmit break gave ${JSON.stringify(sa.outcome)}, want UNCONFIRMED`);
      const afterA = await deliveredCount(k);
      if (afterA > before + 1) fail('L12', 'more than one physical send for one command');
      h.breakNextSend('before-transmit');
      const b = command(k, env);
      await sendOk('L12', k, b);
      const sb = await waitSettled('L12', k, b.turnId);
      expectFailed('L12', sb, true, ['TRANSIENT', 'FLOW_ABORTED']);
      await idle(k, LONG_WAIT_FAKE_MS);
      await expectNoNewDelivery('L12', k, afterA, 'waiting past every backoff');
      for (const st of [sa, sb]) {
        const now = await status('L12', k, st.turnId);
        if (JSON.stringify(now?.outcome) !== JSON.stringify(st.outcome)) fail('L12', 'a settled attempt changed while nobody asked');
        await expectSettledOnce('L12', k, st);
        if ((await h.settledFor(st.turnId)).length !== 1) fail('L12', 'the channel attempted again on its own');
      }
    },
  },
  {
    id: 'L13', title: 'deadline: a command not started before notAfter expires unsent; a running phone intent does not expire by time',
    run: async (h) => {
      const k = kitOf(h);
      const env = await oneInbound('L13', k);
      const before = await deliveredCount(k);
      const late = command(k, env, { notAfter: new Date(h.clock.wallNow().getTime() - 1_000).toISOString() });
      await sendOk('L13', k, late);
      const sl = await waitSettled('L13', k, late.turnId);
      expectFailed('L13', sl, true, ['EXPIRED', 'INTENT_EXPIRED']);
      await expectSettledOnce('L13', k, sl);
      await expectNoNewDelivery('L13', k, before, 'an expired command');
      const ontime = command(k, env);
      const held = h.holdBeforeTransmit();
      await sendOk('L13', k, ontime);
      const hold = await driveUntil('L13', k, held, 'the hold before transmit');
      const during = await status('L13', k, ontime.turnId);
      if (during?.phase === 'RUNNING') await idle(k, k.impl.notAfterMs + 60_000);
      hold.release();
      const so = await waitSettled('L13', k, ontime.turnId);
      if (so.outcome?.status === 'FAILED' && (so.outcome.code === 'EXPIRED' || so.outcome.code === 'INTENT_EXPIRED')) {
        fail('L13', 'an attempt that had already started was expired by time');
      }
    },
  },
  {
    id: 'L14', title: 'capabilities are true: the length limit holds at the boundary; the probe marker passes through',
    run: async (h) => {
      const k = kitOf(h);
      const caps = h.gateway.capabilities();
      if (h.gateway.kind !== h.account.kind || h.gateway.transport !== h.account.transport) fail('L14', 'gateway kind/transport differ from the account');
      if (JSON.stringify(caps) !== JSON.stringify(k.impl.capabilities)) fail('L14', `capabilities ${JSON.stringify(caps)} differ from the registry`);
      const env = await oneInbound('L14', k);
      const fits = command(k, env, { text: textOfLength(caps.maxTextLength) });
      if (outboundTextLength(fits.text) !== caps.maxTextLength) fail('L14', 'kit bug: boundary text has the wrong length');
      await sendOk('L14', k, fits);
      expectSent('L14', await waitSettled('L14', k, fits.turnId));
      const before = await deliveredCount(k);
      const tooLong = command(k, env, { text: textOfLength(caps.maxTextLength + 1) });
      const r = await send('L14', k, tooLong);
      if (r.ok) {
        const st = await waitSettled('L14', k, tooLong.turnId);
        expectFailed('L14', st, false, ['TEXT_TOO_LONG']);
        await expectSettledOnce('L14', k, st);
      } else if (r.error.code !== 'COMMON_VALIDATION_FAILED') {
        fail('L14', `an over-long text answered ${r.error.code}`);
      }
      await expectNoNewDelivery('L14', k, before, 'an over-long text');
      const probe: ProbeMarker = { runId: k.ids.next(), turn: 1, depth: 'transport' };
      const probed = command(k, env, { probe, text: `PROBE-ACK ${probe.runId}` });
      await sendOk('L14', k, probed);
      const sp = await waitSettled('L14', k, probed.turnId);
      expectSent('L14', sp);
      const ev = await expectSettledOnce('L14', k, sp);
      if (JSON.stringify(ev.probe) !== JSON.stringify(probe)) fail('L14', `settled probe ${JSON.stringify(ev.probe)}, sent ${JSON.stringify(probe)}`);
      if (h.account.kind === 'EMAIL') {
        const wire = (await h.delivered()).find((d) => d.gatewayRefId === sp.ledgerRef?.id);
        if (wire === undefined) fail('L14', 'the probe reply is not among delivered()');
        if (wire.headers === undefined || wire.headers === null) fail('L14', 'an e-mail harness must report the headers that went out (DeliveredMessage.headers)');
        const echo = wire.headers['x-jeeta-probe-echo'] ?? [];
        if (!echo.includes(encodeMailProbeEchoHeader(probe))) fail('L14', `X-Jeeta-Probe-Echo on the wire: ${JSON.stringify(echo)}`);
      }
    },
  },
];

/** The laws of §4.5 as Jest cases (spec §7.3 "Kanal sözleşmesi"). One fresh harness per law. Every ChannelGateway
 *  implementation's contract test calls this. */
export function describeChannelGatewayContract(name: string, makeHarness: () => Promise<ChannelGatewayHarness>): void {
  describe(`${name} — channel gateway contract (contracts §4.5)`, () => {
    for (const law of CHANNEL_GATEWAY_LAWS) {
      it(`${law.id} ${law.title}`, async () => {
        const h = await makeHarness();
        try {
          await law.run(h);
        } finally {
          await h.dispose();
        }
      }, LAW_TIMEOUT_MS);
    }
  });
}
```

- [ ] **Step 4: Implement the in-memory channel and its faults**

`v2/libs/test-kit/test/support/in-memory-channel.ts` (test support, not part of the package build — `tsconfig.build.json` includes `src/**` only; `tsconfig.json` type-checks it):

```ts
// A tiny in-memory channel that obeys every law of contracts §4.5 — and, with `faults`, breaks exactly one of them.
// It exists only to prove describeChannelGatewayContract: the healthy channel must pass every law, each mutant must
// fail the law it breaks. Two flavours cover both capability branches of the kit: EMAIL/smtp-imap (no echoes, ids
// from the provider, the ledger row stays QUEUED until the point of no return) and WHATSAPP/phone (echoes, synthetic
// ids, RUNNING before the point of no return, one character it cannot type).
import { FakeClock, SequenceIdGenerator, err, isSingleAddress, ok, type Result } from '@jeeta/kernel';
import {
  CHANNEL_IMPLEMENTATIONS, SEND_PERMIT_TIMEOUT_MS, isRetriableSendFailure, outboundTextLength,
  type AppError, type ChannelAccountRef, type ChannelCancelSendResponse, type ChannelGateway, type ChannelHealth,
  type ChannelInboundEnvelope, type ChannelSendCommand, type ChannelSendSettled, type ChannelSendStatus,
  type ChannelSendStatusResponse, type ContactAddress, type SendFailureCode, type SendOutcome, type SendPermitDecision,
} from '@jeeta/contracts';
import { encodeMailProbeEchoHeader } from '@jeeta/contracts/probe-marker';
import type { ChannelGatewayHarness, DeliveredMessage } from '../../src/channel-gateway-contract';

export type ChannelFault =
  | 'throws'              // L1  send() rejects
  | 'resend-same-key'     // L2  a repeat of the same attempt key transmits again
  | 'racy-dedup'          // L2  check, yield, insert: a racing duplicate of the first request opens a second row
  | 'new-row-per-attempt' // L3  attempt 2 opens another ledger row
  | 'unstable-ids'        // L4  re-observation mints a new id
  | 'own-echo'            // L5  our own sent message comes back as ECHO
  | 'health-down'         // L6  a fresh channel says down
  | 'alters-text'         // L7  drops what it cannot type and sends the rest
  | 'ignores-deny'        // L8  sends although the permit says deny / sends are halted
  | 'ignores-timeout'     // L9  sends although the fence never answered
  | 'ignores-cancel'      // L10 sends although the turn was cancelled
  | 'double-settled'      // L11 publishes two settled events for one attempt
  | 'auto-retry'          // L12 retries a failed attempt on its own after 30 s
  | 'ignores-deadline'    // L13 starts a command whose notAfter has passed
  | 'no-length-check';    // L14 sends a text longer than maxTextLength

export type ChannelFlavour = 'EMAIL' | 'WHATSAPP';

interface Row {
  id: string;
  turnId: string;
  attemptNo: number | null;
  phase: ChannelSendStatus['phase'];
  tombstoned: boolean;
  outcome: SendOutcome | null;
  externalMessageId: string | null;
  command: ChannelSendCommand | null;
  keys: Set<string>;
}

interface Physical { id: string; text: string; counterparty: ContactAddress; direction: 'INBOUND' | 'OUTBOUND'; ours: boolean }

/** The WHATSAPP flavour's keyboard cannot produce it (law L7). */
const UNTYPEABLE = '\u{1D11E}';
/** A function, not an inline comparison: TypeScript keeps a property narrowed across an await. */
const isSettled = (r: Row): boolean => r.phase === 'SETTLED';

export function makeInMemoryChannelHarness(opts: { flavour: ChannelFlavour; faults?: readonly ChannelFault[] }): Promise<ChannelGatewayHarness> {
  const faults = new Set(opts.faults ?? []);
  const email = opts.flavour === 'EMAIL';
  const key = email ? 'EMAIL/smtp-imap' : 'WHATSAPP/phone';
  const impl = CHANNEL_IMPLEMENTATIONS[key];
  const clock = new FakeClock();
  const ids = new SequenceIdGenerator(clock, email ? 1 : 2);
  const account: ChannelAccountRef = { id: ids.next(), kind: impl.kind, transport: impl.transport, role: 'BUSINESS' };
  const defaultCounterparty: ContactAddress = email ? { kind: 'EMAIL', value: 'customer@example.com' } : { kind: 'PHONE_E164', value: '+905000000001' };

  const rows = new Map<string, Row>();
  const physical: Physical[] = [];
  const ledgerOfPhysical = new Map<string, string>(); // physical id → externalMessageId (the observation ledger)
  const settled: ChannelSendSettled[] = [];
  const delivered: DeliveredMessage[] = [];
  let breakNext: 'before-transmit' | 'after-transmit' | null = null;
  let permit: SendPermitDecision | 'timeout' = { decision: 'allow' };
  let halted: 'halted' | 'running' | 'unreadable' = 'running';
  const notPending = new Set<string>();
  let hold: { reached: () => void; released: Promise<void> } | null = null;
  let pendingHold: { resolve: (h: { release(): void }) => void } | null = null;
  let anySent = false;
  let anyInbound = false;

  const statusOf = (r: Row): ChannelSendStatus => ({
    turnId: r.turnId, attemptNo: r.attemptNo,
    ledgerRef: r.tombstoned && r.command === null ? null : { kind: email ? 'outbound_mail' : 'intent', id: r.id },
    phase: r.phase, tombstoned: r.tombstoned, outcome: r.outcome, externalMessageId: r.externalMessageId,
  });

  const failed = (code: SendFailureCode, detail: string | null = null): SendOutcome => ({
    status: 'FAILED', retriable: isRetriableSendFailure(code), code, retryAfterMs: null, detail,
  });

  const publish = (r: Row): void => {
    if (!r.command || !r.outcome || r.attemptNo === null) return;
    const ev: ChannelSendSettled = {
      account, conversationId: r.command.conversationId, turnId: r.turnId, attemptNo: r.attemptNo,
      ledgerRef: { kind: email ? 'outbound_mail' : 'intent', id: r.id }, outcome: r.outcome,
      settledAt: clock.wallNowIso(), probe: r.command.probe, promotedFrom: null,
    };
    settled.push(ev);
    if (faults.has('double-settled')) settled.push({ ...ev });
  };

  const settle = (r: Row, outcome: SendOutcome): void => {
    r.phase = 'SETTLED';
    r.outcome = outcome;
    publish(r);
  };

  const recipientValid = (a: ContactAddress): boolean =>
    email ? a.kind === 'EMAIL' && isSingleAddress(a.value) : a.kind === 'PHONE_E164' && /^\+\d{8,15}$/.test(a.value);

  const transmit = (r: Row, cmd: ChannelSendCommand): void => {
    const text = faults.has('alters-text') ? cmd.text.split(UNTYPEABLE).join('') : cmd.text;
    const externalMessageId = email ? (r.externalMessageId as string) : `obs:${ids.next()}`;
    const headers = email ? { 'x-jeeta-probe-echo': cmd.probe ? [encodeMailProbeEchoHeader(cmd.probe)] : [] } : null;
    delivered.push({ text, externalMessageId, gatewayRefId: r.id, headers });
    const p: Physical = { id: ids.next(), text, counterparty: cmd.recipient, direction: 'OUTBOUND', ours: true };
    physical.push(p);
    ledgerOfPhysical.set(p.id, externalMessageId);
    anySent = true;
    if (!email) r.externalMessageId = externalMessageId;
  };

  async function attempt(r: Row): Promise<void> {
    const cmd = r.command as ChannelSendCommand;
    if (r.phase === 'SETTLED') return; // cancelled while queued
    if (clock.wallNow().getTime() > Date.parse(cmd.notAfter) && !faults.has('ignores-deadline')) {
      settle(r, failed(email ? 'EXPIRED' : 'INTENT_EXPIRED'));
      return;
    }
    if (!email) r.phase = 'RUNNING';
    if (pendingHold) {
      let release!: () => void;
      const released = new Promise<void>((res) => { release = res; });
      const resolveHold = pendingHold.resolve;
      pendingHold = null;
      hold = { reached: () => resolveHold({ release }), released };
      hold.reached();
      await released;
      hold = null;
      if (isSettled(r)) return; // cancelled while held (EMAIL: still QUEUED)
    }
    // the fence (contracts §4.4): sendsHalted, then send-permit
    if (halted === 'halted' && !faults.has('ignores-deny')) return settle(r, failed('SENDS_HALTED'));
    if (halted === 'unreadable' && !faults.has('ignores-timeout')) return settle(r, failed('PERMIT_TIMEOUT'));
    const answer: SendPermitDecision | 'timeout' = notPending.has(r.turnId) && !faults.has('ignores-cancel') ? { decision: 'deny', code: 'NOT_PENDING' } : permit;
    if (answer === 'timeout') {
      await clock.sleep(SEND_PERMIT_TIMEOUT_MS);
      if (!faults.has('ignores-timeout')) return settle(r, failed('PERMIT_TIMEOUT'));
    } else if (answer.decision === 'deny' && !faults.has('ignores-deny')) {
      return settle(r, failed(answer.code));
    }
    r.phase = 'COMMITTED';
    const broken = breakNext;
    breakNext = null;
    if (broken === 'before-transmit') {
      settle(r, failed(email ? 'TRANSIENT' : 'FLOW_ABORTED'));
      if (faults.has('auto-retry')) {
        clock.setTimeout(() => {
          r.phase = 'COMMITTED';
          transmit(r, cmd);
          r.outcome = { status: 'SENT', externalMessageId: r.externalMessageId as string, sentAt: clock.wallNowIso() };
        }, 30_000);
      }
      return;
    }
    transmit(r, cmd);
    if (broken === 'after-transmit') return settle(r, { status: 'UNCONFIRMED', code: email ? 'OUTCOME_UNKNOWN' : 'INTERRUPTED_AFTER_TAP', detail: null });
    settle(r, { status: 'SENT', externalMessageId: r.externalMessageId as string, sentAt: clock.wallNowIso() });
  }

  const schedule = (r: Row): void => {
    clock.setTimeout(() => void attempt(r), 10);
  };

  /** A turn seen for the first time: open its row, run the gates (contracts §4.3 "Send reply", mail's REFUSED), queue it. */
  const openRow = (cmd: ChannelSendCommand): ChannelSendStatus => {
    const rowId = ids.next();
    const r: Row = {
      id: rowId, turnId: cmd.turnId, attemptNo: cmd.attemptNo, phase: 'QUEUED', tombstoned: false, outcome: null,
      externalMessageId: email ? `${rowId}@biz.example.com` : null, command: cmd, keys: new Set([`${cmd.turnId}:${cmd.attemptNo}`]),
    };
    rows.set(cmd.turnId, r);
    const gate: SendFailureCode | null =
      !recipientValid(cmd.recipient) ? 'INVALID_RECIPIENT'
        : !physical.some((p) => ledgerOfPhysical.get(p.id) === cmd.replyToExternalMessageId) ? 'REPLY_TARGET_UNKNOWN'
          : outboundTextLength(cmd.text) > impl.capabilities.maxTextLength && !faults.has('no-length-check') ? 'TEXT_TOO_LONG'
            : !email && cmd.text.includes(UNTYPEABLE) && !faults.has('alters-text') ? 'TEXT_FIDELITY'
              : null;
    if (gate !== null) settle(r, failed(gate));
    else schedule(r);
    return statusOf(r);
  };

  const gateway: ChannelGateway = {
    kind: impl.kind,
    transport: impl.transport,
    capabilities: () => ({ ...impl.capabilities }),
    send: (cmd): Promise<Result<ChannelSendStatus, AppError>> => {
      if (faults.has('throws')) return Promise.reject(new Error('transport exploded'));
      const attemptKey = `${cmd.turnId}:${cmd.attemptNo}`;
      const r = rows.get(cmd.turnId);
      // the fault: the lookup and the insert are not one step, so a duplicate arriving in between is not seen
      if (r === undefined && faults.has('racy-dedup')) return Promise.resolve().then(() => ok(openRow(cmd)));
      if (r) {
        if (r.tombstoned && r.command === null) return Promise.resolve(ok(statusOf(r)));
        if (r.keys.has(attemptKey)) {
          if (faults.has('resend-same-key') && r.phase === 'SETTLED') transmit(r, cmd);
          return Promise.resolve(ok(statusOf(r)));
        }
        const retriable = r.outcome?.status === 'FAILED' && r.outcome.retriable;
        if (!(retriable && r.attemptNo !== null && cmd.attemptNo > r.attemptNo)) return Promise.resolve(ok(statusOf(r)));
        if (faults.has('new-row-per-attempt')) r.id = ids.next();
        r.keys.add(attemptKey);
        r.attemptNo = cmd.attemptNo;
        r.command = cmd;
        r.phase = 'QUEUED';
        r.outcome = null;
        schedule(r);
        return Promise.resolve(ok(statusOf(r)));
      }
      return Promise.resolve(ok(openRow(cmd)));
    },
    cancel: (turnId): Promise<Result<ChannelCancelSendResponse, AppError>> => {
      const r = rows.get(turnId);
      if (faults.has('ignores-cancel')) {
        return Promise.resolve(r ? ok({ cancelled: false, status: statusOf(r) }) : err({ code: 'COMMON_INTERNAL', message: 'ignored', retriable: true }));
      }
      if (!r) {
        const tomb: Row = {
          id: ids.next(), turnId, attemptNo: null, phase: 'SETTLED', tombstoned: true, outcome: failed('CANCELLED'),
          externalMessageId: null, command: null, keys: new Set(),
        };
        rows.set(turnId, tomb);
        return Promise.resolve(ok({ cancelled: true, status: statusOf(tomb) }));
      }
      if (r.phase === 'QUEUED') {
        settle(r, failed('CANCELLED'));
        return Promise.resolve(ok({ cancelled: true, status: statusOf(r) }));
      }
      return Promise.resolve(ok({ cancelled: false, status: statusOf(r) }));
    },
    sendStatus: (turnId): Promise<Result<ChannelSendStatusResponse, AppError>> => {
      const r = rows.get(turnId);
      return Promise.resolve(ok(r ? { found: true, status: statusOf(r) } : { found: false }));
    },
    health: (acct): Promise<ChannelHealth> => Promise.resolve({
      account: acct,
      send: faults.has('health-down') && !anySent ? 'down' : anySent ? 'up' : 'unknown',
      receive: anyInbound ? 'up' : 'unknown',
      detail: null,
      observedAt: clock.wallNowIso(),
    }),
  };

  const envelopeFor = (p: Physical, direction: 'INBOUND' | 'ECHO'): ChannelInboundEnvelope => {
    const externalMessageId = ledgerOfPhysical.get(p.id) as string;
    return {
      account, ledgerRef: { kind: email ? 'inbound_item' : 'observed_message', id: p.id }, direction, externalMessageId,
      counterparty: p.counterparty, counterpartyDisplayName: null, subject: email ? 'Sipariş' : null, text: p.text, media: [],
      sentAt: null, observedAt: clock.wallNowIso(), automation: { state: 'allowed' }, channelMode: 'AUTO',
      authVerdict: email ? 'pass' : null, probe: null,
      email: email ? { messageId: externalMessageId, inReplyTo: null, references: [] } : null,
      phone: email ? null : { threadKey: `thread:${p.counterparty.value}` },
    };
  };

  const counterpartyOf = (value: string | undefined): ContactAddress =>
    value === undefined ? defaultCounterparty : { kind: defaultCounterparty.kind, value };

  return Promise.resolve({
    gateway,
    account,
    clock,
    injectInbound: (text, o) => {
      const p: Physical = { id: ids.next(), text, counterparty: counterpartyOf(o?.counterparty), direction: 'INBOUND', ours: false };
      physical.push(p);
      ledgerOfPhysical.set(p.id, email ? `${ids.next()}@customer.example.com` : `obs:${p.id}`);
      anyInbound = true;
      return Promise.resolve([envelopeFor(p, 'INBOUND')]);
    },
    injectExternalEcho: (text, o) => {
      if (email) return Promise.resolve([]);
      const p: Physical = { id: ids.next(), text, counterparty: counterpartyOf(o?.counterparty), direction: 'OUTBOUND', ours: false };
      physical.push(p);
      ledgerOfPhysical.set(p.id, `obs:${p.id}`);
      return Promise.resolve([envelopeFor(p, 'ECHO')]);
    },
    reobserve: () => {
      const out: ChannelInboundEnvelope[] = [];
      for (const p of physical) {
        if (faults.has('unstable-ids')) ledgerOfPhysical.set(p.id, email ? `${ids.next()}@customer.example.com` : `obs:${ids.next()}`);
        if (p.direction === 'INBOUND') out.push(envelopeFor(p, 'INBOUND'));
        else if (!email && (!p.ours || faults.has('own-echo'))) out.push(envelopeFor(p, 'ECHO'));
      }
      return Promise.resolve(out);
    },
    settledFor: (turnId) => Promise.resolve(settled.filter((e) => e.turnId === turnId)),
    delivered: () => Promise.resolve([...delivered]),
    breakNextSend: (at) => { breakNext = at; },
    setPermit: (d) => { permit = d; },
    setSendsHalted: (s) => { halted = s; },
    cancel: async (turnId) => {
      notPending.add(turnId);
      await gateway.cancel(turnId, { correlationId: ids.next(), causationId: null });
    },
    holdBeforeTransmit: () => new Promise((resolve) => { pendingHold = { resolve }; }),
    unreproducibleSample: () => (email ? null : UNTYPEABLE),
    dispose: () => Promise.resolve(),
  });
}
```

Append to `v2/libs/test-kit/src/index.ts`:

```ts
export type { ChannelGatewayHarness, DeliveredMessage } from './channel-gateway-contract';
export { describeChannelGatewayContract } from './channel-gateway-contract';
```

- [ ] **Step 5: Run it and see it pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/channel-gateway-contract.spec.ts && pnpm build && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Tests: 57 passed, 57 total` (14 laws × 2 flavours + 28 mutant cases + 1 catalog check) in about 5 s; the gates silent or `✔ no dependency violations found (…)`.

Negative control (the healthy channel's own checks bite too): in `test/support/in-memory-channel.ts` temporarily replace the line `      return settle(r, failed(answer.code));` (the permit-deny branch of `attempt`) with `      transmit(r, cmd);` and re-run the spec. Expected: `Tests: 3 failed, 54 passed, 57 total` — `L8 permit denied or sends halted…` in both flavours with `L8: want FAILED{retriable:false, PAUSED}, got {"status":"SENT"…`, and the WHATSAPP flavour's `L10 early cancel…` (its cancelled RUNNING intent is stopped only by the deny). Undo the edit; the spec is back to 57 passed.

- [ ] **Step 6: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/channel-gateway-contract.ts v2/libs/test-kit/src/channel-gateway-contract.spec.ts \
  v2/libs/test-kit/test/support/in-memory-channel.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): channel-gateway contract kit with laws L1-L14, proven against fifteen broken channels"
cd v2
```


### Task 6: The architecture primitives — file walking, comment stripping, import sites, pinned exemptions

Spec §13.1 layer 0 ("kaynak tarayan Jest testleri (v1 `*.arch.spec.ts` tekniği)") and §13.2's closing rule ("muafiyetler sayıyla sabitlenir"), contracts §3.8 ("architecture fitness helpers") with X8. The pinned-exemption technique is v1's: an exemption that silences more sites than it was written for — or none any more — fails, because a key that names a file would otherwise also excuse every later sibling in that file. `importsOf` uses the TypeScript parser instead of v1's regular expressions, so a specifier inside a string or a comment is never an import and a type-only import is never missed (Review Focus 3).

**Files:**
- Lift: `walkTs` of `backend/src/modules/marketing/workspace-scoping.arch.spec.ts` lines 748–757 and `stripComments` of `backend/src/modules/marketing/channels/email-send-parity.arch.spec.ts` lines 271–275 → `v2/libs/test-kit/src/arch/files.ts` (then replace, Step 3a); the exemption bookkeeping of `workspace-scoping.arch.spec.ts` lines 711–746 and 972–1000 is the model for `assertions.ts`
- Create: `v2/libs/test-kit/src/arch/assertions.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/arch/files.spec.ts`, `v2/libs/test-kit/src/arch/assertions.spec.ts`

**Interfaces:**
- Consumes: `typescript` 6.0.3 (`ts.createSourceFile`, the node guards `isImportDeclaration`, `isExportDeclaration`, `isImportEqualsDeclaration`, `isExternalModuleReference`, `isCallExpression`, `isImportTypeNode`, `isLiteralTypeNode`, `isStringLiteralLike`, `isNamedImports`), Task 1's dependency.
- Produces (from `@jeeta/test-kit`): `interface PinnedExemption { file: string; pattern: RegExp; count: number; reason: string }`; `walkFiles(root: string, opts?: { extensions?: readonly string[]; ignore?: readonly RegExp[] }): string[]`; `stripComments(source: string): string`; `importsOf(file: string): Array<{ specifier: string; typeOnly: boolean }>`; `assertSingleImportSite(opts: { roots: readonly string[]; moduleRe: RegExp; allowedDirs: readonly string[]; exemptions?: readonly PinnedExemption[] }): void`; `assertNoPattern(opts: { files: readonly string[]; patterns: readonly RegExp[]; reason: string; exemptions?: readonly PinnedExemption[] }): void`; `interface Site { file: string; line: number; text: string }` and `applyExemptions(sites: readonly Site[], exemptions: readonly PinnedExemption[], describe: (s: Site) => string): string[]` (X15: Task 12's AST detectors pin exemptions with them). Module exports used by Tasks 7–9: `importSites(file, source?)`, `isTestPath(posixPath)` (files.ts); `interface Site { file: string; line: number; text: string }`, `applyExemptions(sites, exemptions, describe): string[]`, `productionFiles(roots): string[]` (assertions.ts).

- [ ] **Step 1: Write the failing tests**

`v2/libs/test-kit/src/arch/files.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { importsOf, stripComments, walkFiles } from './files';

const tree = (files: Record<string, string>): string => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-arch-'));
  for (const [rel, body] of Object.entries(files)) {
    mkdirSync(join(root, rel, '..'), { recursive: true });
    writeFileSync(join(root, rel), body);
  }
  return root;
};

describe('walkFiles', () => {
  it('walks sorted, filters by extension and ignore, and never enters node_modules, dist, .tsbuild or generated', () => {
    const root = tree({
      'a.ts': '', 'b/c.tsx': '', 'b/d.json': '', 'node_modules/x/i.ts': '', 'dist/o.ts': '', 'p/generated/client.ts': '', 'skip/me.ts': '',
    });
    expect(walkFiles(root, { extensions: ['.ts', '.tsx'], ignore: [/^skip\//] }).map((f) => f.slice(root.length + 1))).toEqual(['a.ts', 'b/c.tsx']);
    expect(walkFiles(join(root, 'a.ts'))).toEqual([join(root, 'a.ts')]);
  });
});

describe('stripComments', () => {
  it('blanks comments but keeps line numbers and URLs', () => {
    const src = "const u = 'https://x.example.com/a'; // import 'nodemailer'\n/* import 'imapflow'\n */ const b = 1;";
    const out = stripComments(src);
    expect(out.split('\n')).toHaveLength(3);
    expect(out).toContain("'https://x.example.com/a'");
    expect(out).not.toMatch(/nodemailer|imapflow/);
  });
});

describe('importsOf', () => {
  it('finds static, type-only, re-export, require, dynamic and import-type specifiers — and nothing inside strings or comments', () => {
    const root = tree({
      'x.ts': [
        "import a from 'a';",
        "import type { B } from 'b';",
        "import { type C1, type C2 } from 'c';",
        "import { type D1, d2 } from 'd';",
        "export { e } from 'e';",
        "export type { F } from 'f';",
        "import g = require('g');",
        "const h = require('h');",
        "const i = import('i');",
        "type J = import('j').J;",
        "// import k from 'k';",
        "const s = \"import l from 'l'\";",
        'export const all = [a, d2, g, h, i, s];',
      ].join('\n'),
    });
    expect(importsOf(join(root, 'x.ts'))).toEqual([
      { specifier: 'a', typeOnly: false }, { specifier: 'b', typeOnly: true }, { specifier: 'c', typeOnly: true },
      { specifier: 'd', typeOnly: false }, { specifier: 'e', typeOnly: false }, { specifier: 'f', typeOnly: true },
      { specifier: 'g', typeOnly: false }, { specifier: 'h', typeOnly: false }, { specifier: 'i', typeOnly: false },
      { specifier: 'j', typeOnly: true },
    ]);
  });
});
```

`v2/libs/test-kit/src/arch/assertions.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { assertNoPattern, assertSingleImportSite } from './assertions';

const tree = (files: Record<string, string>): string => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-arch-'));
  for (const [rel, body] of Object.entries(files)) {
    mkdirSync(join(root, rel, '..'), { recursive: true });
    writeFileSync(join(root, rel), body);
  }
  return root;
};

describe('assertSingleImportSite', () => {
  const root = tree({
    'services/mail/src/adapters/outbound/smtp/smtp.adapter.ts': "import { createTransport } from 'nodemailer';\nexport const t = createTransport;\n",
    'services/mail/src/application/use-cases/send.ts': "import type { Transporter } from 'nodemailer';\nexport type T = Transporter;\n",
    'services/mail/test/smtp.contract.spec.ts': "import { createTransport } from 'nodemailer';\nexport const t = createTransport;\n",
  });
  const base = { roots: [join(root, 'services')], moduleRe: /^nodemailer$/, allowedDirs: [join(root, 'services/*/src/adapters/outbound/smtp')] };

  it('reports an import outside the allowed directory — a type-only one too — and ignores test files', () => {
    expect(() => assertSingleImportSite(base)).toThrow(/use-cases\/send\.ts:1 imports 'nodemailer'/);
    let message = '';
    try { assertSingleImportSite(base); } catch (e) { message = (e as Error).message; }
    expect(message).not.toMatch(/smtp\.contract\.spec/);
  });

  it('an exemption must silence exactly its pinned count and carry a reason', () => {
    const file = join(root, 'services/mail/src/application/use-cases/send.ts');
    expect(() => assertSingleImportSite({ ...base, exemptions: [{ file, pattern: /nodemailer/, count: 1, reason: 'type only, for the test' }] })).not.toThrow();
    expect(() => assertSingleImportSite({ ...base, exemptions: [{ file, pattern: /nodemailer/, count: 2, reason: 'x' }] })).toThrow(/silences 1 site\(s\); it is pinned to 2/);
    expect(() => assertSingleImportSite({ ...base, exemptions: [{ file, pattern: /nodemailer/, count: 1, reason: ' ' }] })).toThrow(/no written reason/);
  });
});

describe('assertNoPattern', () => {
  const root = tree({ 'a.ts': "// sendTap( in a comment is fine\nexport const x = 1;\nsendTap(el);\n", 'b.ts': 'sendTap(el); sendTap(other);\n' });

  it('names every match with its line, ignoring comments', () => {
    expect(() => assertNoPattern({ files: [join(root, 'a.ts')], patterns: [/\bsendTap\(/], reason: 'one Send tap' })).toThrow(/a\.ts:3 sendTap\(el\);/);
  });

  it('counts every match on a line against the pinned exemption', () => {
    const file = join(root, 'b.ts');
    expect(() => assertNoPattern({ files: [file], patterns: [/\bsendTap\(/], reason: 'r', exemptions: [{ file, pattern: /sendTap/, count: 2, reason: 'both on purpose' }] })).not.toThrow();
    expect(() => assertNoPattern({ files: [file], patterns: [/\bsendTap\(/], reason: 'r', exemptions: [{ file, pattern: /sendTap/, count: 1, reason: 'one' }] })).toThrow(/silences 2 site\(s\); it is pinned to 1/);
  });

  it('a stale exemption (nothing left to silence) fails too', () => {
    const file = join(root, 'a.ts');
    expect(() => assertNoPattern({ files: [file], patterns: [/\bnever\(/], reason: 'r', exemptions: [{ file, pattern: /never/, count: 1, reason: 'gone' }] })).toThrow(/silences 0 site\(s\)/);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch`
Expected: FAIL — `Cannot find module './files' from 'src/arch/files.spec.ts'` and `Cannot find module './assertions' from 'src/arch/assertions.spec.ts'`.

- [ ] **Step 3: Implement**

**3a — `files.ts`.** From `v2/` (the v1 files are not modified):

```bash
mkdir -p libs/test-kit/src/arch
{ sed -n '748,757p' ../backend/src/modules/marketing/workspace-scoping.arch.spec.ts; sed -n '271,275p' ../backend/src/modules/marketing/channels/email-send-parity.arch.spec.ts; } > libs/test-kit/src/arch/files.ts
```

Then replace its content with the version below. Edits: `walkTs(dir)` (`.ts` only, `*.spec.ts` dropped, no skip list) → `walkFiles(root, { extensions, ignore })` returning every file, sorted, never entering `node_modules`, `dist`, `.tsbuild`, `generated` (a Prisma client is generated code, not source) or `.git`, and accepting a file as root; `stripComments` is v1's, unchanged; new `importSites` / `importsOf` on the TypeScript AST and `isTestPath`.

```ts
// Source-scanning primitives of the architecture-fitness tests (spec §13.2; contracts §3.8, §3.9). walkFiles and
// stripComments are lifted from v1 `backend/src/modules/marketing/workspace-scoping.arch.spec.ts` lines 748-757 and
// `backend/src/modules/marketing/channels/email-send-parity.arch.spec.ts` lines 271-275; importsOf replaces v1's
// regular expressions with the TypeScript parser, so a specifier inside a string, a comment or a template literal is
// never mistaken for an import and a type-only import is never missed.
import { readFileSync, readdirSync } from 'node:fs';
import { extname, join, relative, sep } from 'node:path';
import ts from 'typescript';

/** Directories no scan ever enters: dependencies, build output, generated clients, VCS data. */
const ALWAYS_SKIPPED = new Set(['node_modules', 'dist', '.tsbuild', 'generated', '.git']);

/** Every file under root (absolute paths, sorted). `extensions` keeps only those (with the dot); `ignore` drops a file
 *  or directory whose path relative to root (with '/') matches. node_modules, dist, .tsbuild, generated and .git are
 *  always skipped. A root that is a file yields that file. */
export function walkFiles(root: string, opts: { extensions?: readonly string[]; ignore?: readonly RegExp[] } = {}): string[] {
  const out: string[] = [];
  const rel = (p: string): string => relative(root, p).split(sep).join('/');
  const visit = (dir: string): void => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (opts.ignore?.some((re) => re.test(rel(full)))) continue;
      if (entry.isDirectory()) {
        if (!ALWAYS_SKIPPED.has(entry.name)) visit(full);
      } else if (entry.isFile() && (opts.extensions === undefined || opts.extensions.includes(extname(entry.name)))) {
        out.push(full);
      }
    }
  };
  try {
    visit(root);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== 'ENOTDIR') throw e;
    if (opts.extensions === undefined || opts.extensions.includes(extname(root))) out.push(root);
  }
  return out.sort();
}

/** Blanks out comments, keeping every newline so line numbers stay true (v1 email-send-parity.arch.spec.ts). */
export function stripComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '))
    .replace(/(^|[^:/\\])\/\/[^\n]*/gm, (m, lead: string) => lead + ' '.repeat(m.length - lead.length));
}

export interface ImportSite { specifier: string; typeOnly: boolean; line: number }

const scriptKindOf = (file: string): ts.ScriptKind =>
  file.endsWith('.tsx') ? ts.ScriptKind.TSX : file.endsWith('.js') || file.endsWith('.cjs') || file.endsWith('.mjs') ? ts.ScriptKind.JS : ts.ScriptKind.TS;

/** Static, dynamic and require specifiers of a TS/TSX/JS file in source order, type-only imports included and flagged:
 *  `import`, `import type`, `export … from`, `import x = require()`, `require()`, `import()`, and `import('x').T` types.
 *  An import whose every named binding is `type` counts as type-only. */
export function importSites(file: string, source = readFileSync(file, 'utf8')): ImportSite[] {
  const sf = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, scriptKindOf(file));
  const out: ImportSite[] = [];
  const add = (lit: ts.Node, typeOnly: boolean): void => {
    if (!ts.isStringLiteralLike(lit)) return;
    out.push({ specifier: lit.text, typeOnly, line: sf.getLineAndCharacterOfPosition(lit.getStart(sf)).line + 1 });
  };
  const visit = (node: ts.Node): void => {
    if (ts.isImportDeclaration(node)) {
      const clause = node.importClause;
      const bindings = clause?.namedBindings;
      const allNamedAreTypes = clause !== undefined && clause.name === undefined && bindings !== undefined
        && ts.isNamedImports(bindings) && bindings.elements.length > 0 && bindings.elements.every((e) => e.isTypeOnly);
      add(node.moduleSpecifier, (clause?.isTypeOnly ?? false) || allNamedAreTypes);
    } else if (ts.isExportDeclaration(node) && node.moduleSpecifier !== undefined) {
      add(node.moduleSpecifier, node.isTypeOnly);
    } else if (ts.isImportEqualsDeclaration(node) && ts.isExternalModuleReference(node.moduleReference)) {
      add(node.moduleReference.expression, node.isTypeOnly);
    } else if (ts.isCallExpression(node) && node.arguments.length >= 1) {
      const arg = node.arguments[0] as ts.Expression;
      if (node.expression.kind === ts.SyntaxKind.ImportKeyword) add(arg, false);
      else if (ts.isIdentifier(node.expression) && node.expression.text === 'require') add(arg, false);
    } else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)) {
      add(node.argument.literal, true);
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return out;
}

/** contracts §3.8: the specifiers of a file with their type-only flag. */
export function importsOf(file: string): Array<{ specifier: string; typeOnly: boolean }> {
  return importSites(file).map(({ specifier, typeOnly }) => ({ specifier, typeOnly }));
}

/** True for files that are tests or test data, which the production rules do not scan. */
export const isTestPath = (posixPath: string): boolean =>
  /(\.spec|\.test)\.(ts|tsx)$/.test(posixPath) || /\/(test|fixtures|__fixtures__)\//.test(posixPath);
```

**3b — `assertions.ts`:**

```ts
// Assertions of the architecture-fitness tests (spec §13.2: "Her kuralın kendi algılayıcı testi vardır ve muafiyetler
// sayıyla sabitlenir"; contracts §3.8, §3.9). The pinned-exemption technique is v1's
// (`backend/src/modules/marketing/workspace-scoping.arch.spec.ts` lines 711-746 and 972-1000,
// `backend/src/modules/marketing/channels/email-send-parity.arch.spec.ts` lines 412-427): an exemption names a file and
// what it silences there, and must silence EXACTLY `count` sites — a widened or a dead exemption fails the detector.
import { readFileSync } from 'node:fs';
import { relative, resolve, sep } from 'node:path';
import { importSites, isTestPath, stripComments, walkFiles } from './files';

export interface PinnedExemption { file: string; pattern: RegExp; count: number; reason: string }

/** One finding of a detector: where, and the (comment-stripped) source line or matched text it is about. */
export interface Site { file: string; line: number; text: string }

const CODE_EXTENSIONS = ['.ts', '.tsx', '.js', '.cjs', '.mjs'] as const;
const posix = (p: string): string => p.split(sep).join('/');
const nonGlobal = (re: RegExp): RegExp => new RegExp(re.source, re.flags.replace('g', ''));
const withGlobal = (re: RegExp): RegExp => (re.flags.includes('g') ? re : new RegExp(re.source, `${re.flags}g`));

/** Splits sites into offenders and silenced ones; returns every problem (offender or mis-pinned exemption) as text. */
export function applyExemptions(sites: readonly Site[], exemptions: readonly PinnedExemption[], describe: (s: Site) => string): string[] {
  const used = new Map<PinnedExemption, number>();
  const problems: string[] = [];
  for (const s of sites) {
    const ex = exemptions.find((e) => resolve(e.file) === resolve(s.file) && nonGlobal(e.pattern).test(s.text));
    if (ex) used.set(ex, (used.get(ex) ?? 0) + 1);
    else problems.push(describe(s));
  }
  for (const e of exemptions) {
    if (e.reason.trim().length === 0) problems.push(`exemption ${e.file} ${String(e.pattern)} has no written reason`);
    const n = used.get(e) ?? 0;
    if (n !== e.count) problems.push(`exemption ${e.file} ${String(e.pattern)} silences ${n} site(s); it is pinned to ${e.count}`);
  }
  return problems;
}

function failWith(title: string, problems: readonly string[]): void {
  if (problems.length > 0) throw new Error(`${title}\n  ${problems.join('\n  ')}`);
}

/** A path prefix that may contain `*` for exactly one path segment, as an anchored test on an absolute path. */
const dirMatcher = (dir: string): RegExp => {
  const abs = posix(resolve(dir)).replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '[^/]+');
  return new RegExp(`^${abs}(/|$)`);
};

/** Production source files under the roots: code extensions, no test files or test data. */
export function productionFiles(roots: readonly string[]): string[] {
  return roots.flatMap((root) =>
    walkFiles(root, { extensions: CODE_EXTENSIONS }).filter((f) => !isTestPath(`/${posix(relative(root, f))}`)));
}

/** Rule 5 (spec §13.2): fails unless every production file importing a module matching moduleRe is inside one of
 *  allowedDirs (a `*` stands for one path segment). Relative paths resolve from the working directory. */
export function assertSingleImportSite(opts: { roots: readonly string[]; moduleRe: RegExp; allowedDirs: readonly string[]; exemptions?: readonly PinnedExemption[] }): void {
  const allowed = opts.allowedDirs.map(dirMatcher);
  const re = nonGlobal(opts.moduleRe);
  const sites: Site[] = [];
  for (const file of productionFiles(opts.roots)) {
    if (allowed.some((a) => a.test(posix(file)))) continue;
    for (const imp of importSites(file)) {
      if (re.test(imp.specifier)) sites.push({ file, line: imp.line, text: imp.specifier });
    }
  }
  failWith(
    `only ${opts.allowedDirs.join(', ')} may import ${String(opts.moduleRe)} (spec §13.2 rule 5):`,
    applyExemptions(sites, opts.exemptions ?? [], (s) => `${posix(relative(process.cwd(), s.file))}:${s.line} imports '${s.text}'`),
  );
}

/** Fails on any match of a pattern in the given files (comments stripped); an exemption must match exactly `count`
 *  sites. The site text an exemption pattern is tested against is the whole source line of the match. */
export function assertNoPattern(opts: { files: readonly string[]; patterns: readonly RegExp[]; reason: string; exemptions?: readonly PinnedExemption[] }): void {
  const sites: Site[] = [];
  for (const file of opts.files) {
    const code = stripComments(readFileSync(file, 'utf8'));
    const lines = code.split('\n');
    for (const pattern of opts.patterns) {
      for (const m of code.matchAll(withGlobal(pattern))) {
        const line = code.slice(0, m.index).split('\n').length;
        sites.push({ file, line, text: lines[line - 1] ?? '' });
      }
    }
  }
  failWith(
    `${opts.reason}:`,
    applyExemptions(sites, opts.exemptions ?? [], (s) => `${posix(relative(process.cwd(), s.file))}:${s.line} ${s.text.trim().slice(0, 160)}`),
  );
}
```

**3c — `index.ts`.** Append:

```ts
export type { PinnedExemption, Site } from './arch/assertions';
export { walkFiles, stripComments, importsOf } from './arch/files';
export { applyExemptions, assertSingleImportSite, assertNoPattern } from './arch/assertions';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch && pnpm build && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Test Suites: 2 passed`, `Tests: 8 passed, 8 total`; the gates silent or `✔ no dependency violations found (…)` (`typescript` is in the test kit's `LIB_EXTERNAL` row since Task 1).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/arch/files.ts v2/libs/test-kit/src/arch/files.spec.ts v2/libs/test-kit/src/arch/assertions.ts \
  v2/libs/test-kit/src/arch/assertions.spec.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): source-scanning helpers with AST import sites and count-pinned exemptions"
cd v2
```


### Task 7: Tenant scope and migration pairs (`assertTenantScopedQueries`, `assertMigrationPairs`)

Spec §13.2 rule 6 ("Kiracıya ait her sorgu tenantId taşır"), §11.1 ("Her serviste, v1'in kiracı kapsamı mimari testinin kopyası çalışır") and rule 7 / §11.2 gate 1 ("her migrasyon dizininde iki dosya da var"); contracts §1.3, §3.8, §3.9 rows 6–7, with X8. The tenant scan is a copy of v1's workspace-scoping fitness test with `workspaceId` → `tenantId`, keeping its "projection hole" fix (a `tenantId` that is only selected, sorted or de-duplicated is not a filter). v2 drops v1's id-keyed exemption — every v2 key starts with `tenantId` (contracts §1.3), so `findUnique`, `update` and `delete` must carry it too — and adds raw SQL: a `$queryRaw` / `$executeRaw` / `…Unsafe` call with or without a type argument (`$queryRawUnsafe<T>(`, the form most typed adapters use), flagged when its text names a table without `tenantId` — contracts §3.8 scopes the rule to statements "on a tenant table", so a `SAVEPOINT` (plan 03's history store) or `SELECT now()` (plan 07's persistence) is not a finding and needs no exemption.

**Files:**
- Lift: `sliceArgs` and `stripNonFilterBlocks` (lines 759–833) and the scan of `scanUnscopedCalls` (lines 931–965) of `backend/src/modules/marketing/workspace-scoping.arch.spec.ts` → `v2/libs/test-kit/src/arch/tenant-scope.ts` (then replace, Step 3a)
- Create: `v2/libs/test-kit/src/arch/migrations.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/arch/tenant-scope.spec.ts`, `v2/libs/test-kit/src/arch/migrations.spec.ts`

**Interfaces:**
- Consumes: Task 6's `applyExemptions`, `productionFiles`, `Site`, `PinnedExemption`, `stripComments`.
- Produces (from `@jeeta/test-kit`): `assertTenantScopedQueries(opts: { root: string; delegates: readonly string[]; exemptions?: readonly PinnedExemption[] }): void`; `tenantDelegatesOf(schemaPrisma: string): string[]`; `assertMigrationPairs(migrationsDir: string): void`. Module exports: `PRISMA_METHODS`, `sliceArgs`, `stripNonFilterBlocks`, `findUnscopedCalls(file, source, delegates): Site[]`.

- [ ] **Step 1: Write the failing tests**

`v2/libs/test-kit/src/arch/tenant-scope.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { assertTenantScopedQueries, findUnscopedCalls, stripNonFilterBlocks, tenantDelegatesOf } from './tenant-scope';

const scan = (src: string) => findUnscopedCalls('x.pg.ts', src, ['turn', 'outbox']).map((s) => s.line);

describe('tenant scope — the detector (lifted from v1 workspace-scoping.arch.spec.ts)', () => {
  it('accepts a call that filters on tenantId, including a compound key', () => {
    expect(scan('await db.turn.findMany({ where: { tenantId, conversationId } });')).toEqual([]);
    expect(scan('await db.turn.update({ where: { tenantId_id: { tenantId, id } }, data });')).toEqual([]);
  });

  it('flags a call without tenantId, single-row reads and deletes included', () => {
    expect(scan('\nawait db.turn.findUnique({ where: { id } });')).toEqual([2]);
    expect(scan('await db.outbox.deleteMany({ where: { status: "dispatched" } });')).toEqual([1]);
  });

  it('a tenantId that is only projected, sorted or de-duplicated is not a filter (v1 "projection hole")', () => {
    expect(scan('db.turn.findMany({ where: { a: 1 }, select: { tenantId: true } })')).toEqual([1]);
    expect(scan("db.turn.findMany({ where: { a: 1 }, distinct: ['tenantId'] })")).toEqual([1]);
    expect(stripNonFilterBlocks("({ by: ['tenantId'], where: { tenantId } })").includes('tenantId')).toBe(true);
  });

  it('checks raw SQL — tagged template and Unsafe call form', () => {
    expect(scan('await tx.$queryRaw`SELECT 1 FROM turns WHERE "tenantId" = ${t}`;')).toEqual([]);
    expect(scan('await tx.$executeRaw`DELETE FROM outbox WHERE status = ${s}`;')).toEqual([1]);
    expect(scan("await tx.$queryRawUnsafe('SELECT * FROM turns');")).toEqual([1]);
  });

  it('a statement that names no table is not a tenant query; one that names a table is checked (contracts §3.8)', () => {
    expect(scan('await tx.$executeRawUnsafe(\'SAVEPOINT "monitor_row"\');')).toEqual([]);
    expect(scan('await tx.$executeRawUnsafe(\'ROLLBACK TO SAVEPOINT x\');')).toEqual([]);
    expect(scan('const [r] = await tx.$queryRaw<Array<{ dbNow: Date }>>`SELECT now() AS "dbNow"`;')).toEqual([]);
    expect(scan('await tx.$executeRawUnsafe(\'DELETE FROM "t" WHERE id=$1\', id);')).toEqual([1]);
  });

  it('a type argument does not hide a call — nested generics and arrows inside it included', () => {
    expect(scan("await tx.$queryRawUnsafe<{ id: string }[]>('SELECT id FROM \"t\" WHERE id=$1', id);")).toEqual([1]);
    expect(scan("await tx.$queryRawUnsafe<{ id: string }[]>('SELECT id FROM \"t\" WHERE \"tenantId\"=$1 AND id=$2', t, id);")).toEqual([]);
    expect(scan('await tx.$queryRaw<Array<{ id: string; f: () => void }>>`SELECT id FROM turns WHERE id = ${id}`;')).toEqual([1]);
    expect(scan('const q = tx.$queryRawUnsafe.bind(tx);')).toEqual([]);
  });

  it('ignores delegates that are not tenant-owned and calls inside comments', () => {
    expect(scan('// db.turn.findMany({})\nawait db.migration.findMany({});')).toEqual([]);
  });
});

describe('assertTenantScopedQueries', () => {
  it('fails naming the file and line, and honours a pinned exemption', () => {
    const root = mkdtempSync(join(tmpdir(), 'jeeta-tenant-'));
    mkdirSync(join(root, 'persistence'), { recursive: true });
    const file = join(root, 'persistence', 'turn.pg.ts');
    writeFileSync(file, 'export const q = (db: any) => db.turn.findMany({ where: { id: 1 } });\n');
    expect(() => assertTenantScopedQueries({ root, delegates: ['turn'] })).toThrow(/turn\.pg\.ts:1 has no tenantId/);
    expect(() => assertTenantScopedQueries({ root, delegates: ['turn'], exemptions: [{ file, pattern: /turn\.findMany/, count: 1, reason: 'global sweep by design' }] })).not.toThrow();
  });
});

describe('tenantDelegatesOf', () => {
  it('lists the models that carry tenantId, as delegate names', () => {
    const schema = 'model Turn {\n  id String @id\n  tenantId String\n}\n\nmodel MigrationLock {\n  id Int @id\n}\n\nmodel ConsumedEvent {\n  tenantId String\n  eventId String\n}\n';
    expect(tenantDelegatesOf(schema)).toEqual(['turn', 'consumedEvent']);
  });
});
```

`v2/libs/test-kit/src/arch/migrations.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { assertMigrationPairs } from './migrations';

const dir = (layout: Record<string, string[]>, extraFiles: string[] = ['migration_lock.toml']): string => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-mig-'));
  for (const [d, files] of Object.entries(layout)) {
    mkdirSync(join(root, d), { recursive: true });
    for (const f of files) writeFileSync(join(root, d, f), '-- sql\n');
  }
  for (const f of extraFiles) writeFileSync(join(root, f), '');
  return root;
};

describe('assertMigrationPairs (spec §13.2 rule 7)', () => {
  it('accepts directories that each carry migration.sql and down.sql', () => {
    expect(() => assertMigrationPairs(dir({ '20261002000000_baseline': ['migration.sql', 'down.sql'], '20261002000100_seed_x': ['migration.sql', 'down.sql'] }))).not.toThrow();
  });

  it('names every directory that misses a half', () => {
    const d = dir({ '20261002000000_baseline': ['migration.sql'], '20261002000100_seed_x': ['down.sql'] });
    expect(() => assertMigrationPairs(d)).toThrow(/20261002000000_baseline: MISSING down\.sql[\s\S]*20261002000100_seed_x: MISSING migration\.sql/);
  });

  it('refuses a badly named directory, a stray file and an empty chain; a missing directory throws', () => {
    expect(() => assertMigrationPairs(dir({ 'baseline': ['migration.sql', 'down.sql'] }))).toThrow(/not a <YYYYMMDDHHMMSS>_<snake_name>/);
    expect(() => assertMigrationPairs(dir({ '20261002000000_baseline': ['migration.sql', 'down.sql'] }, ['notes.txt']))).toThrow(/stray file/);
    expect(() => assertMigrationPairs(dir({}))).toThrow(/no migration directory at all/);
    expect(() => assertMigrationPairs(join(tmpdir(), 'jeeta-does-not-exist'))).toThrow(/ENOENT/);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/tenant-scope.spec.ts src/arch/migrations.spec.ts`
Expected: FAIL — `Cannot find module './tenant-scope'` and `Cannot find module './migrations'`.

- [ ] **Step 3: Implement**

**3a — `tenant-scope.ts`.** From `v2/`:

```bash
{ sed -n '759,833p' ../backend/src/modules/marketing/workspace-scoping.arch.spec.ts; sed -n '931,965p' ../backend/src/modules/marketing/workspace-scoping.arch.spec.ts; } > libs/test-kit/src/arch/tenant-scope.ts
```

Then replace its content with the version below. Edits: `sliceArgs` unchanged; `stripNonFilterBlocks` unchanged except that `omit` joins the projection keys (Prisma 7's `omit` names a column without filtering); `scanUnscopedCalls()` over the fixed v1 module with `OWNED_DELEGATES`, `SCOPED_METHODS` and the `ALLOWED_GLOBAL` map → `findUnscopedCalls(file, source, delegates)` on comment-stripped source with the full `PRISMA_METHODS` list, `includes('workspaceId')` → `includes('tenantId')` (so a compound key `tenantId_id` counts), `hasPublicTokenScope` dropped (v2 has no public-token lookups), raw SQL added (the call found by `RAW_SQL_RE` plus `callStart`, a small scanner that steps over one type argument with nested generics, and checked only when `NAMES_A_TABLE_RE` matches its text); the v1 `ALLOWED_GLOBAL` / `ALLOWED_GLOBAL_SITES` maps become the `PinnedExemption` list of the caller; new `assertTenantScopedQueries` and `tenantDelegatesOf`.

```ts
// Rule 6 (spec §13.2 "Kiracıya ait her sorgu tenantId taşır", §11.1): every Prisma delegate call on a tenant-owned
// model and every raw SQL statement on a table carries tenantId. Lifted from v1
// `backend/src/modules/marketing/workspace-scoping.arch.spec.ts` lines 759-833 (sliceArgs, stripNonFilterBlocks) and
// 931-965 (the scan), with `workspaceId` → `tenantId`. v2 differences: there is no id-keyed exemption (every v2 key
// starts with tenantId, contracts §1.3, so findUnique/update/delete carry it too), no public-token scope, and raw SQL
// ($queryRaw / $executeRaw and their Unsafe forms, with or without a type argument) is checked as well when its text
// names a table (contracts §3.8: "on a tenant table"; a SAVEPOINT or a `SELECT now()` touches none). A
// regex-and-brace-slice heuristic, as in v1: it fails loud on a new unscoped call, and the fix (add tenantId) is
// always the right move.
import { readFileSync } from 'node:fs';
import { relative, sep } from 'node:path';
import { applyExemptions, productionFiles, type PinnedExemption, type Site } from './assertions';
import { stripComments } from './files';

/** Every delegate method that reads or writes rows. */
export const PRISMA_METHODS = [
  'findMany', 'findFirst', 'findFirstOrThrow', 'findUnique', 'findUniqueOrThrow', 'count', 'aggregate', 'groupBy',
  'create', 'createMany', 'createManyAndReturn', 'update', 'updateMany', 'updateManyAndReturn', 'upsert', 'delete', 'deleteMany',
] as const;

/** Slice the balanced (...) argument block starting at `openParen` (v1 sliceArgs). */
export function sliceArgs(src: string, openParen: number): string {
  let depth = 0;
  for (let i = openParen; i < src.length; i++) {
    const ch = src[i];
    if (ch === '(') depth++;
    else if (ch === ')') {
      depth--;
      if (depth === 0) return src.slice(openParen, i + 1);
    }
  }
  return src.slice(openParen);
}

/** The template literal starting at the backtick at `start` (no nesting of backticks inside ${…} expected). */
function sliceTemplate(src: string, start: number): string {
  const end = src.indexOf('`', start + 1);
  return end === -1 ? src.slice(start) : src.slice(start, end + 1);
}

/** Projections, sorts and aggregates name a column without filtering on it (v1 lines 773-833). */
const NON_FILTER_KEYS = ['select', 'orderBy', 'include', 'omit', '_count', '_sum', '_avg', '_min', '_max'];
const NON_FILTER_LIST_KEYS = ['distinct', 'by'];

export function stripNonFilterBlocks(args: string): string {
  let out = args;
  for (const key of NON_FILTER_LIST_KEYS) out = out.replace(new RegExp(`\\b${key}\\s*:\\s*\\[[^\\]]*\\]`, 'g'), '');
  for (const key of NON_FILTER_KEYS) {
    const re = new RegExp(`\\b${key}\\s*:\\s*\\{`, 'g');
    let m: RegExpExecArray | null;
    while ((m = re.exec(out)) !== null) {
      const open = out.indexOf('{', m.index);
      let depth = 0;
      let end = -1;
      for (let i = open; i < out.length; i++) {
        if (out[i] === '{') depth++;
        else if (out[i] === '}') {
          depth--;
          if (depth === 0) {
            end = i;
            break;
          }
        }
      }
      if (end === -1) break;
      out = out.slice(0, m.index) + out.slice(end + 1);
      re.lastIndex = 0;
    }
  }
  return out;
}

const RAW_SQL_RE = /\.\$(queryRaw|executeRaw|queryRawUnsafe|executeRawUnsafe)\b/g;
/** A statement that names a table (spec §13.2 rule 6 applies to tenant tables; SAVEPOINT, SET, SELECT now() name none). */
const NAMES_A_TABLE_RE = /\b(FROM|INTO|UPDATE|JOIN|TABLE)\s+"?[a-z_]+/i;

/** From `from` (just after the method name): skip blanks and one optional type argument `<…>` — nested generics such
 *  as `<Array<{ id: string }>>` and arrows `() => T` inside it included — and return the index of the opening backtick
 *  or parenthesis of the call, or -1 when none follows (a property read such as `db.$queryRaw.bind`). */
function callStart(code: string, from: number): number {
  let i = from;
  while (i < code.length && /\s/.test(code[i] ?? '')) i++;
  if (code[i] === '<') {
    let depth = 0;
    for (; i < code.length; i++) {
      const ch = code[i];
      if (ch === '<') depth++;
      else if (ch === '>' && code[i - 1] !== '=') {
        depth--;
        if (depth === 0) break;
      }
    }
    if (depth !== 0) return -1;
    i++;
    while (i < code.length && /\s/.test(code[i] ?? '')) i++;
  }
  return code[i] === '`' || code[i] === '(' ? i : -1;
}

/** Unscoped call sites in one source text (exported for the detector's own tests). */
export function findUnscopedCalls(file: string, source: string, delegates: readonly string[]): Site[] {
  const code = stripComments(source);
  const lines = code.split('\n');
  const sites: Site[] = [];
  const at = (index: number): Site => {
    const line = code.slice(0, index).split('\n').length;
    return { file, line, text: lines[line - 1] ?? '' };
  };
  if (delegates.length > 0) {
    const callRe = new RegExp(`\\.(${delegates.join('|')})\\.(${PRISMA_METHODS.join('|')})\\s*\\(`, 'g');
    for (const m of code.matchAll(callRe)) {
      const open = (m.index ?? 0) + m[0].length - 1;
      if (!stripNonFilterBlocks(sliceArgs(code, open)).includes('tenantId')) sites.push(at(m.index ?? 0));
    }
  }
  for (const m of code.matchAll(RAW_SQL_RE)) {
    const open = callStart(code, (m.index ?? 0) + m[0].length);
    if (open === -1) continue;
    const body = code[open] === '`' ? sliceTemplate(code, open) : sliceArgs(code, open);
    if (NAMES_A_TABLE_RE.test(body) && !body.includes('tenantId')) sites.push(at(m.index ?? 0));
  }
  return sites;
}

/** Rule 6: every Prisma delegate call (findMany, update, …) and every raw SQL statement that names a table carries
 *  tenantId. `root` is a service's persistence adapter directory; `delegates` the lower-camel names of its models
 *  that have a tenantId field. */
export function assertTenantScopedQueries(opts: { root: string; delegates: readonly string[]; exemptions?: readonly PinnedExemption[] }): void {
  const sites = productionFiles([opts.root]).flatMap((f) => findUnscopedCalls(f, readFileSync(f, 'utf8'), opts.delegates));
  const problems = applyExemptions(sites, opts.exemptions ?? [], (s) =>
    `${relative(process.cwd(), s.file).split(sep).join('/')}:${s.line} has no tenantId: ${s.text.trim().slice(0, 160)}`);
  if (problems.length > 0) throw new Error(`every tenant query carries tenantId (spec §13.2 rule 6):\n  ${problems.join('\n  ')}`);
}

/** The delegate names of a schema.prisma's models that carry a tenantId field (model Foo → foo). */
export function tenantDelegatesOf(schemaPrisma: string): string[] {
  const out: string[] = [];
  for (const m of schemaPrisma.matchAll(/^model\s+(\w+)\s*\{([\s\S]*?)^\}/gm)) {
    const [, name, body] = m as unknown as [string, string, string];
    if (/^\s*tenantId\s+String\b/m.test(body)) out.push(name.charAt(0).toLowerCase() + name.slice(1));
  }
  return out;
}
```

**3b — `migrations.ts`:**

```ts
// Rule 7 (spec §13.2 "Her migrasyon dizininde iki yarı da vardır", §11.2 gate 1): every migration directory carries
// both migration.sql and down.sql. The round trip (plan 01b's jeeta-migration-roundtrip) refuses a missing down.sql
// too; this detector names every offender at once and needs no database.
import { existsSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const MIGRATION_DIR_RE = /^\d{14}_[a-z0-9_]+$/;

export function assertMigrationPairs(migrationsDir: string): void {
  const entries = readdirSync(migrationsDir, { withFileTypes: true }); // a missing directory throws: the test fails
  const problems: string[] = [];
  let migrations = 0;
  for (const e of entries) {
    if (e.isFile()) {
      if (e.name !== 'migration_lock.toml') problems.push(`${e.name}: a stray file next to the migration directories`);
      continue;
    }
    if (!e.isDirectory()) continue;
    if (!MIGRATION_DIR_RE.test(e.name)) {
      problems.push(`${e.name}: not a <YYYYMMDDHHMMSS>_<snake_name> migration directory`);
      continue;
    }
    migrations += 1;
    for (const half of ['migration.sql', 'down.sql']) {
      if (!existsSync(join(migrationsDir, e.name, half))) problems.push(`${e.name}: MISSING ${half}`);
    }
  }
  if (migrations === 0) problems.push('no migration directory at all');
  if (problems.length > 0) throw new Error(`every migration ships as an up/down pair (spec §11.2) — ${migrationsDir}:\n  ${problems.join('\n  ')}`);
}
```

**3c — `index.ts`.** Append:

```ts
export { assertTenantScopedQueries, tenantDelegatesOf } from './arch/tenant-scope';
export { assertMigrationPairs } from './arch/migrations';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/tenant-scope.spec.ts src/arch/migrations.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 12 passed, 12 total`; typecheck and lint silent. (With the earlier pattern, which wanted the backtick or the parenthesis right after the method name, and no table filter, the two new raw-SQL cases fail: a `SAVEPOINT` is flagged and a call with a type argument is not seen.)

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/arch/tenant-scope.ts v2/libs/test-kit/src/arch/tenant-scope.spec.ts \
  v2/libs/test-kit/src/arch/migrations.ts v2/libs/test-kit/src/arch/migrations.spec.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): tenant-scope scan lifted from v1 and the migration pair check"
cd v2
```


### Task 8: Env-schema ↔ deploy-template parity (`assertEnvParity`)

Spec §13.2 rule 10 ("Her servisin env şeması ile compose/systemd şablonu eşleşir"); contracts §9.3 ("Env template … keys = `<Svc>EnvSchema` keys minus the secret-file keys compose sets in `environment:` … fitness rule 10 checks the union") and §9.5, with X8. The declared `assertEnvParity(schema, templatePath)` cannot see the compose `environment:` keys (the `*_FILE` secret paths) by its arguments alone, so it gains an optional third argument naming the compose files and the service, and without it finds them itself (`deploy/env/<svc>.env.example` → `deploy/compose/*.yaml`) — plan 08 calls the two-argument form. Plan 05 writes optional keys of `phone.env.example` as `#KEY=` (its Contract addition C15: an empty `KEY=` would fail `min(1)`); they count as template keys, a `# …` line stays a comment (Review Focus 5).

**Files:**
- Create: `v2/libs/test-kit/src/arch/env-parity.ts`
- Modify: `v2/libs/test-kit/src/index.ts`
- Test: `v2/libs/test-kit/src/arch/env-parity.spec.ts`

**Interfaces:**
- Consumes: `yaml` 2.9.1 (`parse(text): unknown`) and `zod` 4.6.5 (`z.ZodObject` and its `shape`), Task 1's dependencies.
- Produces (from `@jeeta/test-kit`): `assertEnvParity(schema: z.ZodObject, templatePath: string, opts?: { compose?: { files: readonly string[]; service: string } }): void` — without `opts.compose` (contracts §3.8's two-argument form, which plan 08 calls) it reads every `*.yaml|yml` of the `compose/` directory beside the template's directory and the service named like the template, and compares a service that no compose file defines (the phone) with its template alone. Module exports: `envTemplateKeys(text: string, label?: string): string[]` (a `#KEY=` line is a declared optional key — plan 05's Contract addition C15 writes `phone.env.example` that way), `composeEnvironmentKeys(composeYaml: string, service: string): string[] | null`.

- [ ] **Step 1: Write the failing test**

`v2/libs/test-kit/src/arch/env-parity.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { z } from 'zod';
import { assertEnvParity, composeEnvironmentKeys, envTemplateKeys } from './env-parity';

const Schema = z.object({
  NATS_URL: z.string(), NATS_NKEY_SEED_FILE: z.string(), DATABASE_URL_FILE: z.string(), HTTP_PORT: z.coerce.number().default(4120),
});
const COMPOSE = [
  'services:',
  '  mail:',
  '    env_file: ../env/mail.env',
  '    environment:',
  '      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed',
  '      DATABASE_URL_FILE: /run/secrets/database_url',
  '  mail-migrate:',
  '    environment: [DATABASE_URL_FILE=/run/secrets/database_url]',
  '',
].join('\n');
const files = (template: string, compose = COMPOSE): { template: string; compose: string } => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-env-'));
  writeFileSync(join(root, 'mail.env.example'), template);
  writeFileSync(join(root, 'compose.yaml'), compose);
  return { template: join(root, 'mail.env.example'), compose: join(root, 'compose.yaml') };
};

describe('env parity (spec §13.2 rule 10)', () => {
  it('reads KEY=value templates and compose environment maps and lists', () => {
    expect(envTemplateKeys('# c\n\nNATS_URL=nats://nats:4222\nHTTP_PORT=4120\n')).toEqual(['NATS_URL', 'HTTP_PORT']);
    expect(() => envTemplateKeys('export X=1')).toThrow(/not a KEY=value line/);
    expect(composeEnvironmentKeys(COMPOSE, 'mail')).toEqual(['NATS_NKEY_SEED_FILE', 'DATABASE_URL_FILE']);
    expect(composeEnvironmentKeys(COMPOSE, 'mail-migrate')).toEqual(['DATABASE_URL_FILE']);
    expect(composeEnvironmentKeys(COMPOSE, 'absent')).toBeNull();
  });

  it('passes when schema = template ∪ compose environment', () => {
    const f = files('NATS_URL=nats://nats:4222\nHTTP_PORT=4120\n');
    expect(() => assertEnvParity(Schema, f.template, { compose: { files: [f.compose], service: 'mail' } })).not.toThrow();
  });

  it('names a key the schema needs and no template gives, and a key deployed that the schema ignores', () => {
    const f = files('NATS_URL=nats://nats:4222\nMAIL_OLD_SETTING=1\n');
    expect(() => assertEnvParity(Schema, f.template, { compose: { files: [f.compose], service: 'mail' } }))
      .toThrow(/HTTP_PORT is in the env schema but in no template[\s\S]*MAIL_OLD_SETTING is deployed but not in the env schema/);
  });

  it('counts a "#KEY=" line as a declared optional key, and a "# KEY" comment as nothing (plan 05 C15)', () => {
    expect(envTemplateKeys('NATS_URL=a\n#HTTP_PORT=\n# NATS_NKEY_SEED_FILE: set by compose\n#DATABASE_URL_FILE=/x\n')).toEqual(['NATS_URL', 'HTTP_PORT']);
    const f = files('NATS_URL=nats://nats:4222\n#HTTP_PORT=\n');
    expect(() => assertEnvParity(Schema, f.template, { compose: { files: [f.compose], service: 'mail' } })).not.toThrow();
  });

  it('without the compose option it reads deploy/compose/*.yaml beside deploy/env, and a service compose does not define stands alone', () => {
    const root = mkdtempSync(join(tmpdir(), 'jeeta-env-'));
    mkdirSync(join(root, 'deploy', 'env'), { recursive: true });
    mkdirSync(join(root, 'deploy', 'compose'), { recursive: true });
    writeFileSync(join(root, 'deploy', 'compose', 'compose.yaml'), COMPOSE);
    writeFileSync(join(root, 'deploy', 'env', 'mail.env.example'), 'NATS_URL=nats://nats:4222\nHTTP_PORT=4120\n');
    expect(() => assertEnvParity(Schema, join(root, 'deploy', 'env', 'mail.env.example'))).not.toThrow();
    writeFileSync(join(root, 'deploy', 'env', 'phone.env.example'), 'NATS_URL=a\nHTTP_PORT=1\n');
    expect(() => assertEnvParity(Schema, join(root, 'deploy', 'env', 'phone.env.example')))
      .toThrow(/NATS_NKEY_SEED_FILE is in the env schema but in no template[\s\S]*DATABASE_URL_FILE is in the env schema but in no template/);
  });

  it('refuses a key set twice and a service missing from compose', () => {
    const twice = files('NATS_URL=a\nHTTP_PORT=1\nDATABASE_URL_FILE=/x\n');
    expect(() => assertEnvParity(Schema, twice.template, { compose: { files: [twice.compose], service: 'mail' } })).toThrow(/DATABASE_URL_FILE is set both/);
    expect(() => assertEnvParity(Schema, twice.template, { compose: { files: [twice.compose], service: 'gateway' } })).toThrow(/defined in 0 of/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/env-parity.spec.ts`
Expected: FAIL with `Cannot find module './env-parity' from 'src/arch/env-parity.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/libs/test-kit/src/arch/env-parity.ts`:

```ts
// Rule 10 (spec §13.2 "Her servisin env şeması ile compose/systemd şablonu eşleşir"; contracts §9.3, §9.5): the keys of a
// service's <Svc>EnvSchema are exactly the keys of its env template (deploy/env/<svc>.env.example) plus the keys the
// compose file sets in the service's `environment:` (the *_FILE secret paths). A key in only one of them is drift: a
// setting the code expects and the deployment never gives, or a setting the deployment gives and the code ignores.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { parse } from 'yaml';
import type { z } from 'zod';

const KEY_RE = /^[A-Z][A-Z0-9_]*$/;
/** "#KEY=" (no space after '#', nothing after '='): an optional key the template declares and leaves unset — an empty
 *  "KEY=" would fail a schema's min(1) (plan 05 Contract addition C15). "# KEY: …" stays a comment. */
const DECLARED_UNSET_RE = /^#([A-Z][A-Z0-9_]*)=\s*$/;

/** Keys of a KEY=value file, with the "#KEY=" declarations of optional keys; blank lines and other `#` comments are
 *  ignored. Throws on a line that is neither. */
export function envTemplateKeys(text: string, label = 'env template'): string[] {
  const keys: string[] = [];
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = raw.trim();
    const declared = DECLARED_UNSET_RE.exec(line);
    if (declared?.[1] !== undefined) {
      keys.push(declared[1]);
      return;
    }
    if (line === '' || line.startsWith('#')) return;
    const eq = line.indexOf('=');
    const key = eq > 0 ? line.slice(0, eq) : '';
    if (!KEY_RE.test(key)) throw new Error(`${label}:${i + 1}: not a KEY=value line: ${raw}`);
    keys.push(key);
  });
  return keys;
}

/** The keys a compose file sets in one service's `environment:` (map or list form); null when the file has no such
 *  service. */
export function composeEnvironmentKeys(composeYaml: string, service: string): string[] | null {
  const doc = parse(composeYaml) as { services?: Record<string, { environment?: unknown }> } | null;
  const svc = doc?.services?.[service];
  if (svc === undefined) return null;
  const env = svc.environment;
  if (env === undefined || env === null) return [];
  if (Array.isArray(env)) return env.map((e) => String(e).split('=')[0] ?? '');
  if (typeof env === 'object') return Object.keys(env);
  throw new Error(`compose service ${service}: environment is neither a map nor a list`);
}

/** Without `opts.compose` (the two-argument form of contracts §3.8): the compose files are every *.yaml / *.yml in the
 *  `compose/` directory beside the template's directory (deploy/env → deploy/compose), the service is the template's
 *  name without `.env.example`, and a service that no compose file defines (the phone, a systemd unit) is compared
 *  with its template alone. */
function discoverCompose(templatePath: string): { files: readonly string[]; service: string; required: boolean } {
  const dir = join(dirname(templatePath), '..', 'compose');
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => /\.ya?ml$/.test(f)).sort().map((f) => join(dir, f)) : [];
  return { files, service: basename(templatePath).replace(/\.env\.example$/, ''), required: false };
}

/** Fails unless schema keys = template keys ∪ compose `environment:` keys, with no key in both. With `opts.compose`
 *  the service must be defined in exactly one of the given files; without it, in at most one of the discovered ones. */
export function assertEnvParity(
  schema: z.ZodObject,
  templatePath: string,
  opts: { compose?: { files: readonly string[]; service: string } } = {},
): void {
  const problems: string[] = [];
  const schemaKeys = new Set(Object.keys(schema.shape));
  const template = envTemplateKeys(readFileSync(templatePath, 'utf8'), templatePath);
  const templateKeys = new Set(template);
  for (const k of template.filter((k, i) => template.indexOf(k) !== i)) problems.push(`${k} appears twice in ${templatePath}`);
  const { files, service, required } = opts.compose ? { ...opts.compose, required: true } : discoverCompose(templatePath);
  const found = files
    .map((f) => ({ f, keys: composeEnvironmentKeys(readFileSync(f, 'utf8'), service) }))
    .filter((x): x is { f: string; keys: string[] } => x.keys !== null);
  if (found.length > 1 || (required && found.length !== 1)) {
    problems.push(`compose service '${service}' is defined in ${found.length} of ${files.join(', ')}; want exactly 1`);
  }
  const composeKeys = new Set(found[0]?.keys ?? []);
  for (const k of templateKeys) if (composeKeys.has(k)) problems.push(`${k} is set both in ${templatePath} and in compose environment:`);
  const deployed = new Set([...templateKeys, ...composeKeys]);
  for (const k of schemaKeys) if (!deployed.has(k)) problems.push(`${k} is in the env schema but in no template`);
  for (const k of deployed) if (!schemaKeys.has(k)) problems.push(`${k} is deployed but not in the env schema`);
  if (problems.length > 0) throw new Error(`env schema ↔ deploy template drift (spec §13.2 rule 10):\n  ${problems.join('\n  ')}`);
}
```

Append to `v2/libs/test-kit/src/index.ts`:

```ts
export { assertEnvParity } from './arch/env-parity';
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/env-parity.spec.ts && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Tests: 6 passed, 6 total`; the gates silent or `✔ no dependency violations found (…)` (`yaml` and `zod` are in the test kit's row since Task 1).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/arch/env-parity.ts v2/libs/test-kit/src/arch/env-parity.spec.ts v2/libs/test-kit/src/index.ts
git commit -m "feat(v2-test-kit): env schema vs env template and compose environment parity check"
cd v2
```


### Task 9: The test-data scanner and the sanitiser (spec §10.6)

Spec §10.6 ("Test verileri arındırılır ya da sentetik üretilir; arındırma betiği ve işleme öncesi tarama (telefon numarası, e-posta, uzun serbest metin) plan 01'in CI'ındadır"), §13.2 rule 13, §7.5 "Kanıt" (no real screenshot or UI dump in test data), R13; contracts §3.8 `assertNoPersonalData`, with X8 and X9. The scanner (`findPersonalData`, `assertNoPersonalData`, `testDataFiles`) is architecture rule 13's engine (Task 14 runs it on the tree) and the pre-commit scan; the sanitiser turns a raw capture — plan 12 and 13 record UI and notification dumps — into committable test data with the same structure: phones become reserved numbers and addresses `userN@example.com` (the same original always to the same replacement), and long free text plus the XML attributes and line tails you name are masked letter by letter, so lengths, spacing, times and amounts survive while every name and message does not (Review Focus 1).

**Files:**
- Create: `v2/libs/test-kit/src/arch/personal-data.ts`, `v2/libs/test-kit/src/cli/scan-test-data.ts`, `v2/libs/test-kit/src/cli/sanitise.ts`, `v2/tools/hooks/pre-commit`
- Modify: `v2/libs/test-kit/src/index.ts`, `v2/package.json` (scripts)
- Test: `v2/libs/test-kit/src/arch/personal-data.spec.ts`

**Interfaces:**
- Consumes: Task 6's `walkFiles`, `isTestPath`, `applyExemptions`, `Site`, `PinnedExemption`; `typescript` (string-literal segments of code files).
- Produces (from `@jeeta/test-kit`): `type PersonalDataKind = 'phone' | 'email' | 'long-text' | 'binary'`; `interface PersonalDataFinding { kind: PersonalDataKind; match: string; line: number }`; `findPersonalData(text: string, opts?: { file?: string }): PersonalDataFinding[]`; `assertNoPersonalData(opts: { roots: readonly string[]; allow?: readonly PinnedExemption[] }): void`; `testDataFiles(v2Root: string): string[]` (every test path anywhere under `v2/`, not only `libs/`, `services/`, `tools/`, `console/`: plan 01b adds `tests/*` and `deploy/nats` packages with tests, plan 05 `experiments/`); `interface SanitiseResult { text: string; replaced: Record<'phone' | 'email' | 'masked', number> }`; `sanitiseText(text: string, opts?: { maskAttributes?: readonly string[]; maskAfter?: readonly string[] }): SanitiseResult`. Root scripts `scan:test-data` (no argument: every test-data file; arguments: those of them that are test data) and `sanitise` (`<raw file> [--out <file>] [--mask-attr <name>]… [--mask-after <prefix>]…`). Hook `v2/tools/hooks/pre-commit`.

- [ ] **Step 1: Write the failing test**

`v2/libs/test-kit/src/arch/personal-data.spec.ts` — this file is test data itself and rule 13 scans it, so every realistic value is assembled at run time; the planted numbers use the unassigned Turkish prefix 500 outside the reserved block, the NANP 555-01xx fiction range, and the addresses the reserved `.invalid` TLD, which the scanner flags and which cannot belong to anyone:

```ts
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { assertNoPersonalData, findPersonalData, sanitiseText, testDataFiles } from './personal-data';

// This file is test data itself (rule 13 scans every *.spec.ts): every realistic value below is assembled at run
// time, so no literal in it looks like a number, address or message. The numbers use the unassigned Turkish prefix
// 500 outside the reserved 00-99 block, the US 555-01xx fiction range; the addresses the reserved .invalid TLD — the
// scanner must flag them, and none of them can belong to a person.
const join2 = (...parts: string[]): string => parts.join('');
const PHONE_TR_INTL = join2('+90 5', '00 1', '23 45 67');
const PHONE_TR_NATIONAL = join2('05', '00 123 45 67');
const PHONE_WA_LINK = join2('https://wa.me/90', '50012', '34567');
const PHONE_TR_00 = join2('0090 5', '00 123 45 67');
const PHONE_TR_BARE = join2('90', '50012', '34567');
const PHONE_TR_BARE10 = join2('50012', '34567');
const PHONE_UK_00 = join2('0044 20 7', '946 0958');
const PHONE_US = join2('+1 (415) 5', '55-0100');
const EMAIL_REAL = join2('ayse.yilmaz', '@', 'posta', '.invalid');
const EMAIL_OTHER = join2('can', '@', 'firma', '.invalid');
const PROSE = Array.from({ length: 70 }, (_, i) => (i % 2 === 0 ? 'siparişim' : 'nerede')).join(' ') + '.';

describe('findPersonalData', () => {
  it('finds phone numbers in international, national and link form, and e-mail addresses', () => {
    const text = `a ${PHONE_TR_INTL} b ${PHONE_TR_NATIONAL} c ${PHONE_WA_LINK} d ${PHONE_US}\nmail ${EMAIL_REAL}, ${EMAIL_OTHER}`;
    expect(findPersonalData(text).map((f) => [f.kind, f.line])).toEqual([
      ['phone', 1], ['phone', 1], ['phone', 1], ['phone', 1], ['email', 2], ['email', 2],
    ]);
  });

  it('finds the 00-prefixed international form and bare Turkish mobile digits (a JSON field, a WhatsApp id)', () => {
    const text = `${PHONE_TR_00} | ${PHONE_UK_00} | {"phone":"${PHONE_TR_BARE}"} | ${PHONE_TR_BARE10}`;
    expect(findPersonalData(text).map((f) => f.match)).toEqual([PHONE_TR_00, PHONE_UK_00, PHONE_TR_BARE, PHONE_TR_BARE10]);
    expect(findPersonalData('5000000000 905000000099 0090 500 000 00 42 v1.2.5001234567')).toEqual([]);
  });

  it('lets the reserved fiction ranges and domains through', () => {
    expect(findPersonalData('+90 500 000 00 07, 0500 000 00 99, +44 7700 900123, wa.me/905000000012')).toEqual([]);
    expect(findPersonalData("['+05000000001', '+5000000001', '0090 500 000 00 01'] and the range +44 7700 900xxx")).toEqual([]);
    expect(findPersonalData('destek@biz.example.com, a@example.org, b@example.net, c@x.test')).toEqual([]);
  });

  it('does not mistake ids, timestamps, digests or package names for personal data', () => {
    const text = '01900000-0000-7000-8000-000000000001 2026-10-02T10:00:00.000+03:00 86_400_000 1700000000000 '
      + 'sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea @jeeta/test-kit "@types/node" emulator-5554';
    expect(findPersonalData(text)).toEqual([]);
  });

  it('finds long free text in data files and in string literals of code, but not in comments or masked text', () => {
    expect(findPersonalData(`{"text": "${PROSE}"}`, { file: 'dump.json' }).map((f) => f.kind)).toEqual(['long-text']);
    expect(findPersonalData(`export const t = '${PROSE}';\n`, { file: 'x.spec.ts' }).map((f) => f.kind)).toEqual(['long-text']);
    expect(findPersonalData(`// ${PROSE}\nexport const x = 1;\n`, { file: 'x.spec.ts' })).toEqual([]);
    expect(findPersonalData(PROSE.replace(/\p{L}/gu, 'x'), { file: 'dump.txt' })).toEqual([]);
    expect(findPersonalData('a'.repeat(5_000), { file: 'blob.txt' })).toEqual([]);
  });
});

describe('assertNoPersonalData (spec §13.2 rule 13)', () => {
  const root = (): string => {
    const r = mkdtempSync(join(tmpdir(), 'jeeta-pii-'));
    mkdirSync(join(r, 'fixtures'));
    return r;
  };

  it('fails naming file, line and kind; a PNG is refused whatever its name', () => {
    const r = root();
    writeFileSync(join(r, 'fixtures', 'notification.txt'), `android.title=Ayşe\nandroid.text=${PHONE_TR_INTL}\n`);
    writeFileSync(join(r, 'fixtures', 'screen.bin'), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
    expect(() => assertNoPersonalData({ roots: [r] })).toThrow(/notification\.txt:2 phone[\s\S]*screen\.bin:1 binary/);
  });

  it('passes clean synthetic data and honours a pinned allow entry', () => {
    const r = root();
    const file = join(r, 'fixtures', 'mail.eml');
    writeFileSync(file, `From: Deniz <deniz@customer.example.org>\nTo: ${EMAIL_REAL}\n\nMerhaba\n`);
    expect(() => assertNoPersonalData({ roots: [r] })).toThrow(/mail\.eml:2 email/);
    expect(() => assertNoPersonalData({ roots: [r], allow: [{ file, pattern: /ayse\.yilmaz@/, count: 1, reason: 'fixture of the scanner itself' }] })).not.toThrow();
  });
});

describe('testDataFiles', () => {
  it('lists every spec file and everything under test/ and fixtures/, in any top-level directory, and nothing else', () => {
    const r = mkdtempSync(join(tmpdir(), 'jeeta-tree-'));
    for (const f of [
      'libs/a/src/x.ts', 'libs/a/src/x.spec.ts', 'libs/a/test/y.ts', 'services/s/test/fixtures/d.xml', 'tools/t/fixtures/f.ts',
      'console/src/App.test.tsx', 'tests/libs-contract/test/bus.contract.spec.ts', 'deploy/nats/test/render.spec.ts',
      'experiments/phone/fixtures/dump.xml', 'deploy/env/mail.env.example', 'libs/a/node_modules/p/test/q.spec.ts', 'libs/a/dist/x.spec.js',
    ]) {
      mkdirSync(join(r, f, '..'), { recursive: true });
      writeFileSync(join(r, f), '');
    }
    expect(testDataFiles(r).map((f) => f.slice(r.length + 1))).toEqual([
      'console/src/App.test.tsx', 'deploy/nats/test/render.spec.ts', 'experiments/phone/fixtures/dump.xml', 'libs/a/src/x.spec.ts',
      'libs/a/test/y.ts', 'services/s/test/fixtures/d.xml', 'tests/libs-contract/test/bus.contract.spec.ts', 'tools/t/fixtures/f.ts',
    ]);
  });
});

describe('sanitiseText', () => {
  it('replaces phones and addresses consistently, masks named attributes and line tails, and the result is clean', () => {
    const raw = [
      `<node text="Ayşe Yılmaz" content-desc="${PHONE_TR_INTL}" resource-id="com.example.chat:id/title" bounds="[0,0][10,10]"/>`,
      `<node text="Saat 10:45 &amp; tamam" resource-id="com.example.chat:id/bubble"/>`,
      `android.title=Ayşe Yılmaz`,
      `android.text=Yazın: ${EMAIL_REAL} ya da ${PHONE_TR_NATIONAL}`,
      `again: ${PHONE_TR_INTL}`,
    ].join('\n');
    const { text, replaced } = sanitiseText(raw, { maskAttributes: ['text', 'content-desc'], maskAfter: ['android.title=', 'android.text='] });
    expect(text.split('\n')).toEqual([
      '<node text="Xxxx Xxxxxx" content-desc="+90 500 000 00 00" resource-id="com.example.chat:id/title" bounds="[0,0][10,10]"/>',
      '<node text="Xxxx 10:45 &amp; xxxxx" resource-id="com.example.chat:id/bubble"/>',
      'android.title=Xxxx Xxxxxx',
      'android.text=Xxxxx: user1@example.com xx xx +90 500 000 00 00',
      'again: +90 500 000 00 00',
    ]);
    expect(replaced).toEqual({ phone: 3, email: 1, masked: 4 });
    expect(findPersonalData(text, { file: 'dump.xml' })).toEqual([]);
  });

  it('masks a long message length for length, so truncation tests keep working', () => {
    const { text } = sanitiseText(`body: ${PROSE}`);
    expect(text).toHaveLength(`body: ${PROSE}`.length);
    expect(text).not.toMatch(/siparişim|nerede/);
    expect(findPersonalData(text, { file: 'body.txt' })).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/personal-data.spec.ts`
Expected: FAIL with `Cannot find module './personal-data' from 'src/arch/personal-data.spec.ts'`.

- [ ] **Step 3: Implement the scanner and the sanitiser**

`v2/libs/test-kit/src/arch/personal-data.ts`:

```ts
// Rule 13 and the public-repository rule (spec §13.2 rule 13, §10.6, R13): committed test data carries no real personal
// data. The scanner finds phone numbers outside the reserved fiction ranges, e-mail addresses outside the reserved
// domains, free text longer than 400 characters, and binary screenshots. The sanitiser turns a raw capture (a UI dump,
// a notification dump, a mail) into committable test data with the same structure: phones and addresses become
// reserved ones, consistently; long free text and the attributes / line tails you name are masked letter by letter, so
// lengths, spacing and short numbers (times, amounts) survive and every name and message does not.
import { readFileSync } from 'node:fs';
import { extname, relative, sep } from 'node:path';
import ts from 'typescript';
import { applyExemptions, type PinnedExemption, type Site } from './assertions';
import { isTestPath, walkFiles } from './files';

export type PersonalDataKind = 'phone' | 'email' | 'long-text' | 'binary';
export interface PersonalDataFinding { kind: PersonalDataKind; match: string; line: number }

/** Reserved for fiction and tests (01a Contract addition A10): +90 500 000 00 00–99 and +44 7700 900000–900999 —
 *  and every shorter prefix of them, so prose that names a range ("+44 7700 900xxx") is not a finding. */
const RESERVED_PHONE_RES = [/^9050000000\d{0,2}$/, /^447700900\d{0,3}$/];
/** RFC 2606 / 6761 names: example.com, example.org, example.net (and their subdomains) and the .test TLD. */
const RESERVED_DOMAIN_RE = /(^|\.)(example\.(com|org|net)|test)$/;

const PHONE_RES: readonly RegExp[] = [
  /(?<![\w+])\+\d[\d ().-]{6,22}\d(?!\d)/g,                    // international, with +
  /(?<![\w+.:-])00[1-9][\d ().-]{5,21}\d(?!\d)/g,              // international, with 00 instead of +
  /(?<![\w+])0 ?5\d{2}[ -]?\d{3}[ -]?\d{2}[ -]?\d{2}(?!\d)/g,  // Turkish mobile, national form
  /(?<![\w+.:/-])(?:90)?5\d{9}(?![\w.:-])/g,                    // Turkish mobile, bare digits: 5xxxxxxxxx, 905xxxxxxxxx
  /\bwa\.me\/\d{8,15}(?!\d)/g,                                  // WhatsApp links
  /\btel:\+?\d{8,15}(?!\d)/g,                                     // tel: URIs
];
const EMAIL_RE = /(?<![\w.%+-])[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}(?![\w-])/g;
const LONG_TEXT_MIN = 401;
/** Natural text: ≥ 40 words that are followed by whitespace and another word (JSON keys, base64, hex do not qualify). */
const WORD_PAIR_RE = /\p{L}{2,}(?=[ \t\r\n]+\p{L})/gu;
const MIN_WORD_PAIRS = 40;
const BINARY_EXTENSIONS = new Set(['.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp', '.heic', '.heif']);
const CODE_EXTENSIONS = new Set(['.ts', '.tsx', '.js', '.cjs', '.mjs']);

/** The candidate as country code + number: 00-prefixed and 0-prefixed (Turkish national) forms and a bare 10-digit
 *  Turkish mobile number are rewritten, so every spelling of one number is judged the same way. */
const phoneDigits = (match: string): string => {
  const d = match.replace(/\D/g, '');
  if (d.startsWith('00')) return d.slice(2);
  if (d.startsWith('0')) return `90${d.slice(1)}`;
  if (d.length === 10 && d.startsWith('5')) return `90${d}`;
  return d;
};

const lineAt = (text: string, index: number): number => text.slice(0, index).split('\n').length;

interface Span { kind: 'phone' | 'email'; start: number; end: number; match: string; key: string }

function personalSpans(text: string): Span[] {
  const spans: Span[] = [];
  for (const re of PHONE_RES) {
    for (const m of text.matchAll(re)) {
      const digits = phoneDigits(m[0]);
      if (digits.length < 8 || digits.length > 15 || RESERVED_PHONE_RES.some((r) => r.test(digits))) continue;
      spans.push({ kind: 'phone', start: m.index ?? 0, end: (m.index ?? 0) + m[0].length, match: m[0], key: digits });
    }
  }
  for (const m of text.matchAll(EMAIL_RE)) {
    const domain = m[0].slice(m[0].lastIndexOf('@') + 1).toLowerCase();
    if (RESERVED_DOMAIN_RE.test(domain)) continue;
    spans.push({ kind: 'email', start: m.index ?? 0, end: (m.index ?? 0) + m[0].length, match: m[0], key: m[0].toLowerCase() });
  }
  spans.sort((a, b) => a.start - b.start || b.end - a.end);
  return spans.filter((s, i) => !spans.slice(0, i).some((o) => o.start <= s.start && s.end <= o.end));
}

const isMasked = (run: string): boolean => /^[^\p{L}]*$/u.test(run.replace(/[xX]/g, ''));

/** Long free-text runs in `text`: within one line for code string literals, across lines for data files. */
function longTextRuns(text: string, acrossLines: boolean): Array<{ start: number; end: number }> {
  const re = acrossLines ? /[\p{L}\p{M}\p{N}\p{P}\p{Zs}\r\n]{401,}/gu : /[\p{L}\p{M}\p{N}\p{P}\p{Zs}]{401,}/gu;
  const out: Array<{ start: number; end: number }> = [];
  for (const m of text.matchAll(re)) {
    if (m[0].length < LONG_TEXT_MIN || isMasked(m[0])) continue;
    if ((m[0].match(WORD_PAIR_RE) ?? []).length < MIN_WORD_PAIRS) continue;
    out.push({ start: m.index ?? 0, end: (m.index ?? 0) + m[0].length });
  }
  return out;
}

/** The string and template literal contents of a code file, with their offsets. */
function literalSegments(file: string, source: string): Array<{ start: number; text: string }> {
  const sf = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, file.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const out: Array<{ start: number; text: string }> = [];
  const visit = (n: ts.Node): void => {
    if (ts.isStringLiteralLike(n) || ts.isTemplateHead(n) || ts.isTemplateMiddle(n) || ts.isTemplateTail(n)) {
      out.push({ start: n.getStart(sf), text: n.getText(sf) });
    }
    ts.forEachChild(n, visit);
  };
  visit(sf);
  return out;
}

/** Every finding in one file's text. Code files: phones and addresses anywhere (comments included), long text only
 *  inside string literals; data files: everything. */
export function findPersonalData(text: string, opts: { file?: string } = {}): PersonalDataFinding[] {
  const file = opts.file ?? 'data.txt';
  const findings: PersonalDataFinding[] = personalSpans(text).map((s) => ({ kind: s.kind, match: s.match, line: lineAt(text, s.start) }));
  const segments = CODE_EXTENSIONS.has(extname(file)) ? literalSegments(file, text) : [{ start: 0, text }];
  for (const seg of segments) {
    for (const r of longTextRuns(seg.text, !CODE_EXTENSIONS.has(extname(file)))) {
      findings.push({ kind: 'long-text', match: `${seg.text.slice(r.start, r.start + 60)}… (${r.end - r.start} chars)`, line: lineAt(text, seg.start + r.start) });
    }
  }
  return findings.sort((a, b) => a.line - b.line);
}

const PNG = [0x89, 0x50, 0x4e, 0x47];
const JPEG = [0xff, 0xd8, 0xff];
const GIF = [0x47, 0x49, 0x46, 0x38];
const startsWith = (b: Buffer, sig: number[]): boolean => sig.every((v, i) => b[i] === v);
const isImage = (file: string, bytes: Buffer): boolean =>
  BINARY_EXTENSIONS.has(extname(file).toLowerCase()) || startsWith(bytes, PNG) || startsWith(bytes, JPEG) || startsWith(bytes, GIF)
  || (bytes.subarray(0, 4).toString('latin1') === 'RIFF' && bytes.subarray(8, 12).toString('latin1') === 'WEBP');

/** Rule 13: no real personal data in committed test data. Every file under every root (a root may be a file). An `allow`
 *  exemption names a file and a pattern tested against the finding's matched text; it must match exactly `count`. */
export function assertNoPersonalData(opts: { roots: readonly string[]; allow?: readonly PinnedExemption[] }): void {
  const sites: Site[] = [];
  for (const root of opts.roots) {
    for (const file of walkFiles(root)) {
      const bytes = readFileSync(file);
      if (isImage(file, bytes)) {
        sites.push({ file, line: 1, text: `binary: ${relative(root, file) || file}` });
        continue;
      }
      for (const f of findPersonalData(bytes.toString('utf8'), { file })) sites.push({ file, line: f.line, text: `${f.kind}: ${f.match}` });
    }
  }
  const problems = applyExemptions(sites, opts.allow ?? [], (s) => `${relative(process.cwd(), s.file).split(sep).join('/')}:${s.line} ${s.text}`);
  if (problems.length > 0) {
    throw new Error(`test data must be synthetic or sanitised (spec §10.6, §13.2 rule 13); run the sanitiser (pnpm sanitise):\n  ${problems.join('\n  ')}`);
  }
}

/** Every test-data file of a v2 tree, wherever it lives (libs/, services/, tools/, console/, plan 01b's tests/ and
 *  deploy/ packages, plan 05's experiments/ …; spec §10.6 covers all committed test data): *.spec.ts, *.test.ts(x),
 *  and everything under test/, fixtures/, __fixtures__/. node_modules, dist, .tsbuild, generated and .git are skipped. */
export function testDataFiles(v2Root: string): string[] {
  return walkFiles(v2Root).filter((f) => isTestPath(`/${relative(v2Root, f).split(sep).join('/')}`));
}

// ── sanitiser ────────────────────────────────────────────────────────────────────────────

/** Stand-ins for the replaced values while masking runs: private-use characters (U+E000 … U+E001) that no capture
 *  contains, written as escapes so they survive copying. */
const PLACEHOLDER_RE = /\uE000(\d+)\uE001/g;

/** Letters → x / X (case kept), runs of 6+ digits → 0s; everything else, entities and placeholders untouched. */
function mask(value: string): string {
  return value
    .split(/(&[A-Za-z]+;|&#\d+;|\uE000\d+\uE001)/)
    .map((part, i) => (i % 2 === 1 ? part : part.replace(/\p{L}/gu, (c) => (c !== c.toLowerCase() ? 'X' : 'x')).replace(/\d{6,}/g, (d) => '0'.repeat(d.length))))
    .join('');
}

const pad = (n: number, w: number): string => String(n).padStart(w, '0');
function reservedPhone(i: number): string {
  if (i < 100) return `+90 500 000 00 ${pad(i, 2)}`;
  if (i < 1100) return `+44 7700 900${pad(i - 100, 3)}`;
  throw new Error('sanitiser: more than 1100 distinct phone numbers in one file');
}

export interface SanitiseResult { text: string; replaced: Record<'phone' | 'email' | 'masked', number> }

/** Makes a raw capture committable. Phones → reserved numbers and addresses → userN@example.com, the same original
 *  always to the same replacement; then the values of `maskAttributes` (XML attribute names such as text,
 *  content-desc), the rest of every line after a `maskAfter` prefix (such as android.title=) and every long free-text
 *  run are masked letter by letter. The result passes findPersonalData. */
export function sanitiseText(text: string, opts: { maskAttributes?: readonly string[]; maskAfter?: readonly string[] } = {}): SanitiseResult {
  const replaced = { phone: 0, email: 0, masked: 0 };
  const values: string[] = [];
  const phones = new Map<string, string>();
  const emails = new Map<string, string>();
  let out = '';
  let last = 0;
  for (const s of personalSpans(text)) {
    const table = s.kind === 'phone' ? phones : emails;
    let value = table.get(s.key);
    if (value === undefined) {
      value = s.kind === 'phone' ? reservedPhone(phones.size) : `user${emails.size + 1}@example.com`;
      table.set(s.key, value);
    }
    replaced[s.kind] += 1;
    values.push(value);
    out += `${text.slice(last, s.start)}\uE000${values.length - 1}\uE001`;
    last = s.end;
  }
  out += text.slice(last);
  for (const name of opts.maskAttributes ?? []) {
    out = out.replace(new RegExp(`(\\s${name.replace(/[-]/g, '\\-')}=")([^"]*)(")`, 'g'), (_m, a: string, v: string, b: string) => {
      if (v !== mask(v)) replaced.masked += 1;
      return `${a}${mask(v)}${b}`;
    });
  }
  for (const prefix of opts.maskAfter ?? []) {
    out = out.split('\n').map((line) => {
      const at = line.indexOf(prefix);
      if (at === -1 || line.slice(0, at).trim() !== '') return line;
      const tail = line.slice(at + prefix.length);
      if (tail !== mask(tail)) replaced.masked += 1;
      return line.slice(0, at + prefix.length) + mask(tail);
    }).join('\n');
  }
  for (const r of longTextRuns(out, true).reverse()) {
    out = out.slice(0, r.start) + mask(out.slice(r.start, r.end)) + out.slice(r.end);
    replaced.masked += 1;
  }
  return { text: out.replace(PLACEHOLDER_RE, (_m, i: string) => values[Number(i)] ?? ''), replaced };
}
```

Append to `v2/libs/test-kit/src/index.ts`:

```ts
export type { PersonalDataFinding, PersonalDataKind, SanitiseResult } from './arch/personal-data';
export { assertNoPersonalData, findPersonalData, sanitiseText, testDataFiles } from './arch/personal-data';
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/personal-data.spec.ts`
Expected: `Tests: 10 passed, 10 total`.

- [ ] **Step 5: The two CLIs, the scripts and the hook**

`v2/libs/test-kit/src/cli/scan-test-data.ts`:

```ts
#!/usr/bin/env node
// The pre-commit scan of spec §10.6 ("işleme öncesi tarama"): run from v2/. Without arguments it scans every test-data
// file of the tree (the same files as architecture rule 13); with file arguments (a pre-commit hook passes the staged
// ones) it scans those that are test data. Exit 1 lists every finding.
import { existsSync } from 'node:fs';
import { relative, resolve, sep } from 'node:path';
import { isTestPath } from '../arch/files';
import { assertNoPersonalData, testDataFiles } from '../arch/personal-data';

const root = process.cwd();
const args = process.argv.slice(2);
const files = args.length === 0
  ? testDataFiles(root)
  : args.map((a) => resolve(root, a)).filter((f) => existsSync(f) && isTestPath(`/${relative(root, f).split(sep).join('/')}`));
try {
  assertNoPersonalData({ roots: files });
  console.log(`test data clean (${files.length} files)`);
} catch (e) {
  console.error((e as Error).message);
  process.exitCode = 1;
}
```

`v2/libs/test-kit/src/cli/sanitise.ts` (it refuses to write a result that still carries a finding):

```ts
#!/usr/bin/env node
// The sanitiser of spec §10.6: turns a raw capture into committable test data (see sanitiseText). Run from v2/:
//   pnpm sanitise <raw file> --out <fixture file> [--mask-attr text --mask-attr content-desc] [--mask-after android.title=]
// Without --out the result goes to stdout. The counts go to stderr. The raw file stays outside the repository.
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { findPersonalData, sanitiseText } from '../arch/personal-data';

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    out: { type: 'string' },
    'mask-attr': { type: 'string', multiple: true, default: [] },
    'mask-after': { type: 'string', multiple: true, default: [] },
  },
});
const input = positionals[0];
if (input === undefined || positionals.length !== 1) {
  console.error('usage: sanitise <raw file> [--out <file>] [--mask-attr <xml attribute>]… [--mask-after <line prefix>]…');
  process.exit(2);
}
const { text, replaced } = sanitiseText(readFileSync(input, 'utf8'), { maskAttributes: values['mask-attr'], maskAfter: values['mask-after'] });
const left = findPersonalData(text, { file: values.out ?? input });
if (left.length > 0) {
  console.error(`sanitiser left ${left.length} finding(s); nothing written:\n  ${left.map((f) => `${f.line} ${f.kind}: ${f.match}`).join('\n  ')}`);
  process.exit(1);
}
if (values.out === undefined) process.stdout.write(text);
else writeFileSync(values.out, text);
console.error(`sanitised: ${replaced.phone} phone number(s), ${replaced.email} address(es), ${replaced.masked} masked text(s)`);
```

In `v2/package.json` add to `"scripts"` (after `"contracts:check"`):

```json
    "scan:test-data": "tsc -b libs/test-kit/tsconfig.build.json && node libs/test-kit/dist/cli/scan-test-data.js",
    "sanitise": "tsc -b libs/test-kit/tsconfig.build.json && node libs/test-kit/dist/cli/sanitise.js",
```

`v2/tools/hooks/pre-commit` (then `chmod +x tools/hooks/pre-commit`):

```sh
#!/bin/sh
# Jeeta v2 pre-commit scan (spec §10.6 "işleme öncesi tarama"): refuses a commit whose staged v2 test data carries a
# phone number, an e-mail address, long free text or a screenshot. CI runs the same scan (architecture rule 13).
# Enable it once per clone, from the repository root:  ln -s ../../v2/tools/hooks/pre-commit .git/hooks/pre-commit
set -eu
top="$(git rev-parse --show-toplevel)"
files="$(git diff --cached --name-only --diff-filter=ACMR -- v2/ | sed 's#^v2/##')"
[ -z "$files" ] && exit 0
cd "$top/v2"
# shellcheck disable=SC2086 # one path per word: v2 paths contain no spaces
exec pnpm --silent scan:test-data $files
```

Smoke-test the CLIs from `v2/` (the raw file lives in `/tmp`, outside the repository; its number is in the unassigned 500 block, its address under `.invalid`):

```bash
printf '<node text="Ali Veli" content-desc="+90 500 123 45 67"/>\nandroid.text=Merhaba ben Ali, numaram 0500 123 45 67, adresim ali@posta.invalid\n' > /tmp/jeeta-raw.xml
pnpm --silent sanitise /tmp/jeeta-raw.xml --mask-attr text --mask-after android.text=
mkdir libs/test-kit/test/zz-smoke && cp /tmp/jeeta-raw.xml libs/test-kit/test/zz-smoke/raw.xml
pnpm --silent scan:test-data libs/test-kit/test/zz-smoke/raw.xml libs/kernel/src/index.ts; echo "exit $?"
rm -r libs/test-kit/test/zz-smoke /tmp/jeeta-raw.xml
pnpm --silent scan:test-data; echo "exit $?"
sh -n tools/hooks/pre-commit && echo hook-syntax-ok
```

Expected, in order: the sanitised text on stdout —

```text
<node text="Xxx Xxxx" content-desc="+90 500 000 00 00"/>
android.text=Xxxxxxx xxx Xxx, xxxxxxx +90 500 000 00 00, xxxxxxx user1@example.com
```

— and `sanitised: 2 phone number(s), 1 address(es), 2 masked text(s)` on stderr; then `test data must be synthetic or sanitised (spec §10.6, §13.2 rule 13); run the sanitiser (pnpm sanitise):` listing `libs/test-kit/test/zz-smoke/raw.xml:1 phone: +90 500 123 45 67`, `…:2 phone: 0500 123 45 67`, `…:2 email: ali@posta.invalid` and `exit 1` (`libs/kernel/src/index.ts` is not test data and is not scanned); then `test data clean (<number of test-data files> files)` and `exit 0` — the whole tree of plans 01a and 01b is clean; then `hook-syntax-ok`.

- [ ] **Step 6: Run every gate**

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm --filter @jeeta/test-kit test`
Expected: silent or `✔ no dependency violations found (…)` (`node:util` is in the test kit's row since Task 1); the test-kit unit run passes every suite.

- [ ] **Step 7: Commit**

```bash
cd ..
git add v2/libs/test-kit/src/arch/personal-data.ts v2/libs/test-kit/src/arch/personal-data.spec.ts v2/libs/test-kit/src/cli \
  v2/libs/test-kit/src/index.ts v2/package.json v2/tools/hooks/pre-commit
git commit -m "feat(v2-test-kit): test-data scanner, sanitiser and the pre-commit scan"
cd v2
```

**Owner's optional local step** (a hook is per clone and is not committed as active): from the repository root run `ln -s ../../v2/tools/hooks/pre-commit .git/hooks/pre-commit`. Check it once: run `mkdir v2/libs/test-kit/test/zz-hook && printf '+90 500 123 45 67\n' > v2/libs/test-kit/test/zz-hook/x.txt && git add v2/libs/test-kit/test/zz-hook/x.txt && git commit -m test` — the commit is refused with the `phone:` finding — then `git restore --staged v2/libs/test-kit/test/zz-hook/x.txt && rm -r v2/libs/test-kit/test/zz-hook`. CI runs the same scan on every push (Task 14), so the hook is a convenience, not the gate.


### Task 10: A skipped test fails the run (`tools/ci/jest-no-skip-reporter.cjs`)

Spec §13.1: "Sözleşme ve duman hatları, altyapı eksikse CI'da **başarısız olur, atlamaz**. (v1'de Redis'siz geçen bir Redis testi var.)" v1's real-mail lane skipped itself when Docker was missing (`backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` lines 135–153: `const describeLive = HAVE_DOCKER ? describe : describe.skip`), so a red infrastructure read as green. In v2 the kit's helpers throw when Docker is unreachable (plan 01a `requireDocker`) and Jest fails when it finds no tests at all; this task closes the last door — a test that skips itself — at run time for every Jest run of the workspace (Review Focus 4). Task 14 adds the static half and keeps a permanent proof of this reporter (`tools/arch/no-skip.arch.spec.ts`); X13.

**Files:**
- Create: `v2/tools/ci/jest-no-skip-reporter.cjs`
- Modify: `v2/jest.base.cjs`
- Test (planted, deleted again in Step 4): `v2/libs/kernel/src/zz-skip.spec.ts`

**Interfaces:**
- Consumes: Jest 30.5.2's reporter interface — `constructor(globalConfig)`, `onRunComplete(contexts, results)` with `results.testResults[].testResults[].status` (`'pending' | 'skipped' | 'todo' | 'disabled' | 'passed' | 'failed'`), and `getLastError()`: `@jest/core` 30.5.2 calls every reporter's `getLastError()` after `onRunComplete` and sets `success = false` when one returns an Error (read in `node_modules/.pnpm/@jest+core@30.5.2*/node_modules/@jest/core/build/index.js`, `ReporterDispatcher.hasErrors`).
- Produces: every package's `jest.config.cjs` (they spread `jest.base.cjs`) reports `['default', '<v2>/tools/ci/jest-no-skip-reporter.cjs']`; a run with a skipped, pending or todo test exits 1 and lists each one; a run narrowed with `-t`, `--onlyFailures`, `--onlyChanged` or `--findRelatedTests` is not judged.

- [ ] **Step 1: Plant a skipping suite (the failing test)**

`v2/libs/kernel/src/zz-skip.spec.ts`:

```ts
// Deliberate (Task 10): removed again in Step 4.
describe('x', () => {
  it('runs', () => expect(1).toBe(1));
  it.skip('skipped', () => undefined);
  it.todo('later');
});
```

- [ ] **Step 2: Run it and see the skip pass unnoticed**

Run: `pnpm --filter @jeeta/kernel exec jest --config jest.config.cjs src/zz-skip.spec.ts; echo "exit $?"`
Expected: `Tests: 1 skipped, 1 todo, 1 passed, 3 total` and `exit 0` — the failure this task fixes.

- [ ] **Step 3: Implement**

`v2/tools/ci/jest-no-skip-reporter.cjs`:

```js
// Jest reporter: a skipped, pending or todo test FAILS the run (spec §13.1 "Sözleşme ve duman hatları, altyapı eksikse CI'da
// başarısız olur, atlamaz"; v1 had a Redis test that passed without Redis by skipping). A run the developer narrowed on
// purpose (-t / --testNamePattern, --onlyFailures, --onlyChanged, --findRelatedTests) skips by request and is not judged.
const path = require('node:path');

class NoSkipReporter {
  constructor(globalConfig) {
    this.globalConfig = globalConfig;
    this.error = undefined;
  }

  onRunComplete(_contexts, results) {
    const g = this.globalConfig;
    if (g.testNamePattern || g.onlyFailures || g.onlyChanged || g.findRelatedTests) return;
    const skipped = [];
    for (const file of results.testResults) {
      for (const t of file.testResults) {
        if (t.status === 'pending' || t.status === 'skipped' || t.status === 'todo' || t.status === 'disabled') {
          skipped.push(`${path.relative(process.cwd(), file.testFilePath)} › ${t.fullName} (${t.status})`);
        }
      }
    }
    if (skipped.length > 0) {
      this.error = new Error(`${skipped.length} test(s) did not run — in v2 a skip is a failure (spec §13.1):\n  ${skipped.join('\n  ')}`);
      process.stderr.write(`\n${this.error.message}\n`);
    }
  }

  getLastError() {
    return this.error;
  }
}

module.exports = NoSkipReporter;
```

In `v2/jest.base.cjs` — before:

```js
  clearMocks: true,
};
```

after:

```js
  clearMocks: true,
  // A skipped test fails the run (spec §13.1): tools/ci/jest-no-skip-reporter.cjs.
  reporters: ['default', path.join(__dirname, 'tools/ci/jest-no-skip-reporter.cjs')],
};
```

(`path` is already required at the top of `jest.base.cjs`; if plan 01b set `reporters` there, add the path to its list.)

- [ ] **Step 4: Run it and see the skip fail the run; then remove the plant**

```bash
pnpm --filter @jeeta/kernel exec jest --config jest.config.cjs src/zz-skip.spec.ts; echo "exit $?"
pnpm --filter @jeeta/kernel exec jest --config jest.config.cjs src/zz-skip.spec.ts -t runs; echo "exit $?"
rm libs/kernel/src/zz-skip.spec.ts
pnpm test
```

Expected: the first run prints `2 test(s) did not run — in v2 a skip is a failure (spec §13.1):` with `src/zz-skip.spec.ts › x skipped (pending)` and `src/zz-skip.spec.ts › x later (todo)`, then `exit 1`; the `-t runs` run (narrowed on purpose) prints `exit 0`; `pnpm test` passes every package (no committed v2 test skips — plans 01a and 01b follow the rule).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tools/ci/jest-no-skip-reporter.cjs v2/jest.base.cjs
git commit -m "test(v2-ci): a skipped or todo test fails the Jest run"
cd v2
```


### Task 11: `v2/tools/arch` and the graph and lint rules of spec §13.2 rules 1–4

Spec §6.1 (domain/application import only their own layers, `@jeeta/kernel`, `@jeeta/contracts` and the port-only packages; no NestJS, Prisma, NATS, nodemailer, imapflow, WebdriverIO, `child_process`, `process.env`, `Date.now()`, `new Date()`, `setTimeout`), §13.2 rules 1–4 and contracts §3.9 (detectors `core-allowed-imports`, `domain-not-to-application`, `core-no-fakes-no-buffer`, `core-no-clock-env-timers`, `no-cross-service`, `no-v1-or-outside-v2`, `prisma-client-only-in-persistence`, `console-contracts-only`), with X12. The proven pair `domain-pure` / `application-no-io` (contracts §11 b.8) is stricter than the spec in one place and looser in two: it refuses `domain/` → `@jeeta/contracts`, `@jeeta/bus`, `@jeeta/persistence` (the spec allows them), and it has no inward-direction rule and no console rule. This task creates the `@jeeta/arch` package with the two tool runners, proves every graph and lint rule by running the REAL configuration on fixtures (a tree laid out like `v2/` under `tools/arch/fixtures/depcruise/`; single files linted under a virtual path), and replaces the pair with the spec's allow-list (Review Focus 3).

**Files:**
- Create: `v2/tools/arch/package.json`, `tsconfig.json`, `jest.config.cjs`, `src/layout.ts`, `src/tools.ts`
- Create (fixtures, never compiled, linted or cruised by the real gates): `v2/tools/arch/fixtures/depcruise/**`, `v2/tools/arch/fixtures/outside-v2/v1-module.ts`, `v2/tools/arch/fixtures/eslint/eslint.fixture.config.mjs`, `core-clock-env-timers.ts`, `core-no-fakes-no-buffer.ts`
- Modify: `v2/package.json` (scripts `arch`, `arch:test`), `v2/tsconfig.json`, `v2/.dependency-cruiser.cjs`, `v2/eslint.config.mjs`
- Test: `v2/tools/arch/core-imports.arch.spec.ts`, `v2/tools/arch/core-lint.arch.spec.ts`

**Interfaces:**
- Consumes: `@jeeta/test-kit` `walkFiles` (Task 6); the workspace binaries `node_modules/.bin/{depcruise,eslint,jest}`.
- Produces: package `@jeeta/arch` (root script `pnpm arch:test` = `jest --config tools/arch/jest.config.cjs`; no `test` script, so the unit lane does not run it twice); `src/layout.ts` — `V2_ROOT`, `FIXTURES`, `fixture(rule: string): string`, `serviceDirs(base: string): string[]`, `pascal(name: string): string`, `existing(...dirs: string[]): string[]`, `posix(p: string): string`, `codeFiles(dir: string, exts?: readonly string[]): string[]`; `src/tools.ts` — `depcruiseViolations(cwd: string, roots: readonly string[]): Promise<CruiseViolation[]>`, `eslintMessages(fixtureFile: string, virtualPath: string): Promise<LintMessage[]>`, `runJest(config: string): Promise<{ code: number; stdout: string; stderr: string }>`, `interface CruiseViolation { rule: string; from: string; to: string }`, `interface LintMessage { ruleId: string | null; line: number; message: string }`; `"arch": "depcruise libs services tools tests deploy --config .dependency-cruiser.cjs"` (`tests` and `deploy` where plan 01b created them, Step 1; plan 04 adds `console`; contracts §3.9, X12).

- [ ] **Step 1: Create the package and the runners**

`v2/tools/arch/package.json`:

```json
{
  "name": "@jeeta/arch",
  "version": "0.0.0",
  "private": true,
  "description": "The architecture-fitness detectors of spec §13.2, each proven by a deliberately violating fixture (run: pnpm arch:test).",
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "typescript": "catalog:",
    "zod": "catalog:"
  }
}
```

`v2/tools/arch/tsconfig.json` (the fixtures are excluded on purpose: several of them do not compile — that is their point):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/arch.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["*.ts", "src/**/*.ts"],
  "exclude": ["fixtures/**"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/tools/arch/jest.config.cjs`:

```js
/** The architecture lane (contracts §3.9): `pnpm arch:test` from v2/. Each detector is proven on its fixture first. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'arch',
  rootDir: __dirname,
  testMatch: ['<rootDir>/*.arch.spec.ts'],
  testTimeout: 120_000,
};
```

`v2/tools/arch/src/layout.ts`:

```ts
// Where the detectors look. Every rule function takes a `base`: the v2 root for the real check, or a fixture root
// (tools/arch/fixtures/<rule>/, laid out like v2) for the proof that the detector catches a violation.
import { existsSync, readdirSync } from 'node:fs';
import { join, sep } from 'node:path';
import { walkFiles } from '@jeeta/test-kit';

/** v2/ (this file is v2/tools/arch/src/layout.ts). */
export const V2_ROOT = join(__dirname, '..', '..', '..');
export const FIXTURES = join(__dirname, '..', 'fixtures');
export const fixture = (rule: string): string => join(FIXTURES, rule);

/** The directory names under <base>/services (the services and the plan-01b template). */
export function serviceDirs(base: string): string[] {
  const dir = join(base, 'services');
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort();
}

/** conversation → Conversation, the prefix of <Svc>EnvSchema (contracts §6.x(a)). */
export const pascal = (name: string): string =>
  name.split('-').map((part) => part.charAt(0).toUpperCase() + part.slice(1)).join('');

/** Existing directories among the candidates. */
export const existing = (...dirs: string[]): string[] => dirs.filter((d) => existsSync(d));

export const posix = (p: string): string => p.split(sep).join('/');

/** Production code files under `dir` (no *.spec.ts / *.test.ts(x)); [] when the directory does not exist. */
export const codeFiles = (dir: string, exts: readonly string[] = ['.ts', '.tsx']): string[] =>
  existsSync(dir) ? walkFiles(dir, { extensions: exts }).filter((f) => !/(\.spec|\.test)\.tsx?$/.test(f)) : [];
```

`v2/tools/arch/src/tools.ts`:

```ts
// Runs the two graph/lint tools the way the architecture lane does (pnpm arch, pnpm lint), so a detector test proves the
// REAL configuration catches its violation: dependency-cruiser over a fixture tree laid out like v2, ESLint over a
// fixture file presented under the virtual path its rule targets.
import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { V2_ROOT } from './layout';

const bin = (name: string): string => join(V2_ROOT, 'node_modules', '.bin', name);

function run(cmd: string, args: string[], opts: { cwd: string; input?: string }): Promise<{ code: number; stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    const child = execFile(cmd, args, { cwd: opts.cwd, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, timeout: 120_000 }, (error, stdout, stderr) => {
      if (error && typeof error.code !== 'number') {
        reject(new Error(`${cmd} ${args.join(' ')} could not run: ${error.message}`, { cause: error }));
        return;
      }
      resolve({ code: typeof error?.code === 'number' ? error.code : 0, stdout, stderr });
    });
    if (opts.input !== undefined) child.stdin?.end(opts.input);
  });
}

/** Runs the workspace's Jest on one config (the no-skip reporter's proof). */
export function runJest(config: string): Promise<{ code: number; stdout: string; stderr: string }> {
  return run(bin('jest'), ['--config', config], { cwd: V2_ROOT });
}

export interface CruiseViolation { rule: string; from: string; to: string }

/** dependency-cruiser with the real .dependency-cruiser.cjs, run from `cwd` (paths in the result are relative to it). */
export async function depcruiseViolations(cwd: string, roots: readonly string[]): Promise<CruiseViolation[]> {
  const r = await run(bin('depcruise'), [...roots, '--config', join(V2_ROOT, '.dependency-cruiser.cjs'), '--output-type', 'json'], { cwd });
  let parsed: { summary: { violations: Array<{ rule: { name: string }; from: string; to: string }> } };
  try {
    parsed = JSON.parse(r.stdout) as typeof parsed;
  } catch {
    throw new Error(`dependency-cruiser printed no JSON (exit ${r.code}): ${r.stderr.slice(0, 2000)}`);
  }
  return parsed.summary.violations.map((v) => ({ rule: v.rule.name, from: v.from, to: v.to })).sort((a, b) =>
    `${a.rule}|${a.from}|${a.to}`.localeCompare(`${b.rule}|${b.from}|${b.to}`));
}

export interface LintMessage { ruleId: string | null; line: number; message: string }

/** ESLint with the real eslint.config.mjs (through tools/arch/fixtures/eslint/eslint.fixture.config.mjs, which only
 *  turns type information off) on `fixtureFile`'s content, presented as `virtualPath` (relative to v2/). */
export async function eslintMessages(fixtureFile: string, virtualPath: string): Promise<LintMessage[]> {
  const r = await run(
    bin('eslint'),
    ['--config', join(V2_ROOT, 'tools/arch/fixtures/eslint/eslint.fixture.config.mjs'), '--stdin', '--stdin-filename', virtualPath, '--format', 'json'],
    { cwd: V2_ROOT, input: readFileSync(fixtureFile, 'utf8') },
  );
  let parsed: Array<{ messages: LintMessage[] }>;
  try {
    parsed = JSON.parse(r.stdout) as typeof parsed;
  } catch {
    throw new Error(`ESLint printed no JSON (exit ${r.code}): ${r.stderr.slice(0, 2000)}`);
  }
  return (parsed[0]?.messages ?? []).map((m) => ({ ruleId: m.ruleId, line: m.line, message: m.message }));
}
```

In `v2/package.json` `"scripts"`: set `"arch"` to `"depcruise libs services tools --config .dependency-cruiser.cjs"` (plan 01b added `services` already if it followed plan 01a's A8; then nothing changes), followed — before `--config` — by `tests` and/or `deploy` for each of those directories that exists with TypeScript in it (plan 01b's workspace globs may add a `tests/*` package and `deploy/nats`: rule 4, no import from v1, holds for every v2 file, spec §6.1; `ls -d tests deploy 2>/dev/null` shows which; dependency-cruiser refuses a directory that does not exist) and add `"arch:test": "jest --config tools/arch/jest.config.cjs"`. In `v2/tsconfig.json` add `{ "path": "tools/arch" }` to `"references"`. Then `pnpm install` (links the new package; the lock file gains `tools/arch`).

- [ ] **Step 2: Write the fixtures and the failing tests**

The dependency-cruiser fixture — a tree laid out like `v2/`, with one allowed file (`clean.ts`, `value.ts`, `turn.pg.ts`, `use-case.ts`) beside each planted violation, and a module outside it standing for v1 — written from `v2/`:

```bash
mkdir -p tools/arch/fixtures/depcruise/console/src && cat > tools/arch/fixtures/depcruise/console/src/App.tsx <<'FIXTURE_EOF'
import { contracts } from '../../libs/contracts/src/index';
import { bus } from '../../libs/bus/src/index';
import { probeMarker } from '../../libs/contracts/src/probe-marker';
export const App = [contracts, bus, probeMarker];
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/bus-nats/src && cat > tools/arch/fixtures/depcruise/libs/bus-nats/src/index.ts <<'FIXTURE_EOF'
export const busNats = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/bus/src && cat > tools/arch/fixtures/depcruise/libs/bus/src/index.ts <<'FIXTURE_EOF'
export const bus = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/contracts/src && cat > tools/arch/fixtures/depcruise/libs/contracts/src/index.ts <<'FIXTURE_EOF'
export const contracts = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/contracts/src && cat > tools/arch/fixtures/depcruise/libs/contracts/src/probe-marker.ts <<'FIXTURE_EOF'
export const probeMarker = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/kernel/src && cat > tools/arch/fixtures/depcruise/libs/kernel/src/index.ts <<'FIXTURE_EOF'
export const kernel = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/libs/persistence/src && cat > tools/arch/fixtures/depcruise/libs/persistence/src/index.ts <<'FIXTURE_EOF'
export const persistence = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/inbound/http && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/inbound/http/uses-generated.ts <<'FIXTURE_EOF'
import { prisma } from '../../outbound/persistence/generated/client';
export const j = prisma;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/http.adapter.ts <<'FIXTURE_EOF'
export const adapter = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/uses-other-service.ts <<'FIXTURE_EOF'
import { other } from '../../../../beta/src/domain/other';
export const g = other;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/uses-v1.ts <<'FIXTURE_EOF'
import { outside } from '../../../../../../outside-v2/v1-module';
export const h = outside;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/persistence && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/persistence/turn.pg.ts <<'FIXTURE_EOF'
import { prisma } from './generated/client';
export const i = prisma;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/persistence/generated && cat > tools/arch/fixtures/depcruise/services/alpha/src/adapters/outbound/persistence/generated/client.ts <<'FIXTURE_EOF'
export const prisma = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/application && cat > tools/arch/fixtures/depcruise/services/alpha/src/application/use-case.ts <<'FIXTURE_EOF'
import { value } from '../domain/value';
export const useCase = value;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/application && cat > tools/arch/fixtures/depcruise/services/alpha/src/application/uses-adapter.ts <<'FIXTURE_EOF'
import { adapter } from '../adapters/outbound/http.adapter';
export const e = adapter;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/application && cat > tools/arch/fixtures/depcruise/services/alpha/src/application/uses-npm.ts <<'FIXTURE_EOF'
import type { ScriptTarget } from 'typescript';
export type F = ScriptTarget;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/clean.ts <<'FIXTURE_EOF'
import { kernel } from '../../../../libs/kernel/src/index';
import { contracts } from '../../../../libs/contracts/src/index';
import { bus } from '../../../../libs/bus/src/index';
import type { persistence } from '../../../../libs/persistence/src/index';
import { value } from './value';
export const clean = [kernel, contracts, bus, value];
export type P = typeof persistence;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/uses-adapter-lib.ts <<'FIXTURE_EOF'
import { busNats } from '../../../../libs/bus-nats/src/index';
export const a = busNats;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/uses-application.ts <<'FIXTURE_EOF'
import { useCase } from '../application/use-case';
export const d = useCase;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/uses-node.ts <<'FIXTURE_EOF'
import { execFile } from 'node:child_process';
export const b = execFile;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/uses-probe-marker.ts <<'FIXTURE_EOF'
import type { probeMarker } from '../../../../libs/contracts/src/probe-marker';
export type C = typeof probeMarker;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/alpha/src/domain && cat > tools/arch/fixtures/depcruise/services/alpha/src/domain/value.ts <<'FIXTURE_EOF'
export const value = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/depcruise/services/beta/src/domain && cat > tools/arch/fixtures/depcruise/services/beta/src/domain/other.ts <<'FIXTURE_EOF'
export const other = 1;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/outside-v2 && cat > tools/arch/fixtures/outside-v2/v1-module.ts <<'FIXTURE_EOF'
export const outside = 1;
FIXTURE_EOF
```

The ESLint fixtures. `v2/tools/arch/fixtures/eslint/eslint.fixture.config.mjs` is the real configuration with type information switched off (a fixture belongs to no `tsconfig.json`; every rule the detectors rely on is syntactic):

```js
// Lints a fixture under a virtual path with the real config, minus type information (the fixture belongs to no
// tsconfig): every rule the architecture detectors rely on is syntactic.
import tseslint from 'typescript-eslint';
import base from '../../../../eslint.config.mjs';
export default [
  ...base,
  { files: ['**/*.ts', '**/*.tsx'], ...tseslint.configs.disableTypeChecked },
  { files: ['**/*.ts', '**/*.tsx'], languageOptions: { parserOptions: { projectService: false, project: null } } },
];
```

`v2/tools/arch/fixtures/eslint/core-clock-env-timers.ts`:

```ts
// Deliberate violations of spec §13.2 rule 2 (detector core-no-clock-env-timers). Never compiled, never imported.
export const now = Date.now();
export const today = new Date();
export const env = process.env['TENANT_ID'];
export const t1 = setTimeout(() => undefined, 10);
export const t2 = setInterval(() => undefined, 10);
export const t3 = setImmediate(() => undefined);
export const mono = performance.now();
export const sneaky = globalThis.setTimeout(() => undefined, 10);
export const sneakyClock = globalThis.Date.now();
// allowed: a parsed instant is not a clock read
export const parsed = new Date('2026-10-02T00:00:00.000Z');
export const millis = Date.parse('2026-10-02T00:00:00.000Z');
```

`v2/tools/arch/fixtures/eslint/core-no-fakes-no-buffer.ts`:

```ts
// Deliberate violations of spec §13.2 rule 1, lint half (detector core-no-fakes-no-buffer). Never compiled.
import { InMemoryBus } from '@jeeta/bus';
import { InMemoryUnitOfWork, type UnitOfWork } from '@jeeta/persistence';
import { checkMailProbe } from '@jeeta/contracts/probe-marker';
import type { MessageBus } from '@jeeta/bus';
export const bytes = Buffer.from('x');
export const fakes = [InMemoryBus, InMemoryUnitOfWork, checkMailProbe];
export type Ports = [MessageBus, UnitOfWork];
```

`v2/tools/arch/core-imports.arch.spec.ts`:

```ts
// Spec §13.2 rules 1, 3 and 4 (and the console and generated-client rows of contracts §3.9) are dependency-cruiser
// rules of v2/.dependency-cruiser.cjs, run by `pnpm arch`. This proves the REAL configuration reports each planted
// violation of fixtures/depcruise/ (a tree laid out like v2/) — and nothing for the allowed imports beside them.
import { join } from 'node:path';
import { depcruiseViolations } from './src/tools';
import { V2_ROOT, fixture } from './src/layout';

describe('dependency-cruiser rules catch their violations (spec §13.2 rules 1, 3, 4)', () => {
  it('reports exactly the planted violations of fixtures/depcruise', async () => {
    const got = (await depcruiseViolations(fixture('depcruise'), ['services', 'console', 'libs']))
      .map((v) => `${v.rule} ${v.from} -> ${v.to.replace(/^.*node_modules\/.*\/typescript\/.*$/, '<npm typescript>')}`);
    expect(got).toEqual([
      'console-contracts-only console/src/App.tsx -> libs/bus/src/index.ts',
      'console-contracts-only console/src/App.tsx -> libs/contracts/src/probe-marker.ts',
      'core-allowed-imports services/alpha/src/application/uses-adapter.ts -> services/alpha/src/adapters/outbound/http.adapter.ts',
      'core-allowed-imports services/alpha/src/application/uses-npm.ts -> <npm typescript>',
      'core-allowed-imports services/alpha/src/domain/uses-adapter-lib.ts -> libs/bus-nats/src/index.ts',
      'core-allowed-imports services/alpha/src/domain/uses-node.ts -> child_process',
      'core-allowed-imports services/alpha/src/domain/uses-probe-marker.ts -> libs/contracts/src/probe-marker.ts',
      'domain-not-to-application services/alpha/src/domain/uses-application.ts -> services/alpha/src/application/use-case.ts',
      'no-cross-service services/alpha/src/adapters/outbound/uses-other-service.ts -> services/beta/src/domain/other.ts',
      'no-v1-or-outside-v2 services/alpha/src/adapters/outbound/uses-v1.ts -> ../outside-v2/v1-module.ts',
      'no-v1-or-outside-v2 services/alpha/src/application/uses-npm.ts -> <npm typescript>',
      'prisma-client-only-in-persistence services/alpha/src/adapters/inbound/http/uses-generated.ts -> services/alpha/src/adapters/outbound/persistence/generated/client.ts',
    ]);
  });

  it('the exclude list skips only v2 build output and the fixtures — never an npm package whose entry lives under dist/', () => {
    // eslint-disable-next-line @typescript-eslint/no-require-imports -- the real configuration file, read as data
    const config = require(join(V2_ROOT, '.dependency-cruiser.cjs')) as { options: { exclude: { path: string[] } } };
    const hidden = (p: string): boolean => config.options.exclude.path.some((re) => new RegExp(re).test(p));
    expect(hidden('node_modules/.pnpm/yaml@2.9.1/node_modules/yaml/dist/index.js')).toBe(false);
    expect(hidden('node_modules/.pnpm/imapflow@2.0.0/node_modules/imapflow/dist/cjs/imap-flow.js')).toBe(false);
    expect(hidden('services/hello/src/domain/greeting.ts')).toBe(false);
    expect(hidden('libs/kernel/dist/index.js')).toBe(true);
    expect(hidden('services/hello/dist/composition/main.js')).toBe(true);
    expect(hidden('tools/arch/fixtures/depcruise/services/alpha/src/domain/uses-node.ts')).toBe(true);
  });

  it('the allowed imports beside them — own layers, kernel, contracts root, the port packages, type-only included — pass', async () => {
    const got = await depcruiseViolations(fixture('depcruise'), ['services', 'console', 'libs']);
    expect(got.filter((v) => /domain\/(clean|value)\.ts$|persistence\/turn\.pg\.ts$|application\/use-case\.ts$/.test(v.from))).toEqual([]);
  });
});
```

`v2/tools/arch/core-lint.arch.spec.ts`:

```ts
// Spec §13.2 rule 2 (core-no-clock-env-timers) and the lint half of rule 1 (core-no-fakes-no-buffer) are ESLint blocks
// of v2/eslint.config.mjs, run by `pnpm lint`. Each fixture is linted with the real configuration under a virtual path:
// in domain/ and application/ every planted line is reported, in an adapter or a spec file nothing is.
import { join } from 'node:path';
import { eslintMessages } from './src/tools';
import { fixture } from './src/layout';

const file = (name: string): string => join(fixture('eslint'), name);
const CORE = ['services/zzfixture/src/domain/fixture.ts', 'services/zzfixture/src/application/use-cases/fixture.ts'];
const NOT_CORE = ['services/zzfixture/src/adapters/outbound/fixture.ts', 'services/zzfixture/src/domain/fixture.spec.ts'];

describe('ESLint core rules catch their violations (spec §13.2 rules 1 and 2)', () => {
  it.each(CORE)('core-no-clock-env-timers: every clock, environment and timer read in %s, globalThis included', async (virtualPath) => {
    const got = (await eslintMessages(file('core-clock-env-timers.ts'), virtualPath)).map((m) => `${m.line} ${m.ruleId}`);
    expect(got).toEqual([
      '2 no-restricted-syntax', '3 no-restricted-syntax', '4 no-restricted-globals', '5 no-restricted-globals',
      '6 no-restricted-globals', '7 no-restricted-globals', '8 no-restricted-globals', '9 no-restricted-properties',
      '10 no-restricted-properties',
    ]);
  });

  it.each(CORE)('core-no-fakes-no-buffer: fakes, the Node-only probe-marker entry and Buffer in %s; the port type imports pass', async (virtualPath) => {
    const got = (await eslintMessages(file('core-no-fakes-no-buffer.ts'), virtualPath)).map((m) => `${m.line} ${m.ruleId}`);
    expect(got).toEqual(['2 no-restricted-imports', '3 no-restricted-imports', '4 no-restricted-imports', '6 no-restricted-globals']);
  });

  it.each(NOT_CORE)('neither block applies in %s', async (virtualPath) => {
    expect(await eslintMessages(file('core-clock-env-timers.ts'), virtualPath)).toEqual([]);
    expect(await eslintMessages(file('core-no-fakes-no-buffer.ts'), virtualPath)).toEqual([]);
  });
});
```

- [ ] **Step 3: Run them and see them fail**

Run: `pnpm arch:test`
Expected: `Tests: 6 failed, 3 passed, 9 total`. `core-imports` receives `domain-pure` and `application-no-io` violations instead of `core-allowed-imports` / `domain-not-to-application`, no `console-contracts-only` at all, and `domain-pure` flags the ALLOWED imports of `clean.ts` (→ `libs/bus/src/index.ts`, `libs/contracts/src/index.ts`, `libs/persistence/src/index.ts`); `core-lint` misses lines 7–10 of the clock fixture (`setImmediate`, `performance`, `globalThis.setTimeout`, `globalThis.Date`) in both core paths and every line of the fakes fixture (`Array []` received); the two adapter/spec-path cases and the exclude-list case (Task 1 narrowed the list) already pass. If plan 01b has already replaced the pair with contracts §3.9's `core-allowed-imports` / `domain-not-to-application` (its template service needs the spec's allow-list; `grep -c "name: 'core-allowed-imports'" .dependency-cruiser.cjs` prints `1`), the result is `Tests: 5 failed, 4 passed, 9 total` instead: the first `core-imports` case misses only the two `console-contracts-only` lines, the second passes.

- [ ] **Step 4: Implement the configuration**

**4a — `v2/.dependency-cruiser.cjs`.** Replace the two entries `domain-pure` and `application-no-io` of `forbidden` (plan 01a's text, contracts §11 b.8) with contracts §3.9's pair below. If plan 01b already made this replacement (Step 3's `grep` printed `1`), its two entries must equal the block below character for character — correct any difference, add nothing twice — and only `console-contracts-only` is new:

```js
    {
      name: 'core-allowed-imports',
      comment: 'spec §6.1 / §13.2 rule 1: domain/ and application/ import only their own layers, @jeeta/kernel, ' +
        '@jeeta/contracts (root entry, not probe-marker) and the port packages @jeeta/bus and @jeeta/persistence',
      severity: 'error',
      from: { path: '^services/([^/]+)/src/(domain|application)/', pathNot: '\\.spec\\.ts$' },
      to: { pathNot: ['^services/$1/src/(domain|application)/', '^libs/(kernel|bus|persistence)/src/', '^libs/contracts/src/(?!probe-marker\\.ts$)'] },
    },
    {
      name: 'domain-not-to-application',
      comment: 'dependencies point inward: adapters → application → domain (spec §6.1)',
      severity: 'error',
      from: { path: '^services/[^/]+/src/domain/', pathNot: '\\.spec\\.ts$' },
      to: { path: '^services/[^/]+/src/application/' },
    },
```

and insert, directly above the entry `not-to-unresolvable`:

```js
    {
      name: 'console-contracts-only',
      comment: 'spec §7.8 / contracts §3.9, D27: the console imports the root entry of @jeeta/contracts and no other v2 code',
      severity: 'error',
      from: { path: '^console/' },
      to: { path: '^(libs|services)/', pathNot: '^libs/contracts/src/(?!probe-marker\\.ts$)' },
    },
```

(`core-allowed-imports` lets `domain/` and `application/` reach their own service's `domain/` and `application/` through the `$1` back-reference; that `domain/` never imports `application/` is the separate rule `domain-not-to-application`.)

**4b — `v2/eslint.config.mjs`.** In the first config object (`ignores`), after the line `'tools/contracts-extract/impl/**',` add:

```js
      // Deliberate violations: linted only by their own detector tests, under a virtual path (tools/arch).
      'tools/arch/fixtures/**',
```

and replace the domain/application config object (plan 01a's text, contracts §11 b.9 — the one whose comment starts `// Spec 6.1: no wall clock`) with:

```js
  {
    // Spec 6.1: no wall clock, no env, no timers in the core (Clock / Sleeper ports instead).
    // Detector names (contracts §3.9): core-no-clock-env-timers (globals, syntax, globalThis properties) and
    // core-no-fakes-no-buffer (no-restricted-imports, Buffer).
    files: ['services/*/src/domain/**/*.ts', 'services/*/src/application/**/*.ts'],
    ignores: ['**/*.spec.ts'],
    rules: {
      'no-restricted-globals': [
        'error',
        { name: 'process', message: 'read configuration in composition/config.ts only' },
        { name: 'setTimeout', message: 'use the Sleeper port' },
        { name: 'setInterval', message: 'use a scheduler adapter' },
        { name: 'setImmediate', message: 'use the Scheduler port' },
        { name: 'performance', message: 'use the Clock port' },
        { name: 'Buffer', message: 'use Uint8Array in ports' },
      ],
      'no-restricted-properties': [
        'error',
        { object: 'globalThis', property: 'process', message: 'read configuration in composition/config.ts only' },
        { object: 'globalThis', property: 'setTimeout', message: 'use the Sleeper port' },
        { object: 'globalThis', property: 'setInterval', message: 'use a scheduler adapter' },
        { object: 'globalThis', property: 'setImmediate', message: 'use the Scheduler port' },
        { object: 'globalThis', property: 'performance', message: 'use the Clock port' },
        { object: 'globalThis', property: 'Date', message: 'use the Clock port' },
        { object: 'globalThis', property: 'Buffer', message: 'use Uint8Array in ports' },
      ],
      'no-restricted-syntax': [
        'error',
        { selector: "NewExpression[callee.name='Date'][arguments.length=0]", message: 'use the Clock port' },
        { selector: "CallExpression[callee.object.name='Date'][callee.property.name='now']", message: 'use the Clock port' },
      ],
      'no-restricted-imports': ['error', { paths: [
        { name: '@jeeta/bus', importNames: ['InMemoryBus', 'InMemoryBusNetwork'], message: 'fakes are for tests and composition' },
        { name: '@jeeta/persistence', importNames: ['InMemoryUnitOfWork', 'InMemoryConsumedEvents', 'InMemoryProcessedCommands',
          'InMemoryOutboxStore', 'InMemoryJobQueue', 'InMemoryExclusiveLock', 'InMemoryAuditLog', 'RecordingEventSink'],
          message: 'fakes are for tests and composition' },
        { name: '@jeeta/contracts/probe-marker', message: 'Node-only entry: use it in an adapter' },
      ] }],
    },
  },
```

If plan 01b changed either object, apply the same change to its version and keep its additions.

- [ ] **Step 5: Run them and see them pass; run every gate**

```bash
pnpm arch:test
pnpm typecheck && pnpm lint && pnpm arch && pnpm check:catalog
```

Expected: `Test Suites: 2 passed, 2 total`, `Tests: 9 passed, 9 total` (about 8 s: ESLint is started once per case); the gates silent, `✔ no dependency violations found (…)` — the real `services/hello` of plan 01b satisfies the spec's allow-list (if it does not, the template breaks spec §6.1 and is fixed, not exempted) — and `catalog check OK (…)`.

- [ ] **Step 6: Commit**

```bash
cd ..
git add v2/tools/arch v2/package.json v2/tsconfig.json v2/pnpm-lock.yaml v2/.dependency-cruiser.cjs v2/eslint.config.mjs
git commit -m "feat(v2-arch): spec allow-list for the core, inward and console rules, proven on fixtures"
cd v2
```

`git status --short v2` must list nothing afterwards (no fixture is left out of the commit; `tools/arch/node_modules` is ignored by `v2/.gitignore`).


### Task 12: Detectors for rules 5, 6, 7, 12 and 14, and the one exemption list

Spec §13.2 rule 5 (child_process, nodemailer, imapflow, the Anthropic SDK, WebdriverIO, the NATS client and the generated Prisma client from one adapter per service), rule 6 (tenantId on every tenant query), rule 7 (both halves in every migration directory), rule 12 (no IMAP session in mail for a `PROBE` mailbox) and rule 14 (§6.1: `process.env` only in `composition/config.ts`; a port is an interface in `application/ports/`, bound only in `composition/`); contracts §3.9 rows 5–7 and 12 — its single-import table including the `mailparser` row (plan 06) and the `child_process` sites `tools/console-e2e/e2e` (plan 04) and `tools/email-e2e/src` (plan 09) — with X3, X8, X10, X15. Every detector is a function of a directory laid out like `v2/`: its spec runs it on a fixture (it must name exactly the planted violation and nothing beside it) and then on `v2/` with the exemptions of `src/exemptions.ts` — one list for every rule, empty, its total pinned to 0 (spec §13.2 "muafiyet listesi boş başlar"; Task 14's `exemptions.arch.spec.ts` checks the count). The generated-Prisma-client half of rule 5 is the dependency-cruiser rule `prisma-client-only-in-persistence`, proven in Task 11; rule 12's run-time half is plan 06's component test `probe-mailbox-no-imap.component.spec.ts`. Rule 14's two detectors read the TypeScript AST (a word in a string or a comment is never a finding) and pin exemptions through `applyExemptions` (Task 6, X15). On the real tree they hold for plan 01b's template (it reads its environment only in `composition/config.ts`, its one port is an interface, its adapters are built in `composition/`); a later plan whose code reads the environment elsewhere or constructs an adapter outside `composition/` moves that code when it lands — an exemption is a reviewed decision made in that plan's own commit, with `EXEMPTION_TOTAL` raised there.

**Files:**
- Create: `v2/tools/arch/src/exemptions.ts`, `v2/tools/arch/src/rules/import-sites.ts`, `src/rules/persistence.ts`, `src/rules/mail.ts`, `src/rules/composition.ts`
- Create (fixtures): `v2/tools/arch/fixtures/single-import-sites/**`, `fixtures/tenant-scope/**`, `fixtures/migration-pairs/**` (a service and a test package, each with one migration that misses `down.sql`), `fixtures/probe-mailbox-no-imap/**`, `fixtures/config-and-ports/**`
- Test: `v2/tools/arch/single-import-sites.arch.spec.ts`, `tenant-scope.arch.spec.ts`, `migration-pairs.arch.spec.ts`, `probe-mailbox-no-imap.arch.spec.ts`, `config-and-ports.arch.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/test-kit` — `assertSingleImportSite`, `assertNoPattern`, `assertTenantScopedQueries`, `tenantDelegatesOf`, `assertMigrationPairs`, `PinnedExemption`, `applyExemptions`, `Site` (Tasks 6–7, X15); `typescript` 6.0.3 (`createSourceFile` and the node guards); from `src/layout.ts` — `V2_ROOT`, `fixture`, `serviceDirs`, `existing`, `codeFiles`, `posix` (Task 11).
- Produces: `EXEMPTIONS` (`singleImportSites: Readonly<Record<string, readonly PinnedExemption[]>>` keyed by row name; `tenantScope`, `sendTap`, `noTransportBranching`, `consoleSafeLinks`, `probeMailboxNoImap`, `testData`, `noSkip`, `envReadOnlyInConfig`, `portsAreTypes`: `readonly PinnedExemption[]`), `EXEMPTION_TOTAL = 0`; `importSiteRows(base): ImportSiteRow[]` (rows `nats-client`, `bus-nats`, `persistence-pg`, `auth-client`, `child_process` — with `tools/console-e2e/e2e` and `tools/email-e2e/src` —, `nodemailer`, `imapflow`, `mailparser`, `anthropic-sdk`, `webdriverio`, `image-codecs`), `checkSingleImportSites(base, exemptions?): void`; `checkTenantScope(base, exemptions?): number`, `checkMigrationPairs(base): number` (every `<libs|services|tests|tools|deploy>/<package>/prisma/migrations`, all offenders named at once; returns the number of migration directories checked); `IMAP_SESSION_FILE = 'services/mail/src/adapters/outbound/imap/imap-session.adapter.ts'`, `checkProbeMailboxNoImap(base, exemptions?): void`; `src/rules/composition.ts` — `CONFIG_FILE_RE`, `envReads(file: string): Site[]`, `assertEnvReadOnlyInConfig(base: string, exemptions?: readonly PinnedExemption[]): void`, `isPortStatement(st: ts.Statement): boolean`, `assertPortsAreTypes(base: string, exemptions?: readonly PinnedExemption[]): void`.

- [ ] **Step 1: Write the fixtures and the failing tests**

The fixtures, written from `v2/` (each plants one kind of violation beside allowed code: an allowed adapter next to a side door — `mailparser` in an inbound handler beside the parser adapter, and the two end-to-end tools that may spawn processes beside a flow that may not —, a scoped query next to a leaky one, a paired migration next to an unpaired one, the IMAP session factory next to a second `new ImapFlow(`, and for rule 14 a service `demo` whose adapter reads the environment four ways, whose `composition/main.ts` reads it once, whose port file exports values and whose inbound handler constructs an adapter — beside a clean port file, `config.ts`, the composition root and the adapter's own static factory; the test files prove test files are not production code):

```bash
mkdir -p tools/arch/fixtures/single-import-sites/services/agent/src/application/use-cases && cat > tools/arch/fixtures/single-import-sites/services/agent/src/application/use-cases/run.ts <<'FIXTURE_EOF'
export const llm = import('@anthropic-ai/sdk');
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/conversation/src/adapters/inbound/bus && cat > tools/arch/fixtures/single-import-sites/services/conversation/src/adapters/inbound/bus/turn.handler.ts <<'FIXTURE_EOF'
import type { BusCommandClient } from '@jeeta/bus-nats';
export type Client = BusCommandClient;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/conversation/src/composition && cat > tools/arch/fixtures/single-import-sites/services/conversation/src/composition/wiring.ts <<'FIXTURE_EOF'
import { createNatsBus } from '@jeeta/bus-nats';
export const bus = createNatsBus;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/mail/src/adapters/inbound/bus && cat > tools/arch/fixtures/single-import-sites/services/mail/src/adapters/inbound/bus/raw-mail.handler.ts <<'FIXTURE_EOF'
import { simpleParser } from 'mailparser';
export const parseHere = simpleParser;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/http && cat > tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/http/notify.adapter.ts <<'FIXTURE_EOF'
import { createTransport } from 'nodemailer';
export const sideDoor = createTransport;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/parser && cat > tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/parser/mailparser.parser.ts <<'FIXTURE_EOF'
import { simpleParser } from 'mailparser';
export const parse = simpleParser;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/smtp && cat > tools/arch/fixtures/single-import-sites/services/mail/src/adapters/outbound/smtp/smtp.adapter.ts <<'FIXTURE_EOF'
import { createTransport } from 'nodemailer';
export const transport = createTransport;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/mail/test && cat > tools/arch/fixtures/single-import-sites/services/mail/test/smtp.contract.spec.ts <<'FIXTURE_EOF'
import { createTransport } from 'nodemailer';
export const inTests = createTransport;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/phone/src/adapters/outbound/adb && cat > tools/arch/fixtures/single-import-sites/services/phone/src/adapters/outbound/adb/adb.adapter.ts <<'FIXTURE_EOF'
import { execFile } from 'node:child_process';
export const run = execFile;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/services/phone/src/application/flows && cat > tools/arch/fixtures/single-import-sites/services/phone/src/application/flows/reboot.flow.ts <<'FIXTURE_EOF'
const cp = require('child_process') as { execFile: unknown };
export const sneaky = cp.execFile;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/tools/console-e2e/e2e && cat > tools/arch/fixtures/single-import-sites/tools/console-e2e/e2e/global-setup.ts <<'FIXTURE_EOF'
import { spawn } from 'node:child_process';
export const startStack = spawn;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/single-import-sites/tools/email-e2e/src && cat > tools/arch/fixtures/single-import-sites/tools/email-e2e/src/stack.ts <<'FIXTURE_EOF'
import { spawn } from 'node:child_process';
export const compose = spawn;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/tenant-scope/services/demo/prisma && cat > tools/arch/fixtures/tenant-scope/services/demo/prisma/schema.prisma <<'FIXTURE_EOF'
model Turn {
  id       String @id
  tenantId String
  text     String
}

model Setting {
  id    String @id
  value String
}
FIXTURE_EOF
mkdir -p tools/arch/fixtures/tenant-scope/services/demo/src/adapters/outbound/persistence && cat > tools/arch/fixtures/tenant-scope/services/demo/src/adapters/outbound/persistence/turn.pg.ts <<'FIXTURE_EOF'
type Db = { turn: { findMany(a: unknown): Promise<unknown>; findUnique(a: unknown): Promise<unknown> }; setting: { findMany(a: unknown): Promise<unknown> }; $executeRaw(t: TemplateStringsArray, ...v: unknown[]): Promise<number> };
export const scoped = (db: Db, tenantId: string) => db.turn.findMany({ where: { tenantId } });
export const leaky = (db: Db, id: string) => db.turn.findUnique({ where: { id } });
export const notTenantOwned = (db: Db) => db.setting.findMany({});
export const rawLeak = (db: Db) => db.$executeRaw`DELETE FROM turns WHERE text = ''`;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations && cat > tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/migration_lock.toml <<'FIXTURE_EOF'
provider = "postgresql"
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000000_baseline && cat > tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000000_baseline/down.sql <<'FIXTURE_EOF'
DROP TABLE IF EXISTS demo;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000000_baseline && cat > tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000000_baseline/migration.sql <<'FIXTURE_EOF'
CREATE TABLE IF NOT EXISTS demo (id text PRIMARY KEY);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000100_add_note && cat > tools/arch/fixtures/migration-pairs/services/demo/prisma/migrations/20261002000100_add_note/migration.sql <<'FIXTURE_EOF'
ALTER TABLE demo ADD COLUMN IF NOT EXISTS note text;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/tests/demo-contract/prisma/migrations && cat > tools/arch/fixtures/migration-pairs/tests/demo-contract/prisma/migrations/migration_lock.toml <<'FIXTURE_EOF'
provider = "postgresql"
FIXTURE_EOF
mkdir -p tools/arch/fixtures/migration-pairs/tests/demo-contract/prisma/migrations/20261002000200_seed_demo && cat > tools/arch/fixtures/migration-pairs/tests/demo-contract/prisma/migrations/20261002000200_seed_demo/migration.sql <<'FIXTURE_EOF'
INSERT INTO demo (id) VALUES ('fixed-1') ON CONFLICT DO NOTHING;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/probe-mailbox-no-imap/services/mail/src/adapters/outbound/imap && cat > tools/arch/fixtures/probe-mailbox-no-imap/services/mail/src/adapters/outbound/imap/folder-sweep.ts <<'FIXTURE_EOF'
import { ImapFlow } from 'imapflow';
export const second = (o: never) => new ImapFlow(o);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/probe-mailbox-no-imap/services/mail/src/adapters/outbound/imap && cat > tools/arch/fixtures/probe-mailbox-no-imap/services/mail/src/adapters/outbound/imap/imap-session.adapter.ts <<'FIXTURE_EOF'
import { ImapFlow } from 'imapflow';
export const open = (o: never) => new ImapFlow(o);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/adapters/inbound/bus && cat > tools/arch/fixtures/config-and-ports/services/demo/src/adapters/inbound/bus/notify.handler.ts <<'FIXTURE_EOF'
import { NotifyAdapter } from '../../outbound/http/notify.adapter';
export const handle = (text: string) => new NotifyAdapter('https://notify.example.com').notify(text);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http && cat > tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http/env-reader.ts <<'FIXTURE_EOF'
export const a = process.env['DEMO_A'];
export const b = process['env'];
const { env } = process;
export const c = env;
export const d = globalThis.process.env.DEMO_D;
// process.env in a comment is not a read, and neither is this string:
export const e = 'read process.env only in config.ts';
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http && cat > tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http/notify.adapter.spec.ts <<'FIXTURE_EOF'
import { NotifyAdapter } from './notify.adapter';
export const inTests = [new NotifyAdapter(process.env['NOTIFY_URL'] ?? 'http://127.0.0.1:1')];
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http && cat > tools/arch/fixtures/config-and-ports/services/demo/src/adapters/outbound/http/notify.adapter.ts <<'FIXTURE_EOF'
import type { Notifier } from '../../../application/ports/notifier.port';
export class NotifyAdapter implements Notifier {
  constructor(private readonly base: string) {}
  static forLoopback(): NotifyAdapter { return new NotifyAdapter('http://127.0.0.1:1'); }
  notify(text: string): Promise<void> { return Promise.resolve(void [this.base, text]); }
}
export class NotifyError extends Error {}
export const fail = (): never => { throw new NotifyError('notify failed'); };
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/application/ports && cat > tools/arch/fixtures/config-and-ports/services/demo/src/application/ports/helpers.port.ts <<'FIXTURE_EOF'
import type { Notifier } from './notifier.port';
export function silence(n: Notifier): Notifier { return n; }
export const DEFAULTS = { retries: 3 };
export const HOOKS = { onSend: (text: string) => text.length } as const;
export class NullNotifier implements Notifier { notify(): Promise<void> { return Promise.resolve(); } }
export { NotifyAdapter } from '../../adapters/outbound/http/notify.adapter';
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/application/ports && cat > tools/arch/fixtures/config-and-ports/services/demo/src/application/ports/index.ts <<'FIXTURE_EOF'
export * from './notifier.port';
export type * from './helpers.port';
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/application/ports && cat > tools/arch/fixtures/config-and-ports/services/demo/src/application/ports/notifier.port.ts <<'FIXTURE_EOF'
import type { Clock } from '@jeeta/kernel';
export type { Clock } from '@jeeta/kernel';
export interface Notifier { notify(text: string): Promise<void> }
export type NotifierFactory = (clock: Clock) => Notifier;
export const NOTIFY_LIMITS = { maxTextLength: 2000, kinds: ['info', 'alert'] } as const;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/composition && cat > tools/arch/fixtures/config-and-ports/services/demo/src/composition/config.ts <<'FIXTURE_EOF'
export const DemoEnvSchema = { parse: (env: Record<string, string | undefined>) => env };
export const readDemoConfig = (env: Record<string, string | undefined> = process.env) => DemoEnvSchema.parse(env);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/config-and-ports/services/demo/src/composition && cat > tools/arch/fixtures/config-and-ports/services/demo/src/composition/main.ts <<'FIXTURE_EOF'
import { NotifyAdapter } from '../adapters/outbound/http/notify.adapter';
export const notifier = new NotifyAdapter('https://notify.example.com');
export const port = process.env['HTTP_PORT'];
FIXTURE_EOF
```

`v2/tools/arch/single-import-sites.arch.spec.ts`:

```ts
// Spec §13.2 rule 5: child_process, nodemailer, imapflow, mailparser, the Anthropic SDK, WebdriverIO, the NATS client
// and the adapter libraries are imported from one adapter per service (contracts §3.9 "Single import sites").
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkSingleImportSites } from './src/rules/import-sites';

describe('single import sites (spec §13.2 rule 5)', () => {
  it('the detector names every import outside its allowed adapter, require() and import() included, and skips tests', () => {
    let message = '';
    try {
      checkSingleImportSites(fixture('single-import-sites'));
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/mail\/src\/adapters\/outbound\/http\/notify\.adapter\.ts:1 imports 'nodemailer'/);
    expect(message).toMatch(/conversation\/src\/adapters\/inbound\/bus\/turn\.handler\.ts:1 imports '@jeeta\/bus-nats'/);
    expect(message).toMatch(/phone\/src\/application\/flows\/reboot\.flow\.ts:1 imports 'child_process'/);
    expect(message).toMatch(/agent\/src\/application\/use-cases\/run\.ts:1 imports '@anthropic-ai\/sdk'/);
    expect(message).toMatch(/mail\/src\/adapters\/inbound\/bus\/raw-mail\.handler\.ts:1 imports 'mailparser'/);
    expect(message).not.toMatch(/smtp\.adapter\.ts|wiring\.ts|adb\.adapter\.ts|smtp\.contract\.spec\.ts|mailparser\.parser\.ts|global-setup\.ts|stack\.ts/);
  });

  it('v2 holds the rule', () => {
    expect(() => checkSingleImportSites(V2_ROOT, EXEMPTIONS.singleImportSites)).not.toThrow();
  });
});
```

`v2/tools/arch/tenant-scope.arch.spec.ts`:

```ts
// Spec §13.2 rule 6 / §11.1: every tenant query carries tenantId (contracts §1.3).
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkTenantScope } from './src/rules/persistence';

describe('tenant scope (spec §13.2 rule 6)', () => {
  it('the detector names the unscoped delegate call and the unscoped raw SQL, not the scoped call or a model without tenantId', () => {
    let message = '';
    try {
      checkTenantScope(fixture('tenant-scope'));
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/turn\.pg\.ts:3 has no tenantId: export const leaky/);
    expect(message).toMatch(/turn\.pg\.ts:5 has no tenantId: export const rawLeak/);
    expect(message).not.toMatch(/turn\.pg\.ts:(2|4) /);
  });

  it('v2 holds the rule', () => {
    expect(() => checkTenantScope(V2_ROOT, EXEMPTIONS.tenantScope)).not.toThrow();
  });
});
```

`v2/tools/arch/migration-pairs.arch.spec.ts`:

```ts
// Spec §13.2 rule 7 / §11.2 gate 1: both halves in every migration directory.
import { V2_ROOT, fixture } from './src/layout';
import { checkMigrationPairs } from './src/rules/persistence';

describe('migration pairs (spec §13.2 rule 7)', () => {
  it('the detector names every migration without down.sql — in a service and in a test package — and only those', () => {
    expect(() => checkMigrationPairs(fixture('migration-pairs'))).toThrow(/services\/demo\/prisma\/migrations:\n {2}20261002000100_add_note: MISSING down\.sql/);
    expect(() => checkMigrationPairs(fixture('migration-pairs'))).toThrow(/tests\/demo-contract\/prisma\/migrations:\n {2}20261002000200_seed_demo: MISSING down\.sql/);
    expect(() => checkMigrationPairs(fixture('migration-pairs'))).not.toThrow(/20261002000000_baseline/);
  });

  it('v2 holds the rule, and the plan-01b template is among the packages checked', () => {
    expect(checkMigrationPairs(V2_ROOT)).toBeGreaterThanOrEqual(1);
  });
});
```

`v2/tools/arch/probe-mailbox-no-imap.arch.spec.ts`:

```ts
// Spec §13.2 rule 12 / §7.2: mail opens no IMAP session for a PROBE mailbox. Static half: an IMAP session is
// constructed in one file only, where plan 06 guards it (its component test probe-mailbox-no-imap.component.spec.ts
// proves the runtime half).
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkProbeMailboxNoImap } from './src/rules/mail';

describe('one IMAP session factory in mail (spec §13.2 rule 12)', () => {
  it('the detector names a second `new ImapFlow(` in the mail service', () => {
    expect(() => checkProbeMailboxNoImap(fixture('probe-mailbox-no-imap'))).toThrow(/folder-sweep\.ts:2 export const second/);
    expect(() => checkProbeMailboxNoImap(fixture('probe-mailbox-no-imap'))).not.toThrow(/imap-session\.adapter\.ts:/);
  });

  it('v2 holds the rule', () => {
    expect(() => checkProbeMailboxNoImap(V2_ROOT, EXEMPTIONS.probeMailboxNoImap)).not.toThrow();
  });
});
```

`v2/tools/arch/config-and-ports.arch.spec.ts`:

```ts
// Spec §13.2 rule 14 / §6.1: process.env is read only in composition/config.ts; a port is an interface in
// application/ports/, and an adapter is bound only in composition/.
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { assertEnvReadOnlyInConfig, assertPortsAreTypes } from './src/rules/composition';

const messageOf = (f: () => void): string => {
  try {
    f();
  } catch (e) {
    return (e as Error).message;
  }
  return '';
};

describe('env only in config.ts, ports are types, wiring only in composition (spec §13.2 rule 14)', () => {
  it('the env detector names every read outside composition/config.ts — process["env"], globalThis and destructuring included', () => {
    const message = messageOf(() => assertEnvReadOnlyInConfig(fixture('config-and-ports')));
    for (const line of [1, 2, 3, 5]) expect(message).toMatch(new RegExp(`adapters/outbound/http/env-reader\\.ts:${line} `));
    expect(message).toMatch(/composition\/main\.ts:3 export const port = process\.env/);
    expect(message).not.toMatch(/env-reader\.ts:(4|6|7) |config\.ts:\d|notify\.adapter\.spec\.ts/);
  });

  it('the ports detector names every value a port file exports and every adapter constructed outside composition/', () => {
    const message = messageOf(() => assertPortsAreTypes(fixture('config-and-ports')));
    for (const line of [2, 3, 4, 5, 6]) expect(message).toMatch(new RegExp(`application/ports/helpers\\.port\\.ts:${line} `));
    expect(message).toMatch(/adapters\/inbound\/bus\/notify\.handler\.ts:2 export const handle/);
    expect(message).not.toMatch(/notifier\.port\.ts|ports\/index\.ts|helpers\.port\.ts:1 |composition\/main\.ts|notify\.adapter\.ts:|notify\.adapter\.spec\.ts/);
  });

  it('v2 holds the rule', () => {
    expect(() => assertEnvReadOnlyInConfig(V2_ROOT, EXEMPTIONS.envReadOnlyInConfig)).not.toThrow();
    expect(() => assertPortsAreTypes(V2_ROOT, EXEMPTIONS.portsAreTypes)).not.toThrow();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm arch:test`
Expected: the five new suites FAIL with `Cannot find module './src/exemptions'` (and `./src/rules/…`); the two core suites of Task 11 still pass.

- [ ] **Step 3: Implement**

`v2/tools/arch/src/exemptions.ts`:

```ts
// The one list of exemptions of the architecture rules (spec §13.2: "muafiyetler sayıyla sabitlenir (v1 tekniği);
// muafiyet listesi boş başlar"; contracts §3.9: empty at launch). An entry names a file (absolute, join(V2_ROOT, …)),
// a pattern for what it silences there, the exact number of sites and a reason somebody else can read.
import type { PinnedExemption } from '@jeeta/test-kit';

export const EXEMPTIONS: Readonly<
  Record<
    | 'tenantScope' | 'sendTap' | 'noTransportBranching' | 'consoleSafeLinks' | 'probeMailboxNoImap' | 'testData' | 'noSkip'
    | 'envReadOnlyInConfig' | 'portsAreTypes',
    readonly PinnedExemption[]
  >
  & { singleImportSites: Readonly<Record<string, readonly PinnedExemption[]>> }
> = {
  /** Keyed by the ImportSiteRow name of src/rules/import-sites.ts. */
  singleImportSites: {},
  tenantScope: [],
  sendTap: [],
  noTransportBranching: [],
  consoleSafeLinks: [],
  probeMailboxNoImap: [],
  testData: [],
  noSkip: [],
  envReadOnlyInConfig: [],
  portsAreTypes: [],
};

/** Raising this number is a reviewed decision, made in the same commit as the entry: the count is the audit. */
export const EXEMPTION_TOTAL = 0;
```

`v2/tools/arch/src/rules/import-sites.ts`:

```ts
// Spec §13.2 rule 5: child_process, nodemailer, imapflow, the Anthropic SDK, WebdriverIO, the NATS client (and the
// adapter libraries of contracts §3) are imported from one place per service. The table is contracts §3.9 "Single
// import sites" with plan 01a's A5 (the test kit's docker helpers, tools/browser-smoke), this plan's tools/arch row,
// plan 04's tools/console-e2e/e2e and plan 09's tools/email-e2e/src (they spawn the built stack), and plan 06's
// mailparser row.
import { join } from 'node:path';
import { assertSingleImportSite, type PinnedExemption } from '@jeeta/test-kit';
import { existing } from '../layout';

export interface ImportSiteRow { name: string; module: RegExp; roots: readonly string[]; allowed: readonly string[] }

export const importSiteRows = (base: string): ImportSiteRow[] => {
  const all = existing(join(base, 'libs'), join(base, 'services'), join(base, 'tools'), join(base, 'console'));
  const services = existing(join(base, 'services'));
  const at = (...p: string[]): string[] => p.map((x) => join(base, x));
  return [
    { name: 'nats-client', module: /^@nats-io\//, roots: all, allowed: at('libs/bus-nats') },
    { name: 'bus-nats', module: /^@jeeta\/bus-nats$/, roots: services, allowed: at('services/*/src/composition') },
    { name: 'persistence-pg', module: /^@jeeta\/persistence-pg$/, roots: services, allowed: at('services/*/src/adapters/outbound/persistence', 'services/*/src/composition') },
    { name: 'auth-client', module: /^@jeeta\/auth-client$/, roots: services, allowed: at('services/gateway/src/adapters', 'services/gateway/src/composition') },
    {
      name: 'child_process', module: /^(node:)?child_process$/, roots: all,
      allowed: at('services/phone/src/adapters/outbound/adb', 'services/phone/src/adapters/outbound/host', 'libs/persistence-pg', 'libs/platform',
        'libs/test-kit/src/docker.ts', 'tools/browser-smoke/src', 'tools/arch/src', 'tools/console-e2e/e2e', 'tools/email-e2e/src'),
    },
    { name: 'nodemailer', module: /^nodemailer(\/|$)/, roots: all, allowed: at('services/mail/src/adapters/outbound/smtp', 'services/monitor/src/adapters/outbound/mail-client', 'libs/test-kit') },
    { name: 'imapflow', module: /^imapflow(\/|$)/, roots: all, allowed: at('services/mail/src/adapters/outbound/imap', 'services/monitor/src/adapters/outbound/mail-client', 'libs/test-kit') },
    { name: 'mailparser', module: /^mailparser(\/|$)/, roots: all, allowed: at('services/mail/src/adapters/outbound/parser') },
    { name: 'anthropic-sdk', module: /^@anthropic-ai\/sdk(\/|$)/, roots: all, allowed: at('services/agent/src/adapters/outbound/anthropic') },
    { name: 'webdriverio', module: /^webdriverio(\/|$)/, roots: all, allowed: at('services/phone/src/adapters/outbound/appium') },
    { name: 'image-codecs', module: /^(pngjs|jpeg-js)(\/|$)/, roots: all, allowed: at('services/phone/src/adapters/outbound/evidence') },
  ];
};

/** Every row; exemptions are keyed by row name (EXEMPTIONS.singleImportSites). */
export function checkSingleImportSites(base: string, exemptions: Readonly<Record<string, readonly PinnedExemption[]>> = {}): void {
  const problems: string[] = [];
  for (const row of importSiteRows(base)) {
    try {
      assertSingleImportSite({ roots: row.roots, moduleRe: row.module, allowedDirs: row.allowed, exemptions: exemptions[row.name] ?? [] });
    } catch (e) {
      problems.push((e as Error).message);
    }
  }
  if (problems.length > 0) throw new Error(problems.join('\n'));
}
```

`v2/tools/arch/src/rules/persistence.ts`:

```ts
// Spec §13.2 rule 6 (every tenant query carries tenantId, §11.1), for every service under <base>/services, and rule 7
// (both halves in every migration directory, §11.2), for every workspace package that has prisma/migrations — a
// service, or a test package such as plan 01b's tests/* with its own migrations.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { assertMigrationPairs, assertTenantScopedQueries, tenantDelegatesOf, type PinnedExemption } from '@jeeta/test-kit';
import { serviceDirs } from '../layout';

/** Returns how many services were checked (those with prisma/schema.prisma and a persistence adapter directory). */
export function checkTenantScope(base: string, exemptions: readonly PinnedExemption[] = []): number {
  let checked = 0;
  for (const svc of serviceDirs(base)) {
    const schema = join(base, 'services', svc, 'prisma', 'schema.prisma');
    const root = join(base, 'services', svc, 'src', 'adapters', 'outbound', 'persistence');
    if (!existsSync(schema) || !existsSync(root)) continue;
    assertTenantScopedQueries({ root, delegates: tenantDelegatesOf(readFileSync(schema, 'utf8')), exemptions });
    checked += 1;
  }
  return checked;
}

/** The workspace package directories (pnpm-workspace.yaml globs) that can hold a prisma/ directory. */
const PACKAGE_PARENTS = ['libs', 'services', 'tests', 'tools', 'deploy'] as const;

/** Returns how many migration directories were checked; every offender of every package is named at once. */
export function checkMigrationPairs(base: string): number {
  let checked = 0;
  const problems: string[] = [];
  for (const parent of PACKAGE_PARENTS) {
    const root = join(base, parent);
    if (!existsSync(root)) continue;
    for (const pkg of readdirSync(root, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort()) {
      const dir = join(root, pkg, 'prisma', 'migrations');
      if (!existsSync(dir)) continue;
      checked += 1;
      try {
        assertMigrationPairs(dir);
      } catch (e) {
        problems.push((e as Error).message);
      }
    }
  }
  if (problems.length > 0) throw new Error(problems.join('\n'));
  return checked;
}
```

`v2/tools/arch/src/rules/mail.ts`:

```ts
// Spec §13.2 rule 12 / §7.2: mail opens no IMAP session for a PROBE mailbox. The static half: an IMAP session is
// constructed in one file only, where plan 06 puts the PROBE-role guard (its component test
// probe-mailbox-no-imap.component.spec.ts proves the run-time half).
import { join, relative } from 'node:path';
import { assertNoPattern, type PinnedExemption } from '@jeeta/test-kit';
import { codeFiles, posix } from '../layout';

export const IMAP_SESSION_FILE = 'services/mail/src/adapters/outbound/imap/imap-session.adapter.ts';

export function checkProbeMailboxNoImap(base: string, exemptions: readonly PinnedExemption[] = []): void {
  assertNoPattern({
    files: codeFiles(join(base, 'services', 'mail', 'src')).filter((f) => posix(relative(base, f)) !== IMAP_SESSION_FILE),
    patterns: [/\bnew\s+ImapFlow\s*\(/],
    reason: `only ${IMAP_SESSION_FILE} opens an IMAP session, so the PROBE-mailbox guard has one place to live (spec §13.2 rule 12)`,
    exemptions,
  });
}
```

`v2/tools/arch/src/rules/composition.ts`:

```ts
// Spec §13.2 rule 14 and §6.1: "process.env yalnız composition/config.ts (ve @jeeta/platform'un ortam yükleyicisi)
// içinde okunur; portlar application/ports/ altında arayüzdür" — and "bağlama yalnız composition/ içinde yapılır".
// Two detectors over every services/<svc>/src (production files only; test files and test data are not scanned):
//   assertEnvReadOnlyInConfig — `process.env`, `process['env']`, `globalThis.process.env` and `const { env } = process`
//     appear only in services/<svc>/src/composition/config.ts. @jeeta/platform's loadConfig (and its systemd notifier)
//     read the environment inside libs/platform, which is not service code; calling loadConfig is not a read.
//   assertPortsAreTypes — a file under services/<svc>/src/application/ports/ declares only interfaces and types,
//     re-exports (type-only, or relative within ports/) and `const` data marked `as const` that holds no function; and
//     an adapter class (a class under src/adapters/ with an `implements` clause) is constructed only in src/composition/
//     (or by itself, in the file that declares it: a static factory is not wiring).
// Both are AST scans (TypeScript parser), so a word inside a string or a comment is never a finding.
import { readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import ts from 'typescript';
import { applyExemptions, type PinnedExemption, type Site } from '@jeeta/test-kit';
import { codeFiles, posix, serviceDirs } from '../layout';

const parse = (file: string): ts.SourceFile =>
  ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true, file.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);

const siteAt = (sf: ts.SourceFile, node: ts.Node): Site => {
  const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
  return { file: sf.fileName, line, text: sf.text.split('\n')[line - 1] ?? '' };
};

/** Production code of services/<svc>/src/<sub>: no *.spec.ts / *.test.ts(x), nothing under test/, fixtures/, __fixtures__/. */
const serviceCode = (base: string, svc: string, ...sub: string[]): string[] =>
  codeFiles(join(base, 'services', svc, 'src', ...sub)).filter((f) => !/\/(test|fixtures|__fixtures__)\//.test(`/${posix(relative(base, f))}`));

const fail = (title: string, base: string, sites: readonly Site[], exemptions: readonly PinnedExemption[]): void => {
  const problems = applyExemptions(sites, exemptions, (s) => `${posix(relative(base, s.file))}:${s.line} ${s.text.trim().slice(0, 160)}`);
  if (problems.length > 0) throw new Error(`${title}\n  ${problems.join('\n  ')}`);
};

/** `process` or `globalThis.process`. */
const isProcess = (e: ts.Expression): boolean =>
  (ts.isIdentifier(e) && e.text === 'process')
  || (ts.isPropertyAccessExpression(e) && e.name.text === 'process' && ts.isIdentifier(e.expression) && e.expression.text === 'globalThis');

/** Every read of the environment in one file: process.env, process?.env, process['env'], globalThis.process.env and a
 *  destructuring `{ env } = process`. */
export function envReads(file: string): Site[] {
  const sf = parse(file);
  const out: Site[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isPropertyAccessExpression(node) && node.name.text === 'env' && isProcess(node.expression)) out.push(siteAt(sf, node));
    else if (ts.isElementAccessExpression(node) && isProcess(node.expression)
      && ts.isStringLiteralLike(node.argumentExpression) && node.argumentExpression.text === 'env') out.push(siteAt(sf, node));
    else if (ts.isVariableDeclaration(node) && node.initializer !== undefined && isProcess(node.initializer) && ts.isObjectBindingPattern(node.name)
      && node.name.elements.some((el) => (el.propertyName ?? el.name).getText(sf) === 'env')) out.push(siteAt(sf, node));
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return out;
}

/** The one file of a service that may read the environment (spec §6.1, contracts §6.0(a)). */
export const CONFIG_FILE_RE = /^services\/[^/]+\/src\/composition\/config\.ts$/;

/** Rule 14, env half: fails naming every read of the environment outside services/<svc>/src/composition/config.ts. */
export function assertEnvReadOnlyInConfig(base: string, exemptions: readonly PinnedExemption[] = []): void {
  const sites = serviceDirs(base)
    .flatMap((svc) => serviceCode(base, svc))
    .filter((f) => !CONFIG_FILE_RE.test(posix(relative(base, f))))
    .flatMap(envReads);
  fail('process.env is read only in services/<svc>/src/composition/config.ts (spec §13.2 rule 14, §6.1):', base, sites, exemptions);
}

const isAsConst = (e: ts.Expression): boolean => {
  const inner = ts.isSatisfiesExpression(e) ? e.expression : e;
  return ts.isAsExpression(inner) && ts.isTypeReferenceNode(inner.type) && inner.type.typeName.getText() === 'const';
};

/** True when the expression holds a function, a class, or computes something (call, `new`). */
const holdsCode = (e: ts.Node): boolean => {
  let found = false;
  const visit = (n: ts.Node): void => {
    if (ts.isArrowFunction(n) || ts.isFunctionExpression(n) || ts.isClassExpression(n) || ts.isMethodDeclaration(n)
      || ts.isGetAccessorDeclaration(n) || ts.isSetAccessorDeclaration(n) || ts.isCallExpression(n) || ts.isNewExpression(n)) found = true;
    else ts.forEachChild(n, visit);
  };
  visit(e);
  return found;
};

const typeOnlyExport = (st: ts.ExportDeclaration): boolean =>
  st.isTypeOnly
  || (st.exportClause !== undefined && ts.isNamedExports(st.exportClause) && st.exportClause.elements.length > 0
    && st.exportClause.elements.every((el) => el.isTypeOnly));

/** A top-level statement a port file may hold: imports, interfaces, types, type-only or relative (within ports/)
 *  re-exports, and `const` data marked `as const` that holds no function. */
export function isPortStatement(st: ts.Statement): boolean {
  if (ts.isImportDeclaration(st) || ts.isInterfaceDeclaration(st) || ts.isTypeAliasDeclaration(st) || ts.isEmptyStatement(st)) return true;
  if (ts.isExportDeclaration(st)) {
    const spec = st.moduleSpecifier !== undefined && ts.isStringLiteral(st.moduleSpecifier) ? st.moduleSpecifier.text : null;
    return typeOnlyExport(st) || (spec !== null && spec.startsWith('./'));
  }
  if (ts.isVariableStatement(st)) {
    return (st.declarationList.flags & ts.NodeFlags.Const) !== 0
      && st.declarationList.declarations.every((d) => d.initializer !== undefined && isAsConst(d.initializer) && !holdsCode(d.initializer));
  }
  return false;
}

/** The classes of a service's src/adapters/** that implement something (a port), with the file that declares each. */
function adapterClasses(base: string, svc: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const file of serviceCode(base, svc, 'adapters')) {
    for (const st of parse(file).statements) {
      if (ts.isClassDeclaration(st) && st.name !== undefined
        && (st.heritageClauses ?? []).some((h) => h.token === ts.SyntaxKind.ImplementsKeyword)) out.set(st.name.text, file);
    }
  }
  return out;
}

/** Rule 14, ports half: fails naming every statement of an application/ports/ file that is not a type or `as const`
 *  data, and every `new <Adapter>(` outside src/composition/ (except in the adapter's own file). */
export function assertPortsAreTypes(base: string, exemptions: readonly PinnedExemption[] = []): void {
  const sites: Site[] = [];
  for (const svc of serviceDirs(base)) {
    const src = join(base, 'services', svc, 'src');
    for (const file of serviceCode(base, svc, 'application', 'ports')) {
      const sf = parse(file);
      for (const st of sf.statements) if (!isPortStatement(st)) sites.push(siteAt(sf, st));
    }
    const adapters = adapterClasses(base, svc);
    if (adapters.size === 0) continue;
    for (const file of serviceCode(base, svc).filter((f) => !posix(relative(src, f)).startsWith('composition/'))) {
      const sf = parse(file);
      const visit = (node: ts.Node): void => {
        if (ts.isNewExpression(node) && ts.isIdentifier(node.expression)) {
          const declaredIn = adapters.get(node.expression.text);
          if (declaredIn !== undefined && declaredIn !== file) sites.push(siteAt(sf, node));
        }
        ts.forEachChild(node, visit);
      };
      visit(sf);
    }
  }
  fail('a port is a TypeScript interface in application/ports/, and an adapter is bound only in composition/ (spec §13.2 rule 14, §6.1):', base, sites, exemptions);
}
```

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm arch:test
pnpm typecheck && pnpm lint && pnpm arch
```

Expected: `Test Suites: 7 passed, 7 total`, `Tests: 20 passed, 20 total`; the gates silent or `✔ no dependency violations found (…)`. The `v2 holds the rule` cases run on the real tree: `checkMigrationPairs(V2_ROOT)` counts plan 01b's `services/hello` (≥ 1; its test packages under `tests/` with their own migrations count too), and `services/hello` passes rules 5, 6 and 14 (its environment is read in `src/composition/config.ts` only, `src/application/ports/greeting-repository.port.ts` is an interface, its adapters are constructed in `src/composition/`). If the template fails one of them, it breaks the spec — fix the template in this task (with its own test) and say so in the commit message; never add an exemption for it.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tools/arch
git commit -m "feat(v2-arch): detectors for single import sites, tenant scope, migration pairs, the IMAP session factory, env reads and port files"
cd v2
```


### Task 13: Detectors for rules 8, 9 and 11 — one Send tap, no transport branching, safe console links

Spec §13.2 rule 8 ("Telefonda Gönder'e basabilen kod yolu tek dosyadır; cihazı değiştiren her çağrı kira jetonu alır"; §7.5 "Çit jetonunu adaptör denetler"), rule 9 ("Çekirdek, kanal transport değerine göre dallanmaz; yalnız yeteneklere göre"; §7.3) and rule 11 ("Konsolda tur verisinden ham href kurulmaz; dangerouslySetInnerHTML yoktur"; §7.8 `SafeLink`); contracts §3.9 rows 8, 9, 11 with X10. The phone service (plans 05, 11), the conversation service (plan 07) and the console (plan 04) do not exist yet: each detector is proven on its fixture now and holds on the real tree trivially until its subject appears — then it holds for real, with no further change. Rule 8's guard half needs no service: it reads the device ports in `@jeeta/contracts` (Review Focus 3).

**Files:**
- Create: `v2/tools/arch/src/rules/phone.ts`, `src/rules/conversation.ts`, `src/rules/console.ts`
- Create (fixtures): `v2/tools/arch/fixtures/phone-send-tap/**`, `fixtures/no-transport-branching/**`, `fixtures/console-safe-links/**`
- Test: `v2/tools/arch/phone-send-tap.arch.spec.ts`, `no-transport-branching.arch.spec.ts`, `console-safe-links.arch.spec.ts`

**Interfaces:**
- Consumes: `assertNoPattern`, `PinnedExemption` (Task 6); `typescript` (`createSourceFile`, `isInterfaceDeclaration`, `isMethodSignature`); `libs/contracts/src/ports/device.ts` (plan 01a, generated from contracts §6.5(e)); Task 11's layout helpers; Task 12's `EXEMPTIONS`.
- Produces: `SEND_TAP_FILE = 'services/phone/src/adapters/outbound/apps/send-tap.ts'`, `checkSendTap(base, exemptions?): void`, `unguardedMethods(file: string, iface: string): string[]`, `UNGUARDED_DEVICE_METHODS`, `checkDeviceGuards(deviceTs: string): void`; `TRANSPORT_BRANCH_PATTERNS: readonly RegExp[]`, `checkNoTransportBranching(base, exemptions?): void`; `SAFE_LINK_FILE = 'console/src/components/SafeLink.tsx'`, `checkConsoleSafeLinks(base, exemptions?): number`.

- [ ] **Step 1: Write the fixtures and the failing tests**

The fixtures, written from `v2/` (`device-with-unguarded-swipe.ts` is the device ports with one extra mutating method that takes no guard; the console fixture's `SafeLink.tsx` is the one place an `href={…}` may stand):

```bash
mkdir -p tools/arch/fixtures/phone-send-tap && cat > tools/arch/fixtures/phone-send-tap/device-with-unguarded-swipe.ts <<'FIXTURE_EOF'
export interface LeaseGuard { readonly token: string }
export interface AdbPort {
  serverVersion(timeoutMs: number): Promise<void>;
  listDevices(timeoutMs: number): Promise<void>;
  execOut(call: unknown, guard: LeaseGuard | null): Promise<void>;
  reconnect(serial: string, timeoutMs: number): Promise<void>;
  reboot(serial: string, timeoutMs: number, guard: LeaseGuard): Promise<void>;
  forceStop(serial: string, pkg: string, guard: LeaseGuard): Promise<void>;
}
export interface UiDriver {
  readonly backend: string;
  ensureSession(serial: string): Promise<void>;
  endSession(): Promise<void>;
  pageSource(): Promise<string>;
  find(chain: unknown, opts: { timeoutMs: number }): Promise<unknown>;
  setText(el: unknown, text: string, guard: LeaseGuard): Promise<void>;
  readText(el: unknown): Promise<string>;
  tap(el: unknown, guard: LeaseGuard): Promise<void>;
  swipe(el: unknown, dx: number): Promise<void>;
  screenshotPng(): Promise<Uint8Array>;
}
FIXTURE_EOF
mkdir -p tools/arch/fixtures/phone-send-tap/services/phone/src/adapters/outbound/apps && cat > tools/arch/fixtures/phone-send-tap/services/phone/src/adapters/outbound/apps/send-tap.ts <<'FIXTURE_EOF'
import { SEND_BUTTON_W4B } from '../../../domain/apps/com.example.chat/selectors';
export function sendTap(): string { return SEND_BUTTON_W4B; }
FIXTURE_EOF
mkdir -p tools/arch/fixtures/phone-send-tap/services/phone/src/application/flows/com.example.chat && cat > tools/arch/fixtures/phone-send-tap/services/phone/src/application/flows/com.example.chat/reply.flow.ts <<'FIXTURE_EOF'
import { sendTap } from '../../../adapters/outbound/apps/send-tap';
export const flow = () => sendTap();
FIXTURE_EOF
mkdir -p tools/arch/fixtures/phone-send-tap/services/phone/src/application/flows/com.example.chat && cat > tools/arch/fixtures/phone-send-tap/services/phone/src/application/flows/com.example.chat/shortcut.flow.ts <<'FIXTURE_EOF'
import { SEND_BUTTON_W4B } from '../../../domain/apps/com.example.chat/selectors';
export const tapItMyself = SEND_BUTTON_W4B;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/phone-send-tap/services/phone/src/domain/apps/com.example.chat && cat > tools/arch/fixtures/phone-send-tap/services/phone/src/domain/apps/com.example.chat/selectors.ts <<'FIXTURE_EOF'
export const SEND_BUTTON_W4B = 'com.example.chat:id/send';
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-transport-branching/services/conversation/src/application/use-cases && cat > tools/arch/fixtures/no-transport-branching/services/conversation/src/application/use-cases/clean.use-case.ts <<'FIXTURE_EOF'
type Caps = { echoes: boolean };
export const usesCapabilities = (c: Caps) => (c.echoes ? 'echo' : 'none');
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-transport-branching/services/conversation/src/domain/policy && cat > tools/arch/fixtures/no-transport-branching/services/conversation/src/domain/policy/route-by-transport.ts <<'FIXTURE_EOF'
type Account = { transport: string; capabilities: { canInitiate: boolean } };
export const a = (x: Account) => x.transport === 'phone';
export const b = (x: Account) => 'smtp-imap' !== x.transport;
export function c(x: Account): number {
  switch (x.transport) {
    case 'phone': return 1;
    default: return 0;
  }
}
export const fine = (x: Account) => x.capabilities.canInitiate;
FIXTURE_EOF
mkdir -p tools/arch/fixtures/console-safe-links/console/src/components && cat > tools/arch/fixtures/console-safe-links/console/src/components/SafeLink.tsx <<'FIXTURE_EOF'
export function SafeLink(p: { to: string }) { return <a href={p.to}>link</a>; }
FIXTURE_EOF
mkdir -p tools/arch/fixtures/console-safe-links/console/src/pages && cat > tools/arch/fixtures/console-safe-links/console/src/pages/ThreadPane.tsx <<'FIXTURE_EOF'
export function ThreadPane(p: { url: string; html: string }) {
  return <div><a href={p.url}>x</a><div dangerouslySetInnerHTML={{ __html: p.html }} /></div>;
}
FIXTURE_EOF
```

`v2/tools/arch/phone-send-tap.arch.spec.ts`:

```ts
// Spec §13.2 rule 8: the code path that can tap "Send" is one file, and every device-mutating call takes the lease
// token (contracts §3.9 row 8, §6.5(e)).
import { join } from 'node:path';
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { UNGUARDED_DEVICE_METHODS, checkDeviceGuards, checkSendTap, unguardedMethods } from './src/rules/phone';

const DEVICE_PORTS = join(V2_ROOT, 'libs/contracts/src/ports/device.ts');

describe('one Send tap, guarded device calls (spec §13.2 rule 8)', () => {
  it('the detector names a sendTap( call and a Send selector used outside send-tap.ts', () => {
    let message = '';
    try {
      checkSendTap(fixture('phone-send-tap'));
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/reply\.flow\.ts:2 export const flow = \(\) => sendTap\(\);/);
    expect(message).toMatch(/shortcut\.flow\.ts:1 import \{ SEND_BUTTON_W4B \}/);
    expect(message).toMatch(/shortcut\.flow\.ts:2 export const tapItMyself/);
    expect(message).not.toMatch(/send-tap\.ts:|selectors\.ts:/);
  });

  it('the guard detector refuses a device port with a mutating method that takes no LeaseGuard', () => {
    expect(unguardedMethods(join(fixture('phone-send-tap'), 'device-with-unguarded-swipe.ts'), 'UiDriver')).toContain('swipe');
    expect(() => checkDeviceGuards(join(fixture('phone-send-tap'), 'device-with-unguarded-swipe.ts'))).toThrow(/UiDriver: methods without a LeaseGuard parameter are \[.*swipe/);
  });

  it('v2 holds the rule: the contracts device ports and the phone service', () => {
    expect(unguardedMethods(DEVICE_PORTS, 'AdbPort')).toEqual([...UNGUARDED_DEVICE_METHODS.AdbPort]);
    expect(() => checkDeviceGuards(DEVICE_PORTS)).not.toThrow();
    expect(() => checkSendTap(V2_ROOT, EXEMPTIONS.sendTap)).not.toThrow();
  });
});
```

`v2/tools/arch/no-transport-branching.arch.spec.ts`:

```ts
// Spec §13.2 rule 9 / §7.3 "Kanal sözleşmesi": the conversation core branches on capabilities, never on transport.
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkNoTransportBranching } from './src/rules/conversation';

describe('no transport branching (spec §13.2 rule 9)', () => {
  it('the detector names a comparison either way round and a switch with its case', () => {
    let message = '';
    try {
      checkNoTransportBranching(fixture('no-transport-branching'));
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/route-by-transport\.ts:2 /);
    expect(message).toMatch(/route-by-transport\.ts:3 /);
    expect(message).toMatch(/route-by-transport\.ts:5 /);
    expect(message).toMatch(/route-by-transport\.ts:6 /);
    expect(message).not.toMatch(/route-by-transport\.ts:1[0-9] |clean\.use-case\.ts/);
  });

  it('v2 holds the rule', () => {
    expect(() => checkNoTransportBranching(V2_ROOT, EXEMPTIONS.noTransportBranching)).not.toThrow();
  });
});
```

`v2/tools/arch/console-safe-links.arch.spec.ts`:

```ts
// Spec §13.2 rule 11 / §7.8: no raw href built from turn data (only SafeLink), no dangerouslySetInnerHTML.
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkConsoleSafeLinks } from './src/rules/console';

describe('console safe links (spec §13.2 rule 11)', () => {
  it('the detector names a raw href and raw HTML outside SafeLink.tsx', () => {
    let message = '';
    try {
      checkConsoleSafeLinks(fixture('console-safe-links'));
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/ThreadPane\.tsx:2 .*href=\{p\.url\}/);
    expect(() => checkConsoleSafeLinks(join(fixture('console-safe-links'), 'none'))).not.toThrow();
  });

  it('v2 holds the rule, and once the console exists the scan is not empty', () => {
    const scanned = checkConsoleSafeLinks(V2_ROOT, EXEMPTIONS.consoleSafeLinks);
    if (existsSync(join(V2_ROOT, 'console', 'src'))) expect(scanned).toBeGreaterThan(0);
    else expect(scanned).toBe(0);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm arch:test`
Expected: the three new suites FAIL with `Cannot find module './src/rules/phone'`, `'./src/rules/conversation'` and `'./src/rules/console'`; the seven earlier suites pass.

- [ ] **Step 3: Implement**

`v2/tools/arch/src/rules/phone.ts`:

```ts
// Spec §13.2 rule 8: the code path that can tap "Send" is one file (contracts §9.3 "Send-tap boundary"), and every
// device-mutating call takes the lease token (contracts §6.5(e): LeaseGuard).
import { readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import ts from 'typescript';
import { assertNoPattern, type PinnedExemption } from '@jeeta/test-kit';
import { codeFiles, posix } from '../layout';

export const SEND_TAP_FILE = 'services/phone/src/adapters/outbound/apps/send-tap.ts';
/** Send selector constants are named SEND_BUTTON… and defined only in a driver's selectors.ts (Contract addition X10). */
const SELECTORS_FILE_RE = /^services\/phone\/src\/domain\/apps\/[^/]+\/selectors\.ts$/;

export function checkSendTap(base: string, exemptions: readonly PinnedExemption[] = []): void {
  const files = codeFiles(join(base, 'services', 'phone', 'src')).filter((f) => {
    const rel = posix(relative(base, f));
    return rel !== SEND_TAP_FILE && !SELECTORS_FILE_RE.test(rel);
  });
  assertNoPattern({
    files,
    patterns: [/\bsendTap\s*\(/, /\bSEND_BUTTON\w*/],
    reason: `only ${SEND_TAP_FILE} taps Send (spec §13.2 rule 8)`,
    exemptions,
  });
}

/** Methods of interface `iface` in `file` that have no parameter whose type mentions LeaseGuard, sorted. */
export function unguardedMethods(file: string, iface: string): string[] {
  const sf = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
  const decl = sf.statements.find((s): s is ts.InterfaceDeclaration => ts.isInterfaceDeclaration(s) && s.name.text === iface);
  if (decl === undefined) throw new Error(`interface ${iface} not found in ${file}`);
  return decl.members
    .filter((m): m is ts.MethodSignature => ts.isMethodSignature(m))
    .filter((m) => !m.parameters.some((p) => p.type !== undefined && /\bLeaseGuard\b/.test(p.type.getText(sf))))
    .map((m) => m.name.getText(sf))
    .sort();
}

/** The read-only device methods (contracts §6.5(e)): they change nothing on the device, so they take no guard. */
export const UNGUARDED_DEVICE_METHODS = {
  AdbPort: ['listDevices', 'reconnect', 'serverVersion'],
  UiDriver: ['endSession', 'ensureSession', 'find', 'pageSource', 'readText', 'screenshotPng'],
} as const;

export function checkDeviceGuards(deviceTs: string): void {
  for (const [iface, want] of Object.entries(UNGUARDED_DEVICE_METHODS)) {
    const got = unguardedMethods(deviceTs, iface);
    if (got.join() !== [...want].join()) {
      throw new Error(`${iface}: methods without a LeaseGuard parameter are [${got.join(', ')}], allowed [${want.join(', ')}] — a new device-mutating method must take the lease guard (spec §13.2 rule 8)`);
    }
  }
}
```

`v2/tools/arch/src/rules/conversation.ts` (both directions of a comparison, `switch (x.transport)` and a `case` on a transport literal; `x.capabilities.canInitiate` is what the core reads instead):

```ts
// Spec §13.2 rule 9 / §7.3 "Kanal sözleşmesi": the conversation core branches on channel capabilities, never on the
// `transport` value (contracts §3.9 row 9).
import { join } from 'node:path';
import { assertNoPattern, type PinnedExemption } from '@jeeta/test-kit';
import { codeFiles } from '../layout';

export const TRANSPORT_BRANCH_PATTERNS: readonly RegExp[] = [
  /\.transport\s*[!=]==/,
  /[!=]==\s*\w+(\.\w+)*\.transport\b/,
  /\bcase\s+['"](smtp-imap|phone|meta-cloud-api|meta-messaging)['"]/,
  /\bswitch\s*\([^)]*\btransport\s*\)/,
  /[!=]==\s*['"](smtp-imap|phone|meta-cloud-api|meta-messaging)['"]/,
  /['"](smtp-imap|phone|meta-cloud-api|meta-messaging)['"]\s*[!=]==/,
];

export function checkNoTransportBranching(base: string, exemptions: readonly PinnedExemption[] = []): void {
  const core = join(base, 'services', 'conversation', 'src');
  assertNoPattern({
    files: [...codeFiles(join(core, 'domain')), ...codeFiles(join(core, 'application'))],
    patterns: TRANSPORT_BRANCH_PATTERNS,
    reason: 'the conversation core branches on capabilities, never on transport (spec §13.2 rule 9)',
    exemptions,
  });
}
```

`v2/tools/arch/src/rules/console.ts`:

```ts
// Spec §13.2 rule 11 / §7.8: no raw href built from turn data (every data link goes through SafeLink) and no
// dangerouslySetInnerHTML anywhere in the console.
import { join, relative } from 'node:path';
import { assertNoPattern, type PinnedExemption } from '@jeeta/test-kit';
import { codeFiles, posix } from '../layout';

export const SAFE_LINK_FILE = 'console/src/components/SafeLink.tsx';

/** Returns how many .tsx files were scanned (0 while plan 04 has not created the console). */
export function checkConsoleSafeLinks(base: string, exemptions: readonly PinnedExemption[] = []): number {
  const files = codeFiles(join(base, 'console', 'src'), ['.tsx']);
  assertNoPattern({
    files: files.filter((f) => posix(relative(base, f)) !== SAFE_LINK_FILE),
    patterns: [/\bhref\s*=\s*\{/],
    reason: `links built from data go through ${SAFE_LINK_FILE} (spec §7.8, §13.2 rule 11)`,
    exemptions,
  });
  assertNoPattern({ files, patterns: [/\bdangerouslySetInnerHTML\b/], reason: 'no raw HTML in the console (spec §13.2 rule 11)', exemptions: [] });
  return files.length;
}
```

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm arch:test
pnpm typecheck && pnpm lint && pnpm arch
```

Expected: `Test Suites: 10 passed, 10 total`, `Tests: 27 passed, 27 total`; the gates silent or `✔ no dependency violations found (…)`. On the real tree: `unguardedMethods(libs/contracts/src/ports/device.ts, 'AdbPort')` is `['listDevices', 'reconnect', 'serverVersion']`, and with no `console/src` yet `checkConsoleSafeLinks(V2_ROOT)` scans 0 files (plan 04 makes it more; the spec then requires more than 0).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tools/arch
git commit -m "feat(v2-arch): detectors for the single Send tap, guarded device calls, transport branching and console links"
cd v2
```


### Task 14: Detectors for rules 10 and 13, the no-skip rule, and the exemption count

Spec §13.2 rule 10 (env schema ↔ compose/systemd template), rule 13 ("Depoda gerçek kişisel veri taşıyan test verisi yoktur (tarama)"; §10.6), §13.1 ("altyapı eksikse … başarısız olur, atlamaz") and the closing rule of §13.2 ("Her kuralın kendi algılayıcı testi vardır ve muafiyetler sayıyla sabitlenir; muafiyet listesi boş başlar"); contracts §3.9 rows 10 and 13 with X9, X11, X13. The rule-13 fixture is written to a temporary directory at run time — committing it would be the violation itself. Rule 10 never passes over a service in silence: a `SERVICE_NAMES` service whose `src/composition/config.ts` does not exist yet (its plan has not run) is printed as `SKIPPED (no config.ts): <svc>`, each service plan's verification shows its own name gone from that list, and `ARCH_ENV_PARITY_STRICT=1` — set by the architecture lane on a `jeeta2-*` tag ref (Task 15) — turns any skip into a failure (X15). The no-skip spec carries the permanent proof of Task 10's reporter: it runs Jest on a fixture project that skips and expects exit 1 (Review Focus 1, 4, 5).

**Files:**
- Create: `v2/tools/arch/src/rules/deploy.ts`, `src/rules/test-data.ts`
- Create (fixtures): `v2/tools/arch/fixtures/env-parity/**`, `fixtures/no-skip/**`, `fixtures/no-skip-runtime/**`
- Test: `v2/tools/arch/env-parity.arch.spec.ts`, `test-data-scan.arch.spec.ts`, `no-skip.arch.spec.ts`, `exemptions.arch.spec.ts`

**Interfaces:**
- Consumes: `assertEnvParity`, `assertNoPersonalData`, `testDataFiles`, `assertNoPattern`, `PinnedExemption` (Tasks 6, 8, 9); `SERVICE_NAMES` (`@jeeta/contracts`, §1.4); `runJest`, layout helpers (Task 11); `EXEMPTIONS`, `EXEMPTION_TOTAL` (Task 12).
- Produces: `checkEnvParity(base: string, opts?: { strict?: boolean }): { checked: string[]; skipped: string[] }` (`skipped` = the `SERVICE_NAMES` without `services/<svc>/src/composition/config.ts`, sorted, each printed `SKIPPED (no config.ts): <svc>`; `strict` defaults to `envParityStrict()`, i.e. `process.env['ARCH_ENV_PARITY_STRICT'] === '1'`, and a skip then throws), `envParityStrict(): boolean`; `checkTestData(base, allow?): number`; `SKIP_PATTERNS: readonly RegExp[]`, `checkNoSkips(base, exemptions?): number`; the detector catalog of `exemptions.arch.spec.ts` (spec §13.2 rule → its spec file).

- [ ] **Step 1: Write the fixtures and the failing tests**

The fixtures, written from `v2/` (the env-parity service `demo` has one key its template lacks and its template one key the schema dropped; the no-skip suites skip five ways (`.skip`, `.todo`, `xit`, `.only`, `.concurrent.skip`) and conditionally twice (`describe.skip` and `xdescribe` chosen at run time), next to a test whose text merely contains the word `fit`; the runtime fixture is a Jest project on the real `jest.base.cjs`):

```bash
mkdir -p tools/arch/fixtures/env-parity/deploy/compose && cat > tools/arch/fixtures/env-parity/deploy/compose/compose.yaml <<'FIXTURE_EOF'
services:
  demo:
    env_file: ../env/demo.env
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
FIXTURE_EOF
mkdir -p tools/arch/fixtures/env-parity/deploy/env && cat > tools/arch/fixtures/env-parity/deploy/env/demo.env.example <<'FIXTURE_EOF'
NATS_URL=nats://nats:4222
HTTP_PORT=4199
DEMO_RETIRED_SETTING=1
FIXTURE_EOF
mkdir -p tools/arch/fixtures/env-parity/services/demo/src/composition && cat > tools/arch/fixtures/env-parity/services/demo/src/composition/config.ts <<'FIXTURE_EOF'
import { z } from 'zod';
export const DemoEnvSchema = z.object({
  NATS_URL: z.string(),
  NATS_NKEY_SEED_FILE: z.string(),
  HTTP_PORT: z.coerce.number().default(4199),
  DEMO_NEW_SETTING: z.string().default('x'),
});
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-skip/libs/demo/src && cat > tools/arch/fixtures/no-skip/libs/demo/src/demo.spec.ts <<'FIXTURE_EOF'
describe('demo', () => {
  it.skip('later', () => undefined);
  test.todo('someday');
  xit('off', () => undefined);
  it.only('focus', () => undefined);
  test.concurrent.skip('in parallel, later', async () => undefined);
});
const describeMaybe = process.env['CI'] === undefined ? describe : xdescribe;
describeMaybe('maybe', () => undefined);
it('fits the box', () => expect('fit').toBe('fit'));
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-skip/libs/demo/test && cat > tools/arch/fixtures/no-skip/libs/demo/test/live.contract.spec.ts <<'FIXTURE_EOF'
const haveDocker = false;
const describeLive = haveDocker ? describe : describe.skip;
describeLive('needs docker', () => undefined);
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-skip-runtime && cat > tools/arch/fixtures/no-skip-runtime/jest.config.cjs <<'FIXTURE_EOF'
// A Jest project with the real jest.base.cjs (so with the no-skip reporter) and one suite that skips: the run must FAIL.
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../../../jest.base.cjs'),
  displayName: 'no-skip-runtime-fixture',
  rootDir: __dirname,
  testMatch: ['<rootDir>/skips.fixture.ts'],
};
FIXTURE_EOF
mkdir -p tools/arch/fixtures/no-skip-runtime && cat > tools/arch/fixtures/no-skip-runtime/skips.fixture.ts <<'FIXTURE_EOF'
// Deliberate: one test runs, one is skipped, one is a todo. Never part of a real run.
describe('a suite that skips', () => {
  it('runs', () => expect(1).toBe(1));
  it.skip('is skipped', () => undefined);
  it.todo('is a todo');
});
FIXTURE_EOF
```

`v2/tools/arch/env-parity.arch.spec.ts`:

```ts
// Spec §13.2 rule 10: every service's env schema matches its compose / systemd template (contracts §9.3, §9.5).
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { SERVICE_NAMES } from '@jeeta/contracts';
import { V2_ROOT, fixture } from './src/layout';
import { checkEnvParity } from './src/rules/deploy';

describe('env schema ↔ deploy template (spec §13.2 rule 10)', () => {
  it('the detector names the key the schema needs and no template gives, and the key deployed that the schema ignores', () => {
    expect(() => checkEnvParity(fixture('env-parity'), { strict: false })).toThrow(/DEMO_NEW_SETTING is in the env schema but in no template[\s\S]*DEMO_RETIRED_SETTING is deployed but not in the env schema/);
  });

  it('a service of SERVICE_NAMES without composition/config.ts is skipped out loud, and strict mode fails on it', () => {
    const empty = mkdtempSync(join(tmpdir(), 'jeeta-arch-env-'));
    expect(checkEnvParity(empty, { strict: false })).toEqual({ checked: [], skipped: [...SERVICE_NAMES].sort() });
    expect(() => checkEnvParity(empty, { strict: true })).toThrow(new RegExp(`SKIPPED \\(no config\\.ts\\): ${[...SERVICE_NAMES].sort()[0] ?? ''}`));
  });

  it('v2 holds the rule for every service (and the template service once it ships an env example)', () => {
    expect(() => checkEnvParity(V2_ROOT)).not.toThrow();
  });
});
```

`v2/tools/arch/test-data-scan.arch.spec.ts`:

```ts
// Spec §13.2 rule 13 and §10.6: no real personal data in committed test data. The planted violations are written to a
// temporary tree at run time — committing them would be the very thing the rule forbids — and they use the unassigned
// prefix +90 500 (outside the reserved 00-99 block) and the reserved .invalid TLD, so no planted value is anybody's.
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT } from './src/layout';
import { checkTestData } from './src/rules/test-data';

const plant = (files: Record<string, string | Buffer>): string => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-arch-pii-'));
  for (const [rel, body] of Object.entries(files)) {
    mkdirSync(join(root, rel, '..'), { recursive: true });
    writeFileSync(join(root, rel), body);
  }
  return root;
};

describe('test-data scan (spec §13.2 rule 13)', () => {
  it('the detector names a phone number, an address, long free text and a screenshot — in test data only', () => {
    const prose = Array.from({ length: 80 }, (_, i) => (i % 2 ? 'kargom' : 'gelmedi')).join(' ');
    const root = plant({
      'services/mail/test/fixtures/inbound.eml': `From: ${['ali', '@', 'posta', '.invalid'].join('')}\n\nMerhaba\n`,
      'services/phone/test/fixtures/notification.txt': `android.text=${['+90 5', '00 222 33 44'].join('')}\n`,
      'libs/x/src/thread.spec.ts': `export const body = '${prose}';\n`,
      'console/src/fixtures/shot.png': Buffer.from([0x89, 0x50, 0x4e, 0x47]),
      'services/mail/src/not-test-data.ts': `export const x = '${['+90 5', '00 222 33 44'].join('')}';\n`,
    });
    let message = '';
    try {
      checkTestData(root);
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/inbound\.eml:1 email:/);
    expect(message).toMatch(/notification\.txt:1 phone:/);
    expect(message).toMatch(/thread\.spec\.ts:1 long-text:/);
    expect(message).toMatch(/shot\.png:1 binary:/);
    expect(message).not.toMatch(/not-test-data\.ts/);
  });

  it('v2 holds the rule', () => {
    expect(checkTestData(V2_ROOT, EXEMPTIONS.testData)).toBeGreaterThan(0);
  });
});
```

`v2/tools/arch/no-skip.arch.spec.ts`:

```ts
// Spec §13.1: "Sözleşme ve duman hatları, altyapı eksikse CI'da başarısız olur, atlamaz." Statically, no v2 test skips
// itself (the run-time half is tools/ci/jest-no-skip-reporter.cjs, wired into jest.base.cjs).
import { join } from 'node:path';
import { EXEMPTIONS } from './src/exemptions';
import { V2_ROOT, fixture } from './src/layout';
import { checkNoSkips } from './src/rules/test-data';
import { runJest } from './src/tools';

describe('no test skips itself (spec §13.1)', () => {
  it('the detector names .skip, .todo, .only (also behind .concurrent), x-prefixed and conditional skips', () => {
    let message = '';
    try {
      checkNoSkips(fixture('no-skip'));
    } catch (e) {
      message = (e as Error).message;
    }
    for (const line of [2, 3, 4, 5, 6, 8]) expect(message).toMatch(new RegExp(`demo\\.spec\\.ts:${line} `));
    expect(message).toMatch(/live\.contract\.spec\.ts:2 /);
    expect(message).not.toMatch(/demo\.spec\.ts:(1|7|9|10) /);
  });

  it('at run time the no-skip reporter of jest.base.cjs fails a run in which a test was skipped or left todo', async () => {
    const r = await runJest(join(fixture('no-skip-runtime'), 'jest.config.cjs'));
    expect(r.code).toBe(1);
    expect(r.stderr).toMatch(/2 test\(s\) did not run — in v2 a skip is a failure/);
    expect(r.stderr).toMatch(/a suite that skips is skipped \(pending\)/);
  });

  it('v2 holds the rule', () => {
    expect(checkNoSkips(V2_ROOT, EXEMPTIONS.noSkip)).toBeGreaterThan(0);
  });
});
```

`v2/tools/arch/exemptions.arch.spec.ts`:

```ts
// Spec §13.2: "Her kuralın kendi algılayıcı testi vardır ve muafiyetler sayıyla sabitlenir; muafiyet listesi boş başlar."
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { EXEMPTIONS, EXEMPTION_TOTAL } from './src/exemptions';

/** Spec §13.2 rule → its detector (contracts §3.9; rules 1–4 are graph/lint rules proven by the core-* specs). */
const DETECTORS: Record<number, string> = {
  1: 'core-imports.arch.spec.ts', 2: 'core-lint.arch.spec.ts', 3: 'core-imports.arch.spec.ts', 4: 'core-imports.arch.spec.ts',
  5: 'single-import-sites.arch.spec.ts', 6: 'tenant-scope.arch.spec.ts', 7: 'migration-pairs.arch.spec.ts',
  8: 'phone-send-tap.arch.spec.ts', 9: 'no-transport-branching.arch.spec.ts', 10: 'env-parity.arch.spec.ts',
  11: 'console-safe-links.arch.spec.ts', 12: 'probe-mailbox-no-imap.arch.spec.ts', 13: 'test-data-scan.arch.spec.ts',
  14: 'config-and-ports.arch.spec.ts',
};

describe('the architecture rules (spec §13.2)', () => {
  it('each of the fourteen rules has its detector', () => {
    expect(Object.keys(DETECTORS).map(Number)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
    for (const file of Object.values(DETECTORS)) expect(existsSync(join(__dirname, file))).toBe(true);
  });

  it('the exemption list is counted, and the count is the one written down (empty at launch)', () => {
    const { singleImportSites, ...flat } = EXEMPTIONS;
    const total = Object.values(flat).reduce((n, list) => n + list.length, 0)
      + Object.values(singleImportSites).reduce((n, list) => n + list.length, 0);
    expect(total).toBe(EXEMPTION_TOTAL);
    expect(EXEMPTION_TOTAL).toBe(0);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm arch:test`
Expected: `env-parity`, `test-data-scan` and `no-skip` FAIL with `Cannot find module './src/rules/deploy'` / `'./src/rules/test-data'`. `exemptions` passes at once — it guards what Task 12 built (the detector catalog's files all exist from this step on, and the list is empty) — and so do the ten earlier suites.

- [ ] **Step 3: Implement**

`v2/tools/arch/src/rules/deploy.ts` (it loads the service's `config.ts` with `require` at run time, so the schema is the one the service really exports; a `config.ts` must therefore not parse `process.env` when it is imported — contracts §3.5 `loadConfig` is called from `main.ts`):

```ts
// Spec §13.2 rule 10: every service's env schema matches its compose / systemd template (contracts §9.3, §9.5).
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import type { z } from 'zod';
import { SERVICE_NAMES } from '@jeeta/contracts';
import { assertEnvParity } from '@jeeta/test-kit';
import { pascal, serviceDirs } from '../layout';

/** Strict mode turns a skipped service into a failure: CI sets ARCH_ENV_PARITY_STRICT=1 on jeeta2-* tags, when every
 *  service of SERVICE_NAMES must exist (spec §13.2 rule 10, §13.3). */
export const envParityStrict = (): boolean => process.env['ARCH_ENV_PARITY_STRICT'] === '1';

/** Services in contracts §1.4 SERVICE_NAMES are always checked; another directory under services/ (plan 01b's
 *  template) is checked once it ships deploy/env/<dir>.env.example. The compose files are every deploy/compose/*.yaml;
 *  the phone's template is the EnvironmentFile of deploy/systemd/jeeta-phone.service. A SERVICE_NAMES service without
 *  services/<svc>/src/composition/config.ts (its plan has not run yet) is skipped out loud: one line
 *  `SKIPPED (no config.ts): <svc>` each, and with `strict` the skip is a failure. Returns the checked and the skipped
 *  names. */
export function checkEnvParity(base: string, opts: { strict?: boolean } = {}): { checked: string[]; skipped: string[] } {
  const checked: string[] = [];
  const configOf = (svc: string): string => join(base, 'services', svc, 'src', 'composition', 'config.ts');
  const skipped = [...SERVICE_NAMES].filter((svc) => !existsSync(configOf(svc))).sort();
  if (skipped.length > 0) {
    const lines = skipped.map((svc) => `SKIPPED (no config.ts): ${svc}`);
    if (opts.strict ?? envParityStrict()) throw new Error(`every service's env schema is checked (spec §13.2 rule 10; ARCH_ENV_PARITY_STRICT=1):\n  ${lines.join('\n  ')}`);
    console.log(lines.join('\n'));
  }
  const composeDir = join(base, 'deploy', 'compose');
  const composeFiles = existsSync(composeDir) ? readdirSync(composeDir).filter((f) => /\.ya?ml$/.test(f)).map((f) => join(composeDir, f)) : [];
  for (const svc of serviceDirs(base)) {
    const config = configOf(svc);
    const template = join(base, 'deploy', 'env', `${svc}.env.example`);
    const isService = (SERVICE_NAMES as readonly string[]).includes(svc);
    if (!existsSync(config) || (!isService && !existsSync(template))) continue;
    if (!existsSync(template)) throw new Error(`${svc}: deploy/env/${svc}.env.example is missing (spec §13.2 rule 10)`);
    // eslint-disable-next-line @typescript-eslint/no-require-imports -- the config module is found at run time
    const mod = require(config) as Record<string, unknown>;
    const schema = mod[`${pascal(svc)}EnvSchema`] as z.ZodObject | undefined;
    if (schema === undefined || typeof schema !== 'object' || !('shape' in schema)) {
      throw new Error(`${svc}: src/composition/config.ts exports no ${pascal(svc)}EnvSchema (contracts §6.x(a))`);
    }
    if (svc === 'phone') {
      const unit = join(base, 'deploy', 'systemd', 'jeeta-phone.service');
      if (!existsSync(unit) || !readFileSync(unit, 'utf8').includes('EnvironmentFile=/etc/jeeta/phone/phone.env')) {
        throw new Error('phone: deploy/systemd/jeeta-phone.service must load EnvironmentFile=/etc/jeeta/phone/phone.env (contracts §6.5(i))');
      }
      assertEnvParity(schema, template);
    } else {
      assertEnvParity(schema, template, { compose: { files: composeFiles, service: svc } });
    }
    checked.push(svc);
  }
  return { checked, skipped };
}
```

`v2/tools/arch/src/rules/test-data.ts`:

```ts
// Spec §13.2 rule 13 / §10.6 (no real personal data in committed test data) and §13.1 (a test never skips itself:
// missing infrastructure fails).
import { relative } from 'node:path';
import { assertNoPattern, assertNoPersonalData, testDataFiles, type PinnedExemption } from '@jeeta/test-kit';
import { posix } from '../layout';

/** Returns how many test-data files were scanned. */
export function checkTestData(base: string, allow: readonly PinnedExemption[] = []): number {
  const files = testDataFiles(base);
  assertNoPersonalData({ roots: files, allow });
  return files.length;
}

/** `.skip` / `.todo` / `.only`, also behind `.concurrent` / `.each` / `.failing`; the x- and f-prefixed globals, also when
 *  passed around as a value (`cond ? describe : xdescribe`); `fit` only where it is called, as the word is common. */
export const SKIP_PATTERNS: readonly RegExp[] = [
  /\b(describe|it|test)(\s*\.\s*(concurrent|each|failing))*\s*\.\s*(skip|todo|only)\b/,
  /\b(xdescribe|xit|xtest|fdescribe)\b/,
  /\bfit\s*(\(|\.\s*each\b)/,
];

/** Returns how many test files were scanned; the deliberate violations of tools/arch/fixtures are not v2's tests. */
export function checkNoSkips(base: string, exemptions: readonly PinnedExemption[] = []): number {
  const files = testDataFiles(base)
    .filter((f) => /\.(ts|tsx)$/.test(f))
    .filter((f) => !posix(relative(base, f)).startsWith('tools/arch/fixtures/'));
  assertNoPattern({ files, patterns: SKIP_PATTERNS, reason: 'a test never skips itself: missing infrastructure fails (spec §13.1)', exemptions });
  return files.length;
}
```

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm arch:test
pnpm typecheck && pnpm lint && pnpm arch
```

Expected: `Test Suites: 14 passed, 14 total`, `Tests: 37 passed, 37 total` (about 9 s); the gates silent or `✔ no dependency violations found (…)`. On the real tree `checkEnvParity(V2_ROOT)` checks every service in `SERVICE_NAMES` that exists (none before plan 02) and plan 01b's `hello` if it ships `deploy/env/hello.env.example`, and prints the seven lines `SKIPPED (no config.ts): agent` … `auth`, `conversation`, `gateway`, `mail`, `monitor`, `phone` (Jest shows them as `console.log` output of `env-parity.arch.spec.ts`); `ARCH_ENV_PARITY_STRICT=1 pnpm arch:test env-parity` fails `v2 holds the rule` with the same seven lines — the tag-time mode, green only once every service exists; `checkTestData` and `checkNoSkips` scan every test file of plans 01a, 01b and this plan, and both pass. A failure on `services/hello` means the template drifts from rule 10 or 13: fix it in this task, never exempt it.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tools/arch
git commit -m "feat(v2-arch): env parity, test-data scan and no-skip detectors, with the pinned empty exemption list"
cd v2
```


### Task 15: `.github/workflows/v2-ci.yml` — six lanes that fail, never skip

Spec §13.3 (a separate workflow with a `v2/**` path filter on Node 24; v1's `ci.yml` untouched; lanes type-check + lint, architecture, unit, contract (Postgres + NATS + GreenMail), migration round trip, compose smoke, console unit + Playwright, emulator; a release job on `jeeta2-*` tags), §4.2 T14, §11.2 (gates 2 and 3 in CI) and §13.1 ("altyapı eksikse CI'da başarısız olur, atlamaz"); contracts §11 c.1–c.12 and e.5, e.7, with X13, X14. This plan builds the six lanes whose subject exists after plans 01a, 01b and 01c. The console lane belongs to plan 04 (it creates `v2/console`), the emulator lane — the job `emulator` of this workflow, not a workflow file of its own — to plan 05, which creates it, and plan 11, which extends it with its emulator contract tests (contracts D321; spec §13.1: it runs when `v2/services/phone/**` changes and is then required), the jobs `ops` and `release` to plan 10 (images, cosign, `jeeta2-*` tags; D311) — each adds or extends its job with the same first two steps as below. Nothing here can fire v1's deploy: no tag is pushed and no `v*` pattern appears.

How each lane fails closed: the set-up action runs `pnpm install --frozen-lockfile` as its own step (contracts §11 e.7: `pnpm run` would otherwise install silently); every gate runs without `--if-present`, so a missing script fails (`ERR_PNPM_RECURSIVE_RUN_NO_SCRIPT`); Jest fails on zero tests and — since Task 10 — on any skipped test; the kit throws when Docker is unreachable; the migration script exits 1 when no service has migrations or PostgreSQL never becomes healthy; the contract and smoke lanes check `docker version` / `docker compose version` first; and `tools/arch/ci-workflow.arch.spec.ts` (Step 4) fails the architecture lane when any `v2-*.yml` gains `continue-on-error`, `--if-present`, `--passWithNoTests`, a tag outside `jeeta2-*` or loses its `v2/` path filter.

**Files:**
- Create: `v2/tools/ci/migration-gates.sh`, `.github/actions/v2-setup/action.yml`, `.github/workflows/v2-ci.yml`
- Create: `v2/tools/arch/src/rules/ci.ts`; fixtures `v2/tools/arch/fixtures/ci-workflow/.github/workflows/{ci,v2-ci,v2-other}.yml`
- Modify: `v2/package.json` (script `test:smoke`, unless plan 01b's Task 17 already added it), `v2/tools/arch/package.json` (`yaml`), `v2/pnpm-lock.yaml`
- Test: `v2/tools/arch/ci-workflow.arch.spec.ts`

**Interfaces:**
- Consumes: plan 01b — the bins `jeeta-migration-roundtrip` (needs `ADMIN_DATABASE_URL`; `--url-env DATABASE_URL`) of `@jeeta/persistence-pg` as a devDependency of every service with migrations, the service's `prisma.config.ts` reading `DATABASE_URL` and `SHADOW_DATABASE_URL` (contracts §3.4 "CLIs", §9.2, §11 c.11, c.12), the template's `"test:smoke"` script (X13), its contract suites under `pnpm test:contract`; this plan's root scripts `arch`, `arch:test`, plan 01a's `check:catalog`, `contracts:check`, `generate`, `build`, `typecheck`, `lint`, `test`, `test:contract`.
- Produces: the workflow `v2 CI` with jobs `typecheck-lint`, `architecture` (its `pnpm arch:test` step sets `ARCH_ENV_PARITY_STRICT` to `1` on a `refs/tags/jeeta2-*` ref, X15 — live once plan 10 adds the tag trigger), `unit`, `contract`, `migration`, `compose-smoke`; the composite action `./.github/actions/v2-setup`; `"test:smoke": "pnpm -r --workspace-concurrency=1 run test:smoke"`; `v2/tools/ci/migration-gates.sh` (spec §11.2 gates 2 and 3 for every `services/*/prisma/migrations`); `tools/arch/src/rules/ci.ts` — `V2_CI_FIRST_STEPS`, `v2Workflows(repoRoot: string): string[]`, `workflowProblems(name: string, text: string): string[]`, `checkCiWorkflows(repoRoot: string): number` — which every later plan that adds a job or a `v2-*.yml` workflow (04, 05, 10, 11) must satisfy: tags only `jeeta2-*`, a `v2/` path filter on push and pull-request triggers, no `continue-on-error`, no `--if-present` / `--passWithNoTests`, and every `v2-ci.yml` job starting with `actions/checkout@v5` then `./.github/actions/v2-setup`.

- [ ] **Step 1: The migration lane — prove it refuses an empty tree, then run it for real**

`v2/tools/ci/migration-gates.sh` (`chmod +x` it; the round trip creates and drops its own `rt_<svc>_<hex>` database; the parity gate needs a scratch database and a shadow database, which the script creates in its own container):

```bash
#!/usr/bin/env bash
# Spec §11.2 gates 2 and 3 for every service that has migrations: the whole chain up → down ×2 → up on a throw-away
# database with catalog snapshots (jeeta-migration-roundtrip of @jeeta/persistence-pg, contracts §3.4, §11 c.11), and
# Prisma schema ↔ migrations parity (contracts §11 c.12). Gate 1 (both halves present) is architecture rule 7, and the
# round trip refuses a missing down.sql too. Run from v2/ after `pnpm install --frozen-lockfile && pnpm generate &&
# pnpm build`. A missing piece FAILS: no Docker, no service with migrations, an unhealthy PostgreSQL (spec §13.1).
set -euo pipefail

IMAGE='postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea'
NAME="jeeta-v2-ci-pg-$$"
PASSWORD="$(od -An -N12 -tx1 /dev/urandom | tr -d ' \n')"
cleanup() { docker rm -f -v "$NAME" >/dev/null 2>&1 || true; }
trap cleanup EXIT

shopt -s nullglob
services=()
for dir in services/*/prisma/migrations; do
  services+=("$(basename "$(dirname "$(dirname "$dir")")")")
done
if [ "${#services[@]}" -eq 0 ]; then
  echo 'migration-gates: no service has prisma/migrations; a lane with nothing to prove fails' >&2
  exit 1
fi

docker run -d --name "$NAME" --label jeeta-v2-ci=1 -e POSTGRES_PASSWORD="$PASSWORD" -p 127.0.0.1::5432 \
  --health-cmd 'pg_isready -U postgres -d postgres' --health-interval 1s --health-timeout 2s --health-retries 60 \
  "$IMAGE" >/dev/null
for _ in $(seq 1 90); do
  [ "$(docker inspect -f '{{.State.Health.Status}}' "$NAME")" = healthy ] && break
  sleep 1
done
if [ "$(docker inspect -f '{{.State.Health.Status}}' "$NAME")" != healthy ]; then
  echo 'migration-gates: PostgreSQL never became healthy' >&2
  exit 1
fi
PORT="$(docker port "$NAME" 5432/tcp | head -n 1 | sed 's/.*://')"
url() { printf 'postgresql://postgres:%s@127.0.0.1:%s/%s' "$PASSWORD" "$PORT" "$1"; }

for svc in "${services[@]}"; do
  echo "── ${svc}"
  docker exec "$NAME" psql -U postgres -v ON_ERROR_STOP=1 -q \
    -c "CREATE DATABASE \"parity_${svc}\"" -c "CREATE DATABASE \"shadow_${svc}\""
  (
    cd "services/${svc}"
    parity=(env DATABASE_URL="$(url "parity_${svc}")" SHADOW_DATABASE_URL="$(url "shadow_${svc}")")
    # Self-check first (contracts §11 e.10): a prisma.config.ts that does not hand Prisma the datasource makes the parity
    # diff below exit 0 on a drifted schema. A schema with models always differs from an empty database, so this diff
    # must exit 2; 1 (no datasource) or 0 (no model) means the parity gate could not see a drift.
    rc=0
    "${parity[@]}" pnpm exec prisma migrate diff --config prisma.config.ts --from-empty --to-schema prisma/schema.prisma --exit-code >/dev/null || rc=$?
    if [ "$rc" -ne 2 ]; then
      echo "migration-gates: ${svc}: 'prisma migrate diff --from-empty' exited ${rc}, want 2 — does prisma.config.ts read DATABASE_URL (contracts §9.2, §11 e.10)?" >&2
      exit 1
    fi
    ADMIN_DATABASE_URL="$(url postgres)" pnpm exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
    "${parity[@]}" pnpm exec prisma migrate diff --config prisma.config.ts \
      --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
    echo "schema ↔ migrations parity OK for ${svc}"
  )
done
echo "migration gates OK (${#services[@]} service(s): ${services[*]})"
```

Run, from `v2/`:

```bash
chmod +x tools/ci/migration-gates.sh
mkdir -p /tmp/jeeta-v2-empty && (cd /tmp/jeeta-v2-empty && bash "$OLDPWD/tools/ci/migration-gates.sh"); echo "exit $?"
pnpm build && bash tools/ci/migration-gates.sh; echo "exit $?"
docker ps -a --filter label=jeeta-v2-ci=1 --format '{{.Names}}'
rmdir /tmp/jeeta-v2-empty
```

Expected: the empty tree prints `migration-gates: no service has prisma/migrations; a lane with nothing to prove fails` and `exit 1`; the real run prints `── hello` (the parity self-check prints nothing when it passes), the round trip's lines ending `round trip OK for hello`, then `schema ↔ migrations parity OK for hello`, `migration gates OK (1 service(s): hello)` and `exit 0` (plan 01b's template; later service plans are picked up without a change); `docker ps` prints nothing. With Docker stopped (`DOCKER_HOST=unix:///nonexistent.sock bash tools/ci/migration-gates.sh`) the script exits non-zero at `docker run` — it never reports success without a database.

Negative control of the parity self-check (contracts §11 e.10: a config that does not hand Prisma the URL turns the parity gate into a silent pass):

```bash
cp services/hello/prisma.config.ts /tmp/jeeta-v2-prisma.config.ts.bak
sed -i "s/process.env\['DATABASE_URL'\]/process.env['DATABASE_URL_NOT_SET']/" services/hello/prisma.config.ts
grep -c DATABASE_URL_NOT_SET services/hello/prisma.config.ts
bash tools/ci/migration-gates.sh; echo "exit $?"
cp /tmp/jeeta-v2-prisma.config.ts.bak services/hello/prisma.config.ts && rm /tmp/jeeta-v2-prisma.config.ts.bak
git status --short services/hello
```

Expected: `1` (the template's config reads `process.env['DATABASE_URL']`, contracts §9.2; if the `grep` prints `0`, the template reads its URL another way — edit that read instead); then `── hello` and, before the round trip starts, `migration-gates: hello: 'prisma migrate diff --from-empty' exited 1, want 2 — does prisma.config.ts read DATABASE_URL (contracts §9.2, §11 e.10)?` and `exit 1`; `git status` prints nothing (the template is restored).

- [ ] **Step 2: The compose-smoke lane's entry point**

In `v2/package.json` `"scripts"`, `"test:smoke"` must read exactly `"pnpm -r --workspace-concurrency=1 run test:smoke"`. Plan 01b's Task 17 adds this very line (`grep -c '"test:smoke": "pnpm -r --workspace-concurrency=1 run test:smoke"' package.json` prints `1`); then nothing changes — never add the key twice. If the `grep` prints `0`, add the line after `"arch:test"`. Run: `pnpm build && pnpm test:smoke; echo "exit $?"`.
Expected: plan 01b's template runs its compose end-to-end proof (outbox → JetStream → consumer after SIGKILL, dead letter + redrive, idempotent command, health, shutdown — plan 01b's brief) and `exit 0`. If it ends with `ERR_PNPM_RECURSIVE_RUN_NO_SCRIPT … None of the selected packages has a "test:smoke" script` and `exit 1`, plan 01b gave its template no `test:smoke` script (Contract addition X13). Do not add a script that passes without proving anything: leave the `compose-smoke` job out of Step 3's workflow, and record in the pull request that the lane waits for the template's script (or for plan 09's full-stack smoke, which uses the same name).

- [ ] **Step 3: The composite set-up action and the workflow**

`.github/actions/v2-setup/action.yml` (repository root, next to v1's `.github/actions/setup-ssh`, which stays as it is):

```yaml
name: v2 setup
description: >-
  Node 24.21.0, pnpm 12.8.1 through corepack, the frozen install of v2/ and the generated Prisma clients
  (spec §13.3, contracts §11 c.1–c.3; e.7: the frozen install is its own step and fails the job).
runs:
  using: composite
  steps:
    - uses: actions/setup-node@v5
      with:
        node-version: 24.21.0
    - name: pnpm through corepack (reads packageManager of v2/package.json)
      shell: bash
      working-directory: v2
      run: corepack enable pnpm && pnpm --version
    - name: install (frozen lock file)
      shell: bash
      working-directory: v2
      run: pnpm install --frozen-lockfile
    - name: generate the Prisma clients
      shell: bash
      working-directory: v2
      run: pnpm generate
```

`.github/workflows/v2-ci.yml`:

```yaml
# Jeeta v2 CI (spec §13.3). A separate workflow: v1's ci.yml, deploy.yml, cutover.yml and release-desktop.yml are
# untouched, and nothing here runs for a change outside v2. Lanes: type-check + lint, architecture, unit, contract
# (PostgreSQL + NATS + GreenMail), migration round trip, compose smoke. A missing piece of infrastructure FAILS a lane,
# it never skips (spec §13.1): every lane runs its gate without --if-present, Jest fails on zero tests and on any skipped
# test (tools/ci/jest-no-skip-reporter.cjs), and the test kit throws when Docker is unreachable.
# Lanes added by the plans that own their subject: console unit + Playwright (plan 04), emulator (created by plan 05,
# extended by plan 11, required whenever v2/services/phone/** changes; contracts D321), ops and release on jeeta2-* tags
# (plan 10). v2 tags never start with "v": v1's deploy fires on v*.*.* (spec §13.3).
name: v2 CI

on:
  push:
    branches: [main]
    paths: ['v2/**', '.github/workflows/v2-ci.yml', '.github/actions/v2-setup/**']
  pull_request:
    paths: ['v2/**', '.github/workflows/v2-ci.yml', '.github/actions/v2-setup/**']
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: v2-ci-${{ github.ref }}
  cancel-in-progress: true

env:
  COREPACK_ENABLE_DOWNLOAD_PROMPT: '0'
  CHECKPOINT_DISABLE: '1'

defaults:
  run:
    shell: bash
    working-directory: v2

jobs:
  typecheck-lint:
    name: type-check + lint
    runs-on: ubuntu-24.04
    timeout-minutes: 20
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: no release-age exclusion slipped into the catalog (contracts §11 e.5)
        run: '! grep -n minimumReleaseAgeExclude pnpm-workspace.yaml'
      - run: pnpm check:catalog
      - run: pnpm contracts:check
      - run: pnpm build
      - run: pnpm typecheck
      - run: pnpm lint

  architecture:
    name: architecture
    runs-on: ubuntu-24.04
    timeout-minutes: 20
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: dependency rules (spec §13.2 rules 1, 3, 4, 5)
        run: pnpm arch
      - name: the detectors of the fourteen rules, each proven on its fixture (spec §13.2)
        # On a jeeta2-* tag (plan 10 adds the tag trigger) every service must be checked by rule 10: no skip (X15).
        env:
          ARCH_ENV_PARITY_STRICT: "${{ startsWith(github.ref, 'refs/tags/jeeta2-') && '1' || '0' }}"
        run: pnpm arch:test

  unit:
    name: unit
    runs-on: ubuntu-24.04
    timeout-minutes: 20
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - run: pnpm test

  contract:
    name: contract (PostgreSQL + NATS + GreenMail)
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker is required (the suites start their own containers on random loopback ports)
        run: docker version
      - run: pnpm build
      - run: pnpm test:contract

  migration:
    name: migration round trip
    runs-on: ubuntu-24.04
    timeout-minutes: 20
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - run: pnpm build
      - name: up → down ×2 → up with catalog snapshots, and schema ↔ migrations parity (spec §11.2 gates 2, 3)
        run: bash tools/ci/migration-gates.sh

  compose-smoke:
    name: compose smoke
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker Compose is required
        run: docker compose version
      - run: pnpm build
      - run: pnpm test:smoke
```

- [ ] **Step 4: A detector that keeps every v2 workflow honest (spec §13.3 tag trap, §13.1 never skip)**

Spec §13.3 says a v2 tag must never start with `v` — v1's production deploy fires on `v*.*.*` — and §13.1 that a lane fails instead of skipping. Plans 04, 05, 10 and 11 add and extend jobs of `v2-ci.yml` later (the console job; the job `emulator`, which plan 05 creates and plan 11 extends — contracts D321, not a workflow file of its own; the jobs `ops` and `release`, the latter on `jeeta2-*` tags), and any later plan may add a `v2-*.yml` workflow, so both are pinned by a test of the architecture lane that reads every `.github/workflows/v2-*.yml`: a tag filter outside `jeeta2-*`, a push or pull-request trigger without a `v2/` path filter, `continue-on-error`, `--if-present` / `--passWithNoTests`, and (in `v2-ci.yml`) a job that does not start with the checkout and the shared set-up action each fail it. v1's workflows are not read. The rule reads YAML, so `@jeeta/arch` gains the catalog's `yaml` (pinned in Task 1).

In `v2/tools/arch/package.json` add `"yaml": "catalog:"` to `"dependencies"` (between `"typescript"` and `"zod"`), then run `pnpm install` (the lock file's `tools/arch` importer gains `yaml 2.9.1`).

The fixture — a broken `v2-ci.yml`, a clean second v2 workflow file, whose jobs need not start with the set-up action (a step-level `if: failure()` is allowed), and a file standing for a v1 workflow that must not be read — written from `v2/`:

```bash
mkdir -p tools/arch/fixtures/ci-workflow/.github/workflows && cat > tools/arch/fixtures/ci-workflow/.github/workflows/ci.yml <<'FIXTURE_EOF'
# Stands for a v1 workflow: not a v2 file, so not checked, whatever it says.
name: CI
on:
  push:
    tags: ['v*.*.*']
jobs:
  build:
    runs-on: ubuntu-24.04
    continue-on-error: true
    steps:
      - run: npm test --if-present
FIXTURE_EOF
mkdir -p tools/arch/fixtures/ci-workflow/.github/workflows && cat > tools/arch/fixtures/ci-workflow/.github/workflows/v2-ci.yml <<'FIXTURE_EOF'
# Deliberately broken (tools/arch/ci-workflow.arch.spec.ts): every line below the jobs key breaks one rule.
name: v2 CI (broken fixture)
on:
  push:
    branches: [main]
    tags: ['v2-*', 'jeeta2-*']
  pull_request: {}
jobs:
  unit:
    runs-on: ubuntu-24.04
    continue-on-error: true
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - run: pnpm -r --if-present run test
  smoke:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v5
      - run: pnpm test:smoke
        continue-on-error: true
      - run: pnpm exec jest --passWithNoTests
FIXTURE_EOF
mkdir -p tools/arch/fixtures/ci-workflow/.github/workflows && cat > tools/arch/fixtures/ci-workflow/.github/workflows/v2-other.yml <<'FIXTURE_EOF'
# A second v2 workflow file that keeps every rule (only v2-ci.yml's jobs must start with the set-up action): no finding.
name: v2 other
on:
  push:
    branches: [main]
    paths: ['v2/services/phone/**', '.github/workflows/v2-other.yml']
  pull_request:
    paths: ['v2/services/phone/**']
jobs:
  lane:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v5
      - run: pnpm install --frozen-lockfile
      - name: logs on failure
        if: failure()
        run: tail -n 50 test-results/log.txt
FIXTURE_EOF
```

`v2/tools/arch/ci-workflow.arch.spec.ts`:

```ts
// Spec §13.3 / §4.2 T14 (a separate v2 workflow behind a v2/** path filter; v2 tags never start with "v": v1's deploy
// fires on v*.*.*) and §13.1 (a lane fails, it never skips), for every .github/workflows/v2-*.yml — the jobs plans 04,
// 05, 10 and 11 add included.
import { join } from 'node:path';
import { V2_ROOT, fixture } from './src/layout';
import { checkCiWorkflows } from './src/rules/ci';

describe('the v2 workflows run only for v2, never on a v* tag, and never skip (spec §13.1, §13.3)', () => {
  it('the detector names every planted problem of a v2 workflow, and nothing of a clean one or of a v1 workflow', () => {
    let message = '';
    try {
      checkCiWorkflows(fixture('ci-workflow'));
    } catch (e) {
      message = (e as Error).message;
    }
    const lines = message.split('\n').slice(1).map((l) => l.trim());
    expect(lines).toEqual([
      "v2-ci.yml: on.push.tags 'v2-*' — a v2 tag starts with jeeta2-; v1's deploy fires on v*.*.* (spec §13.3)",
      'v2-ci.yml: on.push has no v2/ path filter (spec §13.3)',
      'v2-ci.yml: on.pull_request has no v2/ path filter (spec §13.3)',
      'v2-ci.yml: job unit has continue-on-error — a lane fails, it never skips (spec §13.1)',
      'v2-ci.yml: job unit step 3 runs --if-present — a missing script or an empty run must fail the lane (spec §13.1)',
      'v2-ci.yml: job smoke step 2 has continue-on-error — a lane fails, it never skips (spec §13.1)',
      'v2-ci.yml: job smoke step 3 runs --passWithNoTests — a missing script or an empty run must fail the lane (spec §13.1)',
      'v2-ci.yml: job smoke starts with [actions/checkout@v5, pnpm test:smoke], want [actions/checkout@v5, ./.github/actions/v2-setup] (contracts X14)',
    ]);
  });

  it('a repository without .github/workflows/v2-ci.yml fails', () => {
    expect(() => checkCiWorkflows(join(fixture('ci-workflow'), 'none'))).toThrow(/v2-ci\.yml is missing/);
  });

  it('the repository holds the rule', () => {
    expect(checkCiWorkflows(join(V2_ROOT, '..'))).toBeGreaterThanOrEqual(1);
  });
});
```

Run: `pnpm exec jest --config tools/arch/jest.config.cjs tools/arch/ci-workflow.arch.spec.ts`
Expected: FAIL with `Cannot find module './src/rules/ci' from 'ci-workflow.arch.spec.ts'`.

`v2/tools/arch/src/rules/ci.ts`:

```ts
// Spec §13.3 and §4.2 T14 (one separate v2 workflow behind a v2/** path filter; a v2 tag never starts with "v", because
// v1's production deploy fires on v*.*.*) and §13.1 (a lane fails, it never skips): what every
// .github/workflows/v2-*.yml must hold. Later plans add jobs (console, emulator, release) and are held to the same rules.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { parse } from 'yaml';

interface Step { uses?: unknown; run?: unknown; 'continue-on-error'?: unknown }
interface Job { steps?: Step[]; 'continue-on-error'?: unknown }
interface Workflow { on?: unknown; jobs?: Record<string, Job> }

/** The first two steps of every job of v2-ci.yml (contracts X14): the checkout, then the shared set-up action. */
export const V2_CI_FIRST_STEPS = ['actions/checkout@v5', './.github/actions/v2-setup'] as const;
/** Flags that turn a missing script or an empty test run into a green lane. */
const FORBIDDEN_RUN_FLAGS: readonly RegExp[] = [/--if-present\b/, /--passWithNoTests\b/];

const isSet = (v: unknown): boolean => v !== undefined && v !== null && v !== false && v !== 'false';

/** `on:` as a map whatever its form (a string, a list or a map). */
function triggers(on: unknown): Record<string, unknown> {
  if (typeof on === 'string') return { [on]: null };
  if (Array.isArray(on)) return Object.fromEntries(on.map((t) => [String(t), null]));
  return on !== null && typeof on === 'object' ? (on as Record<string, unknown>) : {};
}

/** The v2 workflow files of a repository: .github/workflows/v2-*.yml|yaml (v1's workflows are not v2's business). */
export function v2Workflows(repoRoot: string): string[] {
  const dir = join(repoRoot, '.github', 'workflows');
  if (!existsSync(dir)) return [];
  return readdirSync(dir).filter((f) => /^v2-.*\.ya?ml$/.test(f)).sort().map((f) => join(dir, f));
}

/** Every problem of one workflow file; `name` is its file name (v2-ci.yml gets the set-up check too). */
export function workflowProblems(name: string, text: string): string[] {
  const wf = (parse(text) ?? {}) as Workflow;
  const problems: string[] = [];
  const on = triggers(wf.on);
  for (const event of ['push', 'pull_request']) {
    if (!(event in on)) continue;
    const cfg = (on[event] ?? {}) as { branches?: unknown; tags?: unknown; paths?: unknown };
    const tags = Array.isArray(cfg.tags) ? cfg.tags.map(String) : [];
    for (const tag of tags) {
      if (!tag.startsWith('jeeta2-')) problems.push(`${name}: on.${event}.tags '${tag}' — a v2 tag starts with jeeta2-; v1's deploy fires on v*.*.* (spec §13.3)`);
    }
    const tagsOnly = event === 'push' && tags.length > 0 && cfg.branches === undefined;
    const paths = Array.isArray(cfg.paths) ? cfg.paths.map(String) : [];
    if (!tagsOnly && !paths.some((p) => p.startsWith('v2/'))) problems.push(`${name}: on.${event} has no v2/ path filter (spec §13.3)`);
  }
  for (const [id, job] of Object.entries(wf.jobs ?? {})) {
    if (isSet(job['continue-on-error'])) problems.push(`${name}: job ${id} has continue-on-error — a lane fails, it never skips (spec §13.1)`);
    const steps = job.steps ?? [];
    steps.forEach((step, i) => {
      if (isSet(step['continue-on-error'])) problems.push(`${name}: job ${id} step ${i + 1} has continue-on-error — a lane fails, it never skips (spec §13.1)`);
      const run = typeof step.run === 'string' ? step.run : '';
      for (const flag of FORBIDDEN_RUN_FLAGS) {
        if (flag.test(run)) problems.push(`${name}: job ${id} step ${i + 1} runs ${flag.source.replace('\\b', '')} — a missing script or an empty run must fail the lane (spec §13.1)`);
      }
    });
    if (name === 'v2-ci.yml') {
      const first = steps.slice(0, 2).map((s) => (typeof s.uses === 'string' ? s.uses : typeof s.run === 'string' ? s.run : ''));
      if (first[0] !== V2_CI_FIRST_STEPS[0] || first[1] !== V2_CI_FIRST_STEPS[1]) {
        problems.push(`${name}: job ${id} starts with [${first.join(', ')}], want [${V2_CI_FIRST_STEPS.join(', ')}] (contracts X14)`);
      }
    }
  }
  return problems;
}

/** Fails naming every problem of every v2 workflow; returns how many files were checked. v2-ci.yml must exist. */
export function checkCiWorkflows(repoRoot: string): number {
  const files = v2Workflows(repoRoot);
  const problems: string[] = [];
  if (!files.some((f) => basename(f) === 'v2-ci.yml')) problems.push('.github/workflows/v2-ci.yml is missing');
  for (const f of files) problems.push(...workflowProblems(basename(f), readFileSync(f, 'utf8')));
  if (problems.length > 0) throw new Error(`the v2 workflows must run only for v2, never on a v* tag, and never skip (spec §13.1, §13.3):\n  ${problems.join('\n  ')}`);
  return files.length;
}
```

Run:

```bash
pnpm exec jest --config tools/arch/jest.config.cjs tools/arch/ci-workflow.arch.spec.ts
pnpm arch:test && pnpm typecheck && pnpm lint && pnpm arch && pnpm check:catalog
```

Expected: `Tests: 3 passed, 3 total`; then `Test Suites: 15 passed, 15 total`, `Tests: 40 passed, 40 total`; the gates silent, `✔ no dependency violations found (…)` and `catalog check OK (…)`.

Negative control on the real workflow (the tag trap of spec §13.3), from `v2/`:

```bash
cp ../.github/workflows/v2-ci.yml /tmp/jeeta-v2-ci.yml.bak
sed -i "0,/    branches: \[main\]/s//    tags: ['v2-*']/" ../.github/workflows/v2-ci.yml
pnpm exec jest --config tools/arch/jest.config.cjs tools/arch/ci-workflow.arch.spec.ts; echo "exit $?"
cp /tmp/jeeta-v2-ci.yml.bak ../.github/workflows/v2-ci.yml && rm /tmp/jeeta-v2-ci.yml.bak
pnpm exec jest --config tools/arch/jest.config.cjs tools/arch/ci-workflow.arch.spec.ts
```

Expected: the first run fails `the repository holds the rule` with `v2-ci.yml: on.push.tags 'v2-*' — a v2 tag starts with jeeta2-; v1's deploy fires on v*.*.* (spec §13.3)` and `exit 1`; after the restore `Tests: 3 passed, 3 total`.

- [ ] **Step 5: Check the workflow locally**

From `v2/` — a structural read with the pinned YAML parser of Task 1:

```bash
node -e "const {parse}=require('./libs/test-kit/node_modules/yaml'); const fs=require('fs'); const w=parse(fs.readFileSync('../.github/workflows/v2-ci.yml','utf8')); console.log('paths:', w.on.push.paths.join(' '), '|', w.on.pull_request.paths.join(' ')); for (const [n,j] of Object.entries(w.jobs)) console.log(n, j['runs-on'], j.steps[0].uses, j.steps[1].uses, '->', j.steps.slice(2).map(s=>s.run).join(' ; ')); const a=parse(fs.readFileSync('../.github/actions/v2-setup/action.yml','utf8')); console.log('action:', a.runs.using, a.runs.steps.map(s=>s.uses||s.run).join(' ; '))"
```

Expected exactly:

```text
paths: v2/** .github/workflows/v2-ci.yml .github/actions/v2-setup/** | v2/** .github/workflows/v2-ci.yml .github/actions/v2-setup/**
typecheck-lint ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> ! grep -n minimumReleaseAgeExclude pnpm-workspace.yaml ; pnpm check:catalog ; pnpm contracts:check ; pnpm build ; pnpm typecheck ; pnpm lint
architecture ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> pnpm arch ; pnpm arch:test
unit ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> pnpm test
contract ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> docker version ; pnpm build ; pnpm test:contract
migration ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> pnpm build ; bash tools/ci/migration-gates.sh
compose-smoke ubuntu-24.04 actions/checkout@v5 ./.github/actions/v2-setup -> docker compose version ; pnpm build ; pnpm test:smoke
action: composite actions/setup-node@v5 ; corepack enable pnpm && pnpm --version ; pnpm install --frozen-lockfile ; pnpm generate
```

(without the `compose-smoke` line if Step 2 left the job out). Optionally lint it with actionlint 1.7.7 (a binary outside the repository; checksum checked):

```bash
cd /tmp && curl -fsSLO https://github.com/rhysd/actionlint/releases/download/v1.7.7/actionlint_1.7.7_linux_amd64.tar.gz
echo '023070a287cd8cccd71515fedc843f1985bf96c436b7effaecce67290e7e0757  actionlint_1.7.7_linux_amd64.tar.gz' | sha256sum -c -
tar xzf actionlint_1.7.7_linux_amd64.tar.gz actionlint && cd "$(git -C "$OLDPWD" rev-parse --show-toplevel)" && /tmp/actionlint -no-color .github/workflows/v2-ci.yml; echo "exit $?"; cd v2
```

Expected: `actionlint_1.7.7_linux_amd64.tar.gz: OK`, no finding, `exit 0`. Then run every lane's commands once locally, in the order the jobs run them (Docker running):

```bash
pnpm install --frozen-lockfile && pnpm generate && ! grep -n minimumReleaseAgeExclude pnpm-workspace.yaml && pnpm check:catalog && pnpm contracts:check \
  && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm arch:test && pnpm test && pnpm test:contract \
  && bash tools/ci/migration-gates.sh && pnpm test:smoke && echo ALL-LANES-GREEN
```

Expected: `ALL-LANES-GREEN` (drop `&& pnpm test:smoke` if Step 2 left the lane out).

- [ ] **Step 6: Commit**

```bash
cd ..
git add .github/workflows/v2-ci.yml .github/actions/v2-setup/action.yml v2/tools/ci/migration-gates.sh v2/package.json \
  v2/tools/arch v2/pnpm-lock.yaml
git commit -m "ci(v2-ci): v2 workflow with type-check, architecture, unit, contract, migration and compose-smoke lanes"
cd v2
```

- [ ] **Step 7: See it run on GitHub (needs push access to the repository)**

This is the only step that needs GitHub; nothing else of the plan does. Push the branch (`git push -u origin feat/v2-01c-foundation-arch-testkit-ci`) and open a pull request into `main`. In the pull request's Checks tab:

1. Workflow **v2 CI** runs six jobs (five if Step 2 left `compose-smoke` out) and each is green. The `contract` job pulls the three images by digest; GreenMail alone is about 450 MB.
2. v1's **CI** workflow (`ci.yml`) also runs on the pull request, as it does for every pull request; it must be as green as on `main` (B8: this plan changes no v1 file).
3. No **Release Deploy** run appears (no tag was pushed; v2 tags are `jeeta2-<version>`, spec §13.3).
4. The path filter: on a scratch branch from this one, change only `README.md` at the repository root, push, open a draft pull request — **v2 CI** does not start; close the draft and delete the branch.
5. Fail-closed on GitHub: on a scratch branch, add `it.skip('x', () => undefined);` inside a `describe` of `v2/libs/kernel/src/result.spec.ts`, push — the `unit` job fails with `1 test(s) did not run — in v2 a skip is a failure` and the `architecture` job fails on `no-skip.arch.spec.ts`; delete the branch.

Record the run URLs in the pull request description.


### Task 16: Verification — every gate from a clean checkout

The plan's goal end to end: from a fresh checkout of the branch, the rigs work against real Docker, the detector of each of the fourteen rules catches its planted violation and passes on the real tree, the exemption list is empty and counted, a skipped test fails, the test data of the whole tree is clean, every CI lane's command passes, and v1 is untouched.

**Files:** none created; this task only runs commands.

**Interfaces:**
- Consumes: everything of Tasks 1–15 and of plans 01a and 01b.
- Produces: the evidence below, pasted into the pull-request description.

- [ ] **Step 1: Run every gate in a clean worktree**

From the repository root (Docker running; Node 24.21.0 and corepack's pnpm on `PATH` as in plan 01a Task 1 Step 0):

```bash
REPO="$(git rev-parse --show-toplevel)"
# --detach: the branch is checked out in the main worktree, and git refuses a second worktree on the same branch
git worktree add --detach /tmp/jeeta-v2-01c-verify feat/v2-01c-foundation-arch-testkit-ci
cd /tmp/jeeta-v2-01c-verify/v2
pnpm install --frozen-lockfile
pnpm generate
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml || true
pnpm check:catalog
pnpm contracts:check
pnpm build
pnpm typecheck
pnpm lint
pnpm arch
pnpm arch:test
pnpm test
pnpm test:contract
bash tools/ci/migration-gates.sh
pnpm test:smoke
pnpm --silent scan:test-data
```

Expected, in order: `Lockfile is up to date` and `Done in …`; generate silent or Prisma's `Generated Prisma Client` lines for the template; `0`; `catalog check OK (…)`; `contracts in sync with docs/v2/contracts.md (45 files)` (or the count of the document in the checkout); `tsc -b` twice and `eslint .` silent; `✔ no dependency violations found (…)`; `pnpm arch:test` — `Test Suites: 15 passed, 15 total`, `Tests: 40 passed, 40 total`, with the seven `SKIPPED (no config.ts): <svc>` lines of rule 10 (no service of `SERVICE_NAMES` exists yet); `pnpm test` — every package green, the test kit's unit project with `Test Suites: 12 passed` and `Tests: 119 passed` for the suites of plans 01a and 01c (plus any plan 01b added to it), none skipped (the reporter would have failed the run); `pnpm test:contract` — the test kit with its `postgres`, `nats` and `greenmail` suites (`Tests: 14 passed` for plans 01a and 01c) and plan 01b's suites, all green; `migration gates OK (1 service(s): hello)`; the template's smoke green (skip this line only if Task 15 Step 2 left the lane out, and say so); `test data clean (… files)`.

- [ ] **Step 2: Every detector really fails on its fixture**

The specs prove it on every run; once by hand, so the reviewer sees it with the real tools — from `v2/` (still in the worktree):

```bash
(cd tools/arch/fixtures/depcruise && ../../../../node_modules/.bin/depcruise services console libs --config ../../../../.dependency-cruiser.cjs); echo "exit $?"
npx eslint --config tools/arch/fixtures/eslint/eslint.fixture.config.mjs --stdin --stdin-filename services/zzfixture/src/domain/fixture.ts < tools/arch/fixtures/eslint/core-clock-env-timers.ts; echo "exit $?"
```

Expected: dependency-cruiser lists the twelve violations of `core-imports.arch.spec.ts` (`console-contracts-only` ×2, `core-allowed-imports` ×5, `domain-not-to-application`, `no-cross-service`, `no-v1-or-outside-v2` ×2, `prisma-client-only-in-persistence`), `x 12 dependency violations (12 errors, 0 warnings)` and `exit 12`; ESLint lists nine errors on lines 2–10 and `exit 1`.

- [ ] **Step 3: Check what changed outside `v2/` and the commit messages**

```bash
cd "$REPO"   # set in Step 1 (same shell)
git diff --stat main...feat/v2-01c-foundation-arch-testkit-ci -- . ':!v2'
git diff --stat main...feat/v2-01c-foundation-arch-testkit-ci -- backend frontend desktop docker-compose.yml docker-compose.prod.yml docker-compose.local-ai.yml .github/workflows/ci.yml .github/workflows/deploy.yml .github/workflows/cutover.yml .github/workflows/release-desktop.yml
git log main..feat/v2-01c-foundation-arch-testkit-ci --format=%B | grep -ciE 'co-authored-by|claude|anthropic|generated with' || true
docker ps -a --filter label=jeeta-v2-test=1 --filter label=jeeta-v2-ci=1 --format '{{.Names}}'
git worktree remove /tmp/jeeta-v2-01c-verify
```

Expected: the first diff lists exactly `.github/actions/v2-setup/action.yml` and `.github/workflows/v2-ci.yml`; the second prints nothing (spec B8); the `grep` prints `0`; `docker ps` prints nothing.

- [ ] **Step 4: GitHub**

Task 15 Step 7 is the owner's check on GitHub (push access needed): six green jobs (five if the smoke lane waits for the template), the path filter, the fail-closed skip check. Paste the run URLs into the pull request.

No other step of this plan needs real credentials, the target machine or the phone.

**What this plan deliberately does not do:**

- The console lane (unit + Playwright) — plan **04**, which creates `v2/console` (and then adds `console` to the `arch` script's arguments; `console-contracts-only` and the safe-link detector already wait for it).
- The emulator lane — the job `emulator` of `v2-ci.yml`, created by plan **05** and extended by plan **11** (contracts D321; spec §13.1: runs when `v2/services/phone/**` changes and is then required).
- The jobs `ops` and `release` (the latter on `jeeta2-*` tags: images by digest, cosign keyless) — plan **10** (contracts D311).
- The full-stack compose smoke of spec §13.1 layer 5 (mail in → conversation → scripted LLM → reply out) — plan **09**, under the same `test:smoke` script name.
- A Dovecot harness for STARTTLS — not needed (GreenMail serves IDLE, X1); a plan that needs STARTTLS adds it to the kit by Contract addition (contracts §3.8).
- `startNats()`, the kit's re-exports of `InMemoryBus`, `BusCommandClient` and the persistence fakes, `createTestSchema`'s migrate step — plan **01b**.
- Running `describeChannelGatewayContract` against the real channels — plans **06** (mail) and **11** (phone) supply the harnesses; rule 12's run-time half — plan **06**'s component test.
- Sanitising real UI or notification dumps — plans **12** and **13** record them and run `pnpm sanitise` with the attributes and prefixes their apps need; this plan builds the tool, commits no capture.
- Heartbeats, health endpoints, migrations, seeds: this plan adds no service, no table and no seed, so it ships no up/down pair and no supervision surface (PLAN-RULES 6 and 7 apply to service plans).
- Change the later plans' code that rule 14 (Task 12) will meet when it lands — each of those plans does it in its own commit, moving the environment read into `composition/config.ts` and the construction into `composition/` (or, as a reviewed decision, adding a counted exemption with a reason and raising `EXEMPTION_TOTAL` there): plan 05's `services/phone/src/adapters/outbound/adb/process-runner.ts` spreads `process.env` into the child's environment; plan 02's `services/auth/src/composition/seed-operator.ts` and plan 14's three `services/{auth,mail,monitor}/src/composition/cli.ts` default an `env` parameter to `process.env`; plan 03's `services/monitor/src/adapters/outbound/alert-channel.factory.ts` constructs four alert adapters and plan 04's `services/gateway/src/adapters/inbound/http/stream.controller.ts` constructs `ExpressSseConnection` outside `composition/`. Plan 11's helpers (`eventMeta`, `audit`, `SYSTEM_ACTOR`) live in `services/phone/src/application/core.ts`, not under `application/ports/`, so the port-file half does not touch them.
- Merging Contract additions X1–X15 into `docs/v2/contracts.md` — the document's owner.
