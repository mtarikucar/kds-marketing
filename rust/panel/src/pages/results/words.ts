import type { ReviewKind } from '@/api/reviews';

// The words of reports, checks and notices, for the results screen and the shared report page.

export type Words = typeof WORDS;
const WORDS = {
  kinds: {
    first_month: 'First 30 days', month: 'Monthly report', quarter: 'Quarterly review', year: 'Yearly review', audit: 'Account audit', order_path: 'The way to an order', ads_week: 'Weekly ad summary', ads_audit: 'Ad account audit',
    strategy: 'Strategy review', swot: 'Strengths and weaknesses', questions: 'Frequent questions and objections', knowledge: 'Knowledge check', quality: 'Work quality check',
    search_week: 'Weekly look around', rivals: 'Competitor report', market: 'Monthly market note', words: 'Searched words and hashtags', profile: 'Profile check',
  } as Record<ReviewKind, string>,
  sections: {
    summary: 'Summary', goals: 'Goals', best: 'Best posts', worst: 'Weakest posts', audience: 'Audience', learned: 'Learned', experiment: 'Next experiment',
    decisions: 'Decisions', plan: 'What comes next', competitors: 'Competitors and trends', questions: 'Our questions for you', trends: 'How the period went', highlights: 'Highlights of the year',
    headings: 'Headings', todo: 'To do', steps: 'Steps', keep: 'Stays', change: 'Changes', channels: 'What each channel is for', budget: 'Budget share',
    strengths: 'Strengths', weaknesses: 'Weaknesses', opportunities: 'Opportunities', threats: 'Threats', findings: 'Findings', checked: 'Work looked at',
    asked: 'Topics from customer questions', mentions: 'Who mentions you', looked: 'Where we looked', rivals: 'Competitors', rules: 'Platform rules', brand: 'Where your name appears',
    examples: 'Examples', words: 'Searched words', tags: 'Hashtag sets', accounts: 'Accounts', differences: 'Differences between accounts', kept: 'What we agreed at the start', campaigns: 'Ads',
  } as Record<string, string>,
  fields: {
    now: 'Today', next: 'Next', because: 'Why', evidence: 'Evidence', variable: 'What changes', a: 'A', b: 'B', measure: 'Measure', last_result: 'Last experiment',
    where: 'Where', state: 'State', who: 'Who', purpose: 'Purpose', rhythm: 'Rhythm', share: 'Share', answer: 'Answer', times: 'How often', card: 'Card', fix: 'Fix', kind: 'Kind', heading: 'Heading', best: 'Its best', ads: 'Its ads', followers: 'Followers', does: 'What we do', tone: 'Tone',
  } as Record<string, string>,
  values: {
    good: 'Good', weak: 'Weak', missing: 'Missing', slow: 'Slow', broken: 'Broken', poor: 'Poor', agent: 'Agent', person: 'Person', stale: 'Out of date', contradiction: 'Contradiction',
    question: 'Question', objection: 'Objection', profile: 'Profile', link: 'Link', look: 'Look', posts: 'Posts', formats: 'Formats', rhythm: 'Rhythm', audience: 'Audience',
    conversation: 'Replies', fake_followers: 'Fake followers', impostors: 'Impostors', order_path: 'Way to an order', bad: 'Bad', neutral: 'Neutral', signals: 'Website signals', match_quality: 'Match quality', structure: 'Account structure', test_share: 'Share for tests', audiences: 'Audiences', exclusions: 'Who is kept out', placements: 'Where it is shown', creatives: 'Pictures and videos', landing_page: 'The page it opens', bills: 'Bills',
  } as Record<string, string>,
  sums: {
    posts: 'Posts', stories: 'Stories', reach: 'Reach', engagements: 'Engagement', followers: 'Followers', profile_visits: 'Profile visits', link_clicks: 'Link clicks',
    sales: 'Sales', revenue: 'Revenue', spent: 'Ad spend', paid: 'With tax', impressions: 'Impressions', clicks: 'Clicks', results: 'Results', perResult: 'Per result',
    orders: 'Orders', work: 'Cost of the work', post: 'Per post', idea: 'Idea to post', shoot: 'Shoot request', reply: 'First answer', unanswered: 'Unanswered messages', visits: 'Site visits', carts: 'Added to cart',
  },
  numbers: 'Numbers', before: 'period before', money: 'Advertising and posts', heard: 'How the orders heard of us', notAsked: 'Not asked', site: 'Where the site\'s visitors came from',
  from: { google: 'Google', whatsapp: 'WhatsApp', pinterest: 'Pinterest', search: 'Search engine', email: 'Email', direct: 'Direct', other: 'Other' } as Record<string, string>, days: 'days', hours: 'hours', minutes: 'min', openPost: 'Open the post',
};
export const words = (): Words => (WORDS);
const locale = () => ('en-GB');

/** The period: `December 2026` for a whole month, one day by itself, else its first and last day. */
export function spanWords(from: string, to: string): string {
  const a = new Date(`${from}T00:00:00Z`);
  const b = new Date(`${to}T00:00:00Z`);
  const of = (d: Date, o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), { ...o, timeZone: 'UTC' }).format(d);
  if (from === to) return of(b, { day: 'numeric', month: 'long', year: 'numeric' });
  const whole = a.getUTCDate() === 1 && new Date(b.getTime() + 86_400_000).getUTCDate() === 1;
  const month = (d: Date) => `${d.getUTCFullYear()}-${d.getUTCMonth()}`;
  if (whole && month(a) === month(b)) return of(a, { month: 'long', year: 'numeric' });
  if (whole) return `${of(a, { month: 'long' })} - ${of(b, { month: 'long', year: 'numeric' })}`;
  return `${of(a, { day: 'numeric', month: 'long' })} - ${of(b, { day: 'numeric', month: 'long', year: 'numeric' })}`;
}

export function moneyWords(minor: number, currency: string | null | undefined): string {
  try {
    return new Intl.NumberFormat(locale(), { style: 'currency', currency: currency || 'TRY', maximumFractionDigits: 0 }).format(minor / 100);
  } catch {
    return String(Math.round(minor / 100));
  }
}
export const countWords = (n: number) => new Intl.NumberFormat(locale()).format(n);
/** `5.3%` in English, `%5,3` in Turkish, the minus always in front. */
export const percentWords = (n: number) =>
  `${n < 0 ? '-' : ''}${`${countWords(Math.abs(n))}%`}`;
