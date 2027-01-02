// The door to the copies away from the server: adds and reads, never replaces or deletes (README.md).

const DAY = 86_400_000;
const RENEW_AT_ONCE = 50;
const PART = /^\/(files\/[0-9a-f]{64}|sets\/[A-Za-z0-9_-]{1,100})\/([1-9]\d{0,3})-([1-9]\d{0,3})$/;

const PROOF = /^\/proofs\/([A-Za-z0-9_-]{1,100})$/;

const say = (status, lines = []) => new Response(lines.map((l) => `${l}\n`).join(''), { status });

async function allowed(request, key) {
  const digest = (text) => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
  const [given, right] = await Promise.all([digest(request.headers.get('authorization') ?? ''), digest(`Bearer ${key}`)]);
  return Boolean(key) && crypto.subtle.timingSafeEqual(given, right);
}

async function all(store, prefix) {
  const found = [];
  let cursor;
  do {
    const page = await store.list({ prefix, cursor });
    found.push(...page.objects);
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  return found;
}

/** What is there whole, by name: each with the parts it is made of. */
function whole(objects) {
  const byName = new Map();
  for (const object of objects) {
    const [, name, , parts] = PART.exec(`/${object.key}`) ?? [];
    if (!name) continue;
    const kinds = byName.get(name) ?? byName.set(name, new Map()).get(name);
    kinds.set(parts, [...(kinds.get(parts) ?? []), object]);
  }
  const found = new Map();
  for (const [name, kinds] of byName) {
    for (const [parts, objects] of kinds) if (objects.length === Number(parts)) found.set(name.slice(name.indexOf('/') + 1), objects);
  }
  return found;
}

async function needed(request, env) {
  const store = env.STORE;
  const wanted = [...new Set((await request.text()).split('\n').filter(Boolean))];
  if (!wanted.every((sha) => /^[0-9a-f]{64}$/.test(sha))) return say(400, ['not a list of SHA-256']);
  const there = whole(await all(store, 'files/'));
  const old = wanted.flatMap((sha) => there.get(sha) ?? []).filter((o) => Date.now() - o.uploaded.getTime() > env.RENEW_AFTER_DAYS * DAY);
  for (const { key } of old.slice(0, RENEW_AT_ONCE)) {
    const object = await store.get(key);
    if (object) await store.put(key, object.body, { sha256: object.checksums.sha256 });
  }
  return say(200, [
    ...wanted.map((sha) => (there.has(sha) ? `have ${sha} ${there.get(sha).length}` : `missing ${sha}`)),
    ...(old.length > RENEW_AT_ONCE ? ['more'] : []),
  ]);
}

/** That a set opened on the second machine: its name and when, nothing else. */
async function proven(env, name) {
  if (!whole(await all(env.STORE, `sets/${name}/`)).has(name)) return say(404, ['no such whole set']);
  await env.STORE.put(`proofs/${name}`, 'opened', { onlyIf: new Headers({ 'if-none-match': '*' }) });
  return say(201);
}

async function add(request, env, key) {
  const sha256 = request.headers.get('x-sha256') ?? '';
  const length = Number(request.headers.get('content-length'));
  if (!/^[0-9a-f]{64}$/.test(sha256) || !length) return say(400, ['x-sha256 and a content length are needed']);
  const name = key.slice(0, key.lastIndexOf('/') + 1);
  const there = await all(env.STORE, name);
  if (there.some((object) => object.key === key)) return say(200);
  // Cut another way, the same name would stand in front of what is already whole.
  if (whole(there).size) return say(409, ['this name is whole already, in other parts']);
  // What is free is the account's, so the bucket of the other projects counts too.
  const held = (await Promise.all([env.STORE, env.OTHERS].map((store) => all(store, '')))).flat().reduce((sum, o) => sum + o.size, 0);
  if (held + length > Number(env.MAX_BYTES)) {
    return say(507, [`the account holds ${held} bytes and takes no more than ${env.MAX_BYTES}: make room there, or raise MAX_BYTES`]);
  }
  try {
    // Two at once: the first stays.
    await env.STORE.put(key, request.body, { sha256, onlyIf: new Headers({ 'if-none-match': '*' }) });
  } catch (e) {
    // Only what arrived broken is the sender's; anything else is worth another try.
    return say(/checksum|digest|sha-?256/i.test(e.message) ? 422 : 503, [`not stored: ${e.message}`]);
  }
  return say(201);
}

export default {
  async fetch(request, env) {
    if (!(await allowed(request, env.KEY))) return say(401);
    const { pathname } = new URL(request.url);
    const key = PART.test(pathname) && pathname.slice(1);
    if (key && request.method === 'PUT') return add(request, env, key);
    if (key && request.method === 'GET') {
      const object = await env.STORE.get(key);
      return object ? new Response(object.body, { headers: { 'content-length': String(object.size) } }) : say(404);
    }
    const proof = PROOF.exec(pathname);
    if (proof && request.method === 'PUT') return proven(env, proof[1]);
    if (pathname === '/proofs' && request.method === 'GET') {
      const proofs = await all(env.STORE, 'proofs/');
      return say(200, proofs.map((o) => `${o.key.slice('proofs/'.length)} ${o.uploaded.toISOString().slice(0, 19)}Z`).sort());
    }
    if (pathname === '/files' && request.method === 'POST') return needed(request, env);
    if (pathname === '/sets' && request.method === 'GET') {
      return say(200, [...whole(await all(env.STORE, 'sets/'))].map(([name, objects]) => `${name} ${objects.length}`).sort());
    }
    return say(404);
  },
};
