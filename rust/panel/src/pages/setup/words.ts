
/** The welcome form's questions, asked of whoever knows the business. */
const WORDS = {
  questions: {
    business: ['What do you do?', 'In your own words, a few sentences'],
    products: ['What do you sell, and for how much?', 'Best sellers first'],
    customers: ['Who buys it?', 'Age, city, what they buy it for'],
    why_us: ['Why do they choose you and not someone else?', 'The way customers say it'],
    area: ['Where do you deliver, and when are you open?', ''],
    voice: ['How do you talk to customers?', 'Warm or formal'],
    never: ['What must never be said or shown?', 'Rivals by name, people’s faces, price promises'],
    rivals: ['Who are your rivals, and which accounts do you like?', ''],
    goal: ['What should have happened three months from now?', 'A number is best'],
    dates: ['Which days matter to you?', 'Season, anniversary, campaigns'],
    people: ['Who takes the photos, and who approves a post?', ''],
  } as Record<string, [string, string]>,
  tabs: { start: 'First days', access: 'Access', data: 'Personal data', handover: 'Handover' },
  title: 'Setup',
  steps: {
    intake: 'Fill in the welcome form', call: 'Have the first conversation', accounts: 'Connect the accounts', managers: 'Add a second manager', agent: 'Connect an agent',
    cards: 'Write the knowledge cards', owners: 'Name who answers for each job', two_step: 'Managers sign in in two steps', materials: 'Upload photos and videos',
    plan: 'Plan the posts', first_post: 'Publish the first post', review: 'Talk about the first month',
  } as Record<string, string>,
  day: 'day', of30: 'First 30 days', startNow: 'Start today', restart: 'Start from today', late: 'past its day', done: 'done', by: 'By', go: 'Open',
  form: 'Welcome form', formSend: 'Send the form', formTitle: 'Welcome form', formBody: 'Whoever gets the link tells about the business without an account. The answers reach the knowledge base as a note.', formLink: 'Form link',
  whatsapp: 'Send on WhatsApp', formMessage: 'Hello, a short form so that we get to know your business:', renew: 'Renew the link', close: 'Close the link', closed: 'The link is closed.', reopen: 'Open', answersOf: (n: string) => `Written by ${n}`,
  call: 'Conversation', callWrite: 'Write it down', callTitle: 'First conversation', callAt: 'When', callNotes: 'What was said?', callHint: 'Goals, expectations, promises. Agents read this and write it into the knowledge cards.', save: 'Save', cancel: 'Cancel', edit: 'Edit',
  yours: 'Your own sign-in', people: 'Managers', oneManager: 'There is one manager. If they cannot get in, nobody can.', addManager: 'Add a manager', stepOn: 'Two steps', stepOff: 'Password only',
  accounts: 'Connected accounts', account: 'Account', twoAdmins: 'Has two admins', accountStep: 'Two-step sign-in', whose: 'Whose', whoseUnknown: 'Say whose', whoseOf: { business: 'The business’s', agency: 'The agency’s' }, ownerIs: (n: string) => `Owner according to Meta: ${n}`, noAccounts: 'No account is connected', connect: 'Connect an account', broken: 'Needs a new sign-in',
  agencyOwns: 'The account should be the business’s own: its history and audiences stay with them when they leave.',
  keys: 'Agent connections', never: 'Never used', lastSeen: 'Last came', closeIdle: (n: number) => `Close ${n} unused connections`, closeIdleTitle: 'Close the unused connections?', closeIdleBody: 'Agents that have not come for a month can no longer come in with these. They connect again if they need to.', closeOne: 'Close', more: 'Show all', noKeys: 'No agent is connected',
  checked: 'Access last looked over', checkNow: 'I looked, it is right', checkDue: 'Next', neverChecked: 'Not yet',
  owners: 'Who answers for what', nobody: 'Nobody', allMine: 'Give me the empty ones',
  requests: 'Requests', newRequest: 'Write a request', kinds: { delete: 'Delete my data', copy: 'Tell me what you keep', correct: 'Correct my data' }, who: 'Who asked, where and for what?', kind: 'Request', noRequests: 'No request is waiting', lastDay: 'Last day', answered: 'Answered', erase: 'Delete the person and close', eraseTitle: 'Delete this person?', eraseBody: 'Their name, contact details and messages are deleted for good. Order amounts stay without a name.', closeRequest: 'I answered, close it', person: 'Open the person',
  keep: 'How long do you keep people who no longer write?', keepAll: 'Always', months: (n: number) => (n % 12 ? `${n} months` : n === 12 ? '1 year' : `${n / 12} years`), past: (n: number) => (n >= 50 ? '50 or more people are past it' : n === 1 ? '1 person is past it' : `${n} people are past it`), forget: 'Delete', forgetTitle: 'Delete the people past that time?', forgetBody: (n: number) => `The ${n} who have been silent longest are deleted for good. Nobody with an open order is deleted.`,
  pack: 'Handover package', packBody: 'Everything of the business, in one package any computer opens.', posts: 'posts with their results', cards: 'knowledge cards', reports: 'reports', files: 'files', download: 'Download', part: (n: number, of: number) => `Download ${n}/${of}`, leaving: 'When leaving', leave: { pack: 'Download the package', accounts: 'See that the accounts are the business’s own', keys: 'Close the agent connections', people: 'Remove whoever no longer works here from Team' }, handed: 'The handover is done', handedOn: 'Handed over', failed: 'Not saved',
};
export type SetupWords = typeof WORDS;
export const setupWords = (): SetupWords => (WORDS);
export const useSetupWords = () => setupWords();
