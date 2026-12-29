import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { getFlowGraph, type FlowNode, type GraphOut } from '@/api/flow';
import { useSession } from '@/auth/useSession';

export const FLOW_KINDS = [
  'knowledge', 'trend', 'idea', 'olay', 'material', 'content_package', 'post_draft', 'post', 'result', 'engagement', 'lead', 'person', 'sale', 'design', 'learning', 'brief', 'order',
] as const;

const KIND_TR: Record<string, string> = {
  knowledge: 'Bilgi kartı', trend: 'Trend', idea: 'Fikir / kampanya', olay: 'Olay', material: 'Materyal',
  content_package: 'İçerik paketi', post_draft: 'Hazır paylaşım', post: 'Gönderi', result: 'Sonuç', engagement: 'Etkileşim', lead: 'Aday',
  person: 'Kişi', sale: 'Satış', design: 'Tasarım', learning: 'Öğrenilen', brief: 'Günlük not', order: 'Sipariş', raw_lead: 'Ham aday',
};
const KIND_EN: Record<string, string> = {
  knowledge: 'Knowledge card', trend: 'Trend', idea: 'Idea / campaign', olay: 'Event', material: 'Material',
  content_package: 'Content package', post_draft: 'Finished post', post: 'Post', result: 'Result', engagement: 'Engagement', lead: 'Lead',
  person: 'Person', sale: 'Sale', design: 'Design', learning: 'Lesson', brief: 'Daily note', order: 'Order', raw_lead: 'Raw lead',
};
const KIND_HINT_TR: Record<string, string> = {
  knowledge: 'İşletme hakkında bilinenler', trend: 'Yükselen konu, ses ya da biçim', idea: 'Üretilecek içerik ya da kampanya fikri',
  olay: 'İçeriğin konusu olan olay: lansman, sipariş, özel gün', material: 'Fotoğraf, video ya da dosya',
  content_package: 'Yayına hazır içerik ve platform sürümleri', post_draft: 'Kendi modülünün hazırladığı, saatini bekleyen paylaşım', post: 'Yayınlanmış gönderi', result: 'Gönderi ya da kampanyanın ölçülen sonucu',
  engagement: 'Yorum, mesaj, yanıt ya da arama', lead: 'İletişime geçilecek potansiyel müşteri', person: 'Bilinen kişi ya da müşteri',
  sale: 'Kazanılan satış', design: 'Tasarlanmış parça ya da ürün', order: 'Satış sonrası sipariş: aşaması, ödemesi',
  learning: 'Geçmiş bir sonuçtan öğrenilen: hangi biçim, saat, kanal iyi gitti', brief: 'Günün notu: müşterilerin sorduğu, satılan, gündemdeki',
  raw_lead: 'Bulunmuş, henüz denetlenmemiş aday',
};
const KIND_HINT_EN: Record<string, string> = {
  knowledge: 'What is known about the business', trend: 'A rising topic, sound or format', idea: 'A content or campaign idea to produce',
  olay: 'What content is about: a launch, an order, a special day', material: 'A photo, video or file',
  content_package: 'A finished content with its platform versions', post_draft: 'A post your own module finished, waiting for a time', post: 'A published post', result: 'A measured result of a post or campaign',
  engagement: 'A comment, message, reply or call', lead: 'A potential customer to contact', person: 'A known contact or customer',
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

/** The words of a record kind, in the panel's language; an unknown key reads as itself. */
export function useKindWords() {
  const { i18n } = useTranslation();
  const tr = (i18n.resolvedLanguage ?? i18n.language).startsWith('tr');
  const kinds = useFlowGraph().data?.kinds;
  return {
    tr,
    name: (key: string) => (tr ? KIND_TR : KIND_EN)[key] ?? (kinds?.find(k => k.key === key)?.label || key.replace(/_/g, ' ')),
    hint: (key: string) => (tr ? KIND_HINT_TR : KIND_HINT_EN)[key] ?? '',
  };
}

/** The fields of Jeeta's own formats in a person's words: [tr, en]. */
const FIELDS: Record<string, [string, string]> = {
  frame: ['Sürüm', 'Version'], topics: ['Konu sayısı', 'Topics'], topic: ['Konu', 'Topic'], channel: ['Kanal', 'Channel'], source_url: ['Kaynak adresi', 'Source address'],
  strength: ['Güç (0-1)', 'Strength (0-1)'], observed_at: ['Görüldüğü gün', 'Seen on'], scheduled_at: ['Planlanan gün', 'Planned day'], lane: ['Organik / reklam', 'Organic / paid'],
  angle: ['Ne anlatıyor', 'What it says'], audience: ['Kime', 'For whom'], metric: ['Ölçüt', 'Metric'], status: ['Durum', 'Status'], format: ['Biçim', 'Format'],
  olay_id: ['Olay', 'Event'], starts_on: ['İlk gün', 'First day'], ends_on: ['Son gün', 'Last day'], place: ['Yer', 'Place'], material_id: ['Dosya', 'File'], mime: ['Dosya türü', 'File type'],
  tags: ['Etiketler', 'Tags'], project_id: ['İçerik', 'Content'], versions: ['Sürüm sayısı', 'Versions'], external_id: ['Platformdaki kimliği', 'Id on the platform'], url: ['Adres', 'Address'],
  metrics: ['Sayılar', 'Numbers'], scope: ['Kapsam', 'Scope'], window: ['Dönem', 'Period'], measured_at: ['Ölçüldüğü gün', 'Measured on'], counts: ['Neyi sayıyor', 'What counts'],
  type: ['Tür', 'Type'], outcome: ['Sonuç', 'Outcome'], duration_s: ['Süre (sn)', 'Length (s)'], text: ['Metin', 'Text'], name: ['Ad', 'Name'], sector: ['Sektör', 'Sector'], city: ['Şehir', 'City'], phone: ['Telefon', 'Phone'], email: ['E-posta', 'Email'], website: ['Web sitesi', 'Website'], instagram: ['Instagram', 'Instagram'], prospect_id: ['Aday', 'Prospect'], journey_id: ['Görüşme', 'Conversation'],
  score: ['Puan (0-100)', 'Score (0-100)'], contact: ['İletişim', 'Contact'], reason: ['Neden', 'Why'], person_id: ['Kişi', 'Person'], amount_minor: ['Tutar (kuruş)', 'Amount (smallest unit)'],
  currency: ['Para birimi', 'Currency'], product: ['Ürün', 'Product'], first_touch: ['İlk temas', 'First touch'], order_id: ['Sipariş', 'Order'], stage: ['Aşama', 'Stage'], event: ['Ne oldu', 'What happened'],
  paid_minor: ['Ödenen (kuruş)', 'Paid (smallest unit)'], closed: ['Kapandı', 'Closed'], cancelled: ['İptal', 'Cancelled'], key: ['Anahtar', 'Key'], version: ['Sürüm', 'Version'], number: ['Numara', 'Number'],
  spent_minor: ['Harcama (kuruş)', 'Spend (smallest unit)'], results: ['Sonuç', 'Results'], sales: ['Satış', 'Sales'], clicks: ['Tıklama', 'Clicks'], impressions: ['Gösterim', 'Impressions'], reach: ['Erişim', 'Reach'],
  engagements: ['Etkileşim', 'Engagement'], total_interactions: ['Etkileşim', 'Engagement'], likes: ['Beğeni', 'Likes'], comments: ['Yorum', 'Comments'], shares: ['Paylaşma', 'Shares'], saved: ['Kaydetme', 'Saves'], views: ['Görüntülenme', 'Views'],
  avg_watch_ms: ['Ortalama izlenme (ms)', 'Average watch time (ms)'], skip_rate_bp: ['İlk 3 saniyede geçen (on binde)', 'Left in the first 3 seconds (per 10,000)'],
  quantity: ['Adet', 'Quantity'], material: ['Malzeme', 'Material'], content_type: ['İçerik türü', 'Content type'], shoot: ['Çekilecek', 'To film'], title: ['Başlık', 'Title'], material_ids: ['Dosyalar', 'Files'], link: ['Bağlantı', 'Link'], capability_id: ['Hesap', 'Account'], hypothesis_id: ['Strateji konusu', 'Strategy topic'],
  day: ['Gün', 'Day'], points: ['Maddeler', 'Points'],
};
/** A format field's label; one a workspace named reads as itself. */
export function fieldLabel(name: string, tr: boolean): string {
  const known = Object.prototype.hasOwnProperty.call(FIELDS, name) ? FIELDS[name] : undefined;
  return known ? known[tr ? 0 : 1] : name.replace(/_/g, ' ');
}

/** A format as one line: its fields, a required one marked with *. */
export function formatLine(fields: { name: string; required?: boolean }[] | undefined): string {
  return (fields ?? []).map(f => `${f.name}${f.required ? '*' : ''}`).join(', ');
}

export const flowKey = (workspaceId: string | null | undefined) => ['flow-graph', workspaceId] as const;
export function useFlowGraph() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: flowKey(workspaceId), queryFn: getFlowGraph, enabled: !!workspaceId, refetchInterval: 30_000 });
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
