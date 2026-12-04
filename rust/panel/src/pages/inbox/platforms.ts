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
  type LucideIcon,
} from 'lucide-react';
import type { InboxConversationRow } from '@/api/types';

/*
 * The inbox is browsed by platform (owner request 2026-12-04). The list of platforms comes from
 * the server (`GET /api/inbox/platforms`, in its order); this file only gives each key its mark
 * and its name. A key it does not know yet (a channel added later) still shows, with a generic
 * mark and its name from `inbox.platform.<key>` when the copy has one.
 */

/** The view of every platform at once: the default. */
export const ALL_PLATFORMS = 'all';

const ICONS: Record<string, LucideIcon> = {
  [ALL_PLATFORMS]: Inbox,
  whats_app: MessageCircle,
  instagram_dm: Instagram,
  messenger: Facebook,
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
