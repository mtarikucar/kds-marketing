# The method, as this repository runs it

The skills in `.claude/skills/` are unmodified copies of
[mattpocock/skills](https://github.com/mattpocock/skills) (MIT). This page holds what is ours. Where the
two differ, this page wins.

## Following a skill without a slash command

Many of the skills (`implement`, `to-spec`, `to-tickets`, `grill-with-docs`, `triage`, `retro` and more)
start only when a person types them, so the Skill tool refuses them. In a session where nobody types
commands, open `.claude/skills/<name>/SKILL.md` and follow it as written. When it says to call the Skill
tool for `tdd`, `grilling`, `domain-modeling`, `codebase-design` or `code-review`, do that; if the tool is
missing, read that file instead. `code-review` means the copy in this repository, not a built-in command
of the same name.

## Who answers which question

- **Facts** are looked up, never asked.
- **Product questions** (what a customer sees, what a word means, what is out of scope) go to tarik, in
  Turkish, in one round, each with a recommended answer.
- **Technical questions** (seams, schema, module shape, ticket size) are settled by whoever builds and
  written into the spec or the pull request. Skills that say "check with the user" about seams or ticket
  breakdown mean this.
- When a request already answers the product questions, there is nothing to grill: start.
- Anything bigger than one session starts building after tarik has agreed to the spec.

## Seams

Test at the highest existing one that shows the behaviour:

1. use cases in `rust/crates/jt_app/tests/`
2. HTTP and MCP surface in `rust/crates/adapters/jt_panel_http` and `jt_mcp`
3. storage in `rust/crates/adapters/jt_pg` (needs `JEETA_TEST_DATABASE_URL`)
4. panel screens in `rust/panel/src/**/*.test.tsx`
5. a business's own code, which needs the real program for its closed box, in `rust/bin/jeeta/tests/own_code.rs`
6. the Worker Store modules run in, in Cloudflare's own runtime, in `rust/cloud/modules/test/`, and the server's
   side of it in `rust/crates/adapters/jt_own_code/tests/away.rs`
7. backup, off-site copy and restore, with the real scripts, in `rust/scripts/tests/`

While iterating, run the one test file. The full suite runs in CI on the pull request.

## Finished

A ticket is finished when the behaviour was seen working where the customer meets it, not when tests
pass or the merge goes live. Say which of the two was checked.

## Ending a session

After a build that went sideways, follow `retro`. Its findings go to the narrowest home: an automated
check first, then `CODING_STANDARDS.md`, and `CLAUDE.md` last.

## Updating the skills

`skills-lock.json` pins the upstream commit. To move to a newer one, re-add from the new commit and read
the diff in the pull request, because these files steer every agent here:

```sh
npx skills@1.12.2 add https://github.com/mattpocock/skills/tree/<full-sha> -a claude-code --copy --skill <name>
```

Do not edit the copies; put our differences on this page.
