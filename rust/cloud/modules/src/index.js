// The Worker Store modules run in (ADR 0006). Jeeta's server alone may call it.
//
//   POST /<place>/<run>   place: one installation, a name that says nothing; run: one job
//     authorization   Bearer <KEY>
//     x-now           when the job was given, in ms: the same for every call of one run
//     x-answers       how many of the box's questions are answered by now
//     x-start: 1      the body is the whole input: the job, the records, the answers so far.
//                     Without it the body is the one new answer.
//   200  what the box says after its earlier questions: the next one, or its end with the records
//        x-looks      how long it ran, in looks at the clock (box.js)
//   410  the run is not here (any more): start it again with everything
//
// Nothing is kept: a run is in memory until its end, and nothing of it is written or logged.

import { DurableObject } from "cloudflare:workers";
import box from "../dist/box.wasm";
import { start } from "./box.js";

const PATH = /^\/([0-9a-f]{32})\/([0-9a-f]{32})$/;
const STOPPED = '{"done":{"out":{"Err":"The code stopped unexpectedly (it may have passed the memory limit)"},"data":null}}\n';

/** One installation: a business's own copy of a module. No two businesses ever meet in one. */
export class Installation extends DurableObject {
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
    // Its earlier questions stand first, as many as were answered.
    let from = 0;
    for (let i = 0; i < answers && from >= 0; i++) from = said.bytes.indexOf(10, from) + 1 || -1;
    const headers = { "x-looks": String(said.looks) };
    const rest = from < 0 ? [] : said.bytes.subarray(from);
    if (said.error !== null || rest.length === 0) return new Response(STOPPED, { headers });
    if (said.waits) this.waiting = { run, answers, input };
    return new Response(rest, { headers });
  }
}

export default {
  async fetch(request, env) {
    if (!(await allowed(request.headers.get("authorization") ?? "", env.KEY))) return new Response(null, { status: 401 });
    const path = PATH.exec(new URL(request.url).pathname);
    if (request.method !== "POST" || !path) return new Response(null, { status: 404 });
    // `EU` is off in the test alone: the runtime on its own knows no places.
    const all = env.EU === false ? env.INSTALLATIONS : env.INSTALLATIONS.jurisdiction("eu");
    return all.getByName(path[1]).fetch(request);
  },
};

async function allowed(told, key) {
  if (!key) return false;
  const hash = (text) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return crypto.subtle.timingSafeEqual(await hash(told), await hash(`Bearer ${key}`));
}
