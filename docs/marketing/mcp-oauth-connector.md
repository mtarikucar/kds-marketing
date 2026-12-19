# Connecting Claude to Jeeta over OAuth

Jeeta (the Rust server) is an OAuth 2.1 authorization server for its own MCP endpoint. That is
what lets **claude.ai** (on the web, in the desktop app and on mobile) add
`https://jeetagrowth.com/mcp` as a connector from its own settings: you sign in to Jeeta, choose
a workspace and what the connection may do on a consent page, and Claude works in that
workspace as an agent you approved, without any key to copy.

This is the companion to [`mcp-connector.md`](./mcp-connector.md). Read this one for **how a
client signs in**; the tools themselves, their risks and the audit trail are the same whichever
way a client connected. The implementation lives in `rust/crates/jt_app/src/usecases/mcp_oauth.rs`
(the rules), `rust/crates/adapters/jt_mcp/src/oauth.rs` and `auth.rs` (the HTTP endpoints and the
bearer check), `rust/crates/adapters/jt_panel_http/src/routes/oauth_consent.rs` and
`rust/panel/src/pages/oauth/` (the consent page).

| | OAuth connector (this document) | API key (`jt_live_…`) |
|---|---|---|
| Set up by | a member allowed to connect agents (`api_keys.manage`), from Claude's settings | the same, on the Agents page |
| Client | any MCP client that signs in with OAuth (claude.ai, Claude Desktop and mobile, Claude Code, Codex, Cursor…) | anything that can set a header |
| Acts in | one workspace, chosen on the consent page | the key's workspace |
| Permissions | chosen on the consent page, never more than your role holds there | the key's scopes, never more than the issuer's role |
| Bound to | you (the approver): leave the workspace or lose a permission, and the connection follows at its next request | the issuer, in exactly the same way |
| Shown | on the Agents page as "Claude bağlayıcısı · claude.ai" | on the Agents page as the key's name |
| Revoked by | **Erişimi kes** on its Agents row, removing you from the workspace | the same |

Both are the same kind of agent inside Jeeta: an approved connection is backed by an API key row
of its own (one no one can present as a bearer), so every tool, gate, ledger entry, connection
record and rate limit behaves exactly as for an API key.

## 1. Add the connector

**claude.ai, Claude Desktop, Claude mobile**: Settings → Connectors → **Add custom connector** →
paste the address:

```
https://jeetagrowth.com/mcp
```

Nothing else is needed: no client ID to create, no secret to paste, no registration step in
Jeeta. Claude identifies itself with a **Client ID Metadata Document** (see
[How the flow works](#how-the-flow-works)). Any other MCP client that does the same (Codex,
Cursor, …) connects the same way, with the same address and nothing configured for it in Jeeta.

### More than one workspace

A connection works in exactly one workspace; that isolation stays. To use Claude in two
workspaces, add one connector per workspace with that workspace's **own address**:

```
https://jeetagrowth.com/mcp/w/<workspace-slug>
```

Each such address is a resource of its own: its consent page offers only that workspace, its
tokens are accepted only there, and a credential of another workspace is refused there (`401`).
The plain `/mcp` keeps working for API keys exactly as before and, for OAuth, asks on the consent
page which workspace to connect; a connection made at the plain address is also accepted at its
own workspace's address (as an API key is), never at another's. (The slug is the workspace's
address name, e.g. `acme-x1y2`.)

### A module's own address

A module also has an address, inside its workspace's or the plain one:
`https://jeetagrowth.com/mcp/w/<slug>/m/<module>` and `https://jeetagrowth.com/mcp/m/<module>`
(e.g. `…/m/materials`). Each is a resource of its own as well: its `401` names its own metadata,
`/.well-known/oauth-protected-resource/mcp/w/<slug>/m/<module>`, whose `resource` is that
address itself (some clients, such as those built on the Go MCP SDK, refuse anything else).

**The rule: a connection is accepted at its own address and at every address within it.**

| Connection approved for | Accepted at |
|---|---|
| `/mcp` | `/mcp`, its own workspace's `/mcp/w/<slug>`, every module address of its workspace (`/mcp/m/<module>`, `/mcp/w/<slug>/m/<module>`) |
| `/mcp/w/<slug>` | that address and its module addresses `/mcp/w/<slug>/m/<module>` |
| `/mcp/m/<module>` | that address and the same module under its own workspace, `/mcp/w/<slug>/m/<module>` |
| `/mcp/w/<slug>/m/<module>` | that address only |

Never at another workspace's address, and a workspace's or a module's connection never at the
plain `/mcp`: a narrower connection never opens anything wider. Connections made before module
addresses were resources (a workspace's, e.g. Codex's) keep working at their module addresses.

## 2. Approve it

Claude opens a browser window at Jeeta. If you are not signed in, you get the normal sign-in page
and come back to the consent page afterwards with the request intact.

The consent page (`/oauth/consent`) shows:

- **who is asking**: the client's name (e.g. "Claude", "Codex") and, prominently, the verified
  host its identity document was fetched from (`claude.ai`, `chatgpt.com`), with the document's
  full address. The name is whatever the client says (stripped of control and invisible
  formatting characters); the host is what Jeeta checked: only whoever controls `claude.ai` can
  serve a document at a `claude.ai` address, so a document calling itself "Claude" on
  `evil.example` shows `evil.example`. By default any MCP client with a document on a public host
  may ask (no client needs configuration of its own); the operator may restrict that to pinned
  client ids (`JEETA_OAUTH_CLIENT_IDS`) or to hosts (`JEETA_OAUTH_CLIENT_HOSTS`).
- **which workspace** it will act in: only active workspaces where your role may connect agents
  (`api_keys.manage`) are offered; for a workspace's own address, only that one.
- **what it may do**, one sentence per permission ("Gelen kutusundaki konuşmaları okuyup
  yanıtlayabilir…"), all ticked at first; untick any you do not want to grant.
- where the browser goes back to afterwards;
- and, above the buttons: "Bu bağlantı isteğini az önce sen başlattıysan devam et.
  Sana gönderilen bir bağlantıyla buraya geldiysen onaylama." A request someone else started and
  sent you as a link would connect *their* Claude to *your* workspace: never approve one.

**İzin ver** returns to Claude, which exchanges its code for tokens. **Reddet** returns to Claude
with `error=access_denied`, and nothing is created.

### What can never be granted

The consent page is not a way around the permission model. What is granted is capped, on the
server:

1. by what the client asked for (its `scope`, when it names permissions Jeeta knows),
2. by the permissions your role holds in the chosen workspace,
3. and never includes **team.manage** (the old system's `users.manage`), **api_keys.manage** (a
   connection must not mint keys that would outlive its own revocation), or the bridges' own
   **calls.bridge** and **devices.bridge**.

A decision asking for more is refused (`403`, naming the permissions that cannot be granted).
Your role is re-read on every request, so a demotion narrows the connection at once and leaving
the workspace stops it.

## 3. Check it works

Ask Claude to call `jeeta_agent_whoami`. It answers the workspace, your role, the effective
permissions and `credential: {"kind": "oauth", "client_id": …}` (an API key says `"api_key"`).
The Agents page shows the connector on its own row; its ledger entries are the agent's, on your
authority, as for a key you issued.

## 4. Revoke it

On the Agents page, open the connector's row and press **Erişimi kes**. The grant, its key and
every token are revoked at once; Claude's next request is answered `401` and its refresh is
refused. Removing you from the workspace does the same. Claude can be connected again only
through a new approval.

## How the flow works

```
Claude                          Jeeta                                  You
  │ 1. POST /mcp (no token)       │                                      │
  │──────────────────────────────►│                                      │
  │ 401 WWW-Authenticate: Bearer resource_metadata=                       │
  │   "https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp" │
  │◄──────────────────────────────│                                      │
  │ 2. GET that document → resource + authorization server               │
  │ 3. GET /.well-known/oauth-authorization-server → endpoints, S256,    │
  │    client_id_metadata_document_supported, token auth "none"          │
  │ 4. browser → GET /oauth/authorize?client_id=<document URL>&          │
  │    redirect_uri=…&code_challenge=…&code_challenge_method=S256&       │
  │    resource=https://jeetagrowth.com/mcp&state=…                      │
  │                               │ fetches the client document          │
  │                               │ (public hosts only) and checks it    │
  │                               │ 302 → /oauth/consent?request=…       │
  │                               │─────────────────────────────────────►│ signs in,
  │                               │◄─────────────────────────────────────│ approves
  │ 5. redirect_uri?code=…&state=…&iss=https://jeetagrowth.com           │
  │◄──────────────────────────────│                                      │
  │ 6. POST /oauth/token (code, code_verifier, redirect_uri, client_id,  │
  │    resource) → access token (1 h) + refresh token                    │
  │ 7. POST /mcp with Authorization: Bearer <access token>               │
  │ 8. POST /oauth/token (refresh_token) → a new pair, the old retired   │
```

The properties worth knowing, because they change what can go wrong:

- **PKCE is mandatory, S256 only.** A request without `code_challenge`, or with
  `code_challenge_method=plain` or none, is refused.
- **The client is identified by its metadata document, not by registration.** `client_id` is an
  `https` URL with a path on a public host name (no IP address, port, query, fragment or user
  information): by default on any such host; with `JEETA_OAUTH_CLIENT_HOSTS` set, only on those
  hosts; with `JEETA_OAUTH_CLIENT_IDS` set, only those exact URLs. Jeeta fetches it through its
  egress client (a client of its own that reaches public host names only, or only the restricted
  hosts, through the DNS guard that refuses private addresses, never following a redirect, at
  most 16 KiB, 5 seconds, 30 fetches of new documents a minute; refreshing a document already
  held does not count) and
  refuses a document that does not claim that exact URL as its own `client_id`, asks for client
  authentication other than `none`, or declares **any** redirect URI that is not `https` on the
  document's own host or loopback (on any port at request time, as native clients such as Claude
  Code and Codex use): a document whose JSON tried to send codes elsewhere is refused whole. A valid document is used for 5 minutes and, when its host cannot be
  reached, its last copy stands for 24 hours. A definite refusal (a 4xx, a redirect, a document
  too large or not valid) is remembered for a minute and logged once by its host and path; a
  failure to reach the host is never remembered as a refusal.
- **A client may also register itself (RFC 7591)**, for clients that cannot publish a document
  (Gemini CLI, several IDEs): `POST /oauth/register` with JSON naming its `redirect_uris` (1 to
  10), optionally `client_name`, and nothing but a public client (`token_endpoint_auth_method`
  `none`, `grant_types` within `authorization_code` and `refresh_token`, `response_types`
  `code`). Each redirect must be `https` with a host, or loopback `http` (`127.0.0.1`, `[::1]`,
  `localhost`, any port at request time); none may carry user information or a fragment. The
  answer is `201` with a `client_id` starting `jt_dcr_`, no secret. PKCE S256 is required as for
  every client. The endpoint is open, and advertised as `registration_endpoint` in the server
  metadata, only while no client restriction is set (`JEETA_OAUTH_CLIENT_HOSTS` and
  `JEETA_OAUTH_CLIENT_IDS` empty); with one set it answers `404` and registered ids are refused.
  Registrations are limited to 10 a minute per address and 20 a minute in all (`429`), a body
  to 16 KiB; a registration never used is deleted a day later, one idle for 400 days then too
  (by the next registration). Nothing vouches for such a client's name: the consent page shows it
  as **unverified**, with the host its codes go back to, and the Agents page marks its connection
  so. Its connections are listed and revoked like any other.
- **`redirect_uri` must be one the document declares.** An `https` one is compared as the exact
  string. A loopback one (`http://localhost/…`, `http://127.0.0.1/…`, `http://[::1]/…`: Claude
  Code's) is compared by scheme, host as written (`localhost` and `127.0.0.1` are not
  interchanged), path and query; only the port is free. A requested URI with user information or a
  fragment is refused. Until the redirect is validated, an error is shown on Jeeta's page and
  nothing is redirected.
- **Tokens are bound to the resource (RFC 8707).** An authorization request without `resource`
  means the plain `/mcp`; one naming anything but one of this deployment's MCP addresses (`/mcp`,
  `/mcp/w/<slug>`, either with `/m/<module>`) is refused (`invalid_target`). On the token request
  `resource`, when sent, must be an address the grant is accepted at (see the table above), else
  `invalid_target`. The MCP endpoint accepts a token at those addresses only; anywhere else it is
  a `401`.
- **The authorization response carries `iss` (RFC 9207).**
- **Nothing secret is stored in the clear**: request handles, consent tokens, codes and tokens
  are kept as SHA-256 hashes, as API keys are; none of them, nor a verifier or a client document,
  is ever logged or written to the ledger (the ledger gets `oauth.grant`, `oauth.revoke`,
  `oauth.code_reuse`, `oauth.refresh_reuse` and `oauth.refresh_grace`, with the client's id and
  nothing secret).
- **A code is single use and lives one minute**; presenting it again (even at the same moment as
  the first) revokes the whole grant.
- **An access token lives one hour. A refresh token rotates**: each use retires it and answers a
  new one, in the same response, living 30 days, never past one year after the approval (then you
  approve again). A refresh token is issued with every code whatever the scope; `offline_access`
  is not advertised and is ignored if a client asks for it.
- **A short grace for the previous refresh token.** A refresh token retired by rotation is
  honoured again for 60 seconds after its rotation, at most three times: a client that retries
  after losing the response, or two of its processes refreshing at once, keep the connection.
  Every other check still applies, a new pair is issued, the pair of the first rotation stays
  valid, and the use is ledgered (`oauth.refresh_grace`). Presented later, the retired token
  revokes the whole grant; a fourth use inside the window is refused without revoking.
- **One branch only.** Every refresh token knows the token it was issued from, and rotating one
  retires its live siblings (issued from the same token) as superseded. So the retry after a lost
  response, or a race of which only one branch is used on, keeps working; but if a second holder
  keeps using another branch, the superseded token it presents revokes the whole grant, like any
  reuse.
- **Nothing accumulates.** Rows are bounded where they are made: a decided request is deleted at
  once and an undecided one by the next authorization request after its ten minutes; revoking a grant (Agents page, a reuse, the
  approver leaving the workspace) deletes its codes and tokens; issuing tokens keeps at most 10
  live access tokens, 5 live and 10 retired refresh tokens per grant and deletes expired ones and
  refresh tokens retired a day ago; an approval deletes the workspace's codes expired a day ago
  and grants whose code was never redeemed, with their keys. Revoked grants stay, with their
  revoked keys, as the record.
- **The consent decision is protected** against forged requests by the panel's own rules (a
  `SameSite=Strict` session and the `X-Requested-With` header every panel write carries) and a
  consent token the page receives with the request; the first person to open a request claims it,
  and nobody else can read or decide it. The request is consumed only once the grant is stored.
  The page cannot be framed (`frame-ancestors 'none'`).
- **Rate limits** are per caller address, never per client (every Claude user shares one client
  id), an IPv6 caller by its /64: 30 authorization requests a minute per address, and 600 in all
  counted only where a pending request is created (after the client's document was accepted);
  600 token requests a minute per address, of which at most 60 may fail (an unknown, used or wrong
  code or refresh token), with no total (each is one lookup by hash). At most 50,000 addresses are
  counted at once; a new one beyond is refused like one over its limit. Beyond any limit, `429`
  with `Retry-After: 60`. Behind Cloudflare the caller is `CF-Connecting-IP`,
  believed only on connections from the host itself; the host's Nginx writes that header from
  Cloudflare's ranges only (`docs/operations/deployment.md`).

### Discovery lives at the root

| Document | URL |
|---|---|
| Protected resource (RFC 9728) of `/mcp` | `https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp` (also `/.well-known/oauth-protected-resource`) |
| Protected resource of a workspace's address | `https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp/w/<slug>` |
| Protected resource of a module's address | `https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp/w/<slug>/m/<module>` (and `…/mcp/m/<module>`) |
| Client registration (RFC 7591) | `POST https://jeetagrowth.com/oauth/register` (only while any client may ask) |
| Authorization server (RFC 8414) | `https://jeetagrowth.com/.well-known/oauth-authorization-server` (also `/.well-known/openid-configuration`) |

The issuer and every URL in them come from `JEETA_PUBLIC_BASE_URL`, never from the request's
`Host` header; a deployment without it has no OAuth (the documents answer `404`, API keys keep
working). No `/.well-known/*`, `/oauth/authorize`, `/oauth/token`, `/oauth/register` or `/mcp*` path ever falls
through to the panel's page.

## Smoke tests

Discovery, no credential needed:

```bash
curl -s https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp
# {"resource":"https://jeetagrowth.com/mcp","authorization_servers":["https://jeetagrowth.com"],
#  "scopes_supported":["workspace.read","ledger.read",…],"bearer_methods_supported":["header"],…}

curl -s https://jeetagrowth.com/.well-known/oauth-authorization-server
# {"issuer":"https://jeetagrowth.com",
#  "authorization_endpoint":"https://jeetagrowth.com/oauth/authorize",
#  "token_endpoint":"https://jeetagrowth.com/oauth/token",
#  "code_challenge_methods_supported":["S256"],"token_endpoint_auth_methods_supported":["none"],
#  "client_id_metadata_document_supported":true,
#  "authorization_response_iss_parameter_supported":true,…}
```

The 401 that starts discovery:

```bash
curl -si -X POST https://jeetagrowth.com/mcp -H 'Content-Type: application/json' -d '{}' | head
# HTTP/2 401
# www-authenticate: Bearer resource_metadata="https://jeetagrowth.com/.well-known/oauth-protected-resource/mcp"
```

## Troubleshooting

- **Claude says it cannot connect / discovery fails.** The two well-known URLs above must answer
  JSON at the root. HTML there means a proxy or CDN rule sends `/.well-known/` somewhere else
  (see `docs/operations/deployment.md`, TLS proxy); `404` means `JEETA_PUBLIC_BASE_URL` is unset.
- **"This connection request is not valid … invalid_client".** The client's document could not
  be fetched (not a public host, or not reachable), does not claim its own URL, or is too large or
  redirects. With `JEETA_OAUTH_CLIENT_HOSTS` or `JEETA_OAUTH_CLIENT_IDS` set, a client outside
  them is refused too: unset both to let any client ask.
- **`invalid_target` back at the client.** It asked for a `resource` that is not one of this
  deployment's MCP addresses (none at all is fine: the plain `/mcp`), or, at the token endpoint,
  one wider than the address the connection was approved for.
- **A client says a tool name is invalid.** Tool names are `jeeta_<area>_<action>`
  (`^[a-zA-Z0-9_]{1,48}$`), valid for every client; the older dotted names (`jeeta.inbox.reply`)
  are still accepted by `tools/call` but are no longer listed.
- **A client is turned away and you want to know which.** The server logs one line, "an
  authorization request's client was turned away", with the client's host and path and the
  reason. With `JEETA_OAUTH_CLIENT_IDS` set, add the exact id if you trust it, or unset it.
- **The consent page offers no workspace.** You have no active workspace where your role may
  connect agents (`api_keys.manage`); for a workspace's own address, you are not such a member of
  that one.
- **`401` on `/mcp` with a token that worked yesterday.** It expired (Claude refreshes on its
  own), the connection was revoked, you left the workspace, or the token is for another
  workspace's address. All answer alike on purpose.

## The API-key alternative

Claude Code and any client that can set a header use a workspace API key from the Agents page;
see [`mcp-connector.md`](./mcp-connector.md) and `rust/README.md` ("Bir ajanı MCP'ye bağlama"):

```bash
claude mcp add --transport http jeeta https://jeetagrowth.com/mcp \
  --header "Authorization: Bearer jt_live_…"
```

Claude Code can also use OAuth (it then opens a browser for the consent page and listens on a
loopback redirect), when added without a header.
