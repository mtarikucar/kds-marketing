# Jeeta

Live product: `rust/` (Rust server) and `rust/panel/` (React panel). `backend/`, `frontend/` and the
root `README.md` below its first note describe the retired v1: change them only when asked to.

- **Base branch: `design/jeeta-refinement`.** `main` is old. Branch from it and target it.
- **A merge there that touches `rust/**` or `site/landing/**` goes live by itself** in about ten minutes.
- **Whatever the panel can do, a connected agent can do over MCP**, approvals, ads, spending and writing
  to customers included; nobody should ever have to open the panel (`docs/adr/0003`). A test fails for a
  panel action without a way for agents.
- **Never merge a pull request by an outside contributor (`Enesgnnc`), or carry its commits into
  another branch, without tarik's own yes for that pull request.** GitHub does not stop you; this
  rule does.
- The repository and its issues are public: no customer names, messages, phone numbers, keys or
  server details in code, issues, specs or pull requests.

## How we work

Development follows Matt Pocock's skills, installed in `.claude/skills/`. Pick the path by size and
follow the named skill files:

| Work | Path |
| --- | --- |
| Small change, one session | settle open questions (`grilling`) → `implement` |
| Bigger than one session | `grill-with-docs` → `to-spec` → `to-tickets` → `implement` per ticket |
| Bug | `diagnosing-bugs` → `implement` |
| Reported issue | `triage` |

`implement` runs `tdd` and ends with `code-review`; the pull request body follows `pr`. Skip the path
only for a change with no behaviour in it (text, a comment, a dependency bump).

Read `docs/agents/method.md` before your first change: it says who answers which question, and how to
follow a skill when nobody is there to type its slash command.

## Agent skills

### Issue tracker

GitHub Issues of `mtarikucar/kds-marketing`; external pull requests are not a triage surface. See
`docs/agents/issue-tracker.md`.

### Triage labels

The five default labels. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.

## Where things are

- Run, test, crate layout: `rust/README.md` (long: read by heading), `rust/Makefile`
- Panel: `rust/panel/README.md`
- Review rules: `CODING_STANDARDS.md`
- Contributor guide: `CONTRIBUTING.md`
- `docs/superpowers/`: specs and plans written before 27 Dec 2026. History; new specs are issues.
