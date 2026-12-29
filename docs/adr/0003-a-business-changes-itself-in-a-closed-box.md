# A business changes itself in a closed box

Every business works differently, and writing each difference into Jeeta would never end. An outside
agent acting as the business's operations director (operasyon direktörü) writes real code for that one
business: its own functions, records, screens and steps. The code runs in `jt_director`, a JavaScript
engine (QuickJS) over a SQLite file of that workspace. It has no network, file or Postgres access, and
limits on time and memory. A module either stands by itself or joins a built-in one as a further tab.

Nothing changes until the workspace's owner says yes in the panel. Before a proposal reaches the owner
it is tried on a copy of the records, with every module's tests; it is tried again at the yes. The last
version can be taken back.

- The code reaches Jeeta only through its own tools, as the person who presses, with that person's
  permissions, and only the tools the owner saw in the proposal. Tools that spend money or cannot be
  undone are closed to it.
- A module may also work with nobody there: what it `does` runs every few minutes as Jeeta itself. The
  proposal names each of these in the owner's words, and the trial runs them twice, so that nothing is
  asked for a second time. The clock is the module's code, never the director.
- Code alone can count and remind, but much of the work is reading, weighing and writing. So a module may
  give Claude a piece of it (`claude` among what it uses, seen by the owner in the proposal): a session of
  its own that can only read answers in text, and the module goes on with that. At most sixty a day. The first
  three a proposed module would give are done while it waits, so that the owner tries it with real answers.
  The answer is read from what customers wrote: what goes out to a customer needs a person's press.
- Its records are SQLite files beside the server, not Postgres tables: the code may make any table it
  wants without touching anyone else's. They need their own backup.
- The director is an outside agent like any other (ADR 0002). It does not work by the clock:
  `rust/scripts/director.py` holds one call to Jeeta open (`jeeta_director_wait`), which answers the
  moment the owner writes or decides something or something happens in the business. It may read every
  record of the workspace, its own modules' included, and the owner may write to it at any moment.
- Its job is that the whole business runs, so nobody tells it where to look. The same call answers with
  what it owes the business: first a map of how the work really goes, from its own reading, then each
  step the map says Jeeta does not carry, in the order the director itself gave them, worst first. Each
  is given once until it changes, and while three proposals wait for the owner only the worst; that
  bounds the work without a clock. When every step had its turn, nothing waits and some still stand open, it
  is given all of them at once, to find what holds them back together: again after each word or no of the
  owner and each version, and at most three times between those.
- Whoever wrote a proposal reads it kindly. So before anything else a new one is looked at by a separate
  session of Claude that knows nothing of how it came about and can change nothing: it reads the code,
  runs it on a copy of today's records and answers only with what is wrong. The director corrects that
  and proposes anew, at most three looks until the owner speaks: before the last one it keeps only the part that held; what the
  last one finds the owner reads on the proposal. It costs one more session per proposal.
- What an approved module's `watch` finds stands at the top of the owner's page as long as it is so, and is
  counted in the side menu with the proposals and the director's unread words. The director is told of it
  too, but the owner does not depend on it passing that on. Nothing rings a phone yet.
- Much of a business lives in other systems. A local copy may open some of them to the director and its
  modules, to read only.
- Screens run in a sandboxed frame of their own. A frame could still navigate itself elsewhere, so the
  owner's yes is what stands between the code and the people using it.

The whole feature is off unless `JEETA_DIRECTOR_DIR` is set. It is not on in production.
