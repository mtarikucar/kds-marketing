import assert from 'node:assert/strict';
import { test } from 'node:test';
import worker from '../src/index.js';

test('a request reaches the second machine as it was, and the answer says who gave it', async (t) => {
  let seen;
  t.mock.method(globalThis, 'fetch', async (request, options) => {
    seen = { url: request.url, method: request.method, key: request.headers.get('authorization'), body: await request.text(), ...options };
    return new Response(null, { status: 302, headers: { location: 'https://jeeta.example.com/login' } });
  });
  const answer = await worker.fetch(
    new Request('https://jeeta.example.com/mcp?a=1', { method: 'POST', headers: { authorization: 'Bearer k' }, body: 'hello' }),
    { SECOND_MACHINE: 'standby.example.com' },
  );
  assert.deepEqual(seen, { url: 'https://standby.example.com/mcp?a=1', method: 'POST', key: 'Bearer k', body: 'hello', redirect: 'manual' });
  assert.equal(answer.status, 302);
  assert.equal(answer.headers.get('location'), 'https://jeeta.example.com/login');
  assert.equal(answer.headers.get('x-served-by'), 'second-machine');
});
