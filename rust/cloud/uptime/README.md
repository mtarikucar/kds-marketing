# The watch from outside

A Cloudflare Worker that asks `/readyz` every five minutes. After three minutes without a good answer it
sends an error to Jeeta's project in Sentry, whose alert mails the owner: once for each day Jeeta is down.

GitHub's own schedule was tried first and never started a run. `npm test` tries it with an invented
Jeeta and Sentry; `.github/workflows/uptime.yml` runs that and puts the Worker up after a merge. Its runs
are listed under the Worker's cron triggers in Cloudflare.
