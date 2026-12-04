import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient, type InfiniteData } from '@tanstack/react-query';
import { Link, useParams, useSearchParams } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { ChevronDown, CornerUpLeft, PanelRight, Search } from 'lucide-react';
import * as api from '@/api/inbox';
import type { InboxConversationRow, InboxPageOut } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { kindLabel } from '@/lib/capabilities';
import { personName } from '@/lib/people';
import { can } from '@/lib/roles';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, cn, Disclosure, Input } from '@/components/ui';
import { InboxCompliance } from './InboxCompliance';
import { InboxErasure } from './InboxErasure';
import { InboxConversation } from './InboxConversation';
import { InboxJourneyPanel } from './InboxJourneyPanel';
import { Deadline, conversationClass, journeyClass, useInboxKey } from './InboxShared';
import { PersonMessage } from './inbox/PersonMessage';
import { previewLine } from './inbox/MessageFiles';
import { ALL_PLATFORMS, platformIcon, platformName, platformOf } from './inbox/platforms';
import { TourHere, pageShown } from '@/tour/TourProvider';

/** How often the head of the open list (its first page) is read again while the page is visible: a new message moves its conversation up. */
const LIST_REFRESH_MS = 30_000;
/** How often the platforms and the held replies are read again. */
const SIDE_REFRESH_MS = 60_000;
/** The search parameters the list keeps across a reload and a click on a row. */
const LIST_PARAMS = ['platform', 'waiting'] as const;

function locale(language: string): string {
  return language.startsWith('tr') ? 'tr-TR' : 'en-GB';
}

/** A short timestamp like a mail list: the time today, the weekday this week, else the date. */
function shortTime(iso: string | null | undefined, language: string): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  const now = new Date();
  if (date.toDateString() === now.toDateString()) return new Intl.DateTimeFormat(locale(language), { hour: '2-digit', minute: '2-digit' }).format(date);
  if (now.getTime() - date.getTime() < 6 * 86_400_000 && date < now) return new Intl.DateTimeFormat(locale(language), { weekday: 'short' }).format(date);
  return new Intl.DateTimeFormat(locale(language), { day: 'numeric', month: 'short' }).format(date);
}

/** A day and time, for when a snooze ends. */
function shortDateTime(iso: string, language: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return new Intl.DateTimeFormat(locale(language), { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(date);
}

function initials(name: string): string {
  const parts = name.replace(/[^\p{L}\p{N} ]/gu, ' ').trim().split(/\s+/).filter(Boolean);
  return ((parts[0]?.[0] ?? '') + (parts.length > 1 ? parts[parts.length - 1][0] : '')).toLocaleUpperCase() || '·';
}

/** The customer spoke last and nobody answered yet: shown bold, like an unread mail. */
function awaitsReply(row: InboxConversationRow): boolean {
  if (row.state === 'closed' || !row.last_inbound_at) return false;
  return !row.last_outbound_at || row.last_inbound_at > row.last_outbound_at;
}

/** When the conversation last moved, as the list orders it: the latest inbound message, else the latest outbound one, else its creation. */
function activityAt(row: InboxConversationRow): string {
  return row.last_inbound_at ?? row.last_outbound_at ?? row.created_at;
}

/** The list's own search parameters (platform, the waiting filter), kept on a row's link. */
function listSearch(params: URLSearchParams): string {
  const kept = new URLSearchParams();
  for (const name of LIST_PARAMS) {
    const value = params.get(name);
    if (value) kept.set(name, value);
  }
  const text = kept.toString();
  return text ? `?${text}` : '';
}

/** A quiet state mark of a row: small words, coloured only when they ask for something. */
function Mark({ tone = 'muted', children, testId }: { tone?: 'muted' | 'strong' | 'info'; children: ReactNode; testId?: string }) {
  return (
    <span
      data-testid={testId ?? 'mark'}
      className={cn('inline-flex shrink-0 items-center gap-1', tone === 'strong' ? 'font-medium text-foreground' : tone === 'info' ? 'text-info' : 'text-muted-foreground')}
    >
      {tone === 'strong' && <span className="h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />}
      {children}
    </span>
  );
}

/** The state marks that apply to a row, in a fixed order; none when nothing asks for attention. */
function RowMarks({ row }: { row: InboxConversationRow }) {
  const { t, i18n } = useTranslation();
  const marks: ReactNode[] = [];
  if (row.owner_items) marks.push(<Badge key="you" size="sm" tone="warning" data-testid="needs-you">{t('inbox.needsYou')}</Badge>);
  if (row.state === 'ours') marks.push(<Mark key="ours" tone="strong" testId="mark-ours">{t('inbox.mark.ours')}</Mark>);
  if (typeof row.executor === 'object' && row.executor.human.user_id === null && row.state !== 'closed') {
    marks.push(<Mark key="unassigned" testId="mark-unassigned">{t('inbox.mark.unassigned')}</Mark>);
  }
  if (typeof row.state === 'object') {
    marks.push(<Mark key="snoozed" testId="mark-snoozed">{t('inbox.mark.snoozedUntil', { time: shortDateTime(row.state.snoozed.until, i18n.language) })}</Mark>);
  }
  if (row.state === 'closed') marks.push(<Mark key="closed" testId="mark-closed">{t('inbox.mark.closed')}</Mark>);
  if (row.held_replies) marks.push(<Mark key="held" tone="info" testId="mark-held">{t('inbox.public.heldCount', { count: row.held_replies })}</Mark>);
  if (row.owed_items) marks.push(<Mark key="owed" testId="mark-owed">{t('inbox.public.owed', { count: row.owed_items })}</Mark>);
  if (row.surface === 'relay') marks.push(<Mark key="relay" testId="mark-relay">{t('inbox.public.surface.relay')}</Mark>);
  if (row.next_deadline) marks.push(<Deadline key="deadline" at={row.next_deadline} />);
  if (!marks.length) return null;
  return <span className="col-start-2 col-end-4 flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-0.5 text-[11px] leading-4">{marks}</span>;
}

/**
 * One conversation as a compact mail-list row: who (and, in "all", the platform's mark), when it
 * last moved, its latest message on one line, and the state marks that apply.
 */
function ConversationLink({ row, showPlatform = false }: { row: InboxConversationRow; showPlatform?: boolean }) {
  const { t, i18n } = useTranslation();
  const key = useInboxKey();
  const [params] = useSearchParams();
  const person = useQuery({
    queryKey: [...key, 'person', row.person_id],
    queryFn: () => api.getPerson(row.person_id),
  });
  const { conversationId } = useParams();
  const name = personName(t, person.data?.person, person.data?.identities);
  const selected = conversationId === row.id;
  const unread = awaitsReply(row);
  // The row's time is its ordering value (the latest inbound message first), while the preview is
  // the latest message that arrived or left us: a row can read "10:00" beside "↩ our 11:00 reply".
  // The time explains the row's place; the arrow says the last word was ours.
  const when = activityAt(row);
  const platform = platformOf(row);
  const PlatformMark = platform ? platformIcon(platform) : null;
  const preview = row.preview;
  return (
    <Link
      to={`/inbox/${encodeURIComponent(row.id)}${listSearch(params)}`}
      aria-current={selected ? 'page' : undefined}
      data-testid="conversation-row"
      className={cn(
        'relative grid min-w-0 grid-cols-[2rem_minmax(0,1fr)_auto] items-center gap-x-2.5 gap-y-0.5 border-b border-border/60 px-3 py-2.5 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
        selected ? 'bg-primary-50 shadow-[inset_3px_0_0_var(--primary)] dark:bg-primary-950/50' : 'hover:bg-surface-muted',
      )}
    >
      <span className="relative row-span-2 flex h-8 w-8 items-center justify-center self-start rounded-full bg-surface-muted text-xs font-semibold text-foreground" aria-hidden="true">
        {initials(name)}
        {showPlatform && PlatformMark && (
          <span className="absolute -bottom-0.5 -right-0.5 flex h-4 w-4 items-center justify-center rounded-full border border-surface bg-surface text-muted-foreground">
            <PlatformMark className="h-2.5 w-2.5" />
          </span>
        )}
      </span>
      <span className="flex min-w-0 items-center gap-1.5">
        <span className={cn('truncate', unread ? 'font-semibold text-foreground' : 'font-medium')}>{name}</span>
        {showPlatform && platform && <span className="sr-only">{`· ${platformName(t, platform)}`}</span>}
      </span>
      <time dateTime={when} className={cn('text-[11px] tabular-nums', unread ? 'font-semibold text-foreground' : 'text-muted-foreground')}>{shortTime(when, i18n.language)}</time>
      <span data-testid="preview" className={cn('col-start-2 col-end-4 flex min-w-0 items-center gap-1 text-xs', unread ? 'text-foreground/80' : 'text-muted-foreground')}>
        {preview?.direction === 'outbound' && (
          <CornerUpLeft className="h-3 w-3 shrink-0" aria-label={t('inbox.previewOwn')} />
        )}
        <span className="truncate">{preview ? previewLine(t, preview) : platform ? platformName(t, platform) : kindLabel(t, row.kind_key)}</span>
      </span>
      <RowMarks row={row} />
    </Link>
  );
}

const JOURNEY_PANE_KEY = 'jeeta.inbox.journeyPane';
function readJourneyPane(): boolean {
  try { return window.localStorage.getItem(JOURNEY_PANE_KEY) !== 'closed'; } catch { return true; }
}

export function InboxPage() {
  const { t } = useTranslation();
  const session = useSession();
  const allowed = can(session.data, 'inbox.work');
  const manage = can(session.data, 'inbox.manage');
  const connect = can(session.data, 'capabilities.manage');
  const key = useInboxKey();
  const { conversationId } = useParams();
  const [params, setParams] = useSearchParams();
  const asked = params.get('platform') || ALL_PLATFORMS;
  const waiting = params.get('waiting') === '1';
  const [approvalsOpen, setApprovalsOpen] = useState(false);
  const [search, setSearch] = useState('');
  const [queueExpanded, setQueueExpanded] = useState(false);
  const [journeyPane, setJourneyPane] = useState(readJourneyPane);
  const toggleJourneyPane = () => setJourneyPane((open) => {
    try { window.localStorage.setItem(JOURNEY_PANE_KEY, open ? 'closed' : 'open'); } catch { /* per-viewer convenience only */ }
    return !open;
  });
  useEffect(() => setQueueExpanded(false), [conversationId, params.get('person'), params.get('task')]);
  /** Sets (or, with null, removes) one of the list's search parameters, keeping the others. */
  const setListParam = (name: (typeof LIST_PARAMS)[number], value: string | null) =>
    setParams((previous) => {
      const next = new URLSearchParams(previous);
      if (value === null) next.delete(name);
      else next.set(name, value);
      return next;
    }, { replace: true });
  const choosePlatform = (value: string) => {
    setApprovalsOpen(false);
    setListParam('platform', value === ALL_PLATFORMS ? null : value);
  };
  const platforms = useQuery({
    queryKey: [...key, 'platforms'],
    queryFn: api.listPlatforms,
    enabled: allowed,
    refetchInterval: SIDE_REFRESH_MS,
  });
  // A platform the server does not take (an old link, a typo) is "Tümü" once the server's keys are
  // known, and leaves the address; until then the list waits rather than ask for it.
  const serverKeys = platforms.data?.keys;
  const unknownPlatform = asked !== ALL_PLATFORMS && !!serverKeys && !serverKeys.includes(asked);
  const platform = unknownPlatform ? ALL_PLATFORMS : asked;
  const platformSettled = platform === ALL_PLATFORMS || platforms.isSuccess || platforms.isError;
  useEffect(() => {
    // Runs when the verdict changes; setListParam is rebuilt every render and needs no watching.
    if (unknownPlatform) setListParam('platform', null);
  }, [unknownPlatform]);
  // On a phone the platforms are a strip that scrolls sideways: the chosen one is brought into it
  // (after a reload or a link to a platform far along the strip).
  const chosenPlatform = useRef<HTMLButtonElement>(null);
  const platformsLoaded = platforms.isSuccess;
  useEffect(() => {
    chosenPlatform.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [platform, platformsLoaded]);
  const queryClient = useQueryClient();
  const listQuery = { queue: waiting ? 'ours' : 'all', platform: platform === ALL_PLATFORMS ? undefined : platform, order: 'latest' } as const;
  const listKey = [...key, 'conversations', 'latest', platform, listQuery.queue];
  const listEnabled = allowed && !approvalsOpen && platformSettled;
  // The pages read so far, newest first. They are not read again on a timer or on focus: each
  // page costs the server several reads, and only the head of the list changes.
  const rows = useInfiniteQuery({
    queryKey: listKey,
    queryFn: ({ pageParam }) => api.listConversations(listQuery, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled: listEnabled,
    refetchOnWindowFocus: false,
  });
  // The head of the list (its first page), read again every LIST_REFRESH_MS and on focus once
  // stale; it starts from the first page already read, so it asks nothing until the first tick.
  const firstPage = rows.data?.pages[0];
  const head = useQuery({
    queryKey: [...listKey, 'head'],
    queryFn: () => api.listConversations(listQuery),
    enabled: listEnabled && !!firstPage,
    initialData: firstPage,
    initialDataUpdatedAt: rows.dataUpdatedAt,
    staleTime: LIST_REFRESH_MS,
    refetchInterval: LIST_REFRESH_MS,
    refetchOnWindowFocus: true,
  });
  // A fresh head goes on top of what is loaded: its rows win, the same conversation further down
  // goes, and the pages read so far stay (with their cursors), so the scroll and "load more" hold.
  const headData = head.data;
  useEffect(() => {
    if (!headData || headData === firstPage) return;
    const fresh = new Set(headData.items.map((row) => row.id));
    queryClient.setQueryData<InfiniteData<InboxPageOut<InboxConversationRow>, string | undefined>>(listKey, (old) =>
      old && {
        ...old,
        pages: old.pages.map((page, index) => ({
          ...page,
          items: [...(index === 0 ? headData.items : []), ...page.items.filter((row) => !fresh.has(row.id))],
        })),
      },
    );
    // headData changes only on a fresh read of the head, whose key holds listKey's parts.
  }, [headData]);
  // The held replies waiting for a human (spec §3.7), from inbox.pending: the header's count.
  const pending = useQuery({
    queryKey: [...key, 'pending'],
    queryFn: api.getInboxPending,
    enabled: allowed,
    refetchInterval: SIDE_REFRESH_MS,
  });
  const people = useQuery({
    queryKey: [...key, 'search', search.trim()],
    queryFn: () => api.searchPeople(search.trim()),
    enabled: allowed && !!search.trim(),
  });
  const personId = params.get('person');
  const selectedPerson = useQuery({
    queryKey: [...key, 'person', personId],
    queryFn: () => api.getPerson(personId!),
    enabled: allowed && !!personId,
  });
  const taskId = params.get('task');
  const tasks = useQuery({
    queryKey: [...key, 'tasks'],
    queryFn: () => api.listTasks(),
    enabled: allowed && !!taskId,
  });
  // A conversation that moved up between two pages is not on the later ones (the server's cursor
  // is below it). One whose time went down (an older message time written back) can come again
  // on the next page: it is shown once, as the later read has it, at that place.
  const listed = useMemo(() => {
    const all = (rows.data?.pages ?? []).flatMap((page) => page.items);
    const last = new Map(all.map((row, index) => [row.id, index]));
    return all.filter((row, index) => last.get(row.id) === index);
  }, [rows.data]);
  const task = tasks.data?.find((row) => row.id === taskId);
  const journeyId = task?.journey_id ?? selectedPerson.data?.open_journey?.id;
  const hasSelection = !!conversationId || !!personId || !!taskId;
  if (session.isPending) return <QueryState query={session} />;
  if (!allowed)
    return (
      <Callout tone="warning">
        {t('errors.missingPermission', { permission: t('permissions.inbox.work') })}
      </Callout>
    );
  const known = platforms.data?.items ?? [];
  const entries = [ALL_PLATFORMS, ...known.map((p) => p.platform)];
  // A link to a platform the workspace does not have (yet) still shows where the reader is.
  if (!entries.includes(platform)) entries.push(platform);
  const current = known.find((p) => p.platform === platform);
  const approvals = pending.data?.approvals ?? [];
  const listTitle = search.trim() ? t('inbox.search') : approvalsOpen ? t('inbox.public.approvals') : platformName(t, platform);
  const listHidden = hasSelection && !queueExpanded;
  return (
    <div className="flex min-w-0 flex-col lg:h-[calc(100dvh-61px)] lg:min-h-[36rem]">
      <TourHere tour="inbox" {...pageShown(rows)} />
      <header className="flex min-w-0 flex-wrap items-center gap-3 border-b border-border px-4 py-2.5">
        <h1 className="font-display text-xl font-medium">{t('inbox.title')}</h1>
        <label data-tour="inbox-search" className="relative min-w-[12rem] max-w-md flex-1">
          <span className="sr-only">{t('inbox.search')}</span>
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
          <Input className="h-9 bg-surface pl-9" type="search" placeholder={t('inbox.search')} value={search} onChange={(e) => setSearch(e.target.value)} />
        </label>
        <div className="ms-auto flex items-center gap-1">
          {manage && <Button asChild size="sm" variant="ghost"><Link to="/inbox/merges">{t('inbox.merges.title')}</Link></Button>}
          <Button size="sm" variant="ghost" className="hidden xl:inline-flex" aria-pressed={journeyPane} onClick={toggleJourneyPane}>
            <PanelRight className="h-4 w-4" aria-hidden="true" />{t('inbox.journey')}
          </Button>
        </div>
      </header>
      <div
        data-testid="inbox-columns"
        className={cn(
          'grid min-w-0 grid-cols-1 overflow-hidden bg-surface',
          'lg:min-h-0 lg:flex-1 lg:grid-cols-[11rem_19rem_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)_auto]',
          journeyPane ? 'xl:grid-cols-[11rem_21rem_minmax(0,1fr)_17rem] xl:grid-rows-1' : 'xl:grid-cols-[11rem_21rem_minmax(0,1fr)] xl:grid-rows-1 xl:[&_.inbox-journey]:hidden',
        )}
      >
        {hasSelection && <Button variant="ghost" className="justify-between rounded-none border-b border-border px-4 lg:hidden" aria-expanded={queueExpanded} aria-controls="inbox-queue-content" onClick={() => setQueueExpanded((value) => !value)}>
          {t('inbox.ux.browsePlatforms')}
          <ChevronDown className={`h-4 w-4 ${queueExpanded ? 'rotate-180' : ''}`} aria-hidden="true" />
        </Button>}
        <nav data-tour="inbox-platforms" aria-label={t('inbox.platforms')} className={cn('relative min-w-0 border-b border-border bg-surface-muted/60 p-2 lg:row-span-2 xl:row-span-1 lg:flex lg:flex-col lg:gap-0.5 lg:overflow-y-auto lg:border-b-0 lg:border-e', listHidden ? 'hidden' : 'flex gap-1 overflow-x-auto')}>
          <h2 className="hidden px-2 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground lg:block">{t('inbox.platforms')}</h2>
          {entries.map((value) => {
            const Icon = platformIcon(value);
            const info = known.find((p) => p.platform === value);
            const disconnected = value !== ALL_PLATFORMS && !info?.connected;
            const chosen = platform === value && !approvalsOpen;
            return (
              <Button
                key={value}
                size="sm"
                variant="ghost"
                data-testid="platform"
                className={cn('shrink-0 justify-start gap-2 rounded-md px-2.5 lg:w-full', chosen ? 'bg-primary-50 font-semibold text-foreground dark:bg-primary-950/60' : 'text-muted-foreground', disconnected && !chosen && 'opacity-60')}
                aria-pressed={chosen}
                ref={chosen ? chosenPlatform : undefined}
                title={disconnected ? t('inbox.platformNotConnected') : undefined}
                onClick={() => choosePlatform(value)}
              >
                <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
                <span className="truncate">{platformName(t, value)}</span>
                {disconnected && <span className="sr-only">{` (${t('inbox.platformNotConnected')})`}</span>}
              </Button>
            );
          })}
          {platforms.isError && (
            <Button size="sm" variant="ghost" className="shrink-0 justify-start px-2.5 text-muted-foreground lg:w-full" onClick={() => void platforms.refetch()}>
              {t('inbox.platformsRetry')}
            </Button>
          )}
        </nav>
        <section data-tour="inbox-list" id="inbox-queue-content" aria-label={listTitle} className={cn('min-w-0 flex-col border-b border-border lg:row-span-2 xl:row-span-1 lg:flex lg:min-h-0 lg:overflow-y-auto lg:border-b-0 lg:border-e', listHidden ? 'hidden' : cn('flex overflow-y-auto lg:max-h-none', hasSelection && 'max-h-[28rem]'))}>
          <div className="sticky top-0 z-10 flex min-h-[2.75rem] items-center justify-between gap-2 border-b border-border/60 bg-surface/95 px-3 py-1.5 text-xs text-muted-foreground backdrop-blur">
            <h2 className="truncate font-medium text-foreground">{listTitle}</h2>
            {!search.trim() && (
              <div className="flex shrink-0 items-center gap-1">
                {!approvalsOpen && (
                  <Button size="sm" variant="ghost" className={cn('h-7 px-2 text-xs', waiting ? 'bg-primary-50 font-semibold text-foreground dark:bg-primary-950/60' : 'text-muted-foreground')} aria-pressed={waiting} onClick={() => setListParam('waiting', waiting ? null : '1')}>
                    {t('inbox.waitingOnly')}
                  </Button>
                )}
                {(approvals.length > 0 || approvalsOpen) && (
                  <Button size="sm" variant="ghost" data-testid="approvals-control" aria-label={t('inbox.approvalsCount', { count: approvals.length })} className={cn('h-7 gap-1.5 px-2 text-xs', approvalsOpen ? 'bg-primary-50 font-semibold text-foreground dark:bg-primary-950/60' : 'text-foreground')} aria-pressed={approvalsOpen} onClick={() => setApprovalsOpen((open) => !open)}>
                    {t('inbox.public.approvals')}
                    <span className="rounded-full bg-info-subtle px-1.5 text-[11px] font-semibold tabular-nums text-info">{approvals.length}</span>
                  </Button>
                )}
              </div>
            )}
          </div>
          {approvalsOpen && !search.trim() ? (
            <QueryState query={pending}>
              {approvals.map((held) => (
                <Link
                  key={held.outbox_id}
                  data-testid="approval"
                  className="flex flex-col gap-1 border-b border-border/60 px-3 py-2.5 text-sm shadow-[inset_3px_0_0_var(--warning)] hover:bg-surface-muted focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                  to={`/inbox/${encodeURIComponent(held.conversation_id)}${listSearch(params)}`}
                >
                  <span className="font-medium">{t('inbox.public.approvalFor')}</span>
                  {held.deadline && <Deadline at={held.deadline} />}
                </Link>
              ))}
              {pending.data && !approvals.length && (
                <p className="px-3 py-4 text-sm text-muted-foreground">{t('inbox.public.noApprovals')}</p>
              )}
            </QueryState>
          ) : search.trim() ? (
            <QueryState query={people}>
              {people.data?.map((person) => (
                <Link
                  key={person.id}
                  className="border-b border-border/60 px-3 py-2.5 text-sm hover:bg-surface-muted focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                  to={`/inbox?person=${encodeURIComponent(person.id)}`}
                >
                  <span className="font-medium">{personName(t, person)}</span>
                  {person.company && <span className="block text-xs text-muted-foreground">{person.company}</span>}
                </Link>
              ))}
              {people.data?.length === 0 && (
                <div className="space-y-3 p-3">
                  <p className="text-sm text-muted-foreground">{t('people.noMatch')}</p>
                  <Button size="sm" variant="outline" onClick={() => setSearch('')}>{t('people.clearSearch')}</Button>
                </div>
              )}
            </QueryState>
          ) : (
            <QueryState query={rows}>
              {listed.map((row) => (
                <ConversationLink key={row.id} row={row} showPlatform={platform === ALL_PLATFORMS} />
              ))}
              {rows.data && listed.length === 0 && (
                <div data-testid="list-empty" className="space-y-2 px-3 py-4 text-sm text-muted-foreground">
                  {waiting ? (
                    <>
                      <p>{t('inbox.emptyWaiting')}</p>
                      <Button size="sm" variant="outline" onClick={() => setListParam('waiting', null)}>{t('inbox.showEverything')}</Button>
                    </>
                  ) : platform === ALL_PLATFORMS ? (
                    <>
                      <p>{t('inbox.empty')}</p>
                      <p className="leading-6">{t('inbox.ux.emptyAllHint')}</p>
                      {connect && !known.length && <Button asChild size="sm" variant="outline"><Link to="/capabilities">{t('inbox.connectPlatform')}</Link></Button>}
                    </>
                  ) : !platforms.isSuccess ? (
                    // Whether it is connected is not known yet (or could not be read): say only that it is empty.
                    <p>{t('inbox.empty')}</p>
                  ) : current?.connected ? (
                    <p className="leading-6">{t('inbox.emptyPlatform', { platform: platformName(t, platform) })}</p>
                  ) : (
                    <>
                      <p className="leading-6">{t('inbox.platformDisconnected', { platform: platformName(t, platform) })}</p>
                      {connect && <Button asChild size="sm" variant="outline"><Link to="/capabilities">{t('inbox.connectPlatform')}</Link></Button>}
                    </>
                  )}
                </div>
              )}
              {rows.hasNextPage && (
                <Button
                  variant="ghost"
                  className="m-2"
                  loading={rows.isFetchingNextPage}
                  onClick={() => void rows.fetchNextPage()}
                >
                  {t('inbox.more')}
                </Button>
              )}
            </QueryState>
          )}
        </section>
        {conversationId ? (
          <InboxConversation
            key={`${session.data?.current_workspace}:${conversationId}`}
            id={conversationId}
          />
        ) : (
          <>
            <section className={cn(conversationClass, !hasSelection && 'hidden lg:flex')} aria-label={t('inbox.thread')}>
              <h2 className="font-display text-lg font-medium">
                {selectedPerson.data
                  ? personName(t, selectedPerson.data.person, selectedPerson.data.identities)
                  : t('inbox.thread')}
              </h2>
              {!selectedPerson.data ? (
                <div className="flex min-h-72 flex-1 flex-col items-center justify-center text-center">
                  <p className="max-w-sm text-sm leading-6 text-muted-foreground">{t('inbox.ux.chooseHint')}</p>
                </div>
              ) : <p className="text-sm text-muted-foreground">{t('inbox.choose')}</p>}
              {selectedPerson.data && !selectedPerson.data.person.erased_at && !selectedPerson.data.person.merged_into && <>
                <PersonMessage key={`message:${selectedPerson.data.person.id}`} data={selectedPerson.data} />
                <Disclosure key={selectedPerson.data.person.id} title={t('inbox.compliance.title')}><InboxCompliance personId={selectedPerson.data.person.id} /></Disclosure>
              </>}
              {personId && (
                <QueryState query={selectedPerson}>
                  {selectedPerson.data?.conversations.map((row) => (
                    <ConversationLink key={row.id} row={row} showPlatform />
                  ))}
                  {selectedPerson.data?.conversations.length === 0 && <p>{t('inbox.noConversations')}</p>}
                </QueryState>
              )}
              {selectedPerson.data && !selectedPerson.data.person.erased_at && !selectedPerson.data.person.merged_into &&
                <InboxErasure key={`erase:${selectedPerson.data.person.id}`} personId={selectedPerson.data.person.id} />}
              {taskId && (
                <QueryState query={tasks}>
                  {tasks.data && !task && <p>{t('inbox.taskNotFound')}</p>}
                </QueryState>
              )}
            </section>
            {journeyId ? (
              <InboxJourneyPanel
                key={journeyId}
                journeyId={journeyId}
                personId={selectedPerson.data?.person.id}
              />
            ) : (
              <section className={cn(journeyClass, !hasSelection && 'hidden xl:flex')}>
                <h2 className="text-sm font-medium">{t('inbox.journey')}</h2>
                <p className="text-sm leading-6 text-muted-foreground">{t('inbox.noJourney')}</p>
              </section>
            )}
          </>
        )}
      </div>
    </div>
  );
}
