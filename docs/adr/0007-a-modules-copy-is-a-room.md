# A module's copy is a room of its own

A business wants a module more than once: two calendars, two inboxes, a hundred if it likes. What is done in
one may not show in another, its customers and rules included. Two ways were open: a `copy_id` beside
`workspace_id` in every table and every query of every module, or a copy that is itself a workspace.

- **A copy is a room**: a workspace under the business's (`workspaces.parent_id`). What already keeps two
  businesses apart (row level security, the tenant transaction, the jobs' sweep, the storage paths, the brakes)
  then keeps two copies apart, in every module there is and every one still to come. No module's code knows it runs in
  a copy, and a module that forgets about copies cannot leak.
- **There is no limit on how many.** A run gone wrong is held by how many open in an hour.
- **People and agents are the business's.** A room reads its business's roles, members, keys and agent connections and
  changes none of them; the database holds this, not only the code.
- **What runs the business is done at home**: the team, keys, billing, adding modules, opening copies. In a room are the
  module's own tools and what sets it up (its accounts, its knowledge base, its budget, its settings).
- **An agent reaches a copy** at the copy's own MCP address, or from the business's through one tool that names the
  copy and the tool to run there. A person's tab opens it by its workspace.
- **An outside account is live once in a business**, its copies included: two installations answering one customer would
  answer twice. The database holds this too (`capabilities_business_account`). A copy taken away holds none.
- **Nothing crosses by itself.** What one copy should get of another comes along a line a person draws.
- **Taken away, a copy runs nothing and can be put back for 30 days.**

The price: a copy starts empty, its knowledge base too, and a view of several copies side by side has to be
gathered from several rooms. We first built the second calendar as a filter over shared records. It kept accounts and
files apart but shared the rules and the customers, and every other module would have needed a filter of its own.
