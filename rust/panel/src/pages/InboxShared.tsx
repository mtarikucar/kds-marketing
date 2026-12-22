import type { ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { Bot, Mail, MessageCircle, Settings, Smartphone, User } from 'lucide-react';
import { useSession } from '@/auth/useSession';
import { listTeam } from '@/api/team';
import type { InboxAuthor } from '@/api/types';
import { formatDateTime } from '@/lib/format';
import { can } from '@/lib/roles';
import { Sheet, SheetContent, SheetHeader, SheetTitle } from '@/components/ui';

export const selectClass = 'w-full min-w-0 rounded-md border border-input bg-surface px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
export const columnClass =
  'min-w-0 border-t border-border bg-surface p-4 sm:p-5 flex flex-col gap-4 [overflow-wrap:anywhere]';
/** The inbox is one working surface. These panes share dividers, never individual card frames. */
export const conversationClass =
  'min-w-0 flex flex-col bg-surface min-h-0 flex-1 lg:flex-none lg:h-full [overflow-wrap:anywhere]';
/** The journey's content, shown inside the side drawer (`InboxDrawer`). */
export const journeyClass = 'inbox-journey min-w-0 flex flex-col gap-4 text-sm [overflow-wrap:anywhere]';

/**
 * The side drawer of the inbox: the journey, the conversation's snooze, consent and blocks. It
 * takes no room until opened, slides over the right of the page without dimming it, and stays
 * open while the reader works in the chat (Escape or its close button shuts it).
 */
export function InboxDrawer({
  open,
  onOpenChange,
  title,
  children,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  children: ReactNode;
}) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange} modal={false}>
      <SheetContent
        side="right"
        data-testid="inbox-drawer"
        aria-describedby={undefined}
        className="w-full gap-5 sm:max-w-md"
        onInteractOutside={(event) => event.preventDefault()}
        // Focus stays where the reader was (the chat or the button that opened it), not on a form field.
        onOpenAutoFocus={(event) => event.preventDefault()}
      >
        <SheetHeader>
          <SheetTitle className="text-lg">{title}</SheetTitle>
        </SheetHeader>
        {children}
      </SheetContent>
    </Sheet>
  );
}

export function useInboxKey() {
  const session = useSession();
  return ['inbox', session.data?.current_workspace] as const;
}
export function useInboxMutation<T = void>(
  mutationFn: (input: T) => Promise<unknown>,
  onSuccess?: () => void,
) {
  const client = useQueryClient();
  const key = useInboxKey();
  return useMutation({
    mutationFn,
    onSuccess: async () => {
      onSuccess?.();
      await Promise.all([
        client.invalidateQueries({ queryKey: key }),
        client.invalidateQueries({ queryKey: ['work', 'pending'] }),
      ]);
    },
  });
}
const HOUR = 3_600_000;

/** A time left, in days and hours, hours and minutes, or minutes. */
export function durationText(t: TFunction, ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / 60_000));
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return t('inbox.public.time.days', { days, hours });
  if (hours > 0) return t('inbox.public.time.hours', { hours, minutes: minutes % 60 });
  return t('inbox.public.time.minutes', { minutes });
}

/** A deadline as its time left, red under two hours (spec §9); "passed" once it is. */
export function Deadline({ at }: { at: string }) {
  const { t } = useTranslation();
  const left = new Date(at).getTime() - Date.now();
  const urgent = left < 2 * HOUR;
  return (
    <span
      data-testid="deadline"
      data-urgent={urgent ? 'true' : 'false'}
      className={`text-xs font-medium ${urgent ? 'text-danger' : 'text-muted-foreground'}`}
    >
      {left <= 0 ? t('inbox.public.deadlinePassed') : t('inbox.public.deadlineLeft', { time: durationText(t, left) })}
    </span>
  );
}

export function InboxTime({ at }: { at: string }) {
  const { i18n } = useTranslation();
  return (
    <time className="text-xs text-muted-foreground" dateTime={at}>
      {formatDateTime(at, i18n.language)}
    </time>
  );
}
/** The workspace's members, shared by every inbox view that names one. */
export function useInboxTeam() {
  const key = useInboxKey();
  const session = useSession();
  return useQuery({
    queryKey: [...key, 'team'],
    queryFn: listTeam,
    enabled: can(session.data, 'workspace.read'),
  });
}
/** A workspace user as shown: "You", a member's name or e-mail, else "Team member"; never an id. */
export function useMemberName() {
  const { t } = useTranslation();
  const session = useSession();
  const team = useInboxTeam();
  return (userId: string) => {
    if (userId === session.data?.user_id) return t('inbox.you');
    const member = team.data?.find((m) => m.user_id === userId);
    return member?.display_name || member?.email || t('inbox.teamMember');
  };
}
/** Who wrote a message; `channel` tells the business's phone app from its other mail program. */
export function InboxActorLabel({ actor, channel }: { actor: InboxAuthor; channel?: string }) {
  const { t } = useTranslation();
  const memberName = useMemberName();
  const kind = typeof actor === 'object' ? 'human' : actor;
  const mailProgram = kind === 'business_app' && channel === 'mailbox';
  const Icon =
    kind === 'human'
      ? User
      : kind === 'agent'
        ? Bot
        : kind === 'customer'
          ? MessageCircle
          : kind === 'business_app'
            ? mailProgram
              ? Mail
              : Smartphone
            : Settings;
  return (
    <span className="inline-flex min-w-0 items-center gap-1 text-xs text-muted-foreground">
      <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      {t(mailProgram ? 'inbox.actor.mail_program' : `inbox.actor.${kind}`)}
      {typeof actor === 'object' ? ` · ${memberName(actor.human)}` : ''}
    </span>
  );
}
