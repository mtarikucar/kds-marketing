# A business changes itself in a closed box

Every business works differently, and writing each difference into Jeeta would never end. So a business
has modules of its own: its agent writes them over MCP in JavaScript, with their own records, screens and
steps, and they run inside Jeeta for that one workspace (`usecases::own_code`, `jt_own_code`). A module
either stands by itself or joins a built-in one as a further tab.

Nothing changes until the workspace's owner says yes, in the panel or through their agent in chat. Before
that a change is tried on a copy of the records, with every module's tests; it is tried again at the yes.
The last change can be taken back in one step, and again after that; the records stay.

One thing comes without a new yes: a newer version of a module from the store that may do no more than the
one the owner agreed to. The same trial on a copy holds it out, it is taken back the same way, and the
owner may keep the version they have (`usecases::showcase_updates`).

- **The code runs in a process of its own**, started for one job (`jeeta own-box`). The process closes
  itself before it reads a line of that code: it may compute, read and write the two pipes it was given,
  and nothing else. It opens no file, no socket and no program (seccomp), and time and memory end
  (limits, then the server's kill). QuickJS and SQLite already keep the code from all that; the process is
  for the day one of them has a hole. Where the box does not close, no business's code runs.
- **The box is a function of bytes.** The records go in through the pipe and come back through it; the
  server only moves them and never opens a file that a business's code has written.
- The records are one SQLite file per workspace, not Postgres tables: the code may make any table it
  wants without touching anyone else's. They lie under `JEETA_FILES_DIR`, so the same backup holds them.
- The code reaches Jeeta only through Jeeta's own tools, as whoever pressed, with that caller's
  permissions, and only the tools the owner saw in the proposal. Tools that spend money, cannot be
  undone or run the account itself are closed to it.
- What the code asks Jeeta to do is put down in the same step as its own records, and only then done. If
  the server stops in between, the module is told which work never began and which has an unknown outcome;
  Jeeta repeats neither.
- A module may also work with nobody there: on a new record, and every few minutes. Then it has the
  permissions of the tools the owner approved, and of those only the ones on a list of work that stays
  inside Jeeta (`usecases::own_code::ALONE`). The list names what is allowed, so a tool added later stays
  closed until somebody has judged that it cannot reach a customer.
- **The border is the business that wrote the code.** The modules a business wrote for itself share one box
  and one file: one of them could read another's records or use a tool that only another named, which is
  right between modules of one hand. A module that came from another business runs in a box with nothing
  else in it and keeps its records in a file of its own, named after the offer. That stays so when the
  business's agent changes it, for most of its code is still the seller's. The file outlives the module
  by 30 days, in which only the same offer finds it again and the business reads it out as before; then it
  is deleted with every copy kept for going back. The server's own backups are left to run out.
- Within that border the modules of one business may call each other (`ctx.call`, `emit`), which ADR 0001
  dropped for Jeeta's own. The reason there was that swapping a step needed new Jeeta code; here the same
  agent writes both sides and tries them together. Between a module of the business and one of Jeeta, 0001
  holds: records and tools.
- Screens run in a sandboxed frame without the panel's cookie or the network. The panel's policy
  (`frame-src`) lets no frame go to another address, and the panel closes one that tries.
