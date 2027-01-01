# What each module was seen to do

`jeeta_modules_quality` answers the same 22 questions for every module. Where an answer says a module meets
one, it names what shows it: a test by its name, or a heading of this page when only real use can show it. The answers live in
`rust/crates/jt_app/src/usecases/quality.rs`; change one there together with its proof, and write down here
what was seen, when and where. A test passing is not a live sighting.

## Seen in real use

| When | What | Modules |
| --- | --- | --- |
| 22 December 2026 | Worked on its own, with no other module, in a live trial workspace | Knowledge base, Studio, Materials, Prospects, Design, Past results, Ideas, Sales |
| December 2026 | Worked live together with other modules only | Inbox, Calendar |
| December 2026 | Orders opened, moved and paid in daily use | Sales |
| not yet | A real ad, a real campaign to businesses, a real call | Ads, Outreach, Calls |

## Measured

The last 500 agent calls of one busy workspace, 31 December 2026, 08:02 to 21:28 Istanbul.

- Speed: most answers under 0.4 seconds. One check of a planned post took 16.3 seconds (Calendar). Ads,
  Outreach, Calls and Past results had only one or two calls each. Design had none.
- First try: conversations and the knowledge base were worked without refusals that repeat. A content
  package was refused 20 of 23 times (Studio), a check of a planned post 8 of 20 (Calendar).

Many installations, 1 January 2027, a development build with PostgreSQL on a test machine, one business
with no and then with 200 idle installations of its modules:

- An agent's read at the business or in an installation took the same time: ideas 10.6 and 10.3 ms, pending
  work 36 and 40 ms, the module list 18 and 19 ms.
- One pass of all background jobs grew from 0.3 to 10 seconds, about 50 ms for each installation. An idle
  installation is visited by the jobs of its module and of the workspace, so it is not free.

## Size

Lines of use case code, 1 January 2027: Inbox 36,600 (no file over 2,000), Studio 19,900, Calendar 12,900,
Ads 10,200, Materials 8,700, Knowledge base 7,800, Past results 7,400, Calls 7,200, Outreach 5,800, Ideas
4,300, Prospects 4,700, Sales 1,900, Design 1,300. The ground they all stand on (the strategy chain, the
brake, permissions) is 2,900. Where one module uses another's code, and the files over 2,000 lines, are two
lists in `rust/crates/jt_archtest/tests/module_links.rs` that may only get shorter.

## Not measured

- Behaviour under load, for any module, and many installations that all have work.
- Speed and ease of Store modules.
- The screens with a screen reader, or by a person on a phone.
