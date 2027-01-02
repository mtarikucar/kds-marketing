# The store of the copies away from the server

A Cloudflare Worker in front of the private R2 bucket `jeeta-backups` (EU). `scripts/offsite-copy.sh` sends
each night's recovery set through it and `scripts/offsite-fetch.sh` reads it back. What lies in the store was
encrypted before it left the server.

The Worker adds and reads. It never replaces or deletes, so whoever takes over the server cannot spoil what is
already there. What ends a copy is the bucket's own rules: sets go after 35 days, a file
70 days after it was last needed, and for the first 30 days a bucket lock (`lock.json`, put on by a deploy of the Worker when its token may edit R2, with a warning when not) keeps everybody from deleting.

| Request | Answer |
| --- | --- |
| `POST /files`, one SHA-256 a line | `have <sha> <parts>` or `missing <sha>` for each; `more` while files still have to be kept longer: ask again |
| `PUT /files/<sha>/<part>-<parts>` or `/sets/<name>/<part>-<parts>` | 201 stored, 200 was there already, 507 this bucket and the other projects' together hold `MAX_BYTES`, short of what is free |
| `GET` of the same | the part |
| `GET /sets` | `<name> <parts>` of every whole set, oldest first |
| `PUT /proofs/<name>` | 201: that whole set opened on the second machine (`scripts/standby.sh`), now |
| `GET /proofs` | `<name> <time>` of each that did, oldest first |

Everything needs `Authorization: Bearer <KEY>`. `KEY` is made from the Cloudflare token, as for the modules'
Worker. `.github/workflows/backups.yml` tests the Worker and puts it up after a merge.
