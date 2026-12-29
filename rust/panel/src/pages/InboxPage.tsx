import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient, type InfiniteData } from '@tanstack/react-query';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { BarChart3, ChevronDown, CornerUpLeft, PanelRight, GitMerge, Search, Settings } from 'lucide-react';
import type { InboxPlatform } from '@/api/types';
import * as api from '@/api/inbox';
import type { InboxConversationRow, InboxPageOut } from '@/api/types';
import { PlaceMark, PlaceSummary, PlaceTrail } from '@/layout/place';
import { useSession } from '@/auth/useSession';
import { kindLabel } from '@/lib/capabilities';
import { personName } from '@/lib/people';
import { can } from '@/lib/roles';
import { moduleMissing, useModules } from '@/lib/modules';
import { connectForModule } from '@/lib/requirements';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, cn, Dialog, DialogContent, DialogTitle, Disclosure, DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger, Input } from '@/components/ui';
import { InboxCompliance } from './InboxCompliance';
import { InboxErasure } from './InboxErasure';
import { InboxConversation } from './InboxConversation';
import { InboxJourneyPanel } from './InboxJourneyPanel';
import { Deadline, InboxDrawer, conversationClass, useInboxKey } from './InboxShared';
import { PersonMessage } from './inbox/PersonMessage';
import { NewPerson } from './people/PeoplePicker';
import { previewLine } from './inbox/MessageFiles';
import { ALL_PLATFORMS, platformIcon, platformName, platformOf } from './inbox/platforms';
import { AddMenu, ComplaintMark, complaintsByConversation, oneList, openRecords, RecordLink, RecordPane } from './inbox/Records';
import { useCommunity } from './replies/shared';
import { useWords } from './replies/words';
import { TourHere, pageShown } from '@/tour/TourProvider';

/** How often the head of the open list (its first page) is read again while the page is visible: a new message moves its conversation up. */
const LIST_REFRESH_MS = 30_000;
/** How often the platforms and the held replies are read again. */
const SIDE_REFRESH_MS = 60_000;
/** The search parameters the list keeps across a reload and a click on a row. */
const LIST_PARAMS = ['platform', 'waiting'] as const;
/** People listed per read of a search (the server pages with limit/offset). */
const PEOPLE_PAGE = 50;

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
      className={cn('inline-flex shrink-0 items-center gap-1', tone === 'strong' ? 'font-medium text-foreground' : tone === 'info' ? 'font-medium text-warning' : 'text-muted-foreground')}
    >
      {tone === 'strong' && <span className="h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />}
      {children}
    </span>
  );
}

/** The state marks that apply to a row, in a fixed order; none when nothing asks for attention. */
function RowMarks({ row, complaint }: { row: InboxConversationRow; complaint: boolean }) {
  const { t, i18n } = useTranslation();
  const marks: ReactNode[] = [];
  if (complaint) marks.push(<ComplaintMark key="complaint" />);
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
  return <span className="col-start-2 col-end-4 flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-0.5 pt-0.5 text-xs leading-4">{marks}</span>;
}

/**
 * One conversation as a compact mail-list row: who (and, in "all", the platform's mark), when it
 * last moved, its latest message on one line, and the state marks that apply.
 */
function ConversationLink({ row, showPlatform = false, complaint = false }: { row: InboxConversationRow; showPlatform?: boolean; complaint?: boolean }) {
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
        'relative grid min-w-0 grid-cols-[2.25rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-0.5 border-b border-border px-4 py-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
        selected ? 'bg-[color-mix(in_srgb,var(--primary)_8%,var(--surface))]' : 'hover:bg-surface-muted',
      )}
    >
      <span className="relative row-span-2 flex h-9 w-9 items-center justify-center self-start rounded-full bg-[color-mix(in_srgb,var(--muted-foreground)_14%,var(--surface))] text-xs font-semibold text-foreground" aria-hidden="true">
        {initials(name)}
        {showPlatform && PlatformMark && (
          <span className="absolute -bottom-1 -right-1 flex h-[18px] w-[18px] items-center justify-center rounded-full border border-border bg-surface text-foreground">
            <PlatformMark className="h-2.5 w-2.5" />
          </span>
        )}
      </span>
      <span className="flex min-w-0 items-center gap-1.5">
        <span className={cn('truncate', unread ? 'font-semibold text-foreground' : 'font-medium')}>{name}</span>
        {showPlatform && platform && <span className="sr-only">{`· ${platformName(t, platform)}`}</span>}
      </span>
      <time dateTime={when} className={cn('text-xs tabular-nums', unread ? 'font-medium text-foreground' : 'text-muted-foreground')}>{shortTime(when, i18n.language)}</time>
      <span data-testid="preview" className={cn('col-start-2 col-end-4 flex min-w-0 items-center gap-1 text-caption', unread ? 'text-foreground' : 'text-muted-foreground')}>
        {preview?.direction === 'outbound' && (
          <CornerUpLeft className="h-3 w-3 shrink-0" aria-label={t('inbox.previewOwn')} />
        )}
        <span className="truncate">{preview ? previewLine(t, preview) : platform ? platformName(t, platform) : kindLabel(t, row.kind_key)}</span>
      </span>
      <RowMarks row={row} complaint={complaint} />
    </Link>
  );
}

/**
 * The platform filter of the list: the chosen platform with its mark, opening a menu of "Tümü"
 * and the platforms the server names, in its order. A platform not connected says so.
 */
function PlatformFilter({
  platform,
  entries,
  known,
  failed,
  onRetry,
  onChoose,
}: {
  platform: string;
  entries: string[];
  known: InboxPlatform[];
  failed: boolean;
  onRetry: () => void;
  onChoose: (value: string) => void;
}) {
  const { t } = useTranslation();
  const Current = platformIcon(platform);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          size="sm"
          variant="outline"
          data-tour="inbox-platforms"
          data-testid="platform-filter"
          aria-label={`${t('inbox.platformFilter')}: ${platformName(t, platform)}`}
          className="h-8 shrink-0 gap-1.5 px-2.5 text-caption font-medium text-foreground"
        >
          <Current className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          <span className="truncate">{platformName(t, platform)}</span>
          <ChevronDown className="h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" aria-label={t('inbox.platforms')} className="max-h-[60dvh] min-w-[13rem] overflow-y-auto">
        {entries.map((value) => {
          const Icon = platformIcon(value);
          const disconnected = value !== ALL_PLATFORMS && !known.find((p) => p.platform === value)?.connected;
          return (
            <DropdownMenuCheckboxItem
              key={value}
              data-testid="platform"
              checked={platform === value}
              onSelect={() => onChoose(value)}
              className={cn('gap-2', disconnected && 'text-muted-foreground')}
            >
              <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
              <span className="truncate">{platformName(t, value)}</span>
              {disconnected && <span className="ms-auto ps-3 text-[11px]"><span className="sr-only"> (</span>{t('inbox.platformNotConnected')}<span className="sr-only">)</span></span>}
            </DropdownMenuCheckboxItem>
          );
        })}
        {failed && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={onRetry}>{t('inbox.platformsRetry')}</DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The modules whose conversations these are: the inbox and `gate::ANSWERING`. */
export const INBOX_MODULES = ['inbox', 'outreach', 'prospects'];

export function InboxPage() {
  const { t } = useTranslation();
  const session = useSession();
  const allowed = can(session.data, 'inbox.work');
  const manage = can(session.data, 'inbox.manage');
  const connect = can(session.data, 'capabilities.manage');
  const key = useInboxKey();
  const { conversationId } = useParams();
  const [params, setParams] = useSearchParams();
  const w = useWords();
  // The complaints, crises and jobs for the phone need no account; conversations come with one.
  const modules = useModules();
  const connected = INBOX_MODULES.some((id) => modules.data?.modules.some((m) => m.blueprint.id === id && m.installed) && !moduleMissing(modules.data, id).length);
  const community = useCommunity(allowed);
  const complaints = complaintsByConversation(community.data);
  const recordId = params.get('record');
  const asked = params.get('platform') || ALL_PLATFORMS;
  const waiting = params.get('waiting') === '1';
  const [approvalsOpen, setApprovalsOpen] = useState(false);
  const [search, setSearch] = useState('');
  const [drawer, setDrawer] = useState(false);
  const [adding, setAdding] = useState(false);
  const navigate = useNavigate();
  // The inbox fills the window under the app's header, whose height changes on a phone (it wraps),
  // so only the messages scroll and the composer stays at the bottom like a chat app.
  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const fit = () => {
      const top = Math.round(el.getBoundingClientRect().top + window.scrollY);
      if (top > 0) el.style.height = `calc(100dvh - ${top}px)`;
    };
    fit();
    window.addEventListener('resize', fit);
    return () => window.removeEventListener('resize', fit);
  });
  useEffect(() => setDrawer(false), [params.get('person'), params.get('task')]);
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
    enabled: allowed && connected,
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
  const queryClient = useQueryClient();
  const listQuery = { queue: waiting ? 'ours' : 'all', platform: platform === ALL_PLATFORMS ? undefined : platform, order: 'latest' } as const;
  const listKey = [...key, 'conversations', 'latest', platform, listQuery.queue];
  const listEnabled = allowed && connected && !approvalsOpen && platformSettled;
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
    enabled: allowed && connected,
    refetchInterval: SIDE_REFRESH_MS,
  });
  // A search finds people, those with no conversation yet included; there is no separate people
  // list (the Kişiler page and tab are gone).
  const peopleMode = !!search.trim();
  const people = useInfiniteQuery({
    queryKey: [...key, 'search', search.trim()],
    queryFn: ({ pageParam }) => api.searchPeople(search.trim(), PEOPLE_PAGE, pageParam),
    initialPageParam: 0,
    getNextPageParam: (last, all) => (last.length < PEOPLE_PAGE ? undefined : all.length * PEOPLE_PAGE),
    enabled: allowed && peopleMode,
  });
  const peopleRows = people.data?.pages.flat() ?? [];
  /** A person's link: the person in the inbox, keeping the list where it is. */
  const personLink = (id: string) => {
    const next = new URLSearchParams(listSearch(params));
    next.set('person', id);
    return `/inbox?${next.toString()}`;
  };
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
  const hasSelection = !!conversationId || !!personId || !!taskId || !!recordId;
  // A platform's own list holds its conversations only; what has none stands in the whole list.
  const list = oneList(listed, activityAt, platform === ALL_PLATFORMS ? openRecords(community.data) : []);
  const recordLink = (id: string) => {
    const next = new URLSearchParams(listSearch(params));
    next.set('record', id);
    return `/inbox?${next.toString()}`;
  };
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
  return (
    <div ref={frame} className="flex h-dvh min-h-[30rem] min-w-0 flex-col">
      <TourHere tour="inbox" {...pageShown(rows)} />
      {/* Someone who has not written yet: added by hand, then open like any other person. */}
      <Dialog open={adding} onOpenChange={setAdding}>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>{t('peoplePicker.new.title')}</DialogTitle>
          <NewPerson bare asksConsent onAdded={(person) => { setAdding(false); navigate(personLink(person.id)); }} />
        </DialogContent>
      </Dialog>
      <header className={cn('flex min-h-16 shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-border bg-surface py-2.5 pl-14 pr-4 md:px-6', hasSelection && 'max-lg:hidden')}>
        <PlaceMark />
        <div className="min-w-0 flex-1">
          <h1 className="truncate font-display text-lg font-semibold leading-6">{t('inbox.title')}</h1>
          <PlaceSummary />
        </div>
        <PlaceTrail />
        <div className="ms-2 flex items-center gap-2">
          {manage && <Button asChild variant="outline" className="max-md:hidden"><Link to="/inbox/merges"><GitMerge className="h-4 w-4" aria-hidden="true" />{t('inbox.mergePeople')}</Link></Button>}
          <Button asChild variant="outline"><Link to="/inbox/numbers" aria-label={w.inbox.numbers} title={w.inbox.numbers}><BarChart3 className="h-4 w-4" aria-hidden="true" /></Link></Button>
          <Button asChild variant="outline"><Link to="/inbox/setup" aria-label={w.inbox.setup} title={w.inbox.setup}><Settings className="h-4 w-4" aria-hidden="true" /></Link></Button>
          <AddMenu onPerson={() => setAdding(true)} crisisOpen={!!community.data?.crises.some((c) => !c.closed_at)} />
        </div>
      </header>
      <div
        data-testid="inbox-columns"
        className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-surface lg:grid lg:grid-cols-[20rem_minmax(0,1fr)] lg:grid-rows-1 xl:grid-cols-[23rem_minmax(0,1fr)]"
      >
        <section data-tour="inbox-list" id="inbox-queue-content" aria-label={listTitle} className={cn('min-w-0 flex-col border-b border-border lg:flex lg:min-h-0 lg:overflow-y-auto lg:border-b-0 lg:border-e', hasSelection ? 'hidden' : 'flex min-h-0 flex-1 overflow-y-auto')}>
          <div className="sticky top-0 z-10 border-b border-border bg-surface">
            <div className="flex items-center gap-2 px-4 pb-2.5 pt-3">
              <label data-tour="inbox-search" className="relative min-w-0 flex-1">
                <span className="sr-only">{t('inbox.search')}</span>
                <Search className="pointer-events-none absolute left-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
                <Input className="h-8 rounded-md pl-8" type="search" placeholder={t('inbox.search')} value={search} onChange={(e) => setSearch(e.target.value)} />
              </label>
              {!peopleMode && <PlatformFilter platform={platform} entries={entries} known={known} failed={platforms.isError} onRetry={() => void platforms.refetch()} onChoose={choosePlatform} />}
            </div>
            {peopleMode ? <h2 className="truncate px-4 pb-2 text-xs font-medium">{listTitle}</h2> : (
              <div className="flex gap-4 px-4" role="group" aria-label={listTitle}>
                <h2 className="sr-only">{listTitle}</h2>
                {[
                  { key: 'all', label: t('inbox.queueAll'), on: !waiting && !approvalsOpen, run: () => { setApprovalsOpen(false); setListParam('waiting', null); } },
                  { key: 'waiting', label: t('inbox.waitingOnly'), on: waiting && !approvalsOpen, run: () => { setApprovalsOpen(false); setListParam('waiting', '1'); } },
                  ...(approvals.length > 0 || approvalsOpen ? [{ key: 'approvals', label: t('inbox.public.approvals'), on: approvalsOpen, run: () => setApprovalsOpen(true), count: approvals.length }] : []),
                ].map((tab: { key: string; label: string; on: boolean; run: () => void; count?: number }) => (
                  <button key={tab.key} type="button" aria-label={tab.count ? `${tab.label}: ${tab.count}` : undefined} aria-pressed={tab.on} onClick={tab.run} data-testid={tab.key === 'approvals' ? 'approvals-control' : undefined}
                    className={cn('-mb-px flex h-9 items-center gap-1.5 whitespace-nowrap border-b-2 text-caption font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', tab.on ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground')}>
                    {tab.label}
                    {!!tab.count && <span className="rounded-full bg-warning-subtle px-1.5 text-xs font-medium tabular-nums text-warning">{tab.count}</span>}
                  </button>
                ))}
              </div>
            )}
          </div>
          {approvalsOpen && !peopleMode ? (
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
          ) : peopleMode ? (
            <QueryState query={people}>
              {peopleRows.map((person) => (
                <Link
                  key={person.id}
                  data-testid="person-row"
                  aria-current={personId === person.id ? 'page' : undefined}
                  className={cn(
                    'border-b border-border/60 px-3 py-2.5 text-sm focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
                    personId === person.id ? 'bg-primary-50 shadow-[inset_3px_0_0_var(--primary)] dark:bg-primary-950/50' : 'hover:bg-surface-muted',
                  )}
                  to={personLink(person.id)}
                >
                  <span className="font-medium">{personName(t, person)}</span>
                  {person.company && <span className="block text-xs text-muted-foreground">{person.company}</span>}
                </Link>
              ))}
              {people.data && peopleRows.length === 0 && (
                <div className="space-y-3 p-3">
                  <p className="text-sm text-muted-foreground">{t('people.noMatch')}</p>
                  <Button size="sm" variant="outline" onClick={() => setSearch('')}>{t('people.clearSearch')}</Button>
                </div>
              )}
              {people.hasNextPage && (
                <Button variant="ghost" className="m-2" loading={people.isFetchingNextPage} onClick={() => void people.fetchNextPage()}>
                  {t('inbox.more')}
                </Button>
              )}
            </QueryState>
          ) : (
            <QueryState query={connected ? rows : community}>
              {list.map((entry) => 'record' in entry
                ? <RecordLink key={entry.record.id} row={entry.record} selected={recordId === entry.record.id || (!!conversationId && conversationId === entry.record.conversation_id)}
                    to={entry.record.kind === 'case' && entry.record.conversation_id ? `/inbox/${encodeURIComponent(entry.record.conversation_id)}${listSearch(params)}` : recordLink(entry.record.id)} />
                : <ConversationLink key={entry.conversation.id} row={entry.conversation} showPlatform={platform === ALL_PLATFORMS} complaint={complaints.has(entry.conversation.id)} />)}
              {!connected && connect && <Button asChild size="sm" variant="outline" className="m-3"><Link to={connectForModule('inbox')}>{t('inbox.connectPlatform')}</Link></Button>}
              {rows.data && list.length === 0 && (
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
                      {connect && !known.length && <Button asChild size="sm" variant="outline"><Link to={connectForModule('inbox')}>{t('inbox.connectPlatform')}</Link></Button>}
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
        ) : recordId ? <RecordPane key={recordId} id={recordId} data={community.data} /> : (
          <>
            <section className={cn(conversationClass, !hasSelection && 'hidden lg:flex')} aria-label={t('inbox.thread')}>
              <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border px-4 py-2.5 sm:px-6">
                <h2 className="min-w-0 flex-1 truncate font-display text-lg font-medium leading-7">
                  {selectedPerson.data
                    ? personName(t, selectedPerson.data.person, selectedPerson.data.identities)
                    : t('inbox.thread')}
                </h2>
                {hasSelection && (
                  <Button size="sm" variant="ghost" aria-expanded={drawer} aria-haspopup="dialog" onClick={() => setDrawer((open) => !open)}>
                    <PanelRight className="h-4 w-4" aria-hidden="true" />
                    {t('inbox.journey')}
                  </Button>
                )}
              </div>
              <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-4 sm:px-6">
              {!selectedPerson.data ? (
                <div className="flex min-h-72 flex-1 flex-col items-center justify-center text-center">
                  <p className="max-w-sm text-sm leading-6 text-muted-foreground">{t('inbox.ux.chooseHint')}</p>
                </div>
              ) : <p className="text-sm text-muted-foreground">{t('inbox.choose')}</p>}
              {selectedPerson.data && !selectedPerson.data.person.erased_at && !selectedPerson.data.person.merged_into &&
                <PersonMessage key={`message:${selectedPerson.data.person.id}`} data={selectedPerson.data} />}
              {personId && (
                <QueryState query={selectedPerson}>
                  {selectedPerson.data?.conversations.map((row) => (
                    <ConversationLink key={row.id} row={row} showPlatform />
                  ))}
                  {selectedPerson.data?.conversations.length === 0 && <p>{t('inbox.noConversations')}</p>}
                </QueryState>
              )}
              {taskId && (
                <QueryState query={tasks}>
                  {tasks.data && !task && <p>{t('inbox.taskNotFound')}</p>}
                </QueryState>
              )}
              </div>
            </section>
            <InboxDrawer open={drawer && hasSelection} onOpenChange={setDrawer} title={t('inbox.journey')}>
              {journeyId ? (
                <InboxJourneyPanel key={journeyId} journeyId={journeyId} personId={selectedPerson.data?.person.id} />
              ) : (
                <p className="text-sm leading-6 text-muted-foreground">{t('inbox.noJourney')}</p>
              )}
              {selectedPerson.data && !selectedPerson.data.person.erased_at && !selectedPerson.data.person.merged_into && (
                <div className="space-y-4 border-t border-border pt-5">
                  <Disclosure key={selectedPerson.data.person.id} title={t('inbox.compliance.title')}><InboxCompliance personId={selectedPerson.data.person.id} /></Disclosure>
                  <InboxErasure key={`erase:${selectedPerson.data.person.id}`} personId={selectedPerson.data.person.id} />
                </div>
              )}
            </InboxDrawer>
          </>
        )}
      </div>
    </div>
  );
}
