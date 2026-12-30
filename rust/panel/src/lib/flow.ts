import { useQuery } from '@tanstack/react-query';
import { getFlowGraph, type FlowNode, type GraphOut } from '@/api/flow';
import { useSession } from '@/auth/useSession';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

export const FLOW_KINDS = [
  'knowledge', 'trend', 'idea', 'olay', 'material', 'content_package', 'post_draft', 'post', 'result', 'engagement', 'reply', 'lead', 'person', 'sale', 'design', 'learning', 'brief', 'order',
] as const;

const KIND: Record<string, string> = {
  knowledge: 'Knowledge card', trend: 'Trend', idea: 'Idea / campaign', olay: 'Event', material: 'Material',
  content_package: 'Content package', post_draft: 'Finished post', post: 'Post', result: 'Result', engagement: 'Message', reply: 'Reply', lead: 'Lead',
  person: 'Person', sale: 'Sale', design: 'Design', learning: 'Lesson', brief: 'Daily note', order: 'Order', raw_lead: 'Raw lead',
};
const KIND_HINT: Record<string, string> = {
  knowledge: 'What is known about the business', trend: 'A rising topic, sound or format', idea: 'A content or campaign idea to produce',
  olay: 'What content is about: a launch, an order, a special day', material: 'A photo, video or file',
  content_package: 'A finished content with its platform versions', post_draft: 'A post your own module finished, waiting for a time', post: 'A published post', result: 'A measured result of a post or campaign',
  engagement: 'What somebody said: a message, a comment, a call', reply: 'What was sent to a customer: an answer or a campaign\'s message', lead: 'A potential customer to contact', person: 'A known contact or customer',
  sale: 'A won sale', design: 'A designed part or product', order: 'An order after a sale: its stage and payment',
  learning: 'What a past result taught: which format, time, channel did well', brief: 'The day\'s note: what customers asked, what sold, what is going on',
  raw_lead: 'A lead as it was found, not checked yet',
};

const FOLD: Record<string, string> = { ç: 'c', ğ: 'g', ı: 'i', i: 'i', ö: 'o', ş: 's', ü: 'u', â: 'a', î: 'i', û: 'u' };
/** A kind's key from what a person typed (`^[a-z][a-z_]{1,31}$`, as the server keeps it); null when nothing is left. */
export function kindKeyOf(text: string): string | null {
  const folded = text.trim().toLocaleLowerCase('tr').split('').map(c => FOLD[c] ?? c).join('');
  const key = folded.replace(/[^a-z]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 32).replace(/_+$/, '');
  return /^[a-z][a-z_]{1,31}$/.test(key) ? key : null;
}

/** The words of a record kind; an unknown key reads as itself. */
export function useKindWords() {
  const kinds = useFlowGraph().data?.kinds;
  return {
    name: (key: string) => KIND[key] ?? (kinds?.find(k => k.key === key)?.label || key.replace(/_/g, ' ')),
    hint: (key: string) => KIND_HINT[key] ?? '',
  };
}

/** The fields of Jeeta's own formats in a person's words. */
const FIELDS: Record<string, string> = {
  frame: 'Version', topics: 'Topics', topic: 'Topic', channel: 'Channel', source_url: 'Source address',
  strength: 'Strength (0-1)', observed_at: 'Seen on', scheduled_at: 'Planned day', lane: 'Organic / paid',
  angle: 'What it says', audience: 'For whom', metric: 'Metric', status: 'Status', format: 'Format',
  olay_id: 'Event', starts_on: 'First day', ends_on: 'Last day', place: 'Place', material_id: 'File', mime: 'File type',
  tags: 'Tags', project_id: 'Content', versions: 'Versions', external_id: 'Id on the platform', url: 'Address',
  metrics: 'Numbers', scope: 'Scope', window: 'Period', measured_at: 'Measured on', counts: 'What counts',
  type: 'Type', outcome: 'Outcome', duration_s: 'Length (s)', text: 'Text', name: 'Name', sector: 'Sector', city: 'City', phone: 'Phone', email: 'Email', website: 'Website', instagram: 'Instagram', prospect_id: 'Prospect', journey_id: 'Conversation',
  score: 'Score (0-100)', contact: 'Contact', reason: 'Why', person_id: 'Person', amount_minor: 'Amount (smallest unit)',
  currency: 'Currency', product: 'Product', first_touch: 'First touch', order_id: 'Order', stage: 'Stage', event: 'What happened',
  paid_minor: 'Paid (smallest unit)', closed: 'Closed', cancelled: 'Cancelled', key: 'Key', version: 'Version', number: 'Number',
  spent_minor: 'Spend (smallest unit)', results: 'Results', sales: 'Sales', clicks: 'Clicks', impressions: 'Impressions', reach: 'Reach',
  engagements: 'Engagement', total_interactions: 'Engagement', likes: 'Likes', comments: 'Comments', shares: 'Shares', saved: 'Saves', views: 'Views',
  avg_watch_ms: 'Average watch time (ms)', skip_rate_bp: 'Left in the first 3 seconds (per 10,000)',
  quantity: 'Quantity', material: 'Material', content_type: 'Content type', shoot: 'To film', title: 'Title', material_ids: 'Files', link: 'Link', capability_id: 'Account', hypothesis_id: 'Strategy topic',
  day: 'Day', points: 'Points',
};
/** A format field's label; one a workspace named reads as itself. */
export function fieldLabel(name: string): string {
  const known = Object.prototype.hasOwnProperty.call(FIELDS, name) ? FIELDS[name] : undefined;
  return known ?? name.replace(/_/g, ' ');
}

/** A format as one line: its fields, a required one marked with *. */
export function formatLine(fields: { name: string; required?: boolean }[] | undefined): string {
  return (fields ?? []).map(f => `${f.name}${f.required ? '*' : ''}`).join(', ');
}

export const flowKey = (workspaceId: string | null | undefined) => ['flow-graph', workspaceId] as const;
export function useFlowGraph() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: flowKey(workspaceId), queryFn: getFlowGraph, enabled: !!workspaceId, refetchInterval: SCREEN_REFRESH_MS });
}

/** The box the map draws an outside node (`agent-<key id>`, `src-<capability id>`) as; a module's id is its own box. */
export const boxOfEnd = (id: string) => (/^agent-[0-9a-f-]{36}$/.test(id) ? `wk:agent:${id.slice(6)}` : /^src-[0-9a-f-]{36}$/.test(id) ? `src:${id.slice(4)}` : id);
/** The end of a line the server knows a box as: the other way round of `boxOfEnd`. */
export const endOfBox = (box: string) => (box.startsWith('wk:agent:') ? `agent-${box.slice(9)}` : box.startsWith('src:') ? `src-${box.slice(4)}` : box);

/** Whether `id` is an agent's or a tool's by itself, there still or not. */
export const isOutside = (id: string) => boxOfEnd(id) !== id;

/** Whoever may have inputs and outputs: a module, or an agent or a tool by itself, with ports or none yet. */
export function portNode(g: GraphOut | undefined, id: string): Pick<FlowNode, 'id' | 'name' | 'builtin' | 'installed' | 'consumes' | 'produces' | 'added_inputs' | 'added_outputs' | 'works'> | undefined {
  const module = g?.nodes.find(n => n.id === id);
  const box = boxOfEnd(id);
  if (module || box === id) return module;
  const own = g?.outside?.find(o => o.id === id);
  const name = own?.name ?? g?.workers?.find(w => `wk:${w.id}` === box)?.name ?? g?.sources?.find(s => `src:${s.capability_id}` === box)?.name;
  if (!name) return undefined;
  const consumes = own?.inputs.map(i => i.kind) ?? [], produces = own?.outputs ?? [];
  return { id, name, builtin: false, installed: true, consumes, produces, added_inputs: consumes, added_outputs: produces, works: [] };
}
