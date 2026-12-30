# Modules write to topics and listen to topics, as ROS 2 nodes do

ADR-0001 made modules meet through typed records, but a builtin module's inputs were fixed in its code: the
prospect pool took the knowledge base and nothing else, and what builtin modules gave each other still named
the other module. The owner asked for ROS 2's architecture as it is, so:

- **A type is defined outside every module** and changes only by an added optional field, so a module written
  against it keeps working.
- **Jeeta's own records keep their types too** (`usecases::formats`, `flow::put_builtin`): every field is named and
  has one type, a day or a moment is always written the same way, and a test run fails on a field the type does
  not name. Where a type has an older name for the same thing (`kind_key` for `channel`), a record is given
  every name, so whoever reads either one finds it. On 30 Dec 2026 the fields that took anything were given
  their real type, once: outside writers were checked to fit first.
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
- **What a module reads of others it reads by type too**: past results watch and report the numbers any module
  measured (`results::others`), and a campaign's lead filter reads the city, sector and score of a lead whoever
  brought it (`intake::brought`). Every topic of a type counts, not only the one that carries its name.
- **What feeds a module stands on one of its topics** (`usecases::places`), never on the module itself. An account
  the module acts through is its connection: it brings one topic and carries another (messages in, replies out).
  Anything one-way is a source, placed on a topic on either side and moved to another with no code change. A line
  between two modules can be taken off for one topic alone.
- **A record's writer is a module that is here** (`modules::speaker`). Comments and messages are the inbox's own,
  whichever account they came through. Form leads count as the ads' work; without that module the inbox declares
  and writes the type itself. So does the knowledge base with a post a note asks for (`brief`).
- **An agent or a connected tool stands on a topic by itself** (`usecases::outside`), as a ROS 2 node need not
  belong to a package: it writes and listens as `agent-<key id>` or `src-<capability id>`, has its own box and
  lines on the map, and a program without MCP does the same over plain HTTP (`/mcp/topics/{topic}`). An agent
  opens its own ends; what a person takes off, only somebody who manages connections puts back.
- **A service is a name with a request type and a response type** (`usecases::services`), as a ROS 2 service
  is. Whoever asks names the service, never who answers; one provider stands in its place (a module, an agent,
  or a connected tool, which only a person may put there) and can be changed while calls wait: they go to the
  new one. No provider and no answer in time are answers the asker sees.
- **A long job is a ROS 2 action**: accepted or refused, progress, called off, a result. Research tasks and
  material productions keep their own tables and show in the same shape (`flow.jobs`). Once a job is called
  off, its worker's calls to connected sources and its asks are refused until it says it stopped or its hold on
  the job ends, so it spends no more. What an agent buys with its own tools Jeeta does not see.

A record never opens the way to a customer or to money: intake writes rows and tasks, and sending, calling and
spending keep their own approvals.

## Where it differs from ROS 2

Records are stored in the database, not passed in memory: a listener added later can take what was written
before it, and what a module did with each record stays readable.

## Consequences

Intake runs right after the record is stored, and a job goes over what is left, so a failure there never loses
the record or fails the writer. Builtin modules still hand each other rows inside one transaction, not
records: the line between them brings the type, and taking it off stops it.
