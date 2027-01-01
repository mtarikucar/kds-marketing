import { request, seg } from './client';
import type { Blueprint } from './modules';
import type { Reach } from './ownCode';
import type { MakerAnswer, QualityAnswer } from './quality';

// The showcase (`jt_app::usecases::showcase`): modules businesses offer one another, free, for a
// price or by quote. Only a module's definition crosses; no business sees another's records.

export type Pricing = { kind: 'free' } | { kind: 'quote' } | { kind: 'price'; price_minor: number };
export type QuoteState = 'asked' | 'answered' | 'accepted' | 'open' | 'closed';
export interface ShowcaseQuote {
  quote_id: string;
  offer_id: string;
  title: string;
  /** Asked of this workspace; otherwise this workspace asked it. */
  selling: boolean;
  buyer: string;
  message: string;
  state: QuoteState;
  price_minor: number | null;
  currency: string;
  answer: string | null;
}
export interface CodeTouch { tool: string; module: string | null; reach: Reach | null }
export interface ShowcaseCard {
  offer_id: string;
  title: string;
  summary: string;
  seller: string;
  pricing: Pricing;
  version: number;
  /** The kinds it takes in and puts out. */
  consumes: string[];
  produces: string[];
  /** What this workspace has of it; `newer` when the listed version is a later one, `waits` the proposal its owner answers. */
  taken: { version: number; module_id: string; newer: boolean; runs: boolean; waits: number | null; trial_until: string | null; keeps_version: boolean } | null;
  /** It runs its own code: the owner here says yes to it before it runs. */
  runs_code: boolean;
  can_take: boolean;
  /** It costs money and was not tried here yet. */
  can_try: boolean;
  /** This workspace's own request for a price, while it is not closed. */
  quote: ShowcaseQuote | null;
}
/** In how many businesses a module of the showcase is; never which ones. */
export interface CountedModule {
  /** Jeeta's own module; otherwise `offer_id` names a business's. */
  module_id: string | null;
  offer_id: string | null;
  name: string;
  maker: string | null;
  businesses: number;
  /** How many took it in the last seven days; unknown for Jeeta's own. */
  lately: number | null;
  since: string | null;
  /** For the business's own: how many had it at the end of each of the last eight weeks, this one last. */
  weeks?: number[];
}
/** Work that flows wait for and nobody has made a module for. */
export interface WantedWork {
  kind: string;
  businesses: number;
  /** The modules that listen to it, by name. */
  waited_by: string[];
}
export interface OwnOffer {
  offer_id: string;
  module_id: string;
  title: string;
  summary: string;
  pricing: Pricing;
  latest_version: number;
  state: 'pending' | 'listed' | 'refused';
  reason: string | null;
  listed_version: number | null;
  withdrawn: boolean;
  takers: number;
  /** Its versions that Jeeta stopped in every business, with why. */
  stopped: { version: number; why: string }[];
  /** What its maker answered for the latest version. */
  answers?: Record<string, MakerAnswer>;
  making?: Making | null;
  /** What the inspection found in the latest version. */
  inspection?: Inspection | null;
}
/** How a module was made, in its maker's words; the inspection reads it. */
export interface Making {
  problem: string;
  decisions: { asked: string; decided: string }[];
  /** `proof` names the test that shows it, or says what was seen. */
  stories: { wants: string; proof: string }[];
  out_of_scope: string;
  review: { rules: string; request: string };
  /** How whoever takes it reaches its maker. */
  support: string;
  sources: string;
}
/** `jeetas`: a limit of Jeeta itself, held against nobody; `look`: for the reviewer's eyes. */
export type Verdict = 'failed' | 'look' | 'jeetas' | 'passed';
export interface InspectionCheck {
  id: string;
  criteria: 'standards' | 'method' | 'architecture' | 'product';
  asks: string;
  verdict: Verdict;
  found: string[];
}
/** What the automatic inspection found (`jt_app::usecases::showcase_gate`). */
export interface Inspection { rules: number; at: string; passed: boolean; checks: InspectionCheck[] }
export interface CheckResult { module_id: string; ready: boolean; jeetas_own: boolean; inspection: Inspection; problems: string[] }
/** A paid module: `selling` when this workspace is the one that sells. */
export interface ShowcaseOrder {
  order_id: string;
  offer_id: string;
  title: string;
  selling: boolean;
  state: 'waiting' | 'paid' | 'refunding' | 'refunded';
  amount_minor: number;
  seller_minor: number;
  currency: string;
  seller: { name: string; address: string; contact: string };
  payer: Payer;
  pay_url: string | null;
  paid_at: string | null;
  installed: boolean;
  /** Where the seller's share stands, sent from `transfer_from` on. */
  transfer: 'none' | 'sending' | 'sent' | 'arrived';
  transfer_from: string | null;
  /** The seller's bank account was not accepted; a buyer is not told. */
  transfer_refused: boolean;
  can_refund: boolean;
}
export interface Payer {
  name: string;
  email: string;
  phone: string;
  address: string;
}
/** Who is paid for what this workspace sells; a buyer never reads the IBAN. */
export interface Payout {
  name: string;
  iban: string;
  address: string;
  contact: string;
}
export interface Showcase {
  offers: ShowcaseCard[];
  own: OwnOffer[];
  /** The modules here that came from another business. */
  taken_modules: string[];
  /** The modules here that run their own code; whoever takes one can read it. */
  code_modules: string[];
  quotes: ShowcaseQuote[];
  orders: ShowcaseOrder[];
  payout: Payout | null;
  /** Whether Jeeta can charge a fixed price. */
  prices_open: boolean;
  /** Whether the person answers for what goes on the showcase. */
  reviewer: boolean;
  /** Whether Jeeta knows who owns this business; before that no module of it with its own code is listed. */
  seller_known: boolean;
}
export interface ShowcaseDetail extends ShowcaseCard {
  /** The module's name once it is taken. */
  name: string;
  description: string;
  note: string;
  /** Headings only until the module may be taken. */
  steps: string[];
  consumes: string[];
  produces: string[];
  requirements: string[];
  missing: string[];
  /** The module here it cannot stand beside. */
  clashes_with: string | null;
  /** What a module that runs its own code may do here. */
  code: { touches: CodeTouch[]; does: string[]; screens: string[]; health_records: boolean } | null;
  answers?: QualityAnswer[];
  /** How to reach its maker. */
  support?: string | null;
}
export interface ShowcaseReview {
  offer_id: string;
  version: number;
  seller: string;
  title: string;
  summary: string;
  pricing: Pricing;
  note: string;
  listed_version: number | null;
  blueprint: Blueprint;
  answers?: QualityAnswer[];
  making?: Making | null;
  /** `null` until it was inspected; it is not listed before that. */
  inspection?: Inspection | null;
  /** Its own code, while it waits for the answer. */
  code: { code: string; tests: string; uses: string[]; does: string[] } | null;
  /** What that code may do where it is taken. */
  touches: CodeTouch[];
  /** Its seller says it keeps records of people's health. */
  health_records: boolean;
  /** Who sells it; for a module with its own code. */
  seller_is: Seller | null;
  /** Lines of its code a machine finds worth a second look, while it waits. */
  findings: Finding[];
  /** How many more such lines there are. */
  findings_left_out: number;
  /** What it does not share with the version listed before it, while it waits. */
  news: News | null;
}
/** The business behind a module with its own code; name, address and contact are its own words. */
export interface Seller {
  /** Everybody who owns it now was checked. */
  known: boolean;
  who: string | null;
  checked_at: string | null;
  owners: string[];
  name: string | null;
  address: string | null;
  contact: string | null;
}
export interface Finding {
  why: 'makes_code' | 'reaches_out' | 'decodes' | 'unseen' | 'unreadable' | 'address' | 'asks_secret';
  /** It stands in the tests, not in the code. */
  in_tests: boolean;
  line: number;
  text: string;
}
export interface News {
  since: number;
  /** Every business that has the module is asked before this version arrives. */
  may_do_more: boolean;
  touches: CodeTouch[];
  does: string[];
  consumes: string[];
  produces: string[];
  /** The lines that differ: `+` new, `-` gone. */
  code: string;
  tests: string;
}
export interface OfferInput {
  module_id: string;
  /** The offer this is the next version of. */
  offer_id?: string;
  title: string;
  summary: string;
  pricing: Pricing;
  note: string;
  code_is_read?: boolean;
  /** Needed for a module with its own code. */
  health_records?: boolean;
  answers: Record<string, MakerAnswer>;
  making: Making;
}
/** A module put here; `proposal` when its code waits for the owner's yes. */
export interface Put { module_id: string; version: number; proposal: number | null }

const offer = (id: string) => `/api/showcase/offers/${seg(id)}`;
const quote = (id: string) => `/api/showcase/quotes/${seg(id)}`;

export function getShowcase(): Promise<Showcase> {
  return request('GET', '/api/showcase');
}
export function getShowcaseNumbers(): Promise<{ modules: CountedModule[]; wanted?: WantedWork[] }> {
  return request('GET', '/api/showcase/numbers');
}
export function getOffer(id: string): Promise<ShowcaseDetail> {
  return request('GET', offer(id));
}
export function sendOffer(body: OfferInput): Promise<OwnOffer> {
  return request('POST', '/api/showcase/offers', { body });
}
/** What the inspection finds in a module as it would be sent; nothing is sent. */
export function checkOffer(body: Omit<OfferInput, 'pricing' | 'code_is_read'>): Promise<CheckResult> {
  return request('POST', '/api/showcase/check', { body });
}
export function withdrawOffer(id: string): Promise<OwnOffer> {
  return request('POST', `${offer(id)}/withdraw`);
}
export function takeOffer(id: string): Promise<Put> {
  return request('POST', `${offer(id)}/take`, { body: {} });
}
/** Keeps the version of a taken module, or lets newer ones arrive again. */
export function keepVersion(id: string, keep: boolean): Promise<unknown> {
  return request('POST', `${offer(id)}/keep`, { body: { keep } });
}
export function tryOffer(id: string): Promise<Put> {
  return request('POST', `${offer(id)}/try`, { body: {} });
}
export function buyOffer(id: string, body: Payer & { price_minor: number }): Promise<ShowcaseOrder> {
  return request('POST', `${offer(id)}/buy`, { body });
}
/** Gives the whole price back; `amountMinor` is the one the person saw. */
export function refundOrder(id: string, amountMinor: number): Promise<ShowcaseOrder> {
  return request('POST', `/api/showcase/orders/${seg(id)}/refund`, { body: { amount_minor: amountMinor } });
}
export function setPayout(body: Payout): Promise<Payout> {
  return request('PUT', '/api/showcase/payout', { body });
}
export function askQuote(id: string, message: string): Promise<ShowcaseQuote> {
  return request('POST', `${offer(id)}/quotes`, { body: { message } });
}
export type QuoteAnswer = ({ price_minor: number } | { turn_down: true }) & { answer?: string };
export function answerQuote(id: string, body: QuoteAnswer): Promise<ShowcaseQuote> {
  return request('POST', `${quote(id)}/answer`, { body });
}
export function decideQuote(id: string, body: { accept: boolean; price_minor?: number | null }): Promise<ShowcaseQuote> {
  return request('POST', `${quote(id)}/decide`, { body });
}
export function openQuote(id: string): Promise<ShowcaseQuote> {
  return request('POST', `${quote(id)}/open`);
}
/** How much a version with its own code ran in the last 30 days, in all businesses together. */
export interface RunningVersion {
  offer_id: string;
  /** Unknown once the business that has it changed it. */
  version: number | null;
  title: string;
  seller: string;
  businesses: number;
  runs: number;
  seconds: number;
  /** The days it ran on (UTC), the newest first. */
  days: { day: string; runs: number; seconds: number }[];
  /** Why it was stopped; it runs nowhere then. */
  stopped: string | null;
}
export interface ShowcaseReviews {
  running: RunningVersion[];
  waiting: ShowcaseReview[];
  /** On the showcase now. */
  listed: ShowcaseReview[];
  /** Every paid module. */
  sales: ShowcaseOrder[];
}
export function getReviews(): Promise<ShowcaseReviews> {
  return request('GET', '/api/showcase/reviews');
}
export function reviewOffer(id: string, body: { version: number; list: boolean; reason?: string }): Promise<ShowcaseReviews> {
  return request('POST', `${offer(id)}/review`, { body });
}
/** Says who the business behind an offer is, once for all it sells, or takes that back. */
export function checkSeller(id: string, body: { known: boolean; who?: string; owners?: string[] }): Promise<ShowcaseReviews> {
  return request('POST', `${offer(id)}/seller`, { body });
}
/** Stops a version in every business at once, or lets it run again. */
export function stopVersion(id: string, body: { version: number; stop: boolean; reason?: string }): Promise<ShowcaseReviews> {
  return request('POST', `${offer(id)}/stop`, { body });
}
