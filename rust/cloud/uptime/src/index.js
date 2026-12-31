// Asks the live Jeeta from outside whether it can work: nothing on the server can tell anyone that
// the server is gone. A deploy takes Jeeta away for seconds, so it is told only after three minutes
// without an answer, as an error of Jeeta's own project in Sentry, which mails the owner.

const TRIES = 7;
const PAUSE_MS = 30_000;

/** Whether `url` answers that it is ready, and what it last said when it does not. */
export async function ready(url, { ask = fetch, pause = PAUSE_MS } = {}) {
  let last = '';
  for (let n = 1; n <= TRIES; n += 1) {
    try {
      const answer = await ask(url, { signal: AbortSignal.timeout(20_000), headers: { 'user-agent': 'jeeta-uptime' } });
      const body = await answer.text();
      if (answer.status === 200 && body.includes('"ok":true')) return { ok: true };
      last = `http ${answer.status}`;
    } catch (e) {
      last = e.name === 'TimeoutError' ? 'no answer in 20 seconds' : 'no connection';
    }
    if (n < TRIES) await new Promise((done) => setTimeout(done, pause));
  }
  return { ok: false, last };
}

/** One error a day in Sentry however often it is told, so that each day it is down is mailed anew. */
export function envelope(dsn, url, last, now = new Date()) {
  const event = {
    event_id: crypto.randomUUID().replaceAll('-', ''),
    timestamp: now.toISOString(),
    platform: 'other',
    level: 'fatal',
    environment: 'production',
    message: 'Jeeta has not answered for three minutes',
    fingerprint: ['uptime', now.toISOString().slice(0, 10)],
    tags: { module: 'jeeta', source: 'uptime' },
    extra: { url, last },
  };
  return [{ event_id: event.event_id, sent_at: event.timestamp, dsn }, { type: 'event' }, event].map((x) => JSON.stringify(x)).join('\n');
}

export async function watch(env, options = {}) {
  const found = await ready(env.READY_URL, options);
  if (found.ok) return found;
  const at = new URL(env.SENTRY_DSN);
  const told = await (options.ask ?? fetch)(`https://${at.host}/api${at.pathname}/envelope/`, {
    method: 'POST',
    headers: { 'content-type': 'application/x-sentry-envelope' },
    body: envelope(env.SENTRY_DSN, env.READY_URL, found.last),
  });
  if (!told.ok) throw new Error(`Jeeta is down and Sentry did not take it: http ${told.status}`);
  return found;
}

export default {
  scheduled: (_event, env) => watch(env),
};
