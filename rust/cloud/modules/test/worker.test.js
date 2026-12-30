// The Worker as it stands, in Cloudflare's own runtime (workerd), with the real box: `./build.sh` first.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { after, before, test } from "node:test";
import { KEY, local } from "./local.js";

let worker;
before(async () => { worker = await local(); });
after(() => worker?.dispose());

const id = () => randomBytes(16).toString("hex");
const line = (o) => Buffer.from(JSON.stringify(o) + "\n");
const call = (place, run, body, headers = {}) =>
  worker.dispatchFetch(`http://box/${place}/${run}`, {
    method: "POST",
    body,
    headers: { authorization: `Bearer ${KEY}`, "x-now": "1767052800000", "x-answers": "0", "x-start": "1", ...headers },
  });
/** One call of a module whose function's body is `code`. */
const job = (code, data = Buffer.alloc(0)) =>
  Buffer.concat([
    line({
      data: data.length,
      modules: [{ key: "a", code: `export default {title:"A",about:"x",functions:{f:{about:"f",write:true,run(ctx,i){${code}}}}}` }],
      work: { op: { op: "call", args: { module: "a", fn: "f", input: {}, person: {}, now: "2026-12-30T00:00:00Z" }, keep: true } },
    }),
    data,
  ]);
const said = async (answer) => {
  assert.equal(answer.status, 200);
  const all = Buffer.from(await answer.arrayBuffer());
  const end = all.indexOf(10);
  return { ...JSON.parse(all.subarray(0, end)), records: all.subarray(end + 1) };
};
const result = async (answer) => (await said(answer)).done.out;

test("nobody without the key gets in", async () => {
  for (const authorization of ["", "Bearer ", "Bearer wrong"]) {
    assert.equal((await call(id(), id(), job("return 1"), { authorization })).status, 401);
  }
});

test("a function runs and its records come back", async () => {
  const place = id();
  const table = await said(
    await call(place, id(), line({ data: 0, modules: [], work: { prepare: { steps: [["a", [{ id: "a-1", sql: "create table t(x text)" }]]] } } })),
  );
  const added = await said(await call(place, id(), job('ctx.run("insert into t values (?)", "ü"); return ctx.all("select * from t")', table.records)));
  assert.deepEqual(added.done.out.Ok.result, [{ x: "ü" }]);
  assert.equal(added.done.data, added.records.length);
});

const ASKS = 'const a = ctx.jeeta.read("one", {}); const b = ctx.jeeta.read("two", { a }); return [a, b]';

test("a question is answered in a further call", async () => {
  const [place, run] = [id(), id()];
  const next = { "x-start": "0" };
  assert.equal((await said(await call(place, run, job(ASKS)))).ask.tool, "one");
  const two = await said(await call(place, run, line({ Ok: 5 }), { ...next, "x-answers": "1" }));
  assert.deepEqual(two.ask, { module: "a", tool: "two", args: { a: 5 } });
  assert.deepEqual((await result(await call(place, run, line({ Ok: 6 }), { ...next, "x-answers": "2" }))).Ok.result, [5, 6]);
  // It ended: nothing of it is there any more.
  assert.equal((await call(place, run, line({ Ok: 6 }), { ...next, "x-answers": "2" })).status, 410);
});

test("a run that is gone starts again with its answers", async () => {
  const all = Buffer.concat([job(ASKS), line({ Ok: 5 }), line({ Ok: 6 })]);
  assert.deepEqual((await result(await call(id(), id(), all, { "x-answers": "2" }))).Ok.result, [5, 6]);
});

test("large records go in and come back whole", async () => {
  const place = id();
  const table = await said(
    await call(place, id(), line({ data: 0, modules: [], work: { prepare: { steps: [["a", [{ id: "a-1", sql: "create table t(x text)" }]]] } } })),
  );
  const fill = await said(await call(place, id(), job('for (let i = 0; i < 100; i++) ctx.run("insert into t values (?)", "x".repeat(1e5)); return 1', table.records)));
  assert.ok(fill.records.length > 1e7);
  assert.equal(fill.done.data, fill.records.length);
  const seen = await result(await call(place, id(), job('return ctx.all("select count(*) n, sum(length(x)) l from t")', fill.records)));
  assert.deepEqual(seen.Ok.result, [{ n: 100, l: 1e7 }]);
});

test("another taking cannot go on with a run", async () => {
  const run = id();
  await said(await call(id(), run, job(ASKS)));
  assert.equal((await call(id(), run, line({ Ok: 5 }), { "x-start": "0", "x-answers": "1" })).status, 410);
});

test("code that never ends, eats memory or calls itself is stopped, and the next run is fine", async () => {
  const place = id();
  assert.match((await result(await call(place, id(), job("for (;;);")))).Err, /did not finish in 5 seconds/);
  assert.match((await result(await call(place, id(), job('const a = []; for (;;) a.push("x".repeat(1e5) + a.length)')))).Err, /memory/);
  assert.match((await result(await call(place, id(), job("const g = () => g() + 1; return g()")))).Err, /stack/);
  const deep = "let a = {}, b = a; for (let i = 0; i < 1e5; i++) { b.x = {}; b = b.x } return JSON.stringify(a)";
  assert.match((await result(await call(place, id(), job(deep)))).Err, /stopped|stack/);
  assert.equal((await result(await call(place, id(), job("return 1")))).Ok.result, 1);
});

test("nothing stays in memory for the next run, in the same taking or another", async () => {
  const leave = 'globalThis.left = "secret"; Array.prototype.left = "secret"; return typeof left';
  const look = "return [typeof globalThis.left, typeof [].left]";
  const place = id();
  await result(await call(place, id(), job(leave)));
  for (const p of [place, id()]) {
    assert.deepEqual((await result(await call(p, id(), job(look)))).Ok.result, ["undefined", "undefined"]);
  }
});

test("the code reaches no network and nothing of the Worker", async () => {
  const names = ["fetch", "WebSocket", "process", "require", "Deno", "caches", "navigator", "WebAssembly", "KEY", "TAKINGS"];
  const code = `return ${JSON.stringify(names)}.filter((n) => typeof globalThis[n] !== "undefined")`;
  assert.deepEqual((await result(await call(id(), id(), job(code)))).Ok.result, []);
});
