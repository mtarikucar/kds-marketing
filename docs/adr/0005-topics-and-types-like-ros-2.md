# Modules write to topics and listen to topics, as ROS 2 nodes do

ADR-0001 made modules meet through typed records, but a builtin module's inputs were fixed in its code: the
prospect pool took the knowledge base and nothing else, and what builtin modules gave each other still named
the other module. The owner asked for ROS 2's architecture as it is, so:

- **A type is defined outside every module** and changes only by an added optional field, so a module written
  against it keeps working.
- **A topic is a name with a type.** One type can have several topics: the pool takes `raw_lead` and gives
  `lead`, both of type lead, so its own output never comes back to it.
- **Any module can be given an input or an output** (`flow.port_set`), builtin ones too, and it can be taken
  off again. Today's lines and cuts stay as they were.
- **A builtin module works the types it knows, whoever wrote the record** (`usecases::intake`): a lead becomes
  a prospect by the pool's own duplicate and do-not-contact checks, a sale becomes an order. A type it does
  not know waits for whoever sits in the module. What it refuses it marks skipped, with the reason.
- **A module's code names itself and a type, never the module on the other end** (`flow::hears`,
  `flow::arrived`). The rows Jeeta keeps in its own tables come in while a line brings their type. A test
  reads the source and fails on another module's name (`jt_archtest/tests/modules_by_topic.rs`); its short
  list of exceptions says why each stays.
- **An agent or a connected tool stands on a topic by itself** (`usecases::outside`), as a ROS 2 node need not
  belong to a package: it writes and listens as `agent-<key id>` or `src-<capability id>`, has its own box and
  lines on the map, and a program without MCP does the same over plain HTTP (`/mcp/topics/{topic}`). An agent
  opens its own ends; what a person takes off, only somebody who manages connections puts back.

A record never opens the way to a customer or to money: intake writes rows and tasks, and sending, calling and
spending keep their own approvals.

## Where it differs from ROS 2

Records are stored in the database, not passed in memory: a listener added later can take what was written
before it, and what a module did with each record stays readable.

## Consequences

Intake runs right after the record is stored, and a job goes over what is left, so a failure there never loses
the record or fails the writer. Builtin modules still hand each other rows inside one transaction, not
records: the line between them brings the type, and taking it off stops it.
