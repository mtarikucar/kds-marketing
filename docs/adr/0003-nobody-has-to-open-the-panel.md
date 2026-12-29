# Nobody has to open the panel

Whatever a person can do in the panel, an agent connected over MCP can do, so once an agent is connected
neither it nor its person needs the panel again. This includes what a person decides: an approval, a
budget, opening an ad, writing to a customer. The panel stays for whoever prefers it.

**The decision stays the person's; only the place changes.** The agent asks in its own conversation and
sends the answer with the step (`jeeta_panel_do`, `person.said`, and `person.amount` where money is
spent; a sum the step sets must be the one quoted). The server writes the words to the ledger under the agent's name, then runs the step as the person
who connected it, with the connection's own permissions. Two that
the consent page never grants, the owner's side of the workspace (`team.manage`) and the keys, open for
that one step; a key made this way carries neither, so one answer never becomes a standing right. A connection needs `person.relay` for this; an
owner can take it away. Jeeta cannot tell a true quote from an invented one: it can only record it, so the
spending caps, quiet hours and consent checks hold for these steps exactly as in the panel.

**A step runs on the panel's own route**, inside the process, so no check exists twice and a new panel
screen needs one line for agents, not a second implementation. The line is a row in
`usecases::panel_steps::STEPS`; a panel-only use case without one fails the build, unless it is somebody
else's step (a sign-in, an outsider's link page, a device's key), listed with its reason in `NOT_STEPS`.

What a law or a platform asks of a person is moved to the conversation, not dropped: TikTok wants an
express choice for every post, so the agent asks for every post. A provider's own sign-in page stays the
provider's: the person signs in there and no agent ever holds their password.

This replaces the earlier rule that certain use cases are "a person's act in the panel".
