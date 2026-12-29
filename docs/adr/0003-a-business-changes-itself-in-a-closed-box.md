# A business changes itself in a closed box

Every business works differently, and writing each difference into Jeeta would never end. So a business
has modules of its own: its agent writes them over MCP in JavaScript, with their own records, screens and
steps, and they run inside Jeeta for that one workspace (`usecases::own_code`, `jt_own_code`). A module
either stands by itself or joins a built-in one as a further tab.

Nothing changes until the workspace's owner says yes, in the panel or through their agent in chat. Before
that a change is tried on a copy of the records, with every module's tests; it is tried again at the yes.
The last change can be taken back in one step, and again after that; the records stay.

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
- A module may also work with nobody there: on a new record, and every few minutes. Then it has the
  permissions of the tools the owner approved and no other, and nothing it does reaches a customer: that
  needs somebody who pressed.
- **The border is the workspace, not the module.** All modules of a workspace share one box and one file.
  A module could read another's records or use a tool that only another named. That is right for modules
  one business wrote for itself; modules that come from another business need a file and a box of their
  own before they are offered.
- Screens run in a sandboxed frame. A frame could still navigate itself elsewhere, so the owner's yes is
  what stands between the code and the people using it.
