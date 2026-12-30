import type { BoardKind, Phase } from '@/api/board';

// The words of what the ideas are planned from. The fields of a kind are shown in this order.

export type BoardWords = typeof WORDS;
const WORDS = {
  tabs: { ideas: 'Ideas', campaigns: 'Campaigns', partners: 'Collaborations', channels: 'Channels', research: 'Research', profile: 'Profile', writing: 'Writing' },
  kinds: {
    campaign: 'Campaigns', series: 'Series', partner: 'Creators and brands', team_post: 'For the team to share', channel: 'Channels', hand_post: 'To post by hand', rival: 'Competitors', trend: 'Trends', search_word: 'Searched words', tag_set: 'Hashtag sets', example: 'Examples',
    writing: 'Writing rules', proof: 'Proofs', profile: 'Profiles',
  } as Record<BoardKind, string>,
  add: {
    campaign: 'Add a campaign', series: 'Add a series', partner: 'Add a candidate', team_post: 'Add a post', channel: 'Add a channel', hand_post: 'Add a post', rival: 'Add a competitor', trend: 'Add a trend', search_word: 'Add a word', tag_set: 'Add a set', example: 'Add an example',
    writing: 'Write the rules', proof: 'Add a proof', profile: '',
  } as Record<BoardKind, string>,
  none: {
    campaign: 'No campaign planned', series: 'No series', partner: 'No candidate', team_post: 'No post ready', channel: 'No channel chosen', hand_post: 'Nothing to post by hand', rival: 'No competitor listed', trend: 'No trend', search_word: 'No word', tag_set: 'No set', example: 'No example',
    writing: 'No rule written', proof: 'No proof', profile: 'No profile was looked at yet',
  } as Record<BoardKind, string>,
  fields: {
    campaign: { type: 'Type', message: 'Message', goal: 'Goal', from: 'First day', to: 'Last day', measure: 'Measure', audience: 'For whom', discount: 'Percent off', code: 'Discount code', budget: 'Budget',
      prize: 'Prize', rules: 'Rules of the draw', permit: 'Permit of the draw', permit_why: 'Permit number, or why none is needed', draw_on: 'Day of the draw', announced: 'Where the winners were told', place: 'Place of the event', tasks: 'To do at the event', result: 'Result' },
    partner: {
      type: 'Who', account: 'Account', why: 'Why this one', followers: 'Followers', views: 'Views of a post', likes: 'Likes and comments of a post', real: 'Are the followers real', real_why: 'What says so',
      offer: 'First message', gives: 'What we give', stage: 'Stage', terms: 'Agreement', signed_on: 'Signed on', post_on: 'Goes out on', brief: 'Brief', sent_on: 'Product sent on', draft: 'Draft', feedback: 'Our answer to the draft',
      post: 'Post', label: 'Advertising label', code: 'Code for their followers', reach: 'Reach', messages: 'Messages', result: 'Result', reuse: 'Used again',
    },
    team_post: { text: 'Text to write', link: 'Post', until: 'Last day' },
    channel: { channel: 'Channel', use: 'Do we use it', per_month: 'Posts a month', why: 'Why', link: 'Address', looked_on: 'Last look', numbers: 'What it brought', advice: 'Advice', advice_why: 'Why the advice' },
    hand_post: { channel: 'Where', day: 'Day', text: 'Text', how: 'How', done_on: 'Posted on', link: 'Post' },
    series: { what: 'What it shows', rhythm: 'Rhythm', format: 'Format', opening: 'How it opens' },
    rival: { accounts: 'Accounts', why: 'Why we watch', good_at: 'Good at', weak_at: 'Leaves open' },
    trend: { what: 'What people do', where: 'A post of it', decision: 'Decision', because: 'Why' },
    search_word: { seen: 'Where it was seen', use: 'Used for' },
    tag_set: { tags: 'Hashtags', when: 'For which posts' },
    example: { link: 'Post', why: 'Why it works', take: 'What we take' },
    proof: { type: 'Type', text: 'What it says', permission: 'Permission', person: 'Whose', link: 'Link', until: 'Last day' },
    writing: {
      address: 'Address', use: 'Words we use', avoid: 'Words we avoid', emoji_most: 'Most emoji in a text', emoji: 'Emoji', call: 'Usual call',
      openings: 'Ready openings', second_language: 'Second language', second_voice: 'Its voice', second_words: 'Its words',
    },
    profile: {},
  } as Record<BoardKind, Record<string, string>>,
  choices: {
    campaign: 'Campaign', launch: 'New product', sale_day: 'Special day', contest: 'Prize draw', event: 'Event', live: 'Live stream', yes: 'In use', no: 'Not used', keep: 'Keep', close: 'Close', instagram: 'Instagram', facebook: 'Facebook', tiktok: 'TikTok', x: 'X', linkedin: 'LinkedIn', youtube: 'YouTube', pinterest: 'Pinterest', threads: 'Threads', google_business: 'Google Business Profile', whatsapp_channel: 'WhatsApp channel', whatsapp_status: 'WhatsApp status', telegram_channel: 'Telegram channel', instagram_channel: 'Instagram broadcast channel', facebook_groups: 'Facebook groups', shop: 'Instagram and Facebook shop', creator: 'Creator', brand: 'Brand', real: 'Real followers', doubt: 'Doubtful followers', fake: 'Fake followers', candidate: 'Candidate', offered: 'Message sent', agreed: 'Said yes', shown: 'Shown', missing: 'Missing', needed: 'Needed, not there yet', not_needed: 'Not needed', do: 'To do', skip: 'Skipped', review: 'Review', photo: 'Photo', video: 'Video', number: 'Number', press: 'Press',
    given: 'Allowed', asked: 'Asked', none: 'Not allowed', sen: 'Informal', siz: 'Formal',
  } as Record<string, string>,
  parts: { name: 'Name', bio: 'Bio', links: 'Links', photo: 'Profile photo', contact: 'Contact button', category: 'Category', pins: 'Pinned posts', highlights: 'Highlights' } as Record<string, string>,
  phases: { before: 'Before', during: 'During', after: 'After' } as Record<Phase, string>,
  steps: {
    offer: 'First message being written', send_offer: 'Send the message', answer: 'Waiting for the answer', terms: 'Agreement being written', sign: 'Sign the agreement', brief: 'Brief being written', send_product: 'Send the product', ask_draft: 'Ask for the draft',
    feedback: 'Draft being looked at', post: 'Enter the post address', label: 'Label being checked', fix_label: 'Have the label added', result: 'Result being written', reuse: 'To be used again', permit: 'Get the permit', draw: 'Draw today', announce: 'Tell the winners', close_channel: 'The agent advises to close it', hand_post: 'To be posted',
  } as Record<string, string>,
  stepDone: { permit: 'Write the permit', send_offer: 'I sent it', answer: 'They said yes', sign: 'Signed', send_product: 'I sent it', fix_label: 'Added', close_channel: 'Close the channel', hand_post: 'I posted it' } as Record<string, string>,
  until: 'Last day', team: 'Send to the team', file: 'File', monthly: 'a month',
  title: 'Name', lines: 'One per line', save: 'Save', edit: 'Edit', waits: 'Waits for your yes', suggested: 'Suggested by the agent', agree: 'Approve', decline: 'Turn down', close: 'Close', cancel: 'Cancel',
  why: 'Why', undecided: 'Undecided', done: 'I did it', check: 'To be checked', good: 'Good', now: 'Now', want: 'Should be', noWord: 'No searched word in the name',
  ideas: 'ideas', published: 'published', reach: 'reach', orders: 'orders', off: 'off', basis: 'Rests on',
};
export const boardWords = (): BoardWords => (WORDS);
