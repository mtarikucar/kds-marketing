// The Worker Store modules run in (ADR 0006). Jeeta's server alone may call it.
//
//   POST /<place>/<run>   place: one taking, a name that says nothing; run: one job
//     authorization   Bearer <KEY>
//     x-now           when the job was given, in ms: the same for every call of one run
//     x-answers       how many of the box's questions are answered by now
//     x-start: 1      the body is the whole input: the job, the records, the answers so far.
//                     Without it the body is the one new answer.
//   200  what the box says after its earlier questions: the next one, or its end with the records
//        A run that used up what a Worker is given ends here as well: that is the code's doing.
//   410  the run is not here (any more): start it again with everything
//
// Nothing is kept: a run is in memory until its end, and nothing of it is written or logged.

import { DurableObject } from "cloudflare:workers";
import box from "../dist/box.wasm";
import { start } from "./box.js";

const PATH = /^\/([0-9a-f]{32})\/([0-9a-f]{32})$/;
/** How Cloudflare says that a Durable Object passed its limits. */
const USED_UP = /exceeded its (CPU time|memory) limit/i;
const STOPPED = '{"done":{"out":{"Err":"The code stopped unexpectedly (it may have passed the memory limit)"},"data":null}}\n';

/** One taking: a module as one business took it. No two businesses ever meet in one. */
export class Taking extends DurableObject {
  /** The run that waits for an answer: { run, input }. */
  waiting = null;

  async fetch(request) {
    const [, , run] = PATH.exec(new URL(request.url).pathname);
    const answers = Number(request.headers.get("x-answers"));
    const body = new Uint8Array(await request.arrayBuffer());
    let input;
    if (request.headers.get("x-start") === "1") {
      input = [body];
    } else if (this.waiting?.run === run && this.waiting.answers === answers - 1) {
      input = [...this.waiting.input, body];
    } else {
      return new Response(null, { status: 410 });
    }
    this.waiting = null;
    const said = await start(box, input.filter((b) => b.length), Number(request.headers.get("x-now")));
    const rest = after(said.written, answers);
    if (said.error !== null || rest.length === 0) return new Response(STOPPED);
    if (said.waits) this.waiting = { run, answers, input };
    // Piece by piece: the records are large beside the memory there is.
    return new Response(new ReadableStream({
      pull(to) {
        const piece = rest.shift();
        if (piece) to.enqueue(piece); else to.close();
      },
    }));
  }
}

/** What was written after the first `lines` lines: its earlier questions, as many as were answered. */
function after(written, lines) {
  for (let i = 0; i < written.length; i++) {
    let from = 0;
    while (lines > 0) {
      const end = written[i].indexOf(10, from);
      if (end < 0) break;
      from = end + 1;
      lines--;
    }
    if (lines === 0) return [written[i].subarray(from), ...written.slice(i + 1)].filter((b) => b.length);
  }
  return [];
}

export default {
  async fetch(request, env) {
    if (!(await allowed(request.headers.get("authorization") ?? "", env.KEY))) return new Response(null, { status: 401 });
    const path = PATH.exec(new URL(request.url).pathname);
    if (request.method !== "POST" || !path) return new Response(null, { status: 404 });
    // `EU` is off in the test alone: the runtime on its own knows no places.
    const all = env.EU === false ? env.TAKINGS : env.TAKINGS.jurisdiction("eu");
    try {
      return await all.getByName(path[1]).fetch(request);
    } catch (e) {
      // Anything else is this place's fault, and Jeeta runs the module itself.
      return USED_UP.test(String(e)) ? new Response(STOPPED) : new Response(null, { status: 503 });
    }
  },
};

async function allowed(told, key) {
  if (!key) return false;
  const hash = (text) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return crypto.subtle.timingSafeEqual(await hash(told), await hash(`Bearer ${key}`));
}
