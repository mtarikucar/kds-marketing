import { request, seg } from './client';
import type { ConsentDecision, ConsentView } from './types';

/**
 * `GET /api/oauth/requests/{handle}` (`auth.oauth_request`): the connection request the consent
 * page shows, with a fresh consent token. The first person to read it claims it (`403` for anyone
 * else); an unknown, expired or decided one is `404`; signed out, `401` (the page signs in and
 * comes back).
 */
export function getConsent(handle: string): Promise<ConsentView> {
  return request('GET', `/api/oauth/requests/${seg(handle)}`);
}

/**
 * `POST /api/oauth/requests/{handle}/decision` (`auth.oauth_decide`): where the browser goes next,
 * the client's validated redirect address with the code (or `error=access_denied`).
 */
export function decideConsent(handle: string, body: ConsentDecision): Promise<{ redirect_to: string }> {
  return request('POST', `/api/oauth/requests/${seg(handle)}/decision`, { body });
}
