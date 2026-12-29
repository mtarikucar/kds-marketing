import { useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { ArrowLeft, Flame, MessageSquareWarning, MessagesSquare, Plus, Smartphone, UserPlus } from 'lucide-react';
import type { CommunityOut, CommunityRecord, RecordKind } from '@/api/community';
import type { InboxConversationRow } from '@/api/types';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, cn, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui';
import { conversationClass, Deadline, InboxTime } from '../InboxShared';
import { CaseCard, NewCase, OutsideCard } from '../replies/Cases';
import { CrisisCard, NewCrisis } from '../replies/Crisis';
import { HandCard, NewHand } from '../replies/Hands';
import { useCommunity } from '../replies/shared';
import { useWords } from '../replies/words';

const ICONS: Record<RecordKind, typeof Flame> = { case: MessageSquareWarning, crisis: Flame, hand: Smartphone, outside: MessagesSquare };

const everyRecord = (data: CommunityOut | undefined): CommunityRecord[] =>
  data ? [...data.crises, ...data.cases, ...data.outside, ...data.hands] : [];

export const findRecord = (data: CommunityOut | undefined, id: string) => everyRecord(data).find((r) => r.id === id);

/** The conversations with an open complaint. */
export const complaintsByConversation = (data: CommunityOut | undefined) =>
  new Map((data?.cases ?? []).filter((c) => !c.closed_at && c.conversation_id).map((c) => [c.conversation_id!, c]));

export type ListRow = { conversation: InboxConversationRow } | { record: CommunityRecord };

/**
 * The inbox's one list: the conversations in their own order, and among them, by when it was
 * opened, whatever waits without one on the page: a crisis (always first), a complaint heard
 * elsewhere, a comment on another site, a job for the phone. One older than the conversations read
 * so far stands after them, so nothing that waits is out of the list.
 */
export function oneList(conversations: InboxConversationRow[], at: (row: InboxConversationRow) => string, records: CommunityRecord[]): ListRow[] {
  const shown = new Set(conversations.map((c) => c.id));
  const loose = records.filter((r) => !r.closed_at && !(r.kind === 'case' && r.conversation_id && shown.has(r.conversation_id)));
  const time = (iso: string) => new Date(iso).getTime();
  const rest = loose.filter((r) => r.kind !== 'crisis').sort((a, b) => time(b.opened_at) - time(a.opened_at));
  const rows: ListRow[] = loose.filter((r) => r.kind === 'crisis').map((record) => ({ record }));
  for (const conversation of conversations) {
    while (rest.length && time(rest[0].opened_at) > time(at(conversation))) rows.push({ record: rest.shift()! });
    rows.push({ conversation });
  }
  return [...rows, ...rest.map((record) => ({ record }))];
}

export const openRecords = (data: CommunityOut | undefined) => everyRecord(data).filter((r) => !r.closed_at);

/** A record as a row of the list, built like a conversation's. */
export function RecordLink({ row, to, selected }: { row: CommunityRecord; to: string; selected: boolean }) {
  const w = useWords();
  const Icon = ICONS[row.kind];
  return (
    <Link
      to={to}
      aria-current={selected ? 'page' : undefined}
      data-testid="record-row"
      className={cn(
        'grid min-w-0 grid-cols-[2.25rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-0.5 border-b border-border px-4 py-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
        selected ? 'bg-[color-mix(in_srgb,var(--primary)_8%,var(--surface))]' : 'hover:bg-surface-muted',
      )}
    >
      <span className={cn('row-span-2 flex h-9 w-9 items-center justify-center self-start rounded-full', row.kind === 'crisis' ? 'bg-danger-subtle text-danger' : 'bg-warning-subtle text-warning')} aria-hidden="true"><Icon className="h-4 w-4" /></span>
      <span className="truncate font-semibold">{w.inbox.kinds[row.kind]}</span>
      <span className="text-xs text-muted-foreground"><InboxTime at={row.opened_at} /></span>
      <span className="col-start-2 col-end-4 truncate text-caption">{row.data.title}</span>
      {row.kind === 'case' && row.due_at && !row.data.replied_at && <span className="col-start-2 col-end-4 pt-0.5 text-xs"><Deadline at={row.due_at} /></span>}
    </Link>
  );
}

/** A record without a conversation, open where a conversation would be. */
export function RecordPane({ id, community }: { id: string; community: ReturnType<typeof useCommunity> }) {
  const w = useWords();
  const data = community.data;
  const params = new URLSearchParams(useLocation().search);
  params.delete('record');
  const row = findRecord(data, id);
  const back = params.toString();
  return (
    <section className={conversationClass} aria-label={row ? w.inbox.kinds[row.kind] : data && w.inbox.gone}>
      <header className="flex min-h-14 shrink-0 items-center gap-3 border-b border-border px-4 py-2 sm:px-6 max-lg:pl-2">
        <Link to={`/inbox${back && `?${back}`}`} aria-label={w.close} className="relative z-30 flex h-11 w-11 shrink-0 items-center justify-center rounded-md bg-surface lg:hidden"><ArrowLeft className="h-5 w-5" aria-hidden="true" /></Link>
        <h2 className="min-w-0 flex-1 truncate text-base font-semibold leading-6">{row && w.inbox.kinds[row.kind]}</h2>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto sm:px-2">
        <QueryState query={community} />
        {!row ? data && <p className="p-4 text-sm text-muted-foreground">{w.inbox.gone}</p>
          : row.kind === 'crisis' ? <CrisisCard row={row} data={data!} />
          : row.kind === 'case' ? <CaseCard row={row} />
          : row.kind === 'hand' ? <HandCard row={row} />
          : <OutsideCard row={row} />}
      </div>
    </section>
  );
}

/** The open complaint of a conversation, over its messages: who has it and its next step. */
export function ConversationCase({ id }: { id: string }) {
  const w = useWords();
  const row = complaintsByConversation(useCommunity().data).get(id);
  if (!row) return null;
  return <section aria-label={w.inbox.kinds.case} className="shrink-0 border-b border-border bg-warning-subtle/40 sm:px-2"><CaseCard row={row} inThread /></section>;
}

/** The mark of an open complaint on its conversation's row. */
export function ComplaintMark() {
  const w = useWords();
  return <Badge size="sm" tone="warning" data-testid="mark-complaint">{w.inbox.kinds.case}</Badge>;
}

/** What a person adds by hand: someone who has not written yet, or what happened outside Jeeta. */
export function AddMenu({ onPerson, crisisOpen }: { onPerson: () => void; crisisOpen: boolean }) {
  const w = useWords();
  const [adding, setAdding] = useState<'case' | 'hand' | 'crisis' | null>(null);
  const close = () => setAdding(null);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild><Button><Plus aria-hidden="true" className="h-4 w-4" />{w.inbox.add}</Button></DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem className="gap-2" onSelect={onPerson}><UserPlus className="h-4 w-4" aria-hidden="true" />{w.inbox.person}</DropdownMenuItem>
          <DropdownMenuItem className="gap-2" onSelect={() => setAdding('case')}><ICONS.case className="h-4 w-4" aria-hidden="true" />{w.inbox.complaint}</DropdownMenuItem>
          <DropdownMenuItem className="gap-2" onSelect={() => setAdding('hand')}><ICONS.hand className="h-4 w-4" aria-hidden="true" />{w.inbox.hand}</DropdownMenuItem>
          {!crisisOpen && <DropdownMenuItem className="gap-2" onSelect={() => setAdding('crisis')}><ICONS.crisis className="h-4 w-4" aria-hidden="true" />{w.crisis.open}</DropdownMenuItem>}
        </DropdownMenuContent>
      </DropdownMenu>
      {adding === 'case' && <NewCase onClose={close} />}
      {adding === 'hand' && <NewHand onClose={close} />}
      {adding === 'crisis' && <NewCrisis onClose={close} />}
    </>
  );
}
