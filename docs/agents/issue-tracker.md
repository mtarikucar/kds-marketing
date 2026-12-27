# Issue tracker: GitHub

Issues and specs live as GitHub issues in `mtarikucar/kds-marketing`. File only there, never in
`mattpocock/skills`.

**Public.** Anyone can read them. Leave out customer names, messages, phone numbers, prices agreed with a
customer, keys and server details; describe the case without the person.

**Language.** Titles and bodies in Turkish, in the words of `GLOSSARY.md`. Keep the template headings of
the skills as they are.

## Commands

Claude Code cloud sessions can only use the REST form (`gh api`); `gh issue` and `gh pr` are refused
there. On your own computer either form works. `R=repos/mtarikucar/kds-marketing`.

| Do | REST |
| --- | --- |
| Create | `gh api $R/issues -f title='…' -F body=@body.md -f 'labels[]=ready-for-agent'` |
| Read | `gh api $R/issues/<n>` and `gh api $R/issues/<n>/comments` |
| List | `gh api "$R/issues?state=open&labels=ready-for-agent&per_page=100"` (skip rows with `pull_request`) |
| Comment | `gh api $R/issues/<n>/comments -F body=@comment.md` |
| Add / remove a label | `gh api $R/issues/<n>/labels -f 'labels[]=…'` / `gh api -X DELETE $R/issues/<n>/labels/<label>` |
| Make a sub-issue | `gh api $R/issues/<parent>/sub_issues -F sub_issue_id=<child id>` |
| Mark blocked | `gh api $R/issues/<child>/dependencies/blocked_by -F issue_id=<blocker id>` |
| Open blockers | `gh api $R/issues/<n> --jq .issue_dependencies_summary.blocked_by` |
| Close | comment first, then `gh api -X PATCH $R/issues/<n> -f state=closed` |

The two ids are database ids: `gh api $R/issues/<n> --jq .id`, not the `#number`.

## Taking and finishing a ticket

- A ticket is free when it is open, labelled `ready-for-agent`, has no open blocker, no assignee and no
  "I am on this" comment.
- Take it: assign yourself. An outside contributor cannot, so they comment instead, and that counts.
- Name it in the pull request as `Ticket: #<n>`. `Closes #<n>` closes the ticket only when the pull
  request targets the repository's default branch, so after the merge check that the ticket is closed.

## Pull requests as a triage surface

**PRs as a request surface: no.**

## When a skill says "publish to the issue tracker"

Create a GitHub issue.

## When a skill says "fetch the relevant ticket"

Read the issue, its comments, and its parent spec if it has one.

## Wayfinding operations

Used by `wayfinder`. The map is one issue labelled `wayfinder:map` with Notes, Decisions so far and Fog;
its tickets are sub-issues labelled `wayfinder:research`, `wayfinder:prototype`, `wayfinder:grilling` or
`wayfinder:task`. Create these labels the first time a map is made.

- **Frontier**: `gh api "$R/issues/<map>/sub_issues?per_page=100" --jq '.[] | select(.state=="open" and (.assignees|length)==0 and .issue_dependencies_summary.blocked_by==0) | "#\(.number) \(.title)"'`
- **Claim**: assign yourself before anything else.
- **Resolve**: comment the answer, close the ticket, add a line with its link under `## Decisions so far`.
