# Store modules run away from the server

A module a business took from the Store is code Jeeta did not write and that business did not either. One
offer may run in many businesses. ADR 0004 closed every module into a process of its own on Jeeta's server;
what came from the Store now runs at Cloudflare instead (`cloud/modules`), away from everybody's records.

- **It is the same box.** ADR 0004 made the box a function of bytes: a job and records in, an answer and
  records out. The same program (`jt_own_box`) is compiled to WebAssembly and started by a Worker. There is
  one engine and one set of tests. Time, questions and sizes have the same limits; the stack and the memory
  are smaller there. So a module is also opened and tested there before it is offered.
- **The records stay with Jeeta.** They are at Cloudflare only while a job runs, inside the EU, in memory.
  So the backup, the trial on a copy, the undo and the deletion are those of ADR 0004, unchanged.
- **Each taking has a place of its own**, a Durable Object named by a hash of the business and the offer.
  Each job gets a new instance with new memory: two businesses that took the same module never share any.
- **No key goes in.** The box gets two pipes and a clock. What the code asks Jeeta comes back to the
  server, which checks the module's approved tools and the caller's permissions, and answers.
- **A question ends the call.** The answer goes in the next call and the job runs again from its start with
  the answers so far. The clock and the random numbers begin alike, so it comes to the same place, and
  Jeeta is asked each question once. This needs no open connection. Its price: what the code computes before
  a question is computed again for each answer, and all of it together has 20 seconds.
- **When the place does not answer, the module runs in the box on the server.** That is safe because a run
  changes nothing by itself; it begins anew, and asks again. Code that is late or uses up its memory is stopped
  and never brought to the server, or a module could choose where it runs. It is also how Jeeta leaves Cloudflare, should it have to.
- **A module that keeps records of people's health never runs there**; Cloudflare's terms do not allow them. The seller says whether a
  module keeps any, the reviewer and the buyer read it, and such a module runs in the box on the server. What a
  business once had with such a version stays on the server, also when a later version says it keeps none.
- **Jeeta answers for what runs there**, so the reviewer says who a seller is before a module with code is
  listed, and again when the business has a new owner. A machine marks lines worth a second look and shows what
  changed; it refuses nothing, for the box holds whatever the code says.
- A business's own modules stay in the box on the server: their code and records are of one hand.

We did not use Dynamic Workers, Cloudflare's own way to run code it is handed. The code would run in their
engine and not in ours, records would have to live there or be copied both ways, and each business and
version costs by the day.
