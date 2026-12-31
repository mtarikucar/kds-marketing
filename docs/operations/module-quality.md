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

## Size

Lines of use case code, 31 December 2026: Inbox 35,500 (one file of 8,000), the engine Studio, Calendar,
Ads, Materials, Past results and Ideas share 25,900, Knowledge base 7,800, Calls 7,200, Outreach 5,800,
Prospects 3,800, Sales 1,600, Design 1,300.

## Not measured

- Behaviour under load, for any module.
- Speed and ease of Store modules.
- The screens with a screen reader, or by a person on a phone.
