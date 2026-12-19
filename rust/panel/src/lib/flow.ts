import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { getFlowGraph } from '@/api/flow';
import { useSession } from '@/auth/useSession';

export const FLOW_KINDS = [
  'knowledge', 'trend', 'idea', 'olay', 'material', 'content_package', 'post', 'result', 'engagement', 'lead', 'person', 'sale', 'design', 'learning', 'brief', 'order',
] as const;

const KIND_TR: Record<string, string> = {
  knowledge: 'Bilgi kartı', trend: 'Trend', idea: 'Fikir / kampanya', olay: 'Olay', material: 'Materyal',
  content_package: 'İçerik paketi', post: 'Gönderi', result: 'Sonuç', engagement: 'Etkileşim', lead: 'Aday',
  person: 'Kişi', sale: 'Satış', design: 'Tasarım', learning: 'Öğrenilen', brief: 'Günlük not', order: 'Sipariş',
};
const KIND_EN: Record<string, string> = {
  knowledge: 'Knowledge card', trend: 'Trend', idea: 'Idea / campaign', olay: 'Event', material: 'Material',
  content_package: 'Content package', post: 'Post', result: 'Result', engagement: 'Engagement', lead: 'Lead',
  person: 'Person', sale: 'Sale', design: 'Design', learning: 'Lesson', brief: 'Daily note', order: 'Order',
};
const KIND_HINT_TR: Record<string, string> = {
  knowledge: 'İşletme hakkında bilinenler', trend: 'Yükselen konu, ses ya da biçim', idea: 'Üretilecek içerik ya da kampanya fikri',
  olay: 'İçeriğin konusu olan olay: lansman, sipariş, özel gün', material: 'Fotoğraf, video ya da dosya',
  content_package: 'Yayına hazır içerik ve platform sürümleri', post: 'Yayınlanmış gönderi', result: 'Gönderi ya da kampanyanın ölçülen sonucu',
  engagement: 'Yorum, mesaj, yanıt ya da arama', lead: 'İletişime geçilecek potansiyel müşteri', person: 'Bilinen kişi ya da müşteri',
  sale: 'Kazanılan satış', design: 'Tasarlanmış parça ya da ürün', order: 'Satış sonrası sipariş: aşaması, ödemesi',
  learning: 'Geçmiş bir sonuçtan öğrenilen: hangi biçim, saat, kanal iyi gitti', brief: 'Günün notu: müşterilerin sorduğu, satılan, gündemdeki',
};
const KIND_HINT_EN: Record<string, string> = {
  knowledge: 'What is known about the business', trend: 'A rising topic, sound or format', idea: 'A content or campaign idea to produce',
  olay: 'What content is about: a launch, an order, a special day', material: 'A photo, video or file',
  content_package: 'A finished content with its platform versions', post: 'A published post', result: 'A measured result of a post or campaign',
  engagement: 'A comment, message, reply or call', lead: 'A potential customer to contact', person: 'A known contact or customer',
  sale: 'A won sale', design: 'A designed part or product', order: 'An order after a sale: its stage and payment',
  learning: 'What a past result taught: which format, time, channel did well', brief: 'The day\'s note: what customers asked, what sold, what is going on',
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
  return {
    tr,
    name: (key: string) => (tr ? KIND_TR : KIND_EN)[key] ?? key.replace(/_/g, ' '),
    hint: (key: string) => (tr ? KIND_HINT_TR : KIND_HINT_EN)[key] ?? '',
  };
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
