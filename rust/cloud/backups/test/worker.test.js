import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { after, before, test } from 'node:test';
import { KEY, local } from './local.js';

let worker, url;
before(async () => { ({ worker, url } = await local({ bindings: { KEY, MAX_BYTES: 1000, RENEW_AFTER_DAYS: 31 } })); });
after(() => worker?.dispose());

const sha = (body) => createHash('sha256').update(body).digest('hex');
const ask = (method, path, body, headers = {}) =>
  fetch(new URL(path, url), { method, body, headers: { authorization: `Bearer ${KEY}`, ...headers } });
const put = (path, body, headers = { 'x-sha256': sha(body) }) => ask('PUT', path, body, headers);
const lines = async (answer) => (await answer.text()).split('\n').filter(Boolean);

test('nobody without the key gets in', async () => {
  for (const authorization of ['', 'Bearer ', 'Bearer wrong']) {
    assert.equal((await ask('GET', '/sets', undefined, { authorization })).status, 401);
  }
});

test('what was stored comes back, and is not replaced or deleted', async () => {
  const path = `/files/${sha('plain')}/1-1`;
  assert.equal((await put(path, 'first')).status, 201);
  assert.equal((await put(path, 'second')).status, 200);
  assert.equal(await (await ask('GET', path)).text(), 'first');
  assert.equal((await ask('DELETE', path)).status, 404);
  assert.equal(await (await ask('GET', path)).text(), 'first');
});

test('a part that arrived broken is not stored', async () => {
  const path = '/sets/broken/1-1';
  assert.equal((await put(path, 'what came', { 'x-sha256': sha('what was sent') })).status, 422);
  assert.equal((await ask('GET', path)).status, 404);
});

test('only a whole set or file counts', async () => {
  const file = sha('in two parts');
  await put(`/files/${file}/1-2`, 'a');
  await put('/sets/night-1/2-2', 'b');
  assert.deepEqual(await lines(await ask('POST', '/files', file)), [`missing ${file}`]);
  assert.deepEqual(await lines(await ask('GET', '/sets')), []);
  await put(`/files/${file}/2-2`, 'a');
  await put('/sets/night-1/1-2', 'b');
  assert.deepEqual(await lines(await ask('POST', '/files', file)), [`have ${file} 2`]);
  assert.deepEqual(await lines(await ask('GET', '/sets')), ['night-1 2']);
});

test('what is whole cannot be put aside by the same name in other parts', async () => {
  const file = sha('whole');
  await put(`/files/${file}/1-1`, 'good');
  for (const part of ['1-2', '2-2']) assert.equal((await put(`/files/${file}/${part}`, 'junk')).status, 409);
  assert.deepEqual(await lines(await ask('POST', '/files', file)), [`have ${file} 1`]);
});

test('a full store takes no more', async () => {
  assert.equal((await put('/sets/large/1-1', 'x'.repeat(1001))).status, 507);
  // What the other projects keep in the same account leaves less room.
  const others = await worker.getR2Bucket('OTHERS');
  await others.put('theirs', 'x'.repeat(950));
  assert.equal((await put('/sets/small/1-1', 'x'.repeat(50))).status, 507);
  await others.delete('theirs');
  assert.equal((await put('/sets/small/1-1', 'x'.repeat(50))).status, 201);
});

test('other names are refused', async () => {
  for (const path of ['/files/short/1-1', '/sets/a/b/1-1', '/sets/a.b/1-1', '/sets/a/0-1', '/other']) {
    assert.equal((await put(path, 'x')).status, 404);
  }
  assert.equal((await ask('POST', '/files', 'nonsense')).status, 400);
});

test('a file still needed is kept longer, one no longer needed is not', async () => {
  const [needed, left] = [sha('needed'), sha('left')];
  const written = async (store, file) => (await store.head(`files/${file}/1-1`)).version;
  for (const [days, renewed] of [[31, false], [0, true]]) {
    const { worker: other } = await local({ bindings: { KEY, MAX_BYTES: 1000, RENEW_AFTER_DAYS: days } });
    try {
      const store = await other.getR2Bucket('STORE');
      for (const file of [needed, left]) await store.put(`files/${file}/1-1`, 'old', { sha256: sha('old') });
      const before = [await written(store, needed), await written(store, left)];
      await new Promise((done) => setTimeout(done, 20));
      const answer = await other.dispatchFetch('http://store/files', { method: 'POST', body: needed, headers: { authorization: `Bearer ${KEY}` } });
      assert.equal(await answer.text(), `have ${needed} 1\n`);
      assert.equal((await written(store, needed)) !== before[0], renewed);
      assert.equal(await written(store, left), before[1]);
      assert.equal(await (await store.get(`files/${needed}/1-1`)).text(), 'old');
    } finally {
      await other.dispose();
    }
  }
});

test('a whole set can be said to have opened, once', async () => {
  assert.equal((await ask('PUT', '/proofs/night-9')).status, 404);
  await put('/sets/night-9/1-1', 'x');
  assert.equal((await ask('PUT', '/proofs/night-9')).status, 201);
  const [first] = await lines(await ask('GET', '/proofs'));
  assert.match(first, /^night-9 \d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
  assert.equal((await ask('PUT', '/proofs/night-9')).status, 201);
  assert.deepEqual(await lines(await ask('GET', '/proofs')), [first]);
});
