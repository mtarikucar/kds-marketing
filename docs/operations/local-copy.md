# A local copy

A copy of Jeeta on one computer, holding one workspace's records, to try something without its
customers, providers or the live system hearing of it.

`JEETA_LOCAL_COPY=true` makes an instance such a copy:

- it starts only on a loopback address;
- every request and socket to the outside is refused before it is made, whatever accounts the records
  name: no message, post, ad or call leaves the computer;
- no scheduled job runs, whatever `JEETA_JOBS_ENABLED` says;
- agents sign in with an API key only.

The panel marks every page with "Yerel kopya".

Never give a copy the live `JEETA_SECRET_KEY`: with a key of its own the accounts' saved credentials
stay unreadable. Leave sessions, API keys and device tokens out of the records too.

`JEETA_DIRECTOR_DIR=<directory>` turns on the operations director (ADR 0003): its tools
(`jeeta_director_*`), its page and its routes. Each workspace gets its own directory in it; back it up
with the records.

## Filling it

`rust/scripts/copy-workspace.py --help` says how one workspace's records are brought in, read only
from the live database. It leaves sessions, tokens, keys, passwords and every other workspace behind.
The workspace's files are copied as they are: the directory named after its id in `JEETA_FILES_DIR`.
