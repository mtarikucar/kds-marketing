#!/usr/bin/env python3
"""Copies ONE workspace's records into the database of a local copy (docs/operations/local-copy.md).

    copy-workspace.py --workspace <slug> --source "<psql command>" --target "<psql command>" \
                      --password-hash-of <email of a user registered in the target>

`--source` and `--target` are commands that start psql, for example `ssh host sudo -u postgres psql
-p 5436 jeeta`. The source is read in one READ ONLY transaction and nothing is written there. The
target must be a database of its own with the same migrations: everything in it is REPLACED. Records
stream from one to the other and are never kept in a file.

Left behind: other workspaces, sessions, tokens, codes, keys and passwords. Saved credentials arrive
as one empty byte, so an account looks connected and cannot be used. Its owners sign in to the copy
with the password of `--password-hash-of`; every other member has none.
"""
import argparse
import re
import shlex
import subprocess
import sys

# What opens a door, or belongs to the platform and not to the workspace.
LEFT = {
    "_sqlx_migrations", "activation_codes", "agent_wakes", "call_bridge_events", "device_commands",
    "device_pairings", "email_verifications", "m4_grandfathered_manifest", "mcp_oauth_codes",
    "mcp_oauth_requests", "mcp_oauth_tokens", "oauth_pending", "password_resets",
    "payment_notifications", "platform_operators", "platform_sessions", "sessions",
    "studio_upload_links", "user_two_step",
}
WHERE = {
    "workspaces": "id = '{ws}'",
    "users": "id in (select user_id from memberships where workspace_id = '{ws}')",
    "mcp_oauth_clients": "client_id in (select client_id from mcp_oauth_grants where workspace_id = '{ws}')",
}
# A column read as something else than it is.
READ_AS = {
    ("api_keys", "key_hash"): "'copy-' || id::text",
    ("inbound_events", "raw"): "null",
    ("memberships", "invite_token_hash"): "null",
    ("users", "password_hash"): "case when id in (select m.user_id from memberships m join roles r on r.id = m.role_id "
                                "where m.workspace_id = '{ws}' and r.key = 'owner') then '{hash}' else '!' end",
}
COLUMNS = """select table_name, column_name from information_schema.columns c join information_schema.tables t
using (table_schema, table_name) where table_schema = 'public' and table_type = 'BASE TABLE'
and is_generated = 'NEVER' order by table_name, ordinal_position"""
QUIET = ["-X", "-q", "-v", "ON_ERROR_STOP=1"]


def ask(command, text):
    out = subprocess.run([*command, *QUIET, "-At", "-F", "\t"], input=text, capture_output=True, text=True)
    if out.returncode:
        sys.exit(f"psql failed: {out.stderr.strip()}")
    return [line.split("\t") for line in out.stdout.splitlines()]


def columns(command):
    tables = {}
    for table, column in ask(command, COLUMNS + ";"):
        tables.setdefault(table, []).append(column)
    return tables


def expression(table, column, values):
    if (table, column) in READ_AS:
        return READ_AS[table, column].format(**values)
    if column == "sealed" or column.endswith("_sealed"):
        return f"case when {column} is null then null else '\\x00'::bytea end"
    return f'"{column}"'


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("workspace", "source", "target", "password-hash-of"):
        args.add_argument(f"--{name}", required=True)
    args = args.parse_args()
    source, target = shlex.split(args.source), shlex.split(args.target)
    if not re.fullmatch(r"[a-z0-9-]+", args.workspace) or "'" in args.password_hash_of:
        sys.exit("a slug and an email are expected")

    found = ask(source, f"select id from workspaces where slug = '{args.workspace}';")
    if len(found) != 1:
        sys.exit("no such workspace in the source")
    hashes = ask(target, f"select password_hash from users where email = '{args.password_hash_of}';")
    if len(hashes) != 1:
        sys.exit("register that user in the target first")
    values = {"ws": found[0][0], "hash": hashes[0][0]}

    there, here = columns(source), columns(target)
    for table in sorted(set(there) ^ set(here)):
        print(f"only on one side, left out: {table}")
    tables = []
    for table in sorted((set(there) & set(here)) - LEFT):
        if table not in WHERE and "workspace_id" not in there[table]:
            sys.exit(f"{table} has no workspace_id: say here whether it is copied")
        both = [c for c in there[table] if c in here[table]]
        for column in sorted(set(there[table]) ^ set(here[table])):
            print(f"only on one side, left out: {table}.{column}")
        tables.append((table, both))

    reads = ["begin isolation level repeatable read read only;"]
    for table, both in tables:
        where = WHERE.get(table, "workspace_id = '{ws}'").format(**values)
        chosen = ", ".join(expression(table, c, values) for c in both)
        reads.append(f"copy (select {chosen} from {table} where {where}) to stdout;")
        # A line of COPY's text format never holds a lone backslash and dot: this ends the table.
        reads.append("\\echo '\\\\.'")
    reads.append("rollback;")

    reader = subprocess.Popen([*source, *QUIET], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    writer = subprocess.Popen([*target, *QUIET], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    reader.stdin.write("\n".join(reads).encode())
    reader.stdin.close()
    say = writer.stdin.write
    everything = ", ".join(t for t in here if t != "_sqlx_migrations")
    # `replica`: the copied rows are taken as they are, with no trigger or foreign key judging the
    # order they arrive in or what was left behind.
    say(f"begin; set local session_replication_role = replica; truncate {everything} restart identity;\n".encode())
    for table, both in tables:
        named = ", ".join(f'"{c}"' for c in both)
        say(f"copy {table} ({named}) from stdin;\n".encode())
        rows = 0
        for line in reader.stdout:
            say(line)
            if line == b"\\.\n":
                break
            rows += 1
        else:
            writer.kill()
            sys.exit(f"the source stopped at {table}; the target is as it was")
        if rows:
            print(f"{rows:>9}  {table}")
    if reader.wait():
        writer.kill()
        sys.exit("the source failed; the target is as it was")
    say(b"""do $$ declare s record; begin
      for s in select c.oid::regclass as seq, d.refobjid::regclass as tab, a.attname as col from pg_class c
        join pg_depend d on d.objid = c.oid and d.deptype in ('a', 'i') and d.classid = 'pg_class'::regclass
        join pg_attribute a on a.attrelid = d.refobjid and a.attnum = d.refobjsubid where c.relkind = 'S' loop
        execute format('select setval(%L, coalesce((select max(%I) from %s), 0) + 1, false)', s.seq, s.col, s.tab);
      end loop; end $$; commit;\n""")
    writer.stdin.close()
    if writer.wait():
        sys.exit("the target refused the records; it is as it was")
    print("copied")


if __name__ == "__main__":
    main()
