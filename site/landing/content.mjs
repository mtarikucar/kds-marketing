// Every word of the home page; what to tell the agent comes from how-to.mjs.
// A module's takes and gives, what it works with, and the sets, follow `builtin_flow` in
// rust/crates/jt_app/src/usecases/modules.rs. `words` is what else a visitor may type to find the module.
export const modules = {
  inbox: { name: 'Inbox', job: 'Every conversation with a customer in one place', takes: 'Knowledge, leads, people', gives: 'People, won sales, replies', with: ['ads', 'sales', 'outreach'], kind: 'customers', words: 'messages chat whatsapp instagram messenger email reply answer support comments questions dm' },
  content: { name: 'Studio', job: 'From a goal to a post ready to go out', takes: 'Ideas and materials', gives: 'Finished content', with: ['ideas', 'materials', 'social'], kind: 'content', words: 'posts social media reels video text caption design create write instagram tiktok facebook' },
  social: { name: 'Calendar', job: 'Plans, publishes and measures what is finished', takes: 'Finished content', gives: 'Published posts and their results', with: ['content', 'results', 'ads'], kind: 'content', words: 'schedule publish plan posts social media instagram tiktok facebook time' },
  prospects: { name: 'Prospects', job: 'From research to qualified prospects', takes: 'Knowledge', gives: 'Leads', with: ['strategy', 'outreach', 'inbox'], kind: 'customers', words: 'leads research find customers companies list sales' },
  ads: { name: 'Ads', job: 'From a goal and a budget to a running ad', takes: 'Posts, results, won sales', gives: 'Results and leads', with: ['social', 'inbox', 'results'], kind: 'growth', words: 'advertising campaign budget meta facebook instagram leads marketing' },
  sales: { name: 'Orders', full: 'Sales and orders', job: 'From a won sale to delivery', takes: 'Won sales', gives: 'Orders, step by step', with: ['inbox'], kind: 'run', words: 'orders delivery payment deposit shipping sell invoice' },
  ideas: { name: 'Ideas', full: 'Ideas and campaigns', job: 'The week’s ideas, from what worked before', takes: 'Knowledge and lessons', gives: 'Ideas', with: ['strategy', 'results', 'content'], kind: 'content', words: 'campaign plan brainstorm posts what to post trends' },
  results: { name: 'Results', full: 'Past results', job: 'What each ad, post and channel really brought', takes: 'Measures and sales', gives: 'Lessons', with: ['social', 'ads', 'ideas'], kind: 'growth', words: 'analytics report measure statistics performance numbers' },
  outreach: { name: 'Campaigns', job: 'Permitted outreach and follow-up', takes: 'Leads and people', gives: 'Replies', with: ['prospects', 'inbox'], kind: 'customers', words: 'email follow up sequence newsletter' },
  materials: { name: 'Materials', job: 'One store for photos, videos and finished pieces', takes: 'Ideas', gives: 'Photos and videos', with: ['ideas', 'content'], kind: 'content', words: 'photos videos library files images media shoot' },
  strategy: { name: 'Knowledge', full: 'Knowledge base', job: 'What every agent has to know about the business', takes: 'Your notes and files', gives: 'Knowledge, to the other modules', with: ['ideas', 'prospects', 'inbox'], kind: 'run', words: 'knowledge notes prices rules brand documents memory' },
  design: { name: 'Design', job: 'From a part in words to measured files', takes: 'Knowledge', gives: 'Designs with their files', with: ['strategy'], kind: 'run', words: '3d cad drawing step part product print measure' },
  calls: { name: 'Calls', job: 'Call scripts, queues and follow-up', takes: 'Leads and people', gives: 'Call outcomes', with: ['prospects', 'inbox'], kind: 'customers', words: 'phone call center script queue telephone' },
};
// The order of the cards, and the modules that take turns on top of the page.
export const order = ['inbox', 'ads', 'content', 'social', 'prospects', 'sales', 'ideas', 'results', 'materials', 'outreach', 'strategy', 'calls', 'design'];
export const front = ['content', 'inbox', 'prospects', 'social', 'ads', 'sales', 'outreach'];

export default {
  updatedISO: '2027-01-02',
  title: 'Jeeta: the marketplace of modules for AI agents',
  description: 'A marketplace of modules for AI agents. Pick a job your business needs done, add its module, and Claude, Codex or Gemini runs it: inbox, posts, ads, orders.',
  shareAlt: 'Jeeta Store: modules your AI agent runs, each shown as a small white model',
  h1: 'The store for AI agents',
  lead: 'Add a module. Your agent does the job.',
  find: 'What do you need done?',
  by: 'by Jeeta', price: 'Included', priceLong: 'Included with Jeeta, which you pay for once', add: 'Add to Jeeta',
  // The knowledge base is in every workspace already.
  always: { price: 'In every account', priceLong: 'Already in every account', add: 'Create your account' },
  front: 'Featured modules', kind: 'Kind', more: 'Details', pause: 'Pause',
  takes: 'Takes', gives: 'Gives', say: 'Tell your agent', with: 'Works with', screen: 'In the panel, with sample data', close: 'Close',
  modulesTitle: 'Modules',
  kinds: [['all', 'All'], ['content', 'Content'], ['customers', 'Customers'], ['growth', 'Ads and results'], ['run', 'Running the business']],
  none: ['Nothing found', 'Your agent can build it'],
  free: ['Yours', 'Build a module of your own'],
  setsTitle: 'Better together',
  // Each module hands the next one what stands between them.
  sets: [
    ['Social media, start to finish', ['ideas', 'content', 'social', 'results']],
    ['From an ad to an order', ['ads', 'inbox', 'sales']],
    ['New customers', ['strategy', 'prospects', 'outreach']],
  ],
  sell: { title: 'Made by other businesses', text: 'Build a module with your agent and give it to others, free or by quote.', go: ['/blog/build-and-offer-a-module/', 'Offer a module'], see: ['/blog/modules/', 'What is offered'] },
  connect: [['Agents', 'Claude, Codex, Gemini and others that support MCP'], ['Accounts', 'WhatsApp Business, Instagram, Messenger, Facebook, TikTok, X, email and Meta ads']],
  screens: [
    ['store', 'Store', 'Jeeta Store: a search field asking what you need done, and Jeeta’s own modules with an Add button each.'],
    ['studio', 'Studio', 'Jeeta Studio: content cards of a pottery workshop in the columns idea, text, visual, adapting and ready for the calendar; two cards wait for approval.'],
    ['inbox', 'Inbox', 'Jeeta inbox: WhatsApp, Instagram and email conversations on the left, and on the right a customer asking for two red mugs.'],
  ],
  faqTitle: 'Common questions',
  // On /how-to-use/, folded.
  faq: [
    ['What is Jeeta?', 'A marketplace of modules for AI agents, and the place where they run. A module is one job of a business, such as content, inbox or orders. You add it, plug in your agent and it works there. You can also build modules and offer them to other businesses.'],
    ['Which agents can connect?', 'Claude, OpenAI Codex, Google Gemini (through Antigravity) and other agents that support MCP. The agent subscription is yours; Jeeta does not sell an AI of its own. You can also work without an agent.'],
    ['How much does it cost?', 'You pay for Jeeta once; there is no subscription, and Jeeta’s own modules come with it. You see the amount after creating an account. Other businesses set the price of their own modules.'],
    ['Can the agent send messages or spend money without my knowing?', 'You decide whether it may answer messages; if you allow it, it replies without waiting. An ad campaign it proposes never goes live before you approve it.'],
  ],
};
