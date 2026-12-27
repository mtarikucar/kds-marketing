#!/usr/bin/env python3
"""Copies ONE workspace's records into the database of a local copy (docs/operations/local-copy.md).

    copy-workspace.py --workspace <slug> --source "<psql command>" --target "<psql command>" \
                      --password-hash-of <email of a user registered in the target> \
                      [--follow SECONDS] [--then "<command>"]

`--source` and `--target` are commands that start psql, for example `ssh host sudo -u postgres psql
-p 5436 jeeta`. The source is read in one READ ONLY transaction and nothing is written there. The
target must be a database of its own with the same migrations: everything in it is REPLACED. Records
stream from one to the other and are never kept in a file. Whoever reads the target meanwhile sees the old
records until the new ones are all there.

A workspace that is already in the target is refreshed: its sign-ins, its own API keys, its modules
and what they have already taken from the flow stay; every other change made in the copy is lost.
`--follow` keeps doing that, at most every SECONDS and only when something happened in the source.
`--then` runs after each copy, for example to fetch new files.

Left behind: other workspaces, sessions, tokens, codes, keys and passwords. Saved credentials arrive
as one empty byte, so an account looks connected and cannot be used. Its owners sign in to the copy
with the password of `--password-hash-of`; every other member has none.
"""
import argparse
import datetime
import re
import shlex
import subprocess
import sys
import time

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
# What a refresh takes away before the new records come; every other table is emptied.
CLEARED = {
    "sessions": "user_id not in (select user_id from memberships where workspace_id = '{ws}')",
    "api_keys": "key_hash like 'copy-%'",
    "workspace_modules": "workspace_id <> '{ws}'",
}
# Tables whose rows here come back beside the new ones.
BESIDE = ["agent_connections", "flow_receipts"]
# Something happened: an entry that says more than that an agent looked, or a customer's message.
CHANGED = """select (select max(id) from ledger_entries where workspace_id = '{ws}' and action <> 'mcp.tool_call'
and action not like '%.watched'), (select max(last_inbound_at) from conversations where workspace_id = '{ws}');"""
COLUMNS = """select table_name, column_name from information_schema.columns c join information_schema.tables t
using (table_schema, table_name) where table_schema = 'public' and table_type = 'BASE TABLE'
and is_generated = 'NEVER' order by table_name, ordinal_position"""
QUIET = ["-X", "-q", "-v", "ON_ERROR_STOP=1"]


class Failed(Exception):
    pass


def ask(command, text):
    out = subprocess.run([*command, *QUIET, "-At", "-F", "\t"], input=text, capture_output=True, text=True)
    if out.returncode:
        raise Failed(f"psql failed: {out.stderr.strip()}")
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


def copy(workspace, source, target, password_hash_of):
    found = ask(source, f"select id from workspaces where slug = '{workspace}';")
    if len(found) != 1:
        raise Failed("no such workspace in the source")
    ws = found[0][0]
    again = ask(target, f"select 1 from workspaces where id = '{ws}';")
    hashes = ask(target, f"""select u.password_hash from users u join memberships m on m.user_id = u.id join roles r on r.id = m.role_id
        where m.workspace_id = '{ws}' and r.key = 'owner' limit 1;""" if again else f"select password_hash from users where email = '{password_hash_of}';")
    if len(hashes) != 1:
        raise Failed("register that user in the target first")
    values = {"ws": ws, "hash": hashes[0][0]}

    there, here = columns(source), columns(target)
    for table in sorted(set(there) ^ set(here)):
        print(f"only on one side, left out: {table}")
    tables = []
    for table in sorted((set(there) & set(here)) - LEFT):
        if again and table == "workspace_modules":
            continue
        if table not in WHERE and "workspace_id" not in there[table]:
            raise Failed(f"{table} has no workspace_id: say here whether it is copied")
        both = [c for c in there[table] if c in here[table]]
        for column in sorted(set(there[table]) ^ set(here[table])):
            print(f"only on one side, left out: {table}.{column}")
        tables.append((table, both))

    reader = subprocess.Popen([*source, *QUIET], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    writer = subprocess.Popen([*target, *QUIET], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    try:
        rows = stream(reader, writer, tables, again, here, values)
    except BrokenPipeError:
        # Closing it flushes what the dead writer never took.
        writer.stdin = None
        writer.wait()
    except Failed as error:
        # Without its commit the target stays as it was.
        writer.kill()
        raise Failed(f"{error}; the target is as it was") from error
    finally:
        reader.kill()
        reader.wait()
        writer.wait()
    if writer.returncode:
        raise Failed("the target refused the records; it is as it was")
    return rows


def reads_of(tables, values):
    reads = ["begin isolation level repeatable read read only;"]
    for table, both in tables:
        where = WHERE.get(table, "workspace_id = '{ws}'").format(**values)
        chosen = ", ".join(expression(table, c, values) for c in both)
        reads.append(f"copy (select {chosen} from {table} where {where}) to stdout;")
        # A line of COPY's text format never holds a lone backslash and dot: this ends the table.
        reads.append("\\echo '\\\\.'")
    reads.append("rollback;")
    return reads


def stream(reader, writer, tables, again, here, values):
    reader.stdin.write("\n".join(reads_of(tables, values)).encode())
    reader.stdin.close()
    say = writer.stdin.write
    # `replica`: the copied rows are taken as they are, with no trigger or foreign key judging the
    # order they arrive in or what was left behind.
    say(b"begin; set local session_replication_role = replica;\n")
    for table in BESIDE if again else []:
        say(f"create temp table beside_{table} on commit drop as table {table};\n".encode())
    # What is cleared in part asks the other tables, so it goes first.
    for table in sorted(set(here) - {"_sqlx_migrations"}, key=lambda t: (t not in CLEARED, t)):
        where = f" where {CLEARED[table].format(**values)}" if again and table in CLEARED else ""
        say(f"delete from {table}{where};\n".encode())
    counted = {}
    for table, both in tables:
        named = ", ".join(f'"{c}"' for c in both)
        say(f"copy {table} ({named}) from stdin;\n".encode())
        for line in reader.stdout:
            say(line)
            if line == b"\\.\n":
                break
            counted[table] = counted.get(table, 0) + 1
        else:
            raise Failed(f"the source stopped at {table}")
    if reader.wait():
        raise Failed("the source failed")
    for table in BESIDE if again else []:
        say(f"insert into {table} select * from beside_{table} on conflict do nothing;\n".encode())
    say(b"""do $$ declare s record; begin
      for s in select c.oid::regclass as seq, d.refobjid::regclass as tab, a.attname as col from pg_class c
        join pg_depend d on d.objid = c.oid and d.deptype in ('a', 'i') and d.classid = 'pg_class'::regclass
        join pg_attribute a on a.attrelid = d.refobjid and a.attnum = d.refobjsubid where c.relkind = 'S' loop
        execute format('select setval(%L, coalesce((select max(%I) from %s), 0) + 1, false)', s.seq, s.col, s.tab);
      end loop; end $$; commit;\n""")
    writer.stdin.close()
    return counted


def note(text):
    print(f"{datetime.datetime.now():%Y-%m-%d %H:%M:%S} {text}", flush=True)


def follow(args, source, target):
    """Copies again whenever something happened in the source, for as long as it runs."""
    seen, begun, trouble = None, None, ""
    while True:
        try:
            ws = ask(source, f"select id from workspaces where slug = '{args.workspace}';")[0][0]
            now = ask(source, CHANGED.format(ws=ws))
            if now != seen and (begun is None or time.monotonic() - begun >= args.follow):
                begun = time.monotonic()
                rows = copy(args.workspace, source, target, args.password_hash_of)
                after(args)
                seen = now
                note(f"copied {sum(rows.values())} rows in {time.monotonic() - begun:.0f} s")
            trouble = ""
        except (Failed, IndexError) as error:
            if str(error) != trouble:
                note(f"not copied: {error}")
            trouble = str(error)
        time.sleep(min(60, args.follow))


def after(args):
    if args.then and subprocess.run(args.then, shell=True, check=False).returncode:
        raise Failed("the command after the copy failed")


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("workspace", "source", "target"):
        args.add_argument(f"--{name}", required=True)
    args.add_argument("--password-hash-of", default="")
    args.add_argument("--follow", type=int, metavar="SECONDS")
    args.add_argument("--then", metavar="COMMAND")
    args = args.parse_args()
    source, target = shlex.split(args.source), shlex.split(args.target)
    if not re.fullmatch(r"[a-z0-9-]+", args.workspace) or "'" in args.password_hash_of:
        sys.exit("a slug and an email are expected")
    if args.follow:
        follow(args, source, target)
    try:
        for table, rows in copy(args.workspace, source, target, args.password_hash_of).items():
            print(f"{rows:>9}  {table}")
        after(args)
    except Failed as error:
        sys.exit(str(error))
    print("copied")


if __name__ == "__main__":
    main()
