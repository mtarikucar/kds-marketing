# A local copy

A copy of Jeeta on one computer, holding one workspace's records, to try something without its
customers, providers or the live system hearing of it.

`JEETA_LOCAL_COPY=true` makes an instance such a copy:

- it starts only on a loopback address;
- every request and socket to the outside is refused before it is made (but for `JEETA_DIRECTOR_READS`,
  below), whatever accounts the records name: no message, post, ad or call leaves the computer;
- no scheduled job runs, whatever `JEETA_JOBS_ENABLED` says;
- agents sign in with an API key only.

The panel marks every page with "Yerel kopya".

Never give a copy the live `JEETA_SECRET_KEY`: with a key of its own the accounts' saved credentials
stay unreadable. Leave sessions, API keys and device tokens out of the records too.

`JEETA_DIRECTOR_DIR=<directory>` turns on the operations director (ADR 0003): its tools
(`jeeta_director_*`), its page and its routes. Each workspace gets its own directory in it; back it up
with the records.

`rust/scripts/director.py --help` keeps the director at its post beside the server: a program that
stays up, answers the owner on the director's page, looks at the business when something happens in
it, finds out how the business runs and prepares what closes each step Jeeta does not carry, until
three proposals wait for the owner. It needs Claude Code on that computer and an API key that may read
every module; it uses that Claude account's allowance.

`JEETA_DIRECTOR_READS="shop=https://shop.example/api/mcp=/path/to/key"` opens another system of the
business to the director and its modules over MCP (several, separated by spaces). This is the one door
out of a copy: only to those hosts, only from those two. Every tool the key opens is open to them, so
give a key that the other system itself keeps to reading. `JEETA_DIRECTOR_READS_NOT` names tools and
operations they never call: a list that marks what it shows as read, or one that holds codes worth money.

## Filling it

`rust/scripts/copy-workspace.py --help` says how one workspace's records are brought in, read only
from the live database. It leaves sessions, tokens, keys, passwords and every other workspace behind.
With `--follow 300` it stays up and brings the records in again after something happened in the live
workspace; sign-ins, the copy's own keys and the director's modules stay, other changes made in the
copy do not.
The workspace's files are copied as they are: the directory named after its id in `JEETA_FILES_DIR`.
