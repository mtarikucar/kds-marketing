# Modules meet through typed records, never through each other's code

A module is the database and functions of one job, and an agent, an API, an MCP server or another module
must be able to feed it, work in it or be swapped out without a change to Jeeta. So a module declares the
record kinds it takes and gives, the connections of the Akış graph follow from those declarations, and
every module works when it is installed alone.

## Considered Options

- **Builtin modules calling each other directly.** We did this. It was shorter, but adding or replacing a
  step needed new Jeeta code, and a module installed alone had no input. Dropped in December 2026.

## Consequences

A feature that needs another module's data takes it as a record, and also accepts the same record given
by hand or by an agent (`flow.give`). ADR-0005 adds topics, and inputs and outputs a person can give any
module.
