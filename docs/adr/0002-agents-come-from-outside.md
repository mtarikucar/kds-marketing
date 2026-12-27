# Agents come from outside; Jeeta does not think for itself

Jeeta is the field agents work in, so any agent the customer already uses can do the work, and none of
them is built in. Jeeta stores, schedules, publishes and measures; what to write and what to answer is
decided by an agent connected over MCP. AI, media generation and speech libraries are banned from the
dependency tree (`rust/deny.toml`), and there is no code written for one particular agent. Work waiting
while no agent has come is normal, not a fault to fix with a built-in runner.

The one exception is the inbox's automatic replies, which call the Claude API over plain HTTP
(`jt_claude`), because a customer cannot wait for the next agent visit.
