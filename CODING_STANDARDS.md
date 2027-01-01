# Coding standards

Read during review (`code-review`). Only what a machine cannot check belongs here: formatting, lints,
crate boundaries, tenant scoping, HTTP/MCP parity and banned dependencies are already enforced by
`make check` in `rust/` (`jt_archtest`, `deny.toml`, clippy) and by the panel's typecheck and tests.

## Product

- **Nothing is written for one customer.** Rules, layouts and names hold for every workspace. A
  customer's name in a condition is a defect.
- **Every module works alone.** A change that needs a second module installed breaks ADR-0001.
- **No code for one agent or one source.** A new one attaches through the existing connection, or the
  connection is widened for all.
- **Nobody has to open the panel.** Whatever a person can do there, a connected agent can do: a new
  panel-only use case brings its row in `panel_steps::STEPS`. A step a person decides refuses an agent
  with `human_required`, and then runs on that person's words (ADR-0003).
- **A refusal says what to do next**, to a person and to an agent alike.
- **Another module's work is asked for through a topic, a service or the ground in `studio/`**, not by a
  new line in the list of links (`module_links.rs`): that list only gets shorter.

## Panel

- **Screens explain themselves by layout and state, not by paragraphs.** Detail opens on demand.
- **Say it in the customer's words**: `GLOSSARY.md` terms, plain English. No code names on screen.
- **Jeeta speaks English only**: every text it shows, sends to a member or tells an agent. What a business
  sends to its own customers stays in the customer's language. Two tests hold it: `english.test.ts` in the
  panel, `english_only.rs` in `jt_archtest`.
- **A screen handles loading, empty, error and phone width** before it is finished.

## Data

- **A migration that has been live is never edited**; add the next number, with its `down`.
- **An outside call whose answer is unknown is not repeated blindly.** It may have sent the message or
  charged the card: settle it first.

## Tests

- **A test names a behaviour a user would recognise**, at a seam listed in `docs/agents/method.md`.
- **A bug fix brings the test that was red before it.**
- **A provider mock returns what that provider really returned**, from a recorded answer or its docs.

## Pull requests

- **One behaviour per pull request.** Unrelated repairs get their own.
- **A change customers notice brings a release note**, `rust/panel/release-notes/<short-name>.json`
  (format in `rust/panel/README.md`), without a version number.
- **A change to what one of Jeeta's modules does is a new version of it** when a business could want
  the old way back: a line in `usecases/releases.rs`, and the code asks `releases::on`. The old way
  stays at least 30 days. A repair, new text and a new screen are not versions.
- **Never push a `v*.*.*` tag**: it starts the retired system's deploy.
