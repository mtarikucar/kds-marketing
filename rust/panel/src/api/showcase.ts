import { request, seg } from './client';
import type { Blueprint } from './modules';

// The showcase (`jt_app::usecases::showcase`): modules businesses offer one another, free or by
// quote. Only a module's definition crosses; no business sees another's records.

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
export interface ShowcaseCard {
  offer_id: string;
  title: string;
  summary: string;
  seller: string;
  pricing: Pricing;
  version: number;
  /** What this workspace has of it; `newer` when the listed version is a later one. */
  taken: { version: number; module_id: string; newer: boolean } | null;
  can_take: boolean;
  /** This workspace's own request for a price, while it is not closed. */
  quote: ShowcaseQuote | null;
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
}
export interface Showcase {
  offers: ShowcaseCard[];
  own: OwnOffer[];
  /** The modules here that came from another business. */
  taken_modules: string[];
  quotes: ShowcaseQuote[];
  /** Whether the person answers for what goes on the showcase. */
  reviewer: boolean;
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
}
export interface OfferInput {
  module_id: string;
  /** The offer this is the next version of. */
  offer_id?: string;
  title: string;
  summary: string;
  pricing: Pricing;
  note: string;
}

const offer = (id: string) => `/api/showcase/offers/${seg(id)}`;
const quote = (id: string) => `/api/showcase/quotes/${seg(id)}`;

export function getShowcase(): Promise<Showcase> {
  return request('GET', '/api/showcase');
}
export function getOffer(id: string): Promise<ShowcaseDetail> {
  return request('GET', offer(id));
}
export function sendOffer(body: OfferInput): Promise<OwnOffer> {
  return request('POST', '/api/showcase/offers', { body });
}
export function withdrawOffer(id: string): Promise<OwnOffer> {
  return request('POST', `${offer(id)}/withdraw`);
}
export function takeOffer(id: string): Promise<{ module_id: string; version: number }> {
  return request('POST', `${offer(id)}/take`, { body: {} });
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
export interface ShowcaseReviews {
  waiting: ShowcaseReview[];
  /** On the showcase now. */
  listed: ShowcaseReview[];
}
export function getReviews(): Promise<ShowcaseReviews> {
  return request('GET', '/api/showcase/reviews');
}
export function reviewOffer(id: string, body: { version: number; list: boolean; reason?: string }): Promise<ShowcaseReviews> {
  return request('POST', `${offer(id)}/review`, { body });
}
