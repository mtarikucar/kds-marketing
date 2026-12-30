import { request, seg } from './client';

// The sales and order module (`jt_app::usecases::sales`): one stage list (the inbox's stages up
// to the sale, then the workspace's own after it), orders through those stages, and the one
// approval record every module uses. The rules are the server's; it refuses what breaks them.

export interface StageRow {
  key: string;
  label: string;
  needs_approval: boolean;
  needs_payment: boolean;
  needs_full_payment: boolean;
}
export interface ListedStage extends StageRow {
  /** One of the inbox's stages up to the sale. */
  inbox: boolean;
}
export interface StagesOut {
  stages: ListedStage[];
  set: boolean;
  /** Customers are asked for a video and a word once their order is done. */
  ask_customers?: boolean;
  templates: { key: string; label: string; stages: StageRow[] }[];
}
export type Blocker = 'needs_approval' | 'needs_payment' | 'needs_full_payment';
export interface OrderStep {
  what: 'opened' | 'moved' | 'paid' | 'cancelled' | string;
  from?: string;
  to?: string;
  amount_minor?: number;
  note?: string;
  at: string;
}
/** The answers to "where did you hear about us?" (`sales::HEARD_FROM`). */
export const HEARD_FROM = [
  'instagram', 'facebook', 'tiktok', 'google', 'website', 'marketplace', 'friend', 'returning', 'other', 'unknown',
] as const;
export type HeardFrom = (typeof HEARD_FROM)[number];
/** What brought the customer, as the platform told it. */
export interface CameBy { channel: string; kind: string; source_url: string | null; headline: string | null }
export interface Order {
  id: string;
  journey_id: string;
  request_key: string;
  product: string;
  amount_minor: number;
  currency: string;
  paid_minor: number;
  stage: string;
  history: OrderStep[];
  created_at: string;
  updated_at: string;
  closed_at: string | null;
  cancelled: boolean;
  /** Where the customer says they heard of the business; empty until somebody asked. */
  heard_from?: HeardFrom | null;
  thanks?: Thanks | null;
}
/** What a done order's customer was asked for, and what they answered. */
export interface Thanks {
  state: 'asked' | 'given' | 'refused' | 'unreachable';
  asked_at: string;
  material_ids?: string[];
  review?: string;
  stars?: number;
  may_share: boolean;
  said?: string;
  until?: string;
}
export type ThanksInput = Partial<Pick<Thanks, 'material_ids' | 'review' | 'stars' | 'may_share' | 'said' | 'until'>> & { state: Thanks['state'] };
export type ApprovalAnswer = 'approved' | 'changes' | 'rejected';
export interface Approval {
  id: string;
  subject_kind: string;
  subject_id: string;
  version: string;
  file_ref: string | null;
  question: string;
  asked_at: string;
  answer: ApprovalAnswer | null;
  approver: { kind: 'customer' | 'member' } | null;
  note: string;
  answered_at: string | null;
}
export interface OrderOut {
  order: Order;
  stage_label: string;
  next: string | null;
  blocked_by: Blocker | null;
  approvals: Approval[];
  came_by?: CameBy;
}
export interface OrdersOut {
  items: OrderOut[];
  stages: StagesOut;
  /** While more follow: the next page's cursor. */
  next_cursor?: string | null;
}

export const setStages = (input: { stages?: StageRow[]; template?: string; ask_customers?: boolean }): Promise<StagesOut> =>
  request('PUT', '/api/sales/stages', { body: input });
export const orderThanks = (id: string, body: ThanksInput): Promise<OrderOut> =>
  request('PUT', `/api/sales/orders/${seg(id)}/thanks`, { body });
export const listOrders = (all: boolean, cursor?: string): Promise<OrdersOut> =>
  request('GET', '/api/sales/orders', { query: { all: all || undefined, cursor } });
/** Who buys, by hand: matched to a known person by phone or email, else kept as a new one. */
export interface CustomerInput { name: string; phone?: string; email?: string }
export const openOrder = (body: {
  customer: CustomerInput; product: string; amount_minor: number; currency: string; paid_minor?: number; request_key: string; heard_from?: HeardFrom; code?: string;
}): Promise<OrderOut> => request('POST', '/api/sales/orders', { body });
export const moveOrder = (id: string, to: string): Promise<OrderOut> =>
  request('POST', `/api/sales/orders/${seg(id)}/move`, { body: { to } });
export const payOrder = (id: string, amount_minor: number, note = ''): Promise<OrderOut> =>
  request('POST', `/api/sales/orders/${seg(id)}/payments`, { body: { amount_minor, note } });
export const setHeardFrom = (id: string, heard_from: HeardFrom): Promise<OrderOut> =>
  request('PUT', `/api/sales/orders/${seg(id)}/heard`, { body: { heard_from } });
export const cancelOrder = (id: string, note: string): Promise<OrderOut> =>
  request('POST', `/api/sales/orders/${seg(id)}/cancel`, { body: { note } });
export const answerApproval = (id: string, answer: ApprovalAnswer, note = '', by: 'member' | 'customer' = 'member'): Promise<Approval> =>
  request('POST', `/api/approvals/${seg(id)}/answer`, { body: { answer, by, note } });
/** The customer's answer to something shown outside Jeeta, written by a person: asked and answered. */
export const recordCustomerAnswer = async (orderId: string, version: string, answer: ApprovalAnswer): Promise<Approval> => {
  const asked: Approval = await request('POST', '/api/approvals', { body: { subject_kind: 'order', subject_id: orderId, version } });
  return answerApproval(asked.id, answer, '', 'customer');
};
