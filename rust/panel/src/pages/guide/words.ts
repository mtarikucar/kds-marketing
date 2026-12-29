
// The words of the first steps, one entry per module: each step's short name (the row above) and
// its question (the page's title), and the first result it leads to.

interface PathWords {
  /** By step key; `check` is the last look a person takes at what they made. */
  steps: Record<string, string>;
  titles: Record<string, string>;
  /** The title once the first result is there. */
  result: string;
}

const WORDS = {
  open: 'Open the module',
  next: 'Continue',
  paths: {
    strategy: {
      steps: { about: 'About you', products: 'What you sell', check: 'Check' },
      titles: { about: 'Who are you and what do you do?', products: 'What do you offer, and for how much?' },
      result: 'The cards your agents read are ready',
    },
    ideas: {
      steps: { write: 'Write your idea', start: 'Start production' },
      titles: { write: 'What do you want to share?', start: 'Should this idea be made?' },
      result: 'Your first idea is in production',
    },
    materials: {
      steps: { upload: 'Upload a photo', permit: 'Allow its use' },
      titles: { upload: 'Upload your first photo', permit: 'May this photo be shared?' },
      result: 'Your first photo is ready to use',
    },
    content: {
      steps: { tell: 'What it says', make: 'You or an agent', check: 'Check' },
      titles: { tell: 'What should your content say?', make: 'Who should make it?' },
      result: 'Your first content is ready',
    },
    prospects: {
      steps: { seek: 'Who you look for', find: 'Add one or let an agent search', decide: 'Decide' },
      titles: { seek: 'Who are you looking for?', find: 'Who should find them?', decide: 'Is this one right for you?' },
      result: 'Your first qualified prospect',
    },
    sales: {
      steps: { stages: 'Pick what fits', order: 'Write the first order', pay: 'Record a payment' },
      titles: { stages: 'Which way does an order go at yours?', order: 'Write the first order', pay: 'How much was paid?' },
      result: 'Your first order is moving',
    },
    results: {
      steps: { goal: 'What you measure by', add: 'Write the first result' },
      titles: { goal: 'What do you measure success by?', add: 'What was your latest result?' },
      result: 'Your first source is listed',
    },
    social: {
      steps: { connect: 'Connect an account', compose: 'File and text', day: 'Pick a day' },
      titles: { connect: 'Where will you post?', compose: 'What will you post?', day: 'When it goes out' },
      result: 'Your post is out',
    },
  } as Record<string, PathWords>,
  about: { label: 'About you', hint: 'I make ceramic mugs by hand in Ankara. I work to order and deliver in a week.' },
  products: { name: 'What', price: 'Price', add: 'One more', nameHint: 'Handmade mug', priceHint: '450 TL', remove: 'Remove' },
  ideas: { label: 'Your idea', hint: 'A mug’s way from clay to kiln', angle: 'For whom, from which angle', angleHint: 'For people looking for a gift, showing it is made by hand', start: 'Start production', studio: 'Open in the Studio' },
  materials: {
    pick: 'Choose a photo', drop: 'or drop it here',
    shareable: 'Use it anywhere', shareableSub: 'Posts, ads, messages',
    product_only: 'Only the product shows', product_onlySub: 'People and faces stay out',
    not_shareable: 'Do not share it', not_shareableSub: 'Keep it here only',
  },
  content: {
    hint: 'Our new mugs are out of the kiln. Come by the studio this weekend.', label: 'What your content says',
    self: 'I make it', selfGives: ['The text is yours', 'You pick the photo', 'Ready at once'], selfDo: 'Pick a photo',
    agent: 'An agent makes it', agentGives: ['It writes the text', 'It picks or makes the picture', 'You look when it is done'], agentDo: 'Give it to the agent',
    text: 'Text', files: 'Photo or video', upload: 'Upload', finish: 'Ready',
    waiting: 'The agent is making it', instead: 'I will make it', noAgent: 'No agent is connected', connect: 'Connect an agent',
  },
  prospects: {
    sector: 'What they do', sectorHint: 'Café', city: 'In which city', cityHint: 'Ankara',
    self: 'I add one', selfGives: ['Someone you know', 'A name is enough', 'Added at once'], selfDo: 'Write a prospect',
    agent: 'An agent searches', agentGives: ['It looks on the internet', 'It brings contact details', 'You decide'], agentDo: 'Start the search',
    name: 'Name', phone: 'Phone', email: 'Email', website: 'Website', source: 'How you know them', sourceHint: 'I know them myself', save: 'Add',
    waiting: 'The agent is searching', instead: 'I will add one', noAgent: 'No agent is connected', connect: 'Connect an agent',
    yes: 'Right for me', no: 'Not right', rejected: 'The prospect was left out',
    reasons: { not_icp: 'Not who I look for', closed_business: 'Closed down', no_contact_data: 'Cannot be reached', competitor: 'A competitor', already_customer: 'Already a customer', duplicate: 'Already listed' } as Record<string, string>,
  },
  sales: { all: 'All of it', half: 'Half', amount: 'Paid', save: 'Record the payment' },
  results: { revenue: 'Money earned', sales: 'Number of sales', leads: 'Forms filled in', conversations: 'People who wrote' },
  social: {
    account: 'Account', noFormat: 'This account does not take this file. Pick another one.', now: 'Post it now', nowSub: 'Out within a minute', later: 'Pick a day and time', laterSub: 'It goes out by itself then',
    when: 'Day and time', plan: 'Plan it', see: 'Open the post', again: 'Make it again',
  },
  connectTitle: 'Connect an account for {{module}}',
  start: {
    title: 'What do you want to do?',
    agency: 'Run my social media',
    inbox: 'Answer messages in one place', social: 'Plan posts', prospects: 'Find new customers', sales: 'Follow orders',
    calls: 'Make phone calls', outreach: 'Send email to many', ideas: 'Find what to share', materials: 'Gather your photos',
    other: 'Something else', back: 'Back', map: 'Open the map',
  },
  agency: {
    title: 'Put your social media to work',
    knowledge: 'Describe your business', materials: 'Upload your photos', account: 'Connect your account', agent: 'Put your Claude account to work',
    map: 'Open the map',
  },
  steps: '{{module}}: first steps',
  left: '{{n}} steps left',
};

export type GuideWords = typeof WORDS;
export function useGuideWords(): GuideWords {
  return WORDS;
}
/** `text` with `{{name}}` filled in. */
export function fill(text: string, values: Record<string, string | number>): string {
  return text.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(values[name] ?? ''));
}
