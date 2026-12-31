import assert from 'node:assert/strict';
import { test } from 'node:test';
import { watch } from '../src/index.js';

const env = { READY_URL: 'https://jeeta.test/readyz', SENTRY_DSN: 'https://key@sentry.test/42' };
const ready = () => new Response('{"ok":true}');

/** Runs the watch against `jeeta`, which answers its n-th question, and says what Sentry was sent. */
async function run(jeeta, sentry = () => new Response('{}')) {
  const told = [];
  let n = 0;
  const ask = async (url, init) => {
    if (url === env.READY_URL) return jeeta((n += 1));
    told.push({ url, event: JSON.parse(init.body.split('\n')[2]) });
    return sentry();
  };
  await watch(env, { ask, pause: 0 });
  return told;
}

test('says nothing while Jeeta answers, a deploy of seconds included', async () => {
  assert.deepEqual(await run(ready), []);
  assert.deepEqual(await run((n) => (n < 4 ? new Response('', { status: 502 }) : ready())), []);
});

test('tells Sentry once when Jeeta does not come back', async () => {
  const told = await run(() => { throw new TypeError('refused'); });
  assert.equal(told.length, 1);
  assert.equal(told[0].url, 'https://sentry.test/api/42/envelope/');
  assert.equal(told[0].event.level, 'fatal');
  assert.equal(told[0].event.extra.last, 'no connection');
});

test('an answer that is not ready is no answer', async () => {
  const told = await run(() => new Response('{"ok":false}'));
  assert.equal(told[0].event.extra.last, 'http 200');
});

test('fails its own run when Sentry does not take it', async () => {
  await assert.rejects(run(() => new Response('', { status: 503 }), () => new Response('', { status: 429 })), /did not take it/);
});
