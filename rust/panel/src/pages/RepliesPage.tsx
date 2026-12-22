import { useInfiniteQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useParams } from 'react-router-dom';
import { ChevronLeft, MessageCircle, MessagesSquare, Settings } from 'lucide-react';
import * as api from '@/api/inbox';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import { Button, cn, PageHeader } from '@/components/ui';
import { can } from '@/lib/roles';
import { moduleMissing, moduleSettingsPath, useModules } from '@/lib/modules';
import { connectForModule } from '@/lib/requirements';
import { InboxConversation } from './InboxConversation';
import { InboxTime, useInboxKey } from './InboxShared';

const COPY = {
  tr: {
    title: 'Yorum yanıtlayıcı', subtitle: 'Paylaşımlarına gelen yorumlar ve yanıtları.',
    owed: '{{n}} yanıt bekliyor', held: '{{n}} yanıt onayını bekliyor', answered: 'Yanıtlandı', none: 'Henüz yorum yok.', pick: 'Soldan bir yoruma dokun.',
    forbidden: 'Yorumları görme iznin yok.', back: 'Yorumlar', settings: 'Ayarlar', more: 'Daha fazla', messages: 'Mesajlar', connect: 'Hesap bağla', noAccount: 'Yorumların geldiği hesap bağlı değil.',
  },
  en: {
    title: 'Comment replies', subtitle: 'Comments on your posts and the replies.',
    owed: '{{n}} need a reply', held: '{{n}} replies wait for your approval', answered: 'Answered', none: 'No comments yet.', pick: 'Tap a comment on the left.',
    forbidden: 'You may not see comments.', back: 'Comments', settings: 'Settings', more: 'More', messages: 'Messages', connect: 'Connect an account', noAccount: 'No account whose comments arrive is connected.',
  },
};

/**
 * Yorum yanıtlayıcı's own screen: only the comment threads on the workspace's posts, the ones
 * owing a reply first; a thread opens beside the list with its post, its replies and the box.
 */
export function RepliesPage() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const session = useSession();
  const modules = useModules();
  const allowed = can(session.data, 'inbox.work');
  const key = useInboxKey();
  const { conversationId } = useParams();
  const navigate = useNavigate();
  const list = useInfiniteQuery({
    queryKey: [...key, 'replies', 'comments'],
    queryFn: ({ pageParam }) => api.listConversations({ queue: 'all', platform: 'comments', order: 'latest' }, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled: allowed,
  });
  const blueprint = modules.data?.modules.find((m) => m.blueprint.id === 'replies')?.blueprint;
  const title = blueprint?.name ?? copy.title;
  // Comments come with a social account; the calendar's own requirement says whether one is there.
  const unconnected = moduleMissing(modules.data, 'social').length > 0;
  if (!allowed) return <><PageHeader title={title} /><p role="alert">{copy.forbidden}</p></>;
  const rows = (list.data?.pages.flatMap((p) => p.items) ?? [])
    .slice()
    // A reply held for approval first, then the comments owing one (the inbox leaves both here).
    .sort((a, b) => (b.held_replies ?? 0) - (a.held_replies ?? 0) || (b.owed_items ?? 0) - (a.owed_items ?? 0));
  const actions = (
    <div className="flex items-center gap-2">
    {/* This module answers private messages too; they are read where every conversation is. */}
    <Button variant="outline" asChild><Link to="/inbox"><MessagesSquare className="h-4 w-4" aria-hidden="true" /><span className="max-sm:sr-only">{copy.messages}</span></Link></Button>
    <Button variant="outline" asChild><Link to={moduleSettingsPath('replies')}><Settings className="h-4 w-4" aria-hidden="true" /><span className="max-sm:sr-only">{copy.settings}</span></Link></Button>
    </div>
  );
  return (
    <>
      <PageHeader title={title} description={blueprint?.description ?? copy.subtitle} actions={actions} />
      <div className="grid min-w-0 gap-4 lg:grid-cols-[22rem_minmax(0,1fr)]">
        <section aria-label={title} className={cn('min-w-0 rounded-2xl border border-border bg-surface', conversationId && 'max-lg:hidden')}>
          <QueryState query={list}>
            {rows.length === 0 ? (unconnected ? (
              <div className="space-y-3 p-4 text-sm">
                <p className="text-muted-foreground">{copy.noAccount}</p>
                <Button size="sm" asChild><Link to={connectForModule('social')}>{copy.connect}</Link></Button>
              </div>
            ) : <p className="p-4 text-sm text-muted-foreground">{copy.none}</p>) : (
              <ul className="divide-y divide-border">
                {rows.map((row) => (
                  <li key={row.id}>
                    <Link to={`/replies/${row.id}`} className={cn('flex gap-3 px-4 py-3 text-sm hover:bg-surface-muted', row.id === conversationId && 'bg-primary/5 shadow-[inset_3px_0_0_var(--primary)]')}>
                      <MessageCircle aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0 text-muted-foreground" />
                      <span className="min-w-0 flex-1">
                        <span className="line-clamp-2 [overflow-wrap:anywhere]">{row.preview?.text ?? '—'}</span>
                        <span className="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                          {(row.held_replies ?? 0) > 0 && <span className="rounded-full bg-info-subtle px-2 font-semibold text-info">{copy.held.replace('{{n}}', String(row.held_replies))}</span>}
                          {(row.owed_items ?? 0) > 0
                            ? <span className="rounded-full bg-warning-subtle px-2 font-semibold text-warning">{copy.owed.replace('{{n}}', String(row.owed_items))}</span>
                            : <span>{copy.answered}</span>}
                          {row.preview?.at && <InboxTime at={row.preview.at} />}
                        </span>
                      </span>
                    </Link>
                  </li>
                ))}
              </ul>
            )}
            {list.hasNextPage && <div className="p-3"><Button size="sm" variant="outline" className="w-full" loading={list.isFetchingNextPage} onClick={() => void list.fetchNextPage()}>{copy.more}</Button></div>}
          </QueryState>
        </section>
        <section className={cn('min-w-0 rounded-2xl border border-border bg-surface', !conversationId && 'max-lg:hidden')}>
          {conversationId ? (
            <div className="flex h-[calc(100dvh-14rem)] min-h-[28rem] flex-col">
              <button type="button" className="inline-flex min-h-11 items-center gap-1 px-4 text-sm text-muted-foreground lg:hidden" onClick={() => navigate('/replies')}>
                <ChevronLeft aria-hidden="true" className="h-4 w-4" />{copy.back}
              </button>
              <InboxConversation key={conversationId} id={conversationId} />
            </div>
          ) : <p className="p-6 text-sm text-muted-foreground">{copy.pick}</p>}
        </section>
      </div>
    </>
  );
}
