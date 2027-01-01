// Runs inside the closed box, beside code an agent wrote. It is glue, not a border: what a call may
// read or write, who may call it and what is kept is decided outside (engine.rs, room.rs).
import { list, tests } from "box:code";

const modules = new Map(list);
const plain = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
/** Changes when the text changes, so the owner is told which parts a proposal touches. */
const mark = (text) => { let h = 5381; for (const c of String(text)) h = (h * 33 + c.codePointAt(0)) >>> 0; return h.toString(36); };
/** The module's file without the parts that have a mark of their own. */
const rest = (m, code) => [...[m.functions, m.does, m.watch].flatMap((x) => Object.values(x ?? {}).map((f) => f.run)), ...Object.values(m.on ?? {}), ...Object.values(m.screens ?? {}).map((s) => s.html)]
  .map(String).filter(Boolean).reduce((left, part) => left.replace(part, () => ""), code);
/** The part that is left out while the tests run, and the Jeeta tools they made the code ask for. */
let without = null;
const asked = new Set();
const body = (module, part, name, f) => (without === `${module}/${part}.${name}` ? () => undefined : f);
const strings = (v) => (v === undefined ? [] : Array.isArray(v) ? v : [v]).map(String);

// The engine has no locale data; Turkish is the one the businesses here write.
const lower = String.prototype.toLowerCase, upper = String.prototype.toUpperCase;
String.prototype.toLocaleLowerCase = function (l) { return lower.call(String(l).startsWith("tr") ? this.replaceAll("İ", "i").replaceAll("I", "ı") : this); };
String.prototype.toLocaleUpperCase = function (l) { return upper.call(String(l).startsWith("tr") ? this.replaceAll("i", "İ").replaceAll("ı", "I") : this); };

const sql = (mode, text, args) => JSON.parse(__sql(mode, String(text), JSON.stringify(args.map((a) => (a === undefined ? null : a)))));
const moduleOf = (key) => { const m = modules.get(key); if (!m) throw new Error(`No such module: ${key}`); return m; };
const sync = (out) => { if (out && typeof out.then === "function") throw new Error("The code must be synchronous, it cannot be async"); return out; };

function context(at, module, depth) {
  return {
    now: at.now, person: at.person,
    all: (text, ...a) => sql("all", text, a),
    one: (text, ...a) => sql("all", text, a)[0] ?? null,
    run: (text, ...a) => sql("run", text, a),
    insert: (text, ...a) => sql("insert", text, a),
    call: (other, fn, input = {}) => run(at, other, fn, input, depth + 1),
    emit: (event, data) => {
      if (depth > 8) throw new Error("Events keep causing each other without end");
      for (const [key, m] of modules) if (m.on?.[event]) sync(body(key, "on", event, (c, d) => m.on[event](c, d))(context(at, key, depth + 1), plain(data)));
    },
    jeeta: {
      read: (tool, args = {}) => (asked.add(String(tool)), at.fakes && tool in at.fakes ? plain(typeof at.fakes[tool] === "function" ? at.fakes[tool](args) : at.fakes[tool]) : JSON.parse(__jeeta(module, String(tool), JSON.stringify(plain(args))))),
      write: (tool, args = {}, then = null) => { asked.add(String(tool)); at.effects.writes.push({ module, tool: String(tool), args: plain(args), then: plain(then) }); },
    },
  };
}

function run(at, module, fn, input, depth) {
  if (depth > 8) throw new Error("Functions keep calling each other without end");
  const def = moduleOf(module).functions?.[fn];
  if (!def) throw new Error(`No such function: ${module}.${fn}`);
  return sync(body(module, "functions", fn, (c, g) => def.run(c, g))(context(at, module, depth), input));
}
const fresh = () => ({ writes: [] });
const own = (module, part, name) => { const x = moduleOf(module)[part]?.[name]; if (!x) throw new Error(`Not found: ${module}.${part}.${name}`); return x; };
const watched = (at, module, name) => (sync(body(module, "watch", name, (c) => own(module, "watch", name).run(c))(context(at, module, 0))) ?? [])
  .map((f) => ({ key: String(f.key), title: String(f.title), detail: String(f.detail ?? ""), open: f.open == null ? null : String(f.open) }));

const ops = {
  describe: ({ codes }) => [...modules].map(([key, m]) => ({
    key, title: String(m.title ?? key), about: String(m.about ?? ""), place: m.place == null ? null : String(m.place),
    uses: strings(m.uses), gives: strings(m.gives),
    migrations: (m.migrations ?? []).map((x) => ({ id: String(x.id), sql: String(x.sql) })),
    functions: Object.entries(m.functions ?? {}).map(([name, f]) => ({
      name, about: String(f.about ?? ""), write: !!f.write, internal: !!f.internal, needs: strings(f.needs), input: plain(f.input ?? {}), mark: mark(f.run),
    })),
    screens: Object.entries(m.screens ?? {}).map(([name, s]) => ({ name, title: String(s.title ?? name), needs: strings(s.needs), mark: mark(s.html) })),
    on: Object.keys(m.on ?? {}), watch: Object.keys(m.watch ?? {}),
    does: Object.entries(m.does ?? {}).map(([name, d]) => ({ name, about: String(d.about ?? ""), mark: mark(d.run) })),
    marks: Object.fromEntries([...Object.entries(m.on ?? {}).map(([k, f]) => [`on.${k}`, mark(f)]), ...Object.entries(m.watch ?? {}).map(([k, w]) => [`watch.${k}`, mark(w.run)])]),
    rest: mark(rest(m, codes[key])),
  })),
  screen: ({ module, name }) => { const s = moduleOf(module).screens?.[name]; if (!s) throw new Error(`No such screen: ${module}.${name}`); return String(s.html); },
  call: ({ module, fn, input, person, now }) => { const effects = fresh(); return { result: plain(run({ person, now, effects }, module, fn, input, 0)), ...effects }; },
  event: ({ module, event, data, person, now }) => { const effects = fresh(); sync(moduleOf(module).on[event](context({ person, now, effects }, module, 0), data)); return { result: null, ...effects }; },
  does: ({ module, name, person, now }) => { const effects = fresh(); sync(moduleOf(module).does[name].run(context({ person, now, effects }, module, 0))); return { result: null, ...effects }; },
  watch: ({ module, name, person, now }) => watched({ person, now, effects: fresh() }, module, name),
  parts: ({ module }) => ["functions", "does", "on", "watch"].flatMap((part) => Object.keys(moduleOf(module)[part] ?? {}).map((name) => `${part}.${name}`)),
  tests: () => tests.map(([module, name]) => ({ module, name })),
  test: ({ index, now, left_out }) => {
    without = left_out ?? null;
    const effects = fresh(), fakes = {}, [, , written] = tests[index];
    const at = (role) => ({ person: { name: "Test", role }, now, effects, fakes });
    // Which field comes first says nothing.
    const text = (v) => JSON.stringify(v, (_, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));
    sync(written({
      effects,
      fake: (tool, answer) => { fakes[tool] = answer; },
      call: (module, fn, input = {}) => plain(run(at("owner"), module, fn, input, 0)),
      does: (module, name) => { sync(body(module, "does", name, (c) => own(module, "does", name).run(c))(context(at("system"), module, 0))); },
      watch: (module, name) => watched(at("system"), module, name),
      /** From here on it is this moment. */
      time: (iso) => { now = new Date(iso).toISOString(); },
      event: (module, event, data) => sync(body(module, "on", event, (c, d) => moduleOf(module).on[event](c, d))(context(at("system"), module, 0), plain(data))),
      equal: (a, b, note = "") => { if (text(a) !== text(b)) throw new Error(`${note} expected ${text(b)}, got ${text(a)}`.trim()); },
      ok: (v, note = "the condition did not hold") => { if (!v) throw new Error(note); },
      throws: (fn, part = "") => { let m; try { fn(); } catch (e) { m = String(e.message); } if (m === undefined || !m.includes(part)) throw new Error(`expected an error (${part}), got: ${m ?? "none"}`); },
    }));
    return [...asked];
  },
};
globalThis.__op = (name, args) => JSON.stringify(ops[name](JSON.parse(args)) ?? null);
