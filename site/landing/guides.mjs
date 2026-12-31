// The blog's own articles, newest first. A paragraph is a string, a list an array; a section begins with its heading.
// Only what the running product does (see "What the page may say" in README.md).
export default [
  {
    slug: 'what-is-an-ai-agent-marketplace', date: '2026-12-31', title: 'What is a marketplace of modules for AI agents?',
    description: 'An AI agent is good at work but does not know yours. A module gives it the job: records, functions and rules. A marketplace saves you from building each one.',
    parts: [
      ['', 'An AI agent such as Claude can write, search, compare and decide. What it does not have is a place to work: where the customer messages are, which post goes out on Friday, what may be promised and what may not. A module is that place, for one job. A marketplace of modules is where you find the job already prepared.'],
      ['What is inside a module', 'A module in Jeeta holds what one job needs:', ['its records, such as conversations, posts or orders', 'its functions, the things an agent can do there', 'its rules, including what waits for a person', 'what it takes from other modules and what it gives them'], 'The agent reads all of this when it connects. That is why you can swap Claude for Codex or Gemini and the work goes on: the job lives in the module, not in the agent.'],
      ['Why not have the agent build it?', 'You can, and in Jeeta you do it when nothing fits. But a job looks small until it runs every day. Messages arrive twice, a login expires, a payment is late. A module that is already in use has met those cases. Building the same thing again costs you the days it took someone else.'],
      ['How modules fit together', 'What one module makes, the next one takes. Ideas become posts in Studio, Calendar publishes them, and the results teach the next ideas. Each module also works alone, so you can begin with one.'],
      ['Who makes the modules', 'Thirteen come from Jeeta today, for marketing, sales and design. A business can build its own and offer it to others, free or by quote. Sales at a fixed price are opening soon. Jeeta looks at every module before it is listed.'],
    ],
  },
  {
    slug: 'connect-claude-to-your-business', date: '2026-12-31', title: 'How to connect Claude to your business with MCP',
    description: 'Connect Claude, Claude Code, Codex or another MCP agent to your messages, posts and orders in Jeeta: the steps, what the agent can do, and what still waits for you.',
    parts: [
      ['', 'MCP is the open standard that lets an AI agent use other software. Jeeta speaks it, so an agent you already pay for can work in your inbox, calendar and orders. There is no separate AI to buy from Jeeta.'],
      ['Claude on the web, desktop or phone', '', ['Open Agents in Jeeta and copy the address shown there.', 'In Claude, open Settings, then Connectors, then Add custom connector, and paste it.', 'Sign in to Jeeta when it asks, and choose what the agent may do.'], 'You need no key for this. The connection appears in Jeeta on a row of its own, and you can close it there at any time.'],
      ['Claude Code, Codex and other agents', 'Create a key under Agents. For Claude Code, Jeeta shows the whole command to copy. Codex, Gemini through Antigravity and other agents that support MCP use the same address.'],
      ['What to say first', 'Ask for something small whose result you can see: “Read the unanswered messages and draft a reply to each one.” The agent finds the module, reads its rules and does it. If a module is missing, it can add one from the Store for you.'],
      ['What waits for you', 'A new ad campaign never starts before you approve it. For each account you choose whether posts and replies wait too. You can give your answer in the same chat; you do not have to open the panel.'],
    ],
  },
  {
    slug: 'build-and-offer-a-module', date: '2026-12-31', title: 'How to build a module and offer it to other businesses',
    description: 'Describe a job to your agent, let it build the module in Jeeta, use it yourself, then put it in the Store free or by quote. What is shared, what stays, what you earn.',
    parts: [
      ['', 'The best modules begin as somebody’s daily chore. If you already do a job well, your agent can turn the way you do it into a module, first for you and then for others.'],
      ['1. Describe the job', 'Tell your agent what comes in, what you do with it and what goes out. For example: “When an order is ready, book the courier and send the customer the tracking number.” The agent writes the steps and connects the module to the ones you have.'],
      ['2. Add code when it needs it', 'Many modules need only steps. When yours has to calculate, watch or show something, the agent writes code and a screen for it. The code runs in a closed box: it reaches only what you allowed, and it does not start before you approve it.'],
      ['3. Use it yourself', 'Run it on your own work for a while. Fix what annoys you. A module that has survived your own week is worth offering.'],
      ['4. Put it in the Store', 'Give it a name, say what it does for another business, and choose how you give it:', ['Free: any business adds it at once.', 'By quote: a business asks, you name the price, it pays you directly and you open it. Jeeta takes nothing.', 'One price: opening soon. Jeeta will keep 20% and 80% goes to you, less the payment company’s fee.'], 'Jeeta looks at every module before it is listed. For one with code of its own, it also checks once who you are.'],
      ['What others get, and what they do not', 'They get the module’s name, description and steps, and its code if it has any, which they can read. Your records, connections and team stay with you. You see how many businesses added it, not which ones. Modules in the Store also appear on this site, so people can find yours from outside.'],
    ],
  },
];
