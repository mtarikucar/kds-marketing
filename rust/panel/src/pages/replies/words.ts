import type { SavedReply, Situation } from '@/api/community';
import type { CommentLabel } from '@/api/types';

export type Words = typeof WORDS;

const WORDS = {
  tabs: { crisis: 'Crisis', answers: 'Saved replies', numbers: 'Numbers' },
  save: 'Save', saved: 'Saved', cancel: 'Cancel', add: 'Add', remove: 'Remove', close: 'Close', open: 'Open', edit: 'Edit',
  labels: { question: 'Question', praise: 'Praise', complaint: 'Complaint', sale: 'Wants to buy', spam: 'Spam', abuse: 'Abuse', other: 'Other' } as Record<CommentLabel, string>,
  label: 'Label', noLabel: 'No label',
  cases: {
    add: 'Add a complaint', what: 'What happened?', topic: 'Topic', topicHint: 'delivery, price, quality…', note: 'Note',
    take: 'Take it', replied: 'Answered', end: 'Close the complaint', outcome: 'How did it end?', owner: 'Handled by', conversation: 'Conversation', ended: 'Closed complaints',
    waiting: 'Waiting for an answer', answered: 'Answered', elsewhere: 'Comments elsewhere', look: 'Open', stars: '{{n}} stars',
  },
  hands: {
    add: 'Add a job', job: 'Job', what: 'What is to be done?', url: 'Address', reply: 'Text to write', done: 'Done', copy: 'Copy the text', copied: 'Copied', look: 'Open',
    jobs: { pin: 'Pin the comment', block: 'Block the account', engage: 'Write a comment', hide: 'Hide the comment', reply: 'Answer', other: 'Other' },
  },
  crisis: {
    level: 'Level {{n}}', voices: 'Negative voices in 24 hours', usual: 'The 14 days before', open: 'Start a crisis', what: 'What happened?', raise: 'Raise to level {{n}}', end: 'End the crisis',
    outcome: 'How did it end?', resume: 'Let the posts go out again', stopped: 'Posts are stopped', since: 'Began', review: 'What did we learn?', plan: 'Crisis plan',
    from: 'From how many negative voices does level {{n}} begin?', stop: 'When do the posts stop?', never: 'Never', at: 'At level {{n}}', decides: 'Who decides', backup: 'Their backup', name: 'Name', phone: 'Phone',
    mail: 'Email the managers about complaints and crises', past: 'Past crises', statement: 'Prepared statements',
    recovery: 'If an account is taken over', twoStep: 'Two-step sign-in is on', backupAdmin: 'Backup manager', recover: 'Recovery page', recoveryNote: 'Note', platform: 'Platform',
  },
  answers: {
    none: 'No saved replies yet.', start: 'Start with examples', add: 'Add a reply', situation: 'Situation', text: 'Text', approve: 'Approve', approved: 'Approved', waiting: 'Waits for your approval',
    away: 'Outside working hours', awayOn: 'Send this text to whoever writes outside working hours', setHours: 'Choose working hours', pick: 'Saved reply',
    situations: {
      praise: 'Praise', question: 'Question', price: 'Price', complaint: 'Complaint', abuse: 'Abuse', sale: 'Wants to buy', after_hours: 'After hours', other: 'Other',
      crisis_product: 'Crisis: product', crisis_post: 'Crisis: post', crisis_account: 'Crisis: account',
    } as Record<Situation, string>,
  },
  rules: {
    guard: 'Hidden comments', words: 'Hide when these words appear', wordsHint: 'One word or phrase per line', links: 'Hide comments with a link', labelled: 'Hide those labelled spam or abuse', people: 'People whose comments are hidden', noPeople: 'Nobody.', rule: 'Whom do we block?', unblock: 'Remove',
    keyword: 'Automatic answer to a word', noKeyword: 'No rule yet.', addRule: 'Add a rule', name: 'Rule name', keywords: 'Words (comma separated)', privateText: 'Private message', publicText: 'Under the comment', auto: 'Jeeta sends it at once', active: 'On',
    places: 'Review places', place: 'Place', url: 'Address', noPlaces: 'No place added yet.', pace: 'Daily work', engage: 'Comment ideas per day', follow: 'Days before reminding a quiet customer', off: '0: off',
  },
  templates: {
    title: 'WhatsApp templates', none: 'No template yet.', noneHint: 'WhatsApp delivers an approved template at any time, also after 24 hours of silence.', add: 'New template', send: 'Send a template', pick: 'Template', manage: 'WhatsApp templates',
    noneUsable: 'No approved template yet.', waiting: 'Waiting for Meta: {{n}}', fee: 'Meta charges a fee for each template it delivers.', sendNow: 'Send', submit: 'Send to Meta for approval', submitted: 'Sent to Meta. The answer usually comes within minutes.',
    name: 'Name', use: 'What is it for?', language: 'Language', body: 'Message', customer: 'Add the customer’s name', footer: 'Small line at the end (optional)', example: 'Example for {{name}}', preview: 'The customer sees', number: 'WhatsApp number',
    deleteTitle: 'Delete {{name}}?', deleteText: 'It cannot be brought back, and Meta keeps the name taken for 30 days.', deleted: 'Template deleted', metaSaid: 'Meta said: {{reason}}', unread: 'The templates could not be read.', unsure: 'Meta did not answer clearly. Close this and look at the list before you send it again.', another: 'Other',
    uses: { utility: 'About the customer’s order or request', marketing: 'An offer or news' } as Record<string, string>,
    kinds: { utility: 'Order or request', marketing: 'Offer or news', authentication: 'Code' } as Record<string, string>,
    status: { approved: 'Approved', pending: 'Waiting for Meta', in_appeal: 'Waiting for Meta', rejected: 'Rejected', paused: 'Paused by Meta', disabled: 'Closed by Meta', pending_deletion: 'Being deleted' } as Record<string, string>,
    notPlain: 'Needs a picture, a link or a code; send it from WhatsApp Manager.',
    rejected: { invalid_format: 'its format', promotional: 'promotional wording', abusive_content: 'its content', tag_content_mismatch: 'its purpose does not match its text', incorrect_category: 'its purpose does not match its text', scam: 'its content' } as Record<string, string>,
    rejectedFor: 'Reason: {{reason}}',
    closed: { IZIN_YOK: 'After 7 days of silence, or once the conversation is closed, an offer needs this person’s recorded consent.', strategy_required: 'An offer needs an approved strategy.', other: 'This one cannot be sent to this person now. Pick another template.' } as Record<string, string>,
    faults: {
      edge: 'The message cannot start or end with a changing part.', variable: 'Write a changing part as {{customer_name}}, in small letters, or all of them as {{1}}, {{2}}.',
    },
    languages: { tr: 'Turkish', en: 'English', en_US: 'English (US)', en_GB: 'English (UK)', de: 'German', fr: 'French', es: 'Spanish', it: 'Italian', nl: 'Dutch', ar: 'Arabic', ru: 'Russian', az: 'Azerbaijani', fa: 'Persian' } as Record<string, string>,
  },
  numbers: { days: '{{n}} days', comments: 'Comments', messages: 'Messages', inTarget: 'Answered within {{h}} hours', median: 'Middle answer time', waiting: 'Waiting', labels: 'What the comments say', topics: 'Complaint topics', cases: 'Complaints', opened: 'opened', closed: 'closed', regulars: 'Who writes most', wrote: '{{d}} days, {{m}} messages', none: 'Nothing recorded in this period.', min: '{{n}} min', hour: '{{n}} h' },
  inbox: { add: 'Add', person: 'Person', complaint: 'Complaint', hand: 'Job for the phone', setup: 'Replies and rules', numbers: 'Numbers', gone: 'This record is gone.', kinds: { case: 'Complaint', crisis: 'Crisis', hand: 'On the phone', outside: 'Comment elsewhere' } },
  gaps: { replies: 'Saved replies', crisis_statements: 'Crisis statements', guard_rule: 'Blocking rule', approve_statements: 'Statement approval', deciders: 'Who decides in a crisis', recovery: 'Account recovery' },
  missing: 'Missing',
};

export function useWords(): Words {
  return WORDS;
}
/** `text` with `{{name}}` filled in. */
export const fill = (text: string, values: Record<string, string | number>) =>
  text.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(values[name] ?? ''));

/** A first set of answers in plain words, for the person to change; nothing here names a business. */
export function starterReplies(): SavedReply[] {
  const rows: [Situation, string][] = [
    ['praise', 'Thank you so much, reading this made our day.'],
    ['praise', 'We are so glad you like it, enjoy it.'],
    ['question', 'Hello, we saw your question. The details are on their way here.'],
    ['price', 'Hello, the price depends on what you choose. Tell us what you have in mind and we will send the exact price.'],
    ['sale', 'Hello, just send us a message to order and we will finish it together.'],
    ['complaint', 'We are sorry this happened. We want to put it right, could you send us your order details in a private message?'],
    ['complaint', 'You are right, it should have been better. We are on it now and will get back to you today.'],
    ['abuse', 'We want to hear you out, but please keep the language respectful here.'],
    ['after_hours', 'Hello, we got your message. We are closed right now and will write to you as soon as we open.'],
    ['other', 'Hello, thank you for writing. How can we help you?'],
    ['crisis_product', 'We have seen what you wrote about our product and are looking into it. We will take care of everyone affected and share the outcome here.'],
    ['crisis_post', 'We saw that our post upset some of you. That was not our intention and we are sorry. We have taken it down.'],
    ['crisis_account', 'Someone got into our account. Please do not answer messages or open links sent during this time. We will write here once we have it back.'],
  ];
  return rows.map(([situation, text], n) => ({ key: `${situation}-${n + 1}`, situation, text, approved: false }));
}

/** The platforms' own pages for an account that was taken over. */
export const RECOVERY_PAGES: Record<string, string> = {
  Instagram: 'https://www.instagram.com/hacked/',
  Facebook: 'https://www.facebook.com/hacked',
  TikTok: 'https://support.tiktok.com/en/log-in-troubleshoot/log-in/my-account-has-been-hacked',
};
