import { Mail, MessageSquareText, Phone, Smartphone, createLucideIcon, type LucideIcon } from 'lucide-react';
import { cn } from '@/components/ui';
import { TelegramMark, TiktokMark } from '../inbox/platforms';

/*
 * The marks of the platforms the connect page offers, so each is known at a glance (owner request
 * 2026-12-10: the page read as one flat list). Lucide carries no brand icons, so the brands are
 * drawn here in its language (24 × 24, a 2 px stroke in the current colour): the outlines of
 * Tabler's brand icons (MIT). Each sits on its brand's colour.
 */

const mark = (name: string, paths: string[]): LucideIcon =>
  createLucideIcon(name, paths.map((d, i) => ['path', { d, key: `${name}-${i}` }]));

export const InstagramMark = mark('InstagramMark', [
  'M4 8a4 4 0 0 1 4 -4h8a4 4 0 0 1 4 4v8a4 4 0 0 1 -4 4h-8a4 4 0 0 1 -4 -4z',
  'M9 12a3 3 0 1 0 6 0a3 3 0 0 0 -6 0',
  'M16.5 7.5v.01',
]);

export const FacebookMark = mark('FacebookMark', [
  'M7 10v4h3v7h4v-7h3l1 -4h-4v-2a1 1 0 0 1 1 -1h3v-4h-3a5 5 0 0 0 -5 5v2h-3',
]);

export const MessengerMark = mark('MessengerMark', [
  'M3 20l1.3 -3.9c-2.324 -3.437 -1.426 -7.872 2.1 -10.374c3.526 -2.501 8.59 -2.296 11.845 .48c3.255 2.777 3.695 7.266 1.029 10.501c-2.666 3.235 -7.615 4.215 -11.574 2.293l-4.7 1',
  'M8 13l3 -2l2 2l3 -2',
]);

export const WhatsappMark = mark('WhatsappMark', [
  'M3 21l1.65 -3.8a9 9 0 1 1 3.4 2.9l-5.05 .9',
  'M9 10a.5 .5 0 0 0 1 0v-1a.5 .5 0 0 0 -1 0v1a5 5 0 0 0 5 5h1a.5 .5 0 0 0 0 -1h-1a.5 .5 0 0 0 0 1',
]);

export const XMark = mark('XMark', [
  'M4 4l11.733 16h4.267l-11.733 -16z',
  'M4 20l6.768 -6.768m2.46 -2.46l6.772 -6.772',
]);

export const LinkedinMark = mark('LinkedinMark', [
  'M8 11v5',
  'M8 8v.01',
  'M12 16v-5',
  'M16 16v-3a2 2 0 1 0 -4 0',
  'M3 7a4 4 0 0 1 4 -4h10a4 4 0 0 1 4 4v10a4 4 0 0 1 -4 4h-10a4 4 0 0 1 -4 -4z',
]);

export const GoogleMark = mark('GoogleMark', [
  'M20.945 11a9 9 0 1 1 -3.284 -5.997l-2.655 2.392a5.5 5.5 0 1 0 2.119 6.605h-4.125v-3h7.945z',
]);

export const MetaMark = mark('MetaMark', [
  'M12 10.174c1.766 -2.784 3.315 -4.174 4.648 -4.174c2 0 3.263 2.213 4 5.217c.704 2.869 .5 6.783 -2 6.783c-1.114 0 -2.648 -1.565 -4.148 -3.652a27.627 27.627 0 0 1 -2.5 -4.174z',
  'M12 10.174c-1.766 -2.784 -3.315 -4.174 -4.648 -4.174c-2 0 -3.263 2.213 -4 5.217c-.704 2.869 -.5 6.783 2 6.783c1.114 0 2.648 -1.565 4.148 -3.652c1 -1.391 1.833 -2.783 2.5 -4.174z',
]);

interface Brand {
  icon: LucideIcon;
  /** The tile's background: the brand's colour (white marks on it). */
  tone: string;
}

const INSTAGRAM: Brand = { icon: InstagramMark, tone: 'bg-gradient-to-tr from-[#feda75] via-[#d62976] to-[#4f5bd5]' };
const BRANDS: Record<string, Brand> = {
  instagram: INSTAGRAM,
  instagram_dm: INSTAGRAM,
  facebook_page: { icon: FacebookMark, tone: 'bg-[#1877F2]' },
  messenger: { icon: MessengerMark, tone: 'bg-gradient-to-tr from-[#0695FF] via-[#A334FA] to-[#FF6968]' },
  whatsapp_cloud: { icon: WhatsappMark, tone: 'bg-[#25D366]' },
  meta_ads: { icon: MetaMark, tone: 'bg-[#0866FF]' },
  tiktok: { icon: TiktokMark, tone: 'bg-[#111111]' },
  tiktok_dm: { icon: TiktokMark, tone: 'bg-[#111111]' },
  tiktok_ads: { icon: TiktokMark, tone: 'bg-[#111111]' },
  telegram: { icon: TelegramMark, tone: 'bg-[#26A5E4]' },
  x: { icon: XMark, tone: 'bg-[#111111]' },
  x_ads: { icon: XMark, tone: 'bg-[#111111]' },
  linkedin_member: { icon: LinkedinMark, tone: 'bg-[#0A66C2]' },
  linkedin_page: { icon: LinkedinMark, tone: 'bg-[#0A66C2]' },
  linkedin_ads: { icon: LinkedinMark, tone: 'bg-[#0A66C2]' },
  google_ads: { icon: GoogleMark, tone: 'bg-[#4285F4]' },
  sms_line: { icon: MessageSquareText, tone: 'bg-[#0F766E]' },
  netgsm_pbx: { icon: Phone, tone: 'bg-[#0F766E]' },
  netsipp_pbx: { icon: Phone, tone: 'bg-[#0F766E]' },
  verimor_pbx: { icon: Phone, tone: 'bg-[#E4572E]' },
  own_phone: { icon: Smartphone, tone: 'bg-brand-accent' },
  mailbox: { icon: Mail, tone: 'bg-[#475569]' },
};

/** A platform's mark on its colour; a plain one for a kind without a brand here. */
export function KindMark({ kind, size = 'md', className }: { kind: string; size?: 'sm' | 'md' | 'lg'; className?: string }) {
  const brand = BRANDS[kind] ?? { icon: MessageSquareText, tone: 'bg-muted-foreground' };
  const Icon = brand.icon;
  return (
    <span
      aria-hidden="true"
      className={cn(
        'inline-flex shrink-0 items-center justify-center text-white',
        brand.tone,
        size === 'sm' && 'h-7 w-7 rounded-lg',
        size === 'md' && 'h-10 w-10 rounded-xl',
        size === 'lg' && 'h-12 w-12 rounded-2xl',
        className,
      )}
    >
      <Icon className={size === 'sm' ? 'h-4 w-4' : size === 'lg' ? 'h-6 w-6' : 'h-5 w-5'} />
    </span>
  );
}
