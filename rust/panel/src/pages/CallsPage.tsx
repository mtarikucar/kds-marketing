import { useEffect, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowDownLeft, ArrowUpRight, Phone } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate } from 'react-router-dom';
import { isApiError } from '@/api/client';
import {
  CALL_PURPOSES,
  REFUSAL_REASONS,
  getCallPolicy,
  listCallWorkers,
  listCalls,
  placeCall,
  type CallPurpose,
  type CallView,
  type RefusalReason,
} from '@/api/calls';
import { OWN_PHONE, VOICE_BRIDGE, type LineOut } from '@/api/callLine';
import { stops } from '@/api/readiness';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import {
  Badge,
  Button,
  Callout,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  EmptyState,
  Field,
  Input,
  PageHeader,
  TBody,
  TD,
  TH,
  THead,
  TR,
  Table,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  toast,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { can } from '@/lib/roles';
import { CallsPolicy } from './CallsPolicy';
import { CallClosed, useCallCheck } from './calls/CallCheck';
import { callFailure } from './calls/callFailure';
import { CallsBoardView } from './calls/CallsBoard';
import { CallsDesk, POLICY_KEY } from './calls/CallsDesk';
import { CallsInbound } from './calls/CallsInbound';
import { CallsQueues, WORKERS_KEY } from './calls/CallsQueues';
import { LineLights } from './calls/LineLights';
import { LineSetup } from './calls/LineSetup';
import { needsLine, ownLine, useCallLine } from './calls/useCallLine';
import { NewPerson } from './people/PeoplePicker';
import { PersonSearch } from './people/PersonSearch';
import { repLine } from './calls/repLine';
import { selectClass } from './InboxShared';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { plain } from '@/lib/search';

export const CALLS_KEY = ['calls'] as const;
type CallQueue = 'all' | 'open' | 'unrecorded';
const CALLS_PER_PAGE = 10;

/** A missing outcome is work only after the line has ended, never during a live call. */
function inQueue(call: CallView, queue: CallQueue): boolean {
  if (queue === 'open') return call.state !== 'ended';
  if (queue === 'unrecorded') return call.state === 'ended' && call.outcome === null;
  return true;
}

/** `m:ss` of a duration in seconds, or a dash. */
export function duration(seconds: number | null): string {
  if (seconds === null) return '—';
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** The refusal a placed call met, when the server refused it with a known reason. */
function refusalOf(err: unknown): RefusalReason | null {
  if (!isApiError(err) || err.code !== 'CONFLICT') return null;
  const reason = err.details.reason;
  return typeof reason === 'string' && (REFUSAL_REASONS as readonly string[]).includes(reason)
    ? (reason as RefusalReason)
    : null;
}

/** "Place a call": through the line the workspace has, or by hand with the caller's own phone. */
function PlaceCallDialog({ open, onOpenChange, out }: { open: boolean; onOpenChange: (open: boolean) => void; out: LineOut | undefined }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [target, setTarget] = useState('');
  const [person, setPerson] = useState<{ id: string; name: string } | null>(null);
  const [lineId, setLineId] = useState('');
  const usable = (out?.lines ?? []).filter((l) => l.kind !== VOICE_BRIDGE && l.ready);
  const line = usable.find((l) => l.capability_id === lineId) ?? usable.find((l) => l.capability_id === out?.line);
  const byHand = line?.kind === OWN_PHONE;
  const own = ownLine(out);
  const blocked = out !== undefined && own !== undefined && !line ? own : out && line && out.checks.some((c) => c.key !== 'phone' && stops(c)) ? line : null;
  const [typed, setTyped] = useState<string | null>(null);
  const [purpose, setPurpose] = useState<CallPurpose>('service');
  const check = useCallCheck({ personId: person?.id, phone: target, lineId: usable.length > 1 ? line?.capability_id : undefined }, open && !blocked);
  const [scenario, setScenario] = useState('');
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy, enabled: open });
  const workers = useQuery({ queryKey: WORKERS_KEY, queryFn: listCallWorkers, enabled: open });
  // The caller's own line is already there; what they type replaces it.
  const extension = typed ?? workers.data?.find((w) => w.own)?.extension ?? '';
  const scenarios = (policy.data?.desk.scenarios ?? []).filter((s) => s.active && (!s.purpose || s.purpose === purpose));
  const chosen = scenarios.some((s) => s.key === scenario) ? scenario : '';
  const place = useMutation({
    mutationFn: (to?: string) => {
      const value = to ?? person?.id ?? target.trim();
      const byId = /^[0-9a-f-]{36}$/i.test(value);
      return placeCall({
        ...(byId ? { person_id: value } : { phone: value }),
        purpose,
        mode: 'human',
        ...(byHand ? {} : { rep_extension: repLine(extension) }),
        ...(line && usable.length > 1 ? { capability_id: line.capability_id } : {}),
        ...(chosen ? { scenario: chosen } : {}),
      });
    },
    onSuccess: async (out) => {
      if (out.dial) {
        // The call waits for the person to dial it: its own page has the number and the outcome.
        onOpenChange(false);
        navigate(`/calls/${encodeURIComponent(out.call.id)}`);
        return;
      }
      // A call the line refused comes back already over: the dialog stays, saying why.
      if (!callFailure(t, out.call)) {
        toast.success(t(out.call.pbx_unique_id ? 'calls.place.pickedUp' : 'calls.place.placed'));
        onOpenChange(false);
      }
      await queryClient.invalidateQueries({ queryKey: CALLS_KEY });
    },
    onError: async () => {
      await queryClient.invalidateQueries({ queryKey: CALLS_KEY });
    },
  });
  const refusal = refusalOf(place.error);
  const unknown = isApiError(place.error) && place.error.code === 'NOT_FOUND' && !/[a-z]/i.test(target);
  const stranger = !person && (check.stranger || unknown);
  const failure = place.data ? callFailure(t, place.data.call) : null;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!place.isPending && !stranger && !check.closed(purpose)) place.mutate(undefined);
  };
  return (
    <Dialog open={open} onOpenChange={(value) => { if (!place.isPending) onOpenChange(value); }}>
      <DialogContent dismissible={!place.isPending}>
        <DialogHeader>
          <DialogTitle>{t('calls.place.title')}</DialogTitle>
          {!byHand && !blocked && <DialogDescription>{t('calls.place.description')}</DialogDescription>}
        </DialogHeader>
        {blocked && out ? <LineLights out={out} line={blocked} onlyBlocking /> : <form className="flex flex-col gap-4" onSubmit={submit} noValidate>
          <PersonSearch
            label={t('calls.place.target')}
            hint={t('calls.place.targetHint')}
            value={target}
            picked={person}
            onType={(value) => { setTarget(value); setPerson(null); place.reset(); }}
            onPick={(p) => { setPerson(p); setTarget(p.name); place.reset(); }}
          />
          {usable.length > 1 && (
            <Field label={t('calls.place.line')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={line?.capability_id ?? ''} onChange={(e) => setLineId(e.target.value)}>
                  {usable.map((l) => <option key={l.capability_id} value={l.capability_id}>{l.number ? `${l.name} · ${l.number}` : l.name}</option>)}
                </select>
              )}
            </Field>
          )}
          {!byHand && <Field label={t('calls.place.extension')} hint={t('calls.place.extensionHint')}>
            {(ids) => (
              <Input
                id={ids.id}
                aria-describedby={ids.describedBy}
                inputMode="numeric"
                value={extension}
                onChange={(e) => setTyped(e.target.value)}
                required
              />
            )}
          </Field>}
          {check.shut ? <CallClosed check={check.shut} /> : <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 text-sm font-medium">{t('calls.place.purpose')}</legend>
            {CALL_PURPOSES.map((p) => { const closed = check.closed(p); return (
              <label key={p} className={`flex items-start gap-3 border-l-2 px-3 py-3 text-sm ${closed ? 'text-muted-foreground' : 'cursor-pointer'} ${purpose === p && !closed ? 'border-brand-accent bg-surface-muted' : 'border-transparent'}`}>
                <input
                  type="radio"
                  className="mt-1 accent-primary"
                  name="purpose"
                  value={p}
                  checked={purpose === p && !closed}
                  disabled={!!closed}
                  onChange={() => setPurpose(p)}
                />
                <span>
                  <span className="font-medium">{t(`calls.purposes.${p}`)}</span>
                  {closed ? <CallClosed check={closed} /> : <span className="block text-caption text-muted-foreground">{t(`calls.purposeHints.${p}`)}</span>}
                </span>
              </label>
            ); })}
          </fieldset>}
          {scenarios.length > 0 && (
            <Field label={t('calls.desk.scenario')}>
              {(ids) => (
                <select id={ids.id} className={selectClass} value={chosen} onChange={(e) => setScenario(e.target.value)}>
                  <option value="">{t('calls.desk.noScenario')}</option>
                  {scenarios.map((s) => (
                    <option key={s.key} value={s.key}>{s.name}</option>
                  ))}
                </select>
              )}
            </Field>
          )}
          {failure && <Callout tone="warning">{t('calls.place.failed', { reason: failure })}</Callout>}
          {stranger && (
            <div className="flex flex-col gap-3 rounded-lg border border-border p-4">
              <p className="text-sm font-medium">{t('calls.place.stranger')}</p>
              <NewPerson bare asksConsent phone={target.trim()} onAdded={(p) => { setPerson({ id: p.id, name: p.display_name }); setTarget(p.display_name); place.mutate(p.id); }} />
            </div>
          )}
          {place.error && !stranger && (
            <Callout tone="warning">
              {refusal
                ? t('calls.place.refused', { reason: t(`calls.refusals.${refusal}`) })
                : errorMessage(t, place.error)}
            </Callout>
          )}
          <DialogFooter>
            <Button type="button" variant="outline" disabled={place.isPending} onClick={() => onOpenChange(false)}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" loading={place.isPending} disabled={!target.trim() || stranger || !!check.closed(purpose) || (!byHand && !repLine(extension))}>
              {t(place.isPending && !byHand ? 'calls.place.ringing' : 'calls.place.submit')}
            </Button>
          </DialogFooter>
        </form>}
      </DialogContent>
    </Dialog>
  );
}

function CallRow({ call, canManage }: { call: CallView; canManage: boolean }) {
  const { t } = useTranslation();
  const unrecorded = inQueue(call, 'unrecorded');
  return (
    <TR className="hover:bg-surface-muted">
      <TD className="whitespace-nowrap">
        <Link to={`/calls/${encodeURIComponent(call.id)}`} className="rounded-sm font-medium text-foreground underline-offset-4 hover:text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          {formatDateTime(call.started_at)}
        </Link>
        <div className="mt-2">
          <Button asChild size="sm" variant={unrecorded && canManage ? 'outline' : 'ghost'} className="h-7 px-2">
            <Link to={`/calls/${encodeURIComponent(call.id)}`}>
              {unrecorded && canManage
                ? t('calls.workbench.recordOutcome')
                : t('calls.workbench.openCall')}
            </Link>
          </Button>
        </div>
      </TD>
      <TD><span className="inline-flex items-center gap-2 text-muted-foreground">{call.direction === 'inbound' ? <ArrowDownLeft className="h-4 w-4" aria-hidden="true" /> : <ArrowUpRight className="h-4 w-4" aria-hidden="true" />}{t(`calls.directions.${call.direction}`)}</span></TD>
      <TD className="min-w-[12rem] max-w-xs" data-masked-number="">
        <span className="whitespace-nowrap font-medium tabular-nums">{call.counterpart}</span>
        {call.summary && <p className="mt-1 line-clamp-2 text-caption leading-5 text-muted-foreground" title={call.summary}>{call.summary}</p>}
      </TD>
      <TD>{t(`calls.purposes.${call.purpose}`)}</TD>
      <TD>
        <Badge size="sm" tone={call.state === 'ended' ? 'neutral' : 'primary'}>
          {t(`calls.states.${call.state}`)}
        </Badge>
      </TD>
      <TD className="whitespace-nowrap tabular-nums">{duration(call.duration_s)}</TD>
      <TD>{call.outcome ? t(`calls.outcomes.${call.outcome}`) : unrecorded ? <span className="text-warning">{t('calls.workbench.outcomeMissing')}</span> : '—'}</TD>
      <TD>{call.mode.kind === 'human' ? (call.mode.rep_extension ? t('calls.modes.human', { ext: call.mode.rep_extension }) : t('calls.modes.byHand')) : t('calls.modes.agent')}</TD>
    </TR>
  );
}

/** `/calls`: the call log, "Place a call" for whoever may call, and the call policy. */
export function CallsPage() {
  const { t } = useTranslation();
  const session = useSession();
  const canCall = can(session.data, 'calls.work');
  const canManage = can(session.data, 'calls.manage');
  const [placing, setPlacing] = useState(false);
  const [direction, setDirection] = useState<'all' | 'inbound' | 'outbound'>('all');
  const [queue, setQueue] = useState<CallQueue>('all');
  const [search, setSearch] = useState('');
  const [page, setPage] = useState(0);
  const [view, setView] = useState('calls');
  const [settingsOpened, setSettingsOpened] = useState(false);
  const selectedView = canManage || (canCall && (view === 'board' || view === 'queues' || view === 'inbound')) ? view : 'calls';
  const line = useCallLine(canCall);
  // Set while the person is being led to a line, so that a step done does not take the page away.
  const [setup, setSetup] = useState(false);
  const missing = line.data !== undefined && needsLine(line.data);
  useEffect(() => { if (missing) setSetup(true); }, [missing]);
  const settingUp = missing || setup;
  const mine = ownLine(line.data);
  // Without a line the call log is refused: nothing to read until the setup is over.
  const calls = useQuery({ queryKey: CALLS_KEY, queryFn: () => listCalls(), enabled: canCall && !line.isPending && !settingUp });
  const query = plain(search.trim());
  const matchingCalls = (calls.data ?? []).filter((call) => {
    if (direction !== 'all' && call.direction !== direction) return false;
    const searchable = [call.counterpart, call.mode.kind === 'human' ? call.mode.rep_extension : '', call.summary ?? ''];
    return !query || searchable.some((value) => plain(value).includes(query));
  });
  const filteredCalls = matchingCalls.filter((call) => inQueue(call, queue));
  const lastPage = Math.max(0, Math.ceil(filteredCalls.length / CALLS_PER_PAGE) - 1);
  const currentPage = Math.min(page, lastPage);
  const first = currentPage * CALLS_PER_PAGE;
  const visibleCalls = filteredCalls.slice(first, first + CALLS_PER_PAGE);
  useEffect(() => {
    // A refresh may remove the rows on the last page. Never leave the reader on a blank page.
    if (page > lastPage) setPage(lastPage);
  }, [page, lastPage]);
  const queueLabels = {
    all: t('calls.workbench.allCalls'),
    open: t('calls.workbench.openCalls'),
    unrecorded: t('calls.workbench.unrecordedCalls'),
  };
  const clearFilters = () => {
    setDirection('all');
    setQueue('all');
    setSearch('');
    setPage(0);
  };
  // The first step stands once, where the first one will be; the header takes it over from then on.
  // While it is not known which, neither shows it: a button must not move from under the pointer.
  const none = calls.data?.length === 0;
  /** Dials, or first leads to a line of the person's own. */
  const place = () => (line.data && !mine ? setSetup(true) : setPlacing(true));
  const directionOnly = direction !== 'all' && queue === 'all' && !query;
  if (session.isPending) return <QueryState query={session} />;
  if (canCall && line.data && settingUp) {
    return (
      <>
        <PageHeader title={t('calls.title')} />
        {can(session.data, 'capabilities.manage')
          ? <LineSetup out={line.data} onDone={(call) => { setSetup(false); setPlacing(call); }} />
          : <EmptyState icon={<Phone className="h-8 w-8" />} title={t('calls.line.askManager')} />}
      </>
    );
  }
  return (
    <>
      {canCall && <TourHere tour="calls" {...pageShown(calls)} />}
      <PageHeader
        title={t('calls.title')}
        description={t('calls.description')}
        actions={
          canCall && selectedView === 'calls' && !calls.isPending && !none ? (
            <Button data-tour="calls-place" onClick={place}>
              <Phone className="h-4 w-4" aria-hidden="true" />
              {t('calls.place.open')}
            </Button>
          ) : null
        }
      />
      {canCall && line.data && mine && <LineLights out={line.data} line={mine} quiet className="mb-5" />}
      <Tabs value={selectedView} onValueChange={(value) => { setView(value); if (value === 'settings') setSettingsOpened(true); }}>
        <TabsList data-tour="calls-tabs" aria-label={t('calls.workbench.views')}>
          {canCall && <TabsTrigger value="board">{t('calls.board.tab')}</TabsTrigger>}
          <TabsTrigger value="calls">{t('calls.workbench.conversationsTab')}</TabsTrigger>
          {canCall && <TabsTrigger value="queues">{t('calls.queues.tab')}</TabsTrigger>}
          {canCall && <TabsTrigger value="inbound">{t('calls.inbound.tab')}</TabsTrigger>}
          {canManage && <TabsTrigger value="desk">{t('calls.desk.tab')}</TabsTrigger>}
          {canManage && <TabsTrigger value="settings">{t('calls.workbench.settingsTab')}</TabsTrigger>}
        </TabsList>
        <TabsContent value="calls" className="mt-0">
      {!canCall ? (
        <Callout tone="info">{t('calls.noPermission')}</Callout>
      ) : (
        <QueryState query={calls}>
          {none ? (
            <EmptyState className="rounded-none border-x-0" title={t('calls.empty')} description={t('calls.emptyBody')}
              action={<Button data-tour="calls-place" onClick={place}><Phone className="h-4 w-4" aria-hidden="true" />{t('calls.place.open')}</Button>} />
          ) : (
            <section data-tour="calls-list" className="min-w-0 border-b border-border bg-surface">
              <div className="flex flex-wrap gap-x-5 gap-y-1 border-b border-border px-5 py-2" role="group" aria-label={t('calls.workbench.queues')}>
                {(['all', 'open', 'unrecorded'] as const).map((value) => (
                  <Button key={value} size="sm" variant="ghost" aria-pressed={queue === value} className={`h-10 rounded-none border-b-2 px-0 ${queue === value ? 'border-brand-accent text-foreground' : 'border-transparent'}`} onClick={() => { setQueue(value); setPage(0); }}>
                    {queueLabels[value]}
                    <span aria-hidden="true" className="text-caption font-normal tabular-nums text-muted-foreground">{matchingCalls.filter((call) => inQueue(call, value)).length}</span>
                  </Button>
                ))}
              </div>
              <div className="flex flex-wrap items-end gap-x-8 gap-y-4 border-b border-border px-5 py-4">
                <div className="min-w-0 flex-1 basis-64">
                  <Field label={t('calls.workbench.search')}>
                    {(ids) => <Input id={ids.id} type="search" autoComplete="off" value={search} onChange={(event) => { setSearch(event.target.value); setPage(0); }} />}
                  </Field>
                </div>
                <div className="flex flex-wrap items-center gap-3">
                  <span className="text-caption text-muted-foreground">{t('calls.columns.direction')}</span>
                  <div className="flex flex-wrap gap-1" role="group" aria-label={t('calls.columns.direction')}>
                  {(['all', 'inbound', 'outbound'] as const).map((value) => (
                    <Button key={value} size="sm" variant="ghost" className={`rounded-none border-b-2 ${direction === value ? 'border-brand-accent text-foreground' : 'border-transparent'}`} aria-pressed={direction === value} onClick={() => { setDirection(value); setPage(0); }}>
                      {value === 'all' ? t('inbox.queue.all') : t(`calls.directions.${value}`)}
                    </Button>
                  ))}
                </div>
                </div>
              </div>
              <div className="flex flex-col gap-1 px-5 py-3 text-caption text-muted-foreground">
                <p role="status" aria-live="polite">{t('calls.workbench.resultCount', { total: calls.data?.length ?? 0, count: filteredCalls.length })}</p>
                {queue === 'unrecorded' && <p>{t('calls.workbench.unrecordedHint')}</p>}
              </div>
            {visibleCalls.length === 0 ? (
              <EmptyState className="rounded-none border-0"
                title={directionOnly ? t('calls.filterEmpty') : t('calls.workbench.filteredEmpty')}
                description={directionOnly ? t('calls.filterEmptyBody') : t('calls.workbench.filteredEmptyBody')}
                action={<Button variant="outline" onClick={clearFilters}>{t('calls.showAll')}</Button>} />
            ) : (
            <>
            <div className="overflow-x-auto focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring" tabIndex={0} role="region" aria-label={t('calls.title')}>
            <Table aria-label={t('calls.title')}>
              <THead>
                <TR>
                  <TH>{t('calls.columns.started')}</TH>
                  <TH>{t('calls.columns.direction')}</TH>
                  <TH>{t('calls.columns.number')}</TH>
                  <TH>{t('calls.columns.purpose')}</TH>
                  <TH>{t('calls.columns.state')}</TH>
                  <TH>{t('calls.columns.duration')}</TH>
                  <TH>{t('calls.columns.outcome')}</TH>
                  <TH>{t('calls.columns.who')}</TH>
                </TR>
              </THead>
              <TBody>
                {visibleCalls.map((c) => (
                  <CallRow key={c.id} call={c} canManage={canManage} />
                ))}
              </TBody>
            </Table>
            </div>
            <nav className="flex flex-wrap items-center justify-between gap-3 border-t border-border px-5 py-3" aria-label={t('calls.workbench.pagination')}>
              <span className="text-caption tabular-nums text-muted-foreground" aria-live="polite">{t('calls.workbench.pageRange', { first: first + 1, last: first + visibleCalls.length, total: filteredCalls.length })}</span>
              <div className="flex gap-2">
                <Button size="sm" variant="outline" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>{t('calls.workbench.previousPage')}</Button>
                <Button size="sm" variant="outline" disabled={currentPage === lastPage} onClick={() => setPage(currentPage + 1)}>{t('calls.workbench.nextPage')}</Button>
              </div>
            </nav>
            </>
            )}
            </section>
          )}
        </QueryState>
      )}
        </TabsContent>
        {canCall && <TabsContent value="board" className="mt-0">{selectedView === 'board' && <CallsBoardView canManage={canManage} />}</TabsContent>}
        {canCall && <TabsContent value="queues" className="mt-0">{selectedView === 'queues' && <CallsQueues canManage={canManage} />}</TabsContent>}
        {canCall && <TabsContent value="inbound" className="mt-0">{selectedView === 'inbound' && <CallsInbound canManage={canManage} />}</TabsContent>}
        {canManage && <TabsContent value="desk" className="mt-0">{selectedView === 'desk' && <CallsDesk />}</TabsContent>}
        {canManage && <TabsContent value="settings" forceMount hidden={selectedView !== 'settings'} className="mt-0 [&>div]:mt-0 [&>div]:border-t-0">{settingsOpened && <CallsPolicy />}</TabsContent>}
      </Tabs>
      {canCall && <PlaceCallDialog open={placing} onOpenChange={setPlacing} out={line.data} />}
    </>
  );
}
