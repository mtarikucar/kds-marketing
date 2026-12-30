import type { ReactNode } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { Lock } from 'lucide-react';
import { chatSend } from '@/api/devices';
import { isApiError } from '@/api/client';
import { addNote } from '@/api/inbox';
import type { ReplyState, ReplyWay } from '@/api/types';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, toast } from '@/components/ui';
import { formatDateTime } from '@/lib/format';
import { platformName } from './platforms';
import { handoffNote } from '../prospects/MessageDialog';
import { useInboxMutation } from '../InboxShared';

// A conversation whose channel takes no answer now (`reply` of `inbox.conversations.get`), seen
// before anybody types: what closed it, and the ways that still reach the customer.

type PhoneWay = Extract<ReplyWay, { way: 'phone' }>;

/** The state when no answer goes, else `null`. */
export const closedReply = (reply: ReplyState | undefined) => (reply && !reply.open ? reply : null);

/** One line in the composer's place: closed since when, or why, and the other conversations. */
export function ReplyClosed({ state, children }: { state: ReplyState; children?: ReactNode }) {
  const { t } = useTranslation();
  const { search } = useLocation();
  const text =
    state.reason !== 'reply_window_closed'
      ? t(`inbox.replyState.reason.${state.reason}`, { defaultValue: t(`inbox.fence.${state.reason}`, { defaultValue: t('inbox.fence.capability_down') }) })
      : state.until
        ? t('inbox.replyState.closed', { time: formatDateTime(state.until) })
        : t('inbox.replyState.never');
  return (
    <div data-testid="reply-closed" className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm text-muted-foreground">
      <span className="inline-flex min-w-0 items-center gap-1.5">
        <Lock className="h-4 w-4 shrink-0" aria-hidden="true" />
        {text}
      </span>
      {children}
      {state.ways?.map(
        (way) =>
          way.way === 'conversation' && (
            <Button key={way.conversation_id} asChild size="sm" variant="outline">
              <Link to={`/inbox/${encodeURIComponent(way.conversation_id)}${search}`}>
                {t('inbox.replyState.replyOn', { channel: platformName(t, way.channel) })}
              </Link>
            </Button>
          ),
      )}
    </div>
  );
}

/** Sends the text through the workspace's own phone, and notes it on the journey. */
export function usePhoneSend(way: PhoneWay | undefined, journeyId: string | undefined, onSent: () => void) {
  const { t } = useTranslation();
  return useInboxMutation(
    async (text: string) => {
      if (!way) throw new Error('no phone');
      await chatSend({ app: way.app, to: way.to, text, phone: way.phone });
      // The message is out: a note that could not be kept must not read as a failed send.
      if (journeyId) await addNote(journeyId, handoffNote(way.app, text)).catch(() => undefined);
    },
    () => {
      toast.success(t('inbox.replyState.sentFromPhone'));
      onSent();
    },
  );
}

/** Why the phone did not send it. */
export function PhoneSendError({ error }: { error: unknown }) {
  const { t } = useTranslation();
  const reason = isApiError(error) ? error.details.reason : null;
  if (reason === 'not_on_whatsapp') return <Callout tone="warning">{t('inbox.replyState.noWhatsapp')}</Callout>;
  // Refused before the phone did anything: the plain error. Whatever else happened, the message
  // may be out, so the chat is looked at before a second try.
  if (!error || (isApiError(error) && (error.code === 'VALIDATION' || error.code === 'FORBIDDEN' || reason === 'device_offline')))
    return <ErrorCallout error={error} />;
  return <Callout tone="warning">{t('inbox.replyState.phoneFailed')}</Callout>;
}
