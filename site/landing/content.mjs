// Every word of the home page. The how-to page is in how-to.mjs, the blog's own in blog.mjs.
// A module's takes and gives, and the lines, follow `builtin_flow` in
// rust/crates/jt_app/src/usecases/modules.rs. `line` is where the module stands among the others;
// the word between two is what the first hands the second. `work` is an example, not a customer's.
export const modules = {
  inbox: { name: 'Inbox', job: 'Every conversation with a customer in one place', ask: 'Answer customers', takes: 'Knowledge, leads, people', gives: 'People, won sales, replies', work: ['Shipping question', 'Two red mugs, please', 'Opening hours'], line: ['ads', 'leads', 'inbox', 'sales', 'sales'] },
  content: { name: 'Studio', job: 'From a goal to a post ready to go out', ask: 'Make posts', takes: 'Ideas and materials', gives: 'Finished content', work: ['New Year gift guide', 'A day at the workshop', 'Open door on Saturday'], line: ['ideas', 'ideas', 'content', 'posts', 'social', 'results', 'results'] },
  social: { name: 'Calendar', job: 'Plans, publishes and measures what is finished', ask: 'Publish on time', takes: 'Finished content', gives: 'Published posts and their results', work: ['Saturday 12:00, Instagram', 'Sunday 18:00, TikTok', 'Monday 09:00, Facebook'], line: ['content', 'posts', 'social', 'results', 'results', 'lessons', 'ideas'] },
  prospects: { name: 'Prospects', job: 'From research to qualified prospects', ask: 'Find customers', takes: 'Knowledge', gives: 'Leads', work: ['Cafés in the city', 'Gift shops', 'Design studios'], line: ['strategy', 'knowledge', 'prospects', 'leads', 'outreach'] },
  ads: { name: 'Ads', job: 'From a goal and a budget to a running ad', ask: 'Run ads', takes: 'Posts, results, won sales', gives: 'Results and leads', work: ['Plan the audience', 'Pick the best post', 'Watch the budget'], line: ['social', 'posts', 'ads', 'leads', 'inbox', 'sales', 'sales'] },
  sales: { name: 'Orders', full: 'Sales and orders', job: 'From a won sale to delivery', ask: 'Follow orders', takes: 'Won sales', gives: 'Orders, step by step', work: ['Deposit received', 'Preview to approve', 'Ready to ship'], line: ['ads', 'leads', 'inbox', 'sales', 'sales'] },
  ideas: { name: 'Ideas', full: 'Ideas and campaigns', job: 'The week’s ideas, from what worked before', takes: 'Knowledge and lessons', gives: 'Ideas', work: ['Three ways to wrap a gift', 'Meet the maker', 'Glaze of the month'], line: ['results', 'lessons', 'ideas', 'ideas', 'content', 'posts', 'social'] },
  results: { name: 'Results', full: 'Past results', job: 'What each ad, post and channel really brought', takes: 'Measures and sales', gives: 'Lessons', work: ['Reels against photos', 'Best hour to post', 'Sales by channel'], line: ['social', 'results', 'results', 'lessons', 'ideas', 'ideas', 'content'] },
  outreach: { name: 'Campaigns', job: 'Permitted outreach and follow-up', takes: 'Leads and people', gives: 'Replies', work: ['First email', 'Follow up after 3 days', 'Stop on reply'], line: ['strategy', 'knowledge', 'prospects', 'leads', 'outreach'] },
  materials: { name: 'Materials', job: 'One store for photos, videos and finished pieces', takes: 'Ideas', gives: 'Photos and videos', work: ['Label the new photos', 'Cut the kiln video', 'Ask for a real shot'], line: ['ideas', 'ideas', 'materials', 'photos', 'content', 'posts', 'social'] },
  strategy: { name: 'Knowledge', full: 'Knowledge base', job: 'What every agent has to know about the business', takes: 'Your notes and files', gives: 'Knowledge, to every module', work: ['Price list', 'How we answer', 'What we never promise'], line: ['strategy', 'knowledge', 'ideas', 'ideas', 'content', 'posts', 'social'] },
  design: { name: 'Design', job: 'From a part in words to measured files', takes: 'Knowledge', gives: 'Designs with their files', work: ['Dimension table', 'Build and measure', 'Drawing and STEP file'], line: ['strategy', 'knowledge', 'design'] },
  calls: { name: 'Calls', job: 'Call scripts, queues and follow-up', takes: 'Leads and people', gives: 'Call outcomes', work: ['Call back a lead', 'Confirm a delivery', 'Write the outcome'], line: ['prospects', 'leads', 'calls', 'outcomes', 'inbox', 'sales', 'sales'] },
};
// The shelf, row by row from the top; null is the free place in the middle, a dash an empty one.
export const shelf = [['ideas', 'materials', 'strategy', 'results', 'design'], ['content', 'social', null, 'inbox', 'sales'], ['prospects', 'outreach', 'ads', 'calls', '-']];

export default {
  updatedISO: '2026-12-31',
  title: 'Jeeta: the marketplace of modules for AI agents',
  description: 'Take a module off the shelf, plug in Claude, Codex or Gemini and it runs that job for your business. Or build a module of your own and offer it to others.',
  shareAlt: 'Jeeta: take a job off the shelf, your AI agent runs it',
  h1: 'Take a job off the shelf. Your AI agent runs it.',
  lead: 'Jeeta is a marketplace of modules for AI agents. Each module is one job of a business, with its records, functions and rules inside.',
  see: 'See how it works',
  need: 'What do you need done?',
  first: 'content',
  agents: [{ name: 'Claude', color: '#d4633a' }, { name: 'Codex', color: '#1a2130' }, { name: 'Gemini', color: '#16997a' }, { name: 'Your tool', color: '#f2b233', ink: '#1c2434' }],
  words: { by: 'by Jeeta', yours: 'Yours', yourBy: 'by you', empty: 'Waiting for an agent', far: ['Design tools', 'Machines', 'Humanoid robots', 'Brokers', 'Ports', 'Transport'] },
  sample: 'The work shown on the modules is an example.',
  story: [
    { id: 'how-it-works', kind: 'plug', title: 'Plug in the agent you already use',
      text: 'It reads the job from the module and starts. Swap the agent and the work stays put, with not a line of code changed.',
      made: 'Made by Jeeta', takes: 'Takes', gives: 'Gives', at: 'At work', pick: 'Swap it yourself.' },
    { id: 'flow', kind: 'flow', wide: true, title: 'Modules hand work to each other',
      text: 'What one makes, the next one takes. Add another and your line grows.', card: 'Your flow' },
    { id: 'build', kind: 'build', title: 'Not on the shelf? Build it.',
      text: 'Describe the job to your agent and it makes the module in Jeeta.',
      name: 'Name your module', example: 'Bookings',
      rows: [['The job', 'What it does, step by step'], ['Takes and gives', 'What comes in, what goes on'], ['Code and a screen', 'When it needs them, in a closed box of its own'], ['Your yes', 'Its code runs only after you approve']] },
    { id: 'sell', kind: 'sell', wide: true, title: 'Put it on the shelf',
      text: 'Other businesses add it to their own flow. Your records never leave you.',
      own: 'Bookings', ask: 'How do you give it?',
      ways: [['Free', 'Any business adds it with one press.', 'Free'], ['By quote', 'They ask, you name the price, and they pay you directly.', 'By quote'], ['One price', 'Opening soon: 80% goes to you, 20% to Jeeta.', 'One price']],
      foot: 'Jeeta looks at every module before it is listed.' },
    { id: 'direction', kind: 'far', wide: true, title: 'There is room for any job you can think of',
      text: 'The first shelf is ours. The rest of the hall is open.',
      now: 'On the shelf today', today: '13 modules by Jeeta, for marketing, sales and design', then: 'Where we are heading, not here yet' },
  ],
  screensTitle: 'Inside Jeeta',
  screensText: 'From the panel in use today, with sample data.',
  prev: 'Previous screen', next: 'Next screen',
  screens: [
    ['store', 'Store', 'Jeeta Store: a search field asking what you need done, and Jeeta’s own modules with an Add button each.'],
    ['studio', 'Studio', 'Jeeta Studio: content cards of a pottery workshop in the columns idea, text, visual, adapting and ready for the calendar; two cards wait for approval.'],
    ['inbox', 'Inbox', 'Jeeta inbox: WhatsApp, Instagram and email conversations on the left, and on the right a customer asking for two red mugs.'],
  ],
  modulesTitle: 'On the shelf today',
  free: ['Yours', 'Build a module of your own'],
  connect: ['Accounts that connect', 'WhatsApp Business, Instagram, Messenger, Facebook, TikTok, X, email and Meta ads'],
  faqTitle: 'Common questions',
  // Folded on the page; the first one is open. The words stay in the HTML either way.
  faq: [
    ['What is Jeeta?', 'A marketplace of modules for AI agents, and the place where they run. A module is one job of a business, such as content, inbox or orders. You add it, plug in your agent and it works there. You can also build modules and offer them to other businesses.'],
    ['Which agents can connect?', 'Claude, OpenAI Codex, Google Gemini (through Antigravity) and other agents that support MCP. The agent subscription is yours; Jeeta does not sell an AI of its own. You can also work without an agent.'],
    ['How much does it cost?', 'You pay for Jeeta once; there is no subscription, and Jeeta’s own modules come with it. You see the amount after creating an account. Other businesses set the price of their own modules.'],
    ['Can the agent send messages or spend money without my knowing?', 'You decide whether it may answer messages; if you allow it, it replies without waiting. An ad campaign it proposes never goes live before you approve it.'],
  ],
  startTitle: 'Your place on the shelf is free',
  start: ['Create your account', 'Pay once', 'Plug in your agent'],
};
