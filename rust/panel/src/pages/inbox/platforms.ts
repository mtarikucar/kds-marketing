import type { TFunction } from 'i18next';
import {
  Facebook,
  Globe,
  Inbox,
  Instagram,
  Mail,
  MessageCircle,
  MessageSquare,
  MessageSquareText,
  MessagesSquare,
  Phone,
  createLucideIcon,
  type LucideIcon,
} from 'lucide-react';
import type { InboxConversationRow } from '@/api/types';

/*
 * The inbox is browsed by platform (owner request 2026-12-04). The list of platforms comes from
 * the server (`GET /api/inbox/platforms`, in its order); this file only gives each key its mark
 * and its name. A key it does not know yet (a channel added later) still shows, with a generic
 * mark and its name from `inbox.platform.<key>` when the copy has one.
 */

/**
 * TikTok's mark, drawn in the panel's icon language (24 × 24, a 2 px stroke in the current colour,
 * as every lucide icon): lucide carries no brand icons, so the note is drawn here (the outline of
 * Tabler's `brand-tiktok`, MIT).
 */
export const TiktokMark: LucideIcon = createLucideIcon('TiktokMark', [
  [
    'path',
    {
      d: 'M21 7.917v4.034a9.948 9.948 0 0 1 -5 -1.951v4.5a6.5 6.5 0 1 1 -8 -6.326v4.326a2.5 2.5 0 1 0 4 2v-11.5h4.083a6.005 6.005 0 0 0 4.917 4.917z',
      key: 'tiktok-note',
    },
  ],
]);

/** Telegram's paper plane, drawn as Tabler's brand-telegram (MIT) in Lucide's language. */
export const TelegramMark: LucideIcon = createLucideIcon('TelegramMark', [
  ['path', { d: 'M15 10l-4 4l6 6l4 -16l-18 7l4 2l2 6l3 -4', key: 'telegram-plane' }],
]);

/** The view of every platform at once: the default. */
export const ALL_PLATFORMS = 'all';

const ICONS: Record<string, LucideIcon> = {
  [ALL_PLATFORMS]: Inbox,
  whats_app: MessageCircle,
  instagram_dm: Instagram,
  messenger: Facebook,
  tiktok_dm: TiktokMark,
  telegram: TelegramMark,
  email: Mail,
  sms: MessageSquareText,
  phone: Phone,
  comments: MessagesSquare,
  webchat: Globe,
};

/** The two public channels whose conversations the platform `comments` gathers. */
const COMMENT_CHANNELS = new Set(['instagram_comment', 'facebook_comment']);

/** A platform's mark, in the panel's icon language; a generic one for a key not known here. */
export function platformIcon(key: string): LucideIcon {
  return ICONS[key] ?? MessageSquare;
}

/** A platform's name; a key without copy reads as itself, words apart ("x_dm" → "x dm"). */
export function platformName(t: TFunction, key: string): string {
  return t(`inbox.platform.${key}`, { defaultValue: key.replace(/_/g, ' ') });
}

/** The platform a conversation is on: its channel, the comments for either public one; null when unknown. */
export function platformOf(row: InboxConversationRow): string | null {
  const channel = row.channel ?? null;
  if (!channel) return null;
  return COMMENT_CHANNELS.has(channel) ? 'comments' : channel;
}

/** Every private channel at once (`GET /api/inbox/conversations?platform=messages`): the inbox's "all" where Yorum yanıtlayıcı takes the comments. */
export const MESSAGES = 'messages';

/** Whether `key` names the comments, together or one public channel's. */
export function isCommentPlatform(key: string): boolean {
  return key === 'comments' || COMMENT_CHANNELS.has(key);
}
