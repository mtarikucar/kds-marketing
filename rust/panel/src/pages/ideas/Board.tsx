import { useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Check, Copy, ExternalLink, Pencil, Plus, X } from 'lucide-react';
import { decideBoard, getBoard, putBoard, type BoardItem, type BoardKind, type Phase, type ProfilePart } from '@/api/board';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, cn, IconButton, toast, type BadgeProps } from '@/components/ui';
import { copyText } from '@/lib/clipboard';
import { countWords, moneyWords, spanWords } from '@/pages/results/words';
import { ReasonDialog } from './ReasonDialog';
import { RecordSheet } from './RecordSheet';
import { boardWords } from './words';

export const BOARD_TABS = ['campaigns', 'research', 'profile', 'writing'] as const;
export type BoardTab = (typeof BOARD_TABS)[number];
const KINDS_OF: Record<BoardTab, BoardKind[]> = {
  campaigns: ['campaign', 'series'], research: ['rival', 'trend', 'search_word', 'tag_set', 'example'], profile: ['profile'], writing: ['writing', 'proof'],
};
const TONE: Record<string, BadgeProps['tone']> = { do: 'success', skip: 'neutral', given: 'success', asked: 'warning', none: 'danger' };

export function useBoard() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['board', workspaceId], queryFn: () => getBoard(), enabled: !!workspaceId, refetchInterval: 30_000 });
}
const partsOf = (r: BoardItem) => (r.data.parts ?? {}) as Record<string, ProfilePart>;

/** What waits for a person on each tab: an answer, or a profile part to change on the phone. */
export function boardWaits(records: BoardItem[]): Record<BoardTab, number> {
  const count = (tab: BoardTab) => records.filter((r) => KINDS_OF[tab].includes(r.kind)).reduce((n, r) => n + (r.state === 'waiting' ? 1 : 0) + (r.due ?? []).filter((d) => d.state === 'change').length, 0);
  return { campaigns: count('campaigns'), research: count('research'), profile: count('profile'), writing: count('writing') };
}

const isAddress = (v: string) => /^https?:\/\/\S+$/.test(v);
function Address({ to }: { to: string }) {
  return <a href={to} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 text-primary hover:underline">{to.replace(/^https?:\/\/(www\.)?/, '').slice(0, 48)}<ExternalLink aria-hidden="true" className="h-3 w-3" /></a>;
}

function Value({ v }: { v: unknown }) {
  if (Array.isArray(v)) {
    return <span className="flex flex-wrap gap-1.5">{v.map((x) => (isAddress(String(x)) ? <Address key={String(x)} to={String(x)} /> : <span key={String(x)} className="rounded bg-surface-muted px-1.5 py-0.5">{String(x)}</span>))}</span>;
  }
  const s = String(v);
  return isAddress(s) ? <Address to={s} /> : <>{s}</>;
}

function Fields({ record, skip }: { record: BoardItem; skip: string[] }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const rows = Object.entries(w.fields[record.kind]).filter(([k]) => record.data[k] != null && !skip.includes(k));
  if (rows.length === 0) return null;
  return (
    <dl className="flex flex-col gap-2 text-sm">
      {rows.map(([k, label]) => (
        <div key={k}>
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="whitespace-pre-line [overflow-wrap:anywhere]"><Value v={w.choices[String(record.data[k])] && record.kind === 'writing' ? w.choices[String(record.data[k])] : record.data[k]} /></dd>
        </div>
      ))}
    </dl>
  );
}

/** What came of a campaign or a series, with the parts of a launch no idea is planned for. */
function Progress({ record }: { record: BoardItem }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const p = record.progress;
  if (!p) return null;
  const phases: Phase[] = record.kind !== 'campaign' ? [] : record.data.type === 'launch' ? ['before', 'during', 'after'] : ['during'];
  const n = (v: number) => countWords(v, i18n.language);
  const numbers = [
    [p.ideas, w.ideas], [p.published, w.published], [p.measured.reach ?? 0, w.reach], [p.orders, w.orders],
  ].filter(([v], i) => i < 2 || (v as number) > 0) as [number, string][];
  return (
    <div className="flex flex-col gap-2">
      {phases.length > 0 && (
        <ol className="flex gap-1 text-xs">
          {phases.map((ph) => {
            const missing = p.missing.includes(ph);
            return (
              <li key={ph} className="min-w-0 flex-1">
                <span aria-hidden="true" className={cn('block h-1 rounded-full', missing ? 'bg-border' : 'bg-primary')} />
                <span className={cn('mt-1 flex items-center gap-1', missing && 'text-muted-foreground')}>{!missing && <Check aria-hidden="true" className="h-3 w-3 text-success" />}{w.phases[ph]}</span>
              </li>
            );
          })}
        </ol>
      )}
      <p className="flex flex-wrap gap-x-4 text-xs text-muted-foreground">
        {numbers.map(([v, label]) => <span key={label}><strong className="text-sm tabular-nums text-foreground">{n(v)}</strong> {label}</span>)}
        {Object.entries(p.sold).map(([currency, minor]) => <strong key={currency} className="text-sm tabular-nums text-foreground">{moneyWords(minor, currency, i18n.language)}</strong>)}
      </p>
    </div>
  );
}

function useDecide(record: BoardItem) {
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  return useMutation({
    mutationFn: (to: { state: 'active' | 'closed'; reason?: string }) => decideBoard(record.id, to.state, to.reason),
    onSuccess: () => client.invalidateQueries({ queryKey: ['board', workspaceId] }),
  });
}

function RecordCard({ record, canWork, onEdit }: { record: BoardItem; canWork: boolean; onEdit: () => void }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const decide = useDecide(record);
  const [asking, setAsking] = useState(false);
  const { data, kind } = record;
  const waiting = record.state === 'waiting';
  const badge = kind === 'trend' ? data.decision ?? 'undecided' : kind === 'campaign' || kind === 'proof' ? data.type : undefined;
  const offer = [data.discount != null && `%${String(data.discount)} ${w.off}`, data.code, data.budget].filter(Boolean).map(String);
  // Shown on the card's own lines, not among its fields.
  const skip = ['decision', 'type', 'from', 'to', 'permission', ...(kind === 'campaign' ? ['discount', 'code', 'budget'] : [])];
  return (
    <li className="flex flex-col rounded-lg border border-border bg-surface shadow-xs">
      <div className="flex flex-1 flex-col gap-3 p-4">
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            {/* The writing rules are one record under their own heading. */}
            {kind !== 'writing' && <p className="font-medium [overflow-wrap:anywhere]">{record.title}</p>}
            {kind === 'writing' && <Fields record={record} skip={[]} />}
            {kind === 'campaign' && <p className="text-xs text-muted-foreground">{spanWords(String(data.from), String(data.to), i18n.language)}</p>}
          </div>
          {badge != null && <Badge tone={badge === 'undecided' ? 'warning' : TONE[String(badge)] ?? 'neutral'}>{badge === 'undecided' ? w.undecided : w.choices[String(badge)] ?? String(badge)}</Badge>}
          {kind === 'proof' && <Badge tone={TONE[String(data.permission)]}>{w.choices[String(data.permission)]}</Badge>}
          {canWork && (
            <>
              <IconButton size="sm" variant="ghost" aria-label={`${w.edit}: ${kind === 'writing' ? w.kinds.writing : record.title}`} onClick={onEdit}><Pencil className="h-4 w-4" /></IconButton>
              {!waiting && kind !== 'writing' && <IconButton size="sm" variant="ghost" aria-label={`${w.close}: ${record.title}`} onClick={() => setAsking(true)}><X className="h-4 w-4" /></IconButton>}
            </>
          )}
        </div>
        {kind === 'campaign' && offer.length > 0 && <p className="flex flex-wrap gap-1.5">{offer.map((o) => <Badge key={o} tone="primary">{o}</Badge>)}</p>}
        {kind !== 'writing' && <Fields record={record} skip={skip} />}
        <Progress record={record} />
        <ErrorCallout error={decide.error} />
      </div>
      {waiting && (
        <div className="flex min-h-12 flex-wrap items-center gap-1 rounded-b-lg border-t border-warning/20 bg-warning-subtle px-4 py-2">
          <span className="me-auto text-xs font-medium text-warning">{kind === 'campaign' ? w.waits : w.suggested}</span>
          {canWork && <Button size="sm" variant="ghost" disabled={decide.isPending} onClick={() => setAsking(true)}>{w.decline}</Button>}
          {canWork && <Button size="sm" variant="outline" loading={decide.isPending} onClick={() => decide.mutate({ state: 'active' })}>{w.agree}</Button>}
        </div>
      )}
      {asking && <ReasonDialog title={record.title} action={waiting ? w.decline : w.close} onClose={() => setAsking(false)} onSend={(reason) => decide.mutate({ state: 'closed', reason })} />}
    </li>
  );
}

function Part({ record, name, part, canWork }: { record: BoardItem; name: string; part: ProfilePart; canWork: boolean }) {
  const { t, i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  const due = record.due?.find((d) => d.part === name)?.state;
  const done = useMutation({
    mutationFn: () => putBoard({ id: record.id, data: { parts: { [name]: { done: true } } } }),
    onSuccess: () => client.invalidateQueries({ queryKey: ['board', workspaceId] }),
  });
  const copy = async () => {
    if (await copyText(part.want ?? '')) toast.success(t('common.copied'));
    else toast.error(t('common.copyFailed'));
  };
  return (
    <li className="grid gap-x-4 gap-y-2 border-t border-border py-3 first:border-t-0 sm:grid-cols-[9rem_minmax(0,1fr)_auto]">
      <p className="text-sm font-medium">{w.parts[name] ?? name}</p>
      <div className="min-w-0 text-sm">
        {due === 'change' && part.now && <p className="whitespace-pre-line text-muted-foreground line-through [overflow-wrap:anywhere]"><span className="sr-only">{w.now}: </span>{part.now}</p>}
        <p className="whitespace-pre-line [overflow-wrap:anywhere]">{due && <span className="sr-only">{w.want}: </span>}{(due ? part.want : part.now ?? part.want) || '—'}</p>
        {name === 'name' && record.findings?.includes('name_without_search_word') && <p className="mt-1 text-xs text-warning">{w.noWord}</p>}
        <ErrorCallout error={done.error} />
      </div>
      <div className="flex items-start gap-1">
        {due === 'change' ? (
          <>
            <Button size="sm" variant="ghost" onClick={() => void copy()}><Copy aria-hidden="true" className="h-4 w-4" />{t('common.copy')}</Button>
            {canWork && <Button size="sm" variant="outline" loading={done.isPending} onClick={() => done.mutate()}>{w.done}</Button>}
          </>
        ) : <Badge tone={due === 'check' ? 'info' : 'success'}>{due === 'check' ? w.check : w.good}</Badge>}
      </div>
    </li>
  );
}

function Profile({ record, canWork }: { record: BoardItem; canWork: boolean }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const parts = partsOf(record);
  const names = Object.keys(w.parts).filter((k) => parts[k]);
  return (
    <section className="rounded-lg border border-border bg-surface px-4 shadow-xs">
      <h2 className="border-b border-border py-3 text-sm font-semibold">{record.title}</h2>
      <ul>{names.map((k) => <Part key={k} record={record} name={k} part={parts[k]!} canWork={canWork} />)}</ul>
    </section>
  );
}

function Kind({ kind, records, canWork, onOpen }: { kind: BoardKind; records: BoardItem[]; canWork: boolean; onOpen: (record?: BoardItem) => void }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const add: ReactNode = canWork && !(kind === 'writing' && records.length > 0) && <Button size="sm" variant="outline" onClick={() => onOpen()}><Plus aria-hidden="true" className="h-4 w-4" />{w.add[kind]}</Button>;
  return (
    <section aria-label={w.kinds[kind]} className="flex flex-col gap-3">
      <div className="flex min-h-9 items-center gap-2">
        <h2 className="text-sm font-semibold">{w.kinds[kind]}</h2>
        {records.length > 1 && <span className="rounded-full bg-surface-muted px-2 text-xs font-medium leading-5 text-muted-foreground">{records.length}</span>}
        <span className="ms-auto">{add}</span>
      </div>
      {records.length === 0 ? <p className="rounded-lg border border-dashed border-border px-4 py-5 text-sm text-muted-foreground">{w.none[kind]}</p> : (
        <ul className={cn('grid gap-3', kind !== 'writing' && 'sm:grid-cols-2 xl:grid-cols-3')}>
          {records.map((r) => <RecordCard key={r.id} record={r} canWork={canWork} onEdit={() => onOpen(r)} />)}
        </ul>
      )}
    </section>
  );
}

export function BoardSection({ tab, canWork }: { tab: BoardTab; canWork: boolean }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const board = useBoard();
  const [open, setOpen] = useState<{ kind: BoardKind; record?: BoardItem } | null>(null);
  const all = board.data?.records ?? [];
  // What waits for an answer stands first.
  const of = (kind: BoardKind) => all.filter((r) => r.kind === kind).sort((a, b) => Number(b.state === 'waiting') - Number(a.state === 'waiting'));
  return (
    <QueryState query={board}>
      {tab === 'profile' ? (
        <div className="flex max-w-4xl flex-col gap-4">
          {of('profile').length === 0 ? <p className="rounded-lg border border-dashed border-border px-4 py-5 text-sm text-muted-foreground">{w.none.profile}</p> : of('profile').map((r) => <Profile key={r.id} record={r} canWork={canWork} />)}
        </div>
      ) : (
        <div className="flex flex-col gap-8">
          {KINDS_OF[tab].map((kind) => <Kind key={kind} kind={kind} records={of(kind)} canWork={canWork} onOpen={(record) => setOpen({ kind, record })} />)}
        </div>
      )}
      {open && <RecordSheet kind={open.kind} record={open.record} onClose={() => setOpen(null)} />}
    </QueryState>
  );
}
