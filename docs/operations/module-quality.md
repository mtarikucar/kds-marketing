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
| 10 to 12 December 2026 | A real ad on Meta was planned, reviewed by the platform, run and ended by its end date: 1,505 impressions, 78 clicks. Read again on 2 January 2027, its totals and its breakdown agree | Ads |
| 2 January 2027 | One campaign of one email to a mailbox of our own: written and launched without a refusal and accepted by the mail server within a minute. It had not shown up in that mailbox half an hour later, so its arrival was not seen | Outreach |
| 2 January 2027 | Every main step tried once in a live trial workspace, none refused: a part drawn in two versions with a file; an idea proposed, decided, planned and started; an order opened and moved; a goal set, sources compared and a review written; a file added and read by an agent | Design, Ideas, Sales, Past results, Materials |
| not yet | A campaign to other businesses, a real call that is answered | Outreach, Calls |

## Measured

The last 500 agent calls of one busy workspace, 31 December 2026, 08:02 to 21:28 Istanbul.

- Speed: most answers under 0.4 seconds. One check of a planned post took 16.3 seconds (Calendar). Ads,
  Outreach, Calls and Past results had only one or two calls each. Design had none.
- First try: conversations and the knowledge base were worked without refusals that repeat. A content
  package was refused 20 of 23 times (Studio), a check of a planned post 8 of 20 (Calendar).

All agent calls of the same workspace, 28 December 2026 to 1 January 2027, about 3,000 (a refused write is one the agent
had to send again):

| Module | Calls | Half answered within | 95% within | Writes | Refused |
| --- | --- | --- | --- | --- | --- |
| Inbox | 806 | 15 ms | 385 ms | 80 | 14 |
| Materials | 398 | 17 ms | 44 ms | 215 | 22 |
| Calendar | 382 | 21 ms | 841 ms | 148 | 25 |
| Studio | 134 | 13 ms | 239 ms | 83 | 31 |
| Ideas | 83 | 20 ms | 397 ms | 15 | 3 |
| Prospects | 79 | 15 ms | 200 ms | 29 | 0 |
| Knowledge base | 64 | 26 ms | 46 ms | 4 | 0 |
| Sales | 29 | 18 ms | 49 ms | 4 | 0 |
| Ads | 15 | 18 ms | 90 ms | 1 | 1 |
| Outreach | 13 | 20 ms | 39 ms | 1 | 1 |
| Calls | 10 | 16 ms | 26 ms | 1 | 1 |
| Past results | 10 | 22 ms | 46 ms | 1 | 0 |

- Studio: 25 of the 28 deliveries of 29 and 31 December were refused, all before a refusal named everything at once. On
  2 January 2027 two were tried in a live trial workspace: the first was refused once, for a rule the tool did not state
  (it does now), and accepted at the second try; the next was accepted at the first.
- Ads: the first real campaign, 10 and 11 December, needed several tries; one of 27 December was built at once.
- Design, 2 January 2027, a live trial workspace: 5 calls, the slowest 46 ms.

Many installations, 1 January 2027, a development build with PostgreSQL on a test machine, one business
with no and then with 200 idle installations of its modules:

- An agent's read at the business or in an installation took the same time: ideas 10.6 and 10.3 ms, pending
  work 36 and 40 ms, the module list 18 and 19 ms.
- One pass of all background jobs grew from 0.3 to 10 seconds, about 50 ms for each installation. An idle
  installation is visited by the jobs of its module and of the workspace, so it is not free.

The last 500 agent calls of the same workspace, 1 January 2027, 23:04 to 2 January, 15:29 Istanbul: half answered
within 14 ms, 95% within 0.42 seconds. Calendar, 26 calls: 12 and 363 ms, the slowest 1.4 seconds; its two checks of
a planned post that were carried out took 0.2 and 0.3 seconds. The 16.3 seconds of 31 December did not come back.

## Under load

2 January 2027, not in production: the release build, PostgreSQL and the agents together on one machine of 4 cores.
41 businesses, the largest with 8,600 conversations, 170,000 messages and 9,000 ideas. Agents that never pause, three
reads to one write, in all 13 modules at once:

| Agents at once | Calls a second | Half answered within | 95% within | 99% within |
| --- | --- | --- | --- | --- |
| 10 | 293 | 21 ms | 113 ms | 179 ms |
| 100 | 356 | 203 ms | 591 ms | 1.8 s |

- No call failed by the load. Jeeta used 1.3 cores and 314 MB: the machine, shared with the agents, was the limit.
- The slowest: opening an order (half within 1.5 seconds with 100 agents; the orders of one business wait for each
  other), the whole flow and the waiting work of the largest business (0.4 to 0.5 seconds each).
- Ads, Calendar, Calls, Design, Knowledge base, Materials, Outreach and Past results had few records or none.
- Found and repaired by it: every small answer waited 40 ms for the network, and a large inbox was sorted again for
  every page (the waiting work of the largest business took 1.3 seconds, now 0.4).

## Size

Lines of use case code, 1 January 2027: Inbox 36,600 (no file over 2,000), Studio 19,900, Calendar 12,900,
Ads 10,200, Materials 8,700, Knowledge base 7,800, Past results 7,400, Calls 7,200, Outreach 5,800, Ideas
4,300, Prospects 4,700, Sales 1,900, Design 1,300. The ground they all stand on (the strategy chain, the
brake, permissions) is 2,900. Where one module uses another's code, and the files over 2,000 lines, are two
lists in `rust/crates/jt_archtest/tests/module_links.rs` that may only get shorter.

## Not measured

- Behaviour under load of the modules that had few records, and many installations that all have work.
- Speed and ease of Store modules.
- The screens with a screen reader, or by a person on a phone.
