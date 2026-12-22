import { useEffect, useRef, useState } from 'react';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Bot, CheckCircle2, PanelRight, SendHorizontal, UserRound } from 'lucide-react';
import * as api from '@/api/inbox';
import { useSession } from '@/auth/useSession';
import { isApiError } from '@/api/client';
import { QueryState } from '@/components/QueryState';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Callout, Disclosure, Input, Textarea } from '@/components/ui';
import { kindLabel } from '@/lib/capabilities';
import { deliveryText } from '@/lib/delivery';
import { personName } from '@/lib/people';
import { InboxCompliance } from './InboxCompliance';
import { InboxErasure } from './InboxErasure';
import { InboxJourneyPanel } from './InboxJourneyPanel';
import { InboxPublic } from './InboxPublic';
import { MailCopyFields, MailCopyLine, NO_COPIES, addressesIn, othersOn, type CopyText } from './inbox/MailCopies';
import { MessageFiles, MessageText } from './inbox/MessageFiles';
import { ReplyAttach, fileMime, type ReplyFile } from './inbox/ReplyAttach';
import { channelFiles, takesCaption } from './inbox/sendFiles';
import { uploadFile } from './content/uploads';
import {
  conversationClass,
  InboxDrawer,
  Deadline,
  InboxActorLabel,
  InboxTime,
  useInboxKey,
  useInboxMutation,
  useMemberName,
} from './InboxShared';

export function InboxConversation({ id }: { id: string }) {
  const { t } = useTranslation();
  const session = useSession();
  const key = useInboxKey();
  const conversation = useQuery({
    queryKey: [...key, 'conversation', id],
    queryFn: () => api.getConversation(id),
  });
  const context = useQuery({ queryKey: [...key, 'context', id], queryFn: () => api.getContext(id) });
  const personId = conversation.data?.person_id;
  const person = useQuery({
    queryKey: [...key, 'person', personId],
    queryFn: () => api.getPerson(personId!),
    enabled: !!personId,
  });
  const memberName = useMemberName();
  const messages = useInfiniteQuery({
    queryKey: [...key, 'messages', id],
    queryFn: ({ pageParam }) => api.listMessages(id, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  // The first page is the latest: the list opens on its newest message, and scrolls down again
  // when a newer one arrives (never when earlier pages are loaded above).
  // The conversation has one scroll: the messages. The header above and the composer below stay put.
  const scroller = useRef<HTMLDivElement>(null);
  const newest = messages.data?.pages[0]?.items[0]?.id;
  useEffect(() => {
    const el = scroller.current;
    if (el && newest) el.scrollTop = el.scrollHeight;
  }, [newest]);
  const [drawer, setDrawer] = useState(false);
  const [text, setText] = useState('');
  // The composer grows with what is written, up to its max height, then scrolls inside itself.
  const composer = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = composer.current;
    if (!el) return;
    el.style.height = 'auto';
    if (el.scrollHeight) el.style.height = `${el.scrollHeight + 2}px`;
  }, [text]);
  const [subject, setSubject] = useState('');
  const [copies, setCopies] = useState(NO_COPIES);
  const [until, setUntil] = useState('');
  const [files, setFiles] = useState<ReplyFile[]>([]);
  const request = useRef<{ text: string; subject?: string; copies: CopyText; files: ReplyFile[]; key: string }>();
  // A file from the computer is stored once (`studio.file_upload`), then the reply names it.
  const uploaded = useRef(new Map<File, string>());
  const send = useInboxMutation(
    async () => {
      // An empty subject lets the server answer the original one ("Re: <subject>").
      const emailSubject = conversation.data?.kind_key === 'mailbox' ? subject.trim() || undefined : undefined;
      if (
        !request.current ||
        request.current.text !== text.trim() ||
        request.current.subject !== emailSubject ||
        request.current.copies !== copies ||
        request.current.files !== files
      )
        request.current = { text: text.trim(), subject: emailSubject, copies, files, key: crypto.randomUUID() };
      const refs: api.ReplyFileRef[] = [];
      for (const [n, f] of files.entries()) {
        if (f.kind === 'material') {
          refs.push({ material_id: f.material.id });
          continue;
        }
        let stored = uploaded.current.get(f.file);
        if (!stored) {
          stored = await uploadFile(f.file, `${request.current.key}:file:${n}`, f.mime);
          uploaded.current.set(f.file, stored);
        }
        refs.push({ file_id: stored });
      }
      const mail = conversation.data?.kind_key === 'mailbox';
      return api.reply(id, request.current.text, request.current.key, request.current.subject, refs, {
        cc: mail ? addressesIn(copies.cc) : [],
        bcc: mail ? addressesIn(copies.bcc) : [],
      });
    },
    () => {
      setText('');
      setSubject('');
      setCopies(NO_COPIES);
      setFiles([]);
      request.current = undefined;
      uploaded.current = new Map();
    },
  );
  const action = useInboxMutation((value: 'take-over' | 'hand-to-agent' | 'unsnooze' | 'close') =>
    api.conversationAction(id, value),
  );
  const snooze = useInboxMutation(
    () => api.snooze(id, new Date(until).toISOString()),
    () => setUntil(''),
  );
  const row = conversation.data;
  const everyone = othersOn(messages.data?.pages[0]?.items.find((m) => m.direction === 'inbound')?.mail);
  const ctx = context.data;
  // Context's human-held prohibition applies to agents only, never to this human composer.
  const reason =
    ctx?.journey?.status === 'lost'
      ? 'journey_lost'
      : ctx?.person.erased_at
        ? 'person_erased'
        : ctx?.person.merged_into
          ? 'person_merged'
          : null;
  const refusal =
    isApiError(send.error) && send.error.code === 'FORBIDDEN' && typeof send.error.details.reason === 'string'
      ? send.error.details.reason
      : null;
  const disabled = !!reason || (!!refusal && refusal !== 'human_holds_conversation');
  // Why the server refused a file (`field` `files`, or `image`), or that it has no public address
  // for the provider to fetch one from.
  const fileRefusal =
    isApiError(send.error) &&
    ((send.error.code === 'VALIDATION' && ['files', 'image'].includes(String(send.error.details.field))) ||
      (send.error.code === 'CONFLICT' && send.error.details.reason === 'public_base_url_not_configured'))
      ? String(send.error.details.reason ?? '')
      : null;
  const fileTable = channelFiles(row?.kind_key);
  // On a channel that gives the file no caption, the text goes as a message of its own after it.
  const first = files[0];
  const textAfter =
    !!text.trim() &&
    !!fileTable &&
    !!first &&
    row?.kind_key !== 'mailbox' &&
    ((first.kind === 'file' && !!first.sticker) || !takesCaption(fileTable, fileMime(first)));
  const mine = row && typeof row.executor === 'object' && row.executor.human.user_id === session.data?.user_id;
  const busy = action.isPending;
  const snoozedUntil = row && typeof row.state === 'object' ? row.state.snoozed.until : null;
  return (
    <>
      <section className={conversationClass} aria-label={t('inbox.thread')}>
        <QueryState query={conversation}>
          {row && (
            <>
              <header data-testid="conversation-header" className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-b border-border px-4 py-2.5 sm:px-6">
                <div className="min-w-0 flex-1">
                  <h2 className="truncate font-display text-lg font-medium leading-7">
                    {ctx ? personName(t, ctx.person, person.data?.identities) : t('inbox.thread')}
                  </h2>
                  <p className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
                    <span>{kindLabel(t, row.kind_key)}</span>
                    <span aria-hidden="true">·</span>
                    <span>
                      {row.executor === 'agent'
                        ? t('inbox.agentExecutor')
                        : row.executor.human.user_id
                          ? t('inbox.humanExecutor', { user: memberName(row.executor.human.user_id) })
                          : t('inbox.unassignedExecutor')}
                    </span>
                    {snoozedUntil && (
                      <span data-testid="snoozed-note">
                        · {t('inbox.snoozedUntil')} <InboxTime at={snoozedUntil} />
                      </span>
                    )}
                    {row.next_deadline && <Deadline at={row.next_deadline} />}
                  </p>
                </div>
                <div className="flex shrink-0 flex-wrap items-center gap-1.5" role="group" aria-label={t('inbox.thread')}>
                  {!mine && (
                    <Button size="sm" variant={row.executor === 'agent' ? 'secondary' : 'outline'} loading={busy} onClick={() => action.mutate('take-over')}>
                      <UserRound className="h-4 w-4" aria-hidden="true" />
                      <span className="sr-only sm:not-sr-only">{t('inbox.takeOver')}</span>
                    </Button>
                  )}
                  {row.executor !== 'agent' && (
                    <Button size="sm" variant="outline" loading={busy} onClick={() => action.mutate('hand-to-agent')}>
                      <Bot className="h-4 w-4" aria-hidden="true" />
                      <span className="sr-only sm:not-sr-only">{t('inbox.handBack')}</span>
                    </Button>
                  )}
                  {row.state !== 'closed' && (
                    <Button size="sm" variant="ghost" loading={busy} onClick={() => action.mutate('close')}>
                      <CheckCircle2 className="h-4 w-4" aria-hidden="true" />
                      <span className="sr-only sm:not-sr-only">{t('inbox.close')}</span>
                    </Button>
                  )}
                  <Button size="sm" variant="ghost" aria-expanded={drawer} aria-haspopup="dialog" onClick={() => setDrawer((open) => !open)}>
                    <PanelRight className="h-4 w-4" aria-hidden="true" />
                    <span className="sr-only sm:not-sr-only">{t('inbox.journey')}</span>
                  </Button>
                </div>
              </header>
              {action.error && <div className="shrink-0 px-4 pt-3 sm:px-6"><ErrorCallout error={action.error} /></div>}
              <div
                ref={scroller}
                data-testid="conversation-scroll"
                className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 sm:px-6"
              >
                {row.surface === 'public' && ctx?.public ? (
                  <div className="py-4">
                    <QueryState query={messages}>
                      <InboxPublic
                        conversationId={id}
                        context={ctx.public}
                        messages={messages.data?.pages.flatMap((page) => page.items) ?? []}
                      />
                    </QueryState>
                  </div>
                ) : (
                  <QueryState query={messages}>
                    {messages.hasNextPage && (
                      <div className="flex justify-center pt-3">
                        <Button
                          size="sm"
                          variant="ghost"
                          loading={messages.isFetchingNextPage}
                          onClick={() => void messages.fetchNextPage()}
                        >
                          {t('inbox.moreMessages')}
                        </Button>
                      </div>
                    )}
                    <ol className="flex min-w-0 flex-col gap-3 py-4 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" tabIndex={0} aria-label={t('inbox.messages')}>
                      {messages.data?.pages
                        .flatMap((page) => page.items)
                        .slice()
                        .sort((a, b) => a.at.localeCompare(b.at) || a.id.localeCompare(b.id))
                        .map((message) => (
                          <li
                            key={message.id}
                            className={`max-w-[85%] rounded-lg border px-3 py-2 ${message.direction === 'outbound' ? 'ml-auto border-primary-100 bg-primary-50/60 dark:border-primary-900 dark:bg-primary-950/40' : 'mr-auto border-border bg-surface'}`}
                          >
                            <div className="flex flex-wrap justify-between gap-2">
                              <span className="flex flex-wrap items-center gap-1.5">
                                <InboxActorLabel actor={message.author} channel={row.kind_key} />
                                {message.automatic && (
                                  <span className="rounded bg-muted px-1.5 text-caption text-muted-foreground">
                                    {t('inbox.automatic')}
                                  </span>
                                )}
                              </span>
                              <InboxTime at={message.at} />
                            </div>
                            <MailCopyLine mail={message.mail} />
                            <MessageText message={message} />
                            <MessageFiles message={message} />
                            {message.held ? (
                              <HeldActions outboxId={message.held} />
                            ) : (
                              <p className={`text-xs ${message.failure_reason ? 'text-danger' : 'text-muted-foreground'}`}>
                                {deliveryText(t, message)}
                              </p>
                            )}
                          </li>
                        ))}
                    </ol>
                    {messages.data?.pages[0]?.items.length === 0 && (
                      <p className="pb-4 text-sm text-muted-foreground">{t('inbox.noMessages')}</p>
                    )}
                  </QueryState>
                )}
              </div>
              {!(row.surface === 'public' && ctx?.public) && (
                <form
                  data-testid="composer"
                  className="flex shrink-0 flex-col gap-2 border-t border-border bg-surface px-4 py-3 sm:px-6"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if ((text.trim() || files.length) && !disabled && ctx) send.mutate();
                  }}
                >
                  <QueryState query={context} />
                  {reason && <Callout tone="warning">{t(`inbox.fence.${reason}`)}</Callout>}
                  {row.kind_key === 'mailbox' && (
                    <>
                      <Input aria-label={t('inbox.emailSubject')} placeholder={t('inbox.emailSubject')} value={subject} onChange={(e) => setSubject(e.target.value)} maxLength={998} />
                      <MailCopyFields value={copies} onChange={setCopies} everyone={everyone} />
                    </>
                  )}
                  {textAfter && (
                    <p className="text-xs text-muted-foreground">
                      {t(
                        row.kind_key === 'whatsapp_cloud'
                          ? 'inbox.media.textAfterWhatsApp'
                          : row.kind_key === 'tiktok_dm'
                            ? 'inbox.media.textAfterTiktok'
                            : 'inbox.media.textAfter',
                      )}
                    </p>
                  )}
                  {fileRefusal ? (
                    <Callout tone="warning">
                      {t(`inbox.media.refused.${fileRefusal}`, { defaultValue: t('inbox.media.refused.other') })}
                    </Callout>
                  ) : (
                    <ErrorCallout error={send.error} />
                  )}
                  {refusal && (
                    <Button
                      type="button"
                      variant="outline"
                      onClick={() => {
                        send.reset();
                        void context.refetch();
                        void conversation.refetch();
                      }}
                    >
                      {t('common.retry')}
                    </Button>
                  )}
                  <div className="flex items-end gap-2">
                    <label className="min-w-0 flex-1">
                      <span className="sr-only">{t('inbox.reply')}</span>
                      <Textarea
                        ref={composer}
                        value={text}
                        onChange={(e) => setText(e.target.value)}
                        disabled={disabled || send.isPending || !ctx}
                        rows={1}
                        placeholder={t('inbox.reply')}
                        className="max-h-40 min-h-[2.5rem] resize-none overflow-y-auto rounded-2xl bg-surface py-2 leading-6"
                      />
                    </label>
                    <Button type="submit" className="shrink-0" loading={send.isPending} disabled={disabled || (!text.trim() && !files.length) || !ctx}>
                      <SendHorizontal className="h-4 w-4" aria-hidden="true" />
                      {t('inbox.send')}
                    </Button>
                  </div>
                  {fileTable && (
                    <ReplyAttach
                      channel={row.kind_key}
                      refused={row.files_refused ?? null}
                      value={files}
                      onChange={(next) => {
                        send.reset();
                        setFiles(next);
                      }}
                      disabled={disabled || send.isPending || !ctx}
                    />
                  )}
                </form>
              )}
            </>
          )}
        </QueryState>
      </section>
      <InboxDrawer open={drawer} onOpenChange={setDrawer} title={t('inbox.journey')}>
        <div>
          {ctx?.journey ? (
            <InboxJourneyPanel
              key={ctx.journey.id}
              journeyId={ctx.journey.id}
              personId={ctx.person.id}
              reopenInbound={row?.state === 'ours' && !!row.last_inbound_at}
            />
          ) : (
            <QueryState query={context}>
              {ctx && <p className="text-sm text-muted-foreground">{t('inbox.noJourney')}</p>}
            </QueryState>
          )}
        </div>
        {row && (
          <section aria-label={t('inbox.followUp')} className="flex flex-col gap-3 border-t border-border pt-5 text-sm">
            <h3 className="font-medium">{t('inbox.followUp')}</h3>
            {snoozedUntil && (
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p>
                  {t('inbox.snoozedUntil')} <InboxTime at={snoozedUntil} />
                </p>
                <Button size="sm" variant="outline" loading={busy} onClick={() => action.mutate('unsnooze')}>
                  {t('inbox.unsnooze')}
                </Button>
              </div>
            )}
            <form
              className="flex flex-wrap items-end gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                if (until) snooze.mutate();
              }}
            >
              <label className="flex min-w-0 flex-1 flex-col gap-2">
                {t('inbox.snoozeUntil')}
                <Input required type="datetime-local" value={until} onChange={(e) => setUntil(e.target.value)} />
              </label>
              <Button
                type="submit"
                variant="outline"
                loading={snooze.isPending}
                disabled={!until || new Date(until).getTime() <= Date.now()}
              >
                {t('inbox.snooze')}
              </Button>
            </form>
            <ErrorCallout error={snooze.error} />
            <ErrorCallout error={action.error} />
          </section>
        )}
        {ctx && !ctx.person.erased_at && !ctx.person.merged_into && (
          <div className="space-y-4 border-t border-border pt-5">
            <Disclosure key={ctx.person.id} title={t('inbox.compliance.title')}>
              <InboxCompliance personId={ctx.person.id} />
            </Disclosure>
            <InboxErasure key={`erase:${ctx.person.id}`} personId={ctx.person.id} />
          </div>
        )}
      </InboxDrawer>
    </>
  );
}

/** A held reply in the thread: send it as written, or drop it. */
function HeldActions({ outboxId }: { outboxId: string }) {
  const { t } = useTranslation();
  const approve = useInboxMutation(() => api.approveReply(outboxId));
  const discard = useInboxMutation(() => api.discardReply(outboxId));
  const busy = approve.isPending || discard.isPending;
  return (
    <div className="flex flex-col gap-1.5" data-testid="held-in-thread">
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="text-xs text-warning">{t('inbox.heldReply')}</span>
        <Button size="sm" variant="secondary" loading={approve.isPending} disabled={busy} onClick={() => approve.mutate()}>
          {t('inbox.approveHeld')}
        </Button>
        <Button size="sm" variant="ghost" loading={discard.isPending} disabled={busy} onClick={() => discard.mutate()}>
          {t('inbox.discardHeld')}
        </Button>
      </div>
      <ErrorCallout error={approve.error ?? discard.error} />
    </div>
  );
}
