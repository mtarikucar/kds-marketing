# A module passes an inspection before a person sees it

Any business may make a module, and one person used to decide alone whether it goes on sale. He read the code with no
measure beside it, and what he overlooked went to every buyer. Now a machine holds every version against the same
criteria first (`usecases/showcase_gate.rs`), and only what passes waits for him.

- **Four sets of criteria.** The 22 questions every module answers; the way of working (settled, specified, tested,
  reviewed); the architecture (it stands alone and meets others through typed topics); and what a software product is
  measured by elsewhere.
- **Four verdicts.** What a machine settles either passes or fails, and a failure keeps the version from being sent. What it
  only sees goes to the reviewer to read. A limit that is Jeeta's own (one server, so no availability of its own per module) is
  named and held against nobody; else no module could be sold.
- **Tests are weighed, not counted.** Each part of a module is left out in turn, and a test has to fail. Coverage says
  that a line ran; this says that somebody would notice.
- **How it was made is the maker's word**, except where a machine can check it: every story names the test that shows
  it. We do not ask for the maker's repository, as most modules are made in a chat and have none.
- **The same for everybody, ourselves included.** An agent runs it as often as it likes before sending
  (`jeeta_showcase_check`), and it says everything at once. Jeeta's own modules are held against it too; they are not
  sold, so it stops nothing there.
- **The rules have a number.** Whoever makes them stricter raises it, and what waits or is listed is inspected again by
  itself. One listed before and failing now stays listed: taking a module from businesses that use it is a person's
  decision.

No model judges anything here. Its answer would differ from day to day, and a maker could not tell what to change.
