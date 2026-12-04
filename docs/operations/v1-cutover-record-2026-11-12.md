# Cutover record: jeetagrowth.com to the Rust system (2026-11-12)

This is the public record of the switch described in [v1-cutover.md](v1-cutover.md). It names what
was done, in what order, and what is still open. Provider IDs, account bindings, addresses of
hosts, recovery material and anything secret stay in the operator's private change record, as that
procedure requires; none of it is on this page.

## What was done

All times are 2026-11-12, Europe/Istanbul.

| Step | Result |
|---|---|
| Recovery set of v1 | Full database dump of v1 and the leads-only exports of both real workspaces, taken before anything was stopped. |
| Production release | The release proven on staging was installed on production after a rehearsal on a restored copy of the production database (jobs off, network blocked, row counts compared). |
| Public address | `jeetagrowth.com` now serves the Rust panel with its own certificate. `www`, `marketing.hummytummy.com` and `yeni.jeetagrowth.com` redirect to it. |
| The former address | `yeni.jeetagrowth.com` still answers `/mcp`, `/api/`, `/hooks/`, `/oauth/callback/`, `/files/`, `/u/` and `/c/`, so provider callbacks, agent connections and links in mail already sent keep working. Its requests are logged so that what still uses it can be seen before it is removed. |
| v1 | The v1 API and panel were stopped and are not restarted. The v1 database is kept read-only for at least 90 days (until 2027-02-10). |
| Leads | The leads-only import of the 2026-10-26 owner amendment ran for one workspace: 643 leads, after a clean dry run. The other workspace's export (571 leads) waits for that workspace to be registered on the new system. |
| Legal pages | `/privacy`, `/terms` and `/data-deletion` are served as static pages on production and staging. |
| Provider apps | The redirect addresses of the new host were added to the Meta, X, TikTok and LinkedIn apps. |
| Marketplace removal | The marketplace module (Trendyol, Hepsiburada) was removed (#401, migration 0043). Staging, then production, were upgraded to that release, each after a recovery set and a rehearsal; on production the row counts of all 103 tables were unchanged. |

## Where the record differs from the written procedure

- **The operator worked on the host directly.** The procedure dispatches the switch from CI. The
  owner decided on the day that the operator connects to the host; a one-time workflow added the
  operator's key and was removed afterwards (see below).
- **The provider apps were kept.** The procedure expects new provider apps with their own review.
  The existing apps were kept and their redirect addresses extended, so permissions already
  granted stayed valid. Accounts are reconnected on the new host as each workspace moves.
- **Meta's webhooks point at staging.** While the Meta app is in App Review the reviewers use
  staging, so the app's callback address is staging's. A WhatsApp account connected on production
  receives its messages through its own override; `account_update` follows the app's address.

## One-time workflows

Two workflows existed only on the branch `ops/cutover-jeetagrowth`: one that added the operator's
SSH key to the host, and a read-only inventory that never completed. Both were deleted from that
branch after the switch. Nothing on the default branch refers to them.

## Open after the switch

- Reconnect each workspace's provider accounts on `jeetagrowth.com`.
- Activate the second workspace (registered and imported on 2026-12-04, see below).
- Move the Meta app's callback address to production once App Review ends.
- Update the callback addresses in the NetGSM panel. (`yeni.jeetagrowth.com` itself was removed on
  2026-12-04: see below.)
- Decide what happens to the test workspaces on production.
- Close the v1 archive after its retention period (2027-02-10).

## After the switch

- **2026-12-04, `yeni.jeetagrowth.com` removed.** Two weeks of its access log showed no request but
  scanners and the server's own readiness probe, and the production database names it nowhere.
  Its Nginx site, certificate and DNS record are gone, and so is its line in the backup fence's
  host list, in the upgrade's post-check and in `JEETA_ALLOWED_HOSTS`.
- **2026-12-04, v1 removed.** The v1 stack had been started again by hand on 2026-12-03 (not
  routed by Nginx). Until it was stopped it polled the two real workspaces' mailboxes over IMAP
  (38 messages, read by UID by the Rust system too, so none was taken from it), ran the ad budget
  autopilot in shadow mode only (no budget changed), sent three internal digest emails to
  workspace owners, and sent nothing to any customer. Its API, panel, database, Redis, volumes,
  images, source checkout and older dumps were removed from the host. A final full dump, checked
  by restoring it and comparing row counts, is kept beside the cutover recovery set, root-only,
  until the archive closes; whatever is still to be carried over (the second workspace's leads and
  the content listed by the owner) is read from that dump.
- **2026-12-04, `api.jeetagrowth.com` removed** from DNS: no site claimed the name.
- **2026-12-04, the second workspace moved.** Its owner registered on the Rust system with the
  same owner address as in v1, and its leads-only import ran from a fresh export of the final
  dump (572 leads: the v1 workspace's 575 less 3 deleted or merged ones), after a clean dry run:
  572 imported, 5 coalesced onto another lead's person by a shared identity, 1 identity invalid
  and skipped, none conflicting, erased or opted out, no follow-up task due. Result: 567 people,
  568 journeys (550 new, 7 contacted, 2 unreachable, 8 lost and 1 won, both closed), 572 notes.
  The working copy of the export was shredded; the archived one stays with the v1 archive. The
  workspace still waits for activation.
