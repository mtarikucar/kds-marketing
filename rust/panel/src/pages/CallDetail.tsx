import { Fragment, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { Play, Trash2 } from 'lucide-react';
import {
  approveCall,
  CALL_OUTCOMES,
  deleteCallRecording,
  endCall,
  getCall,
  getCallPolicy,
  getCallRecording,
  type CallOutcome,
  type CallTurn,
  type CallView,
  type LatencySummary,
  type Percentiles,
} from '@/api/calls';
import { useSession } from '@/auth/useSession';
import { OwnFields } from '@/components/OwnFields';
import { QueryState } from '@/components/QueryState';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, cn, ConfirmDialog, Field, IconButton, Input, Lead, More, PageHeader, Textarea, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { can } from '@/lib/roles';
import { useTabTitle } from '@/lib/tabTitle';
import { CALLS_KEY, duration } from './CallsPage';
import { failureText } from './calls/callFailure';
import { CallReview } from './calls/CallReview';
import { POLICY_KEY } from './calls/CallsDesk';
import { DialCard } from './calls/DialCard';
import { selectClass } from './InboxShared';

/** The hour of a turn: its day is the call's, said once above. */
const clock = (iso: string) => new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit' }).format(new Date(iso));

/** Who a turn is: the counterpart, the agent, the script, or the line itself. */
function speaker(turn: CallTurn): 'counterpart' | 'agent' | 'script' | 'rep' | 'line' {
  switch (turn.kind.kind) {
    case 'utterance':
    case 'dtmf':
      return 'counterpart';
    case 'say':
      return turn.kind.by;
    case 'holding':
    case 'fallback':
      return 'script';
    default:
      return 'line';
  }
}

function Timeline({ turns }: { turns: CallTurn[] }) {
  const { t } = useTranslation();
  if (turns.length === 0) return <p className="text-sm text-muted-foreground">{t('calls.detail.noTurns')}</p>;
  return (
    <ol className="flex max-h-[65dvh] min-w-0 flex-col gap-4 overflow-y-auto overscroll-contain py-1 pr-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" tabIndex={0} aria-label={t('calls.detail.turns')}>
      {turns.map((turn) => {
        const who = speaker(turn);
        const text = turn.kind.kind === 'event' ? t('calls.detail.event', { name: turn.kind.name }) : turn.text;
        return (
          <li
            key={turn.seq}
            data-speaker={who}
            className={`max-w-[94%] ${who === 'counterpart' ? 'self-start' : who === 'line' ? 'self-center' : 'self-end'}`}
          >
            <div className={`text-sm ${who === 'counterpart' ? 'border-l-2 border-border-strong py-1 pl-4' : who === 'line' ? 'py-2 text-center' : 'rounded-md bg-surface-muted px-4 py-3'}`}>
              <span className="mb-1 block text-xs text-muted-foreground">
                {t(`calls.detail.speakers.${who}`)} · <time dateTime={turn.at} title={formatDateTime(turn.at)}>{clock(turn.at)}</time>
                {turn.meta.latency_ms !== undefined &&
                  ` · ${t('calls.detail.latency', { s: (turn.meta.latency_ms / 1000).toFixed(1) })}`}
              </span>
              <span className={`whitespace-pre-wrap leading-6 [overflow-wrap:anywhere] ${who === 'line' || turn.kind.kind === 'holding' ? 'text-muted-foreground' : ''}`}>
                {text}
              </span>
            </div>
          </li>
        );
      })}
    </ol>
  );
}

/** A call's turn timings as the voice bridge measured them (p50 / p95, ms), and their alerts. */
function Latency({ latency }: { latency: LatencySummary }) {
  const { t } = useTranslation();
  const rows: ['perceived' | 'content' | 'agent' | 'barge_in_stop', Percentiles][] = [
    ['perceived', latency.perceived],
    ['content', latency.content],
    ['agent', latency.agent],
    ['barge_in_stop', latency.barge_in_stop],
  ];
  const ms = (v: number | null) => (v === null ? '—' : String(v));
  return (
    <section aria-label={t('calls.detail.latencyTitle')}>
      <dl className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-3 text-sm">
        {rows.map(([key, p]) => (
          <Fragment key={key}>
            <dt className="text-muted-foreground">{t(`calls.detail.latency_${key}`)}</dt>
            <dd className="text-right tabular-nums">{t('calls.detail.latencyValue', { p50: ms(p.p50), p95: ms(p.p95) })}</dd>
          </Fragment>
        ))}
      </dl>
      {latency.alerts.map((a) => (
        <p key={a} className="text-sm text-destructive">
          {t(`calls.detail.alerts.${a}`, { defaultValue: a })}
        </p>
      ))}
    </section>
  );
}

/** Records how the call went (`POST /api/calls/{id}/end`): the workspace's own outcome when it has a list, the topic, and the fields the call's scenario asks for. */
function EndForm({ call }: { call: CallView }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy });
  const desk = policy.data?.desk;
  const allowed = call.scenario?.outcomes ?? [];
  const own = (desk?.outcomes ?? []).filter((o) => allowed.length === 0 || allowed.includes(o.key));
  const defs = call.scenario?.fields ?? [];
  const [outcome, setOutcome] = useState<CallOutcome>('connected');
  const [result, setResult] = useState('');
  const [topic, setTopic] = useState('');
  const [fields, setFields] = useState<Record<string, string | number | boolean>>({});
  const [summary, setSummary] = useState('');
  const picked = own.find((o) => o.key === result);
  const end = useMutation({
    mutationFn: () =>
      endCall(call.id, {
        ...(own.length > 0 ? { result } : { outcome }),
        ...(topic ? { topic } : {}),
        fields,
        summary,
      }),
    onSuccess: async (out) => {
      toast.success(t('calls.detail.ended'));
      queryClient.setQueryData([...CALLS_KEY, call.id], out);
      await queryClient.invalidateQueries({ queryKey: CALLS_KEY });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!end.isPending) end.mutate();
  };
  const setField = (key: string, value: string | number | boolean | undefined) => {
    const next = { ...fields };
    if (value === undefined || value === '') delete next[key];
    else next[key] = value;
    setFields(next);
  };
  const chip = (on: boolean) => `flex cursor-pointer items-center gap-2 rounded-md border px-3 py-2 text-sm ${on ? 'border-primary bg-surface-muted' : 'border-border'}`;
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t('calls.detail.endTitle')}>
      <fieldset className="flex flex-wrap gap-3">
        <legend className="mb-1 text-sm font-medium">{t('calls.detail.outcome')}</legend>
        {own.length > 0
          ? own.map((o) => (
              <label key={o.key} className={chip(result === o.key)}>
                <input className="accent-primary" type="radio" name="outcome" value={o.key} checked={result === o.key} onChange={() => setResult(o.key)} />
                {o.label}
              </label>
            ))
          : CALL_OUTCOMES.map((o) => (
              <label key={o} className={chip(outcome === o)}>
                <input className="accent-primary" type="radio" name="outcome" value={o} checked={outcome === o} onChange={() => setOutcome(o)} />
                {t(`calls.outcomes.${o}`)}
              </label>
            ))}
      </fieldset>
      {(desk?.topics.length ?? 0) > 0 && (
        <Field label={t('calls.desk.topic')}>
          {(ids) => (
            <select id={ids.id} className={selectClass} value={topic} onChange={(e) => setTopic(e.target.value)}>
              <option value="">—</option>
              {desk?.topics.map((value) => (
                <option key={value} value={value}>{value}</option>
              ))}
            </select>
          )}
        </Field>
      )}
      {defs.map((f) => (
        <Field key={f.key} label={f.label} required={f.required}>
          {(ids) =>
            f.kind === 'yes_no' ? (
              <select id={ids.id} className={selectClass} value={fields[f.key] === undefined ? '' : String(fields[f.key])} onChange={(e) => setField(f.key, e.target.value === '' ? undefined : e.target.value === 'true')}>
                <option value="">—</option>
                <option value="true">{t('calls.desk.yes')}</option>
                <option value="false">{t('calls.desk.no')}</option>
              </select>
            ) : f.kind === 'choice' ? (
              <select id={ids.id} className={selectClass} value={String(fields[f.key] ?? '')} onChange={(e) => setField(f.key, e.target.value)}>
                <option value="">—</option>
                {(f.options ?? []).map((o) => (
                  <option key={o} value={o}>{o}</option>
                ))}
              </select>
            ) : f.kind === 'number' ? (
              <Input id={ids.id} type="number" value={String(fields[f.key] ?? '')} onChange={(e) => setField(f.key, e.target.value === '' ? undefined : Number(e.target.value))} />
            ) : (
              <Input id={ids.id} type={f.kind === 'date' ? 'date' : 'text'} maxLength={500} value={String(fields[f.key] ?? '')} onChange={(e) => setField(f.key, e.target.value)} />
            )
          }
        </Field>
      ))}
      <Field label={t('calls.detail.summary')} required={picked?.note_required}>
        {(ids) => <Textarea id={ids.id} value={summary} maxLength={2000} required={picked?.note_required} onChange={(e) => setSummary(e.target.value)} />}
      </Field>
      <ErrorCallout error={end.error} />
      <div className="flex justify-end">
        <Button type="submit" loading={end.isPending} disabled={own.length > 0 && !result}>
          {t('calls.detail.end')}
        </Button>
      </div>
    </form>
  );
}

/** A person's answer to an agent's planned call (`POST /api/calls/{id}/approval`). */
function Approval({ id }: { id: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const answer = useMutation({
    mutationFn: (approve: boolean) => approveCall(id, approve),
    onSuccess: async (out) => {
      queryClient.setQueryData([...CALLS_KEY, id], out);
      await queryClient.invalidateQueries({ queryKey: CALLS_KEY });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  return (
    <div className="flex flex-wrap justify-end gap-3">
      <Button variant="outline" disabled={answer.isPending} onClick={() => answer.mutate(false)}>
        {t('calls.detail.decline')}
      </Button>
      <Button loading={answer.isPending} onClick={() => answer.mutate(true)}>
        {t('calls.detail.approve')}
      </Button>
    </div>
  );
}

/** The call's stored recording: played on demand (each listen is on the ledger), or deleted early. */
function Recording({ callId }: { callId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [asking, setAsking] = useState(false);
  const onError = (err: unknown) => toast.error(errorMessage(t, err));
  const listen = useMutation({ mutationFn: () => getCallRecording(callId), onError });
  const remove = useMutation({
    mutationFn: () => deleteCallRecording(callId),
    onSuccess: () => {
      setAsking(false);
      return queryClient.invalidateQueries({ queryKey: [...CALLS_KEY, callId] });
    },
    onError,
  });
  return (
    <div className="mt-5 border-t border-border pt-5">
      <div className="flex min-w-0 items-center gap-2">
        {listen.data ? (
          // The transcript beside it is the recording's text.
          <audio controls autoPlay src={listen.data.url} aria-label={t('calls.detail.recording')} className="h-10 min-w-0 flex-1" onError={() => listen.reset()} />
        ) : (
          <Button variant="outline" className="flex-1" loading={listen.isPending} onClick={() => listen.mutate()}>
            <Play className="h-4 w-4" aria-hidden="true" />
            {t('calls.detail.listen')}
          </Button>
        )}
        <IconButton aria-label={t('calls.detail.deleteRecording')} onClick={() => setAsking(true)}>
          <Trash2 className="h-4 w-4" aria-hidden="true" />
        </IconButton>
      </div>
      {listen.data && (
        <p className="mt-2 text-caption text-muted-foreground">
          {t('calls.detail.keptUntil', { date: formatDateTime(listen.data.kept_until) })}
        </p>
      )}
      <ConfirmDialog
        open={asking}
        onOpenChange={setAsking}
        title={t('calls.detail.deleteRecordingAsk')}
        confirmLabel={t('calls.detail.deleteRecording')}
        tone="danger"
        loading={remove.isPending}
        onConfirm={() => remove.mutate()}
      />
    </div>
  );
}

/** `/calls/:callId`: one call, its turns, and recording its outcome (calls.manage). */
export function CallDetail() {
  const { t } = useTranslation();
  const { callId = '' } = useParams();
  const session = useSession();
  const canManage = can(session.data, 'calls.manage');
  const call = useQuery({ queryKey: [...CALLS_KEY, callId], queryFn: () => getCall(callId) });
  const c = call.data?.call;
  useTabTitle(c && (c.counterpart_e164 ?? c.counterpart), { record: true });
  // Nobody but the person who dialled by hand knows how that call went.
  const byHand = c?.mode.kind === 'human' && !c.mode.rep_extension;
  const policy = useQuery({ queryKey: POLICY_KEY, queryFn: getCallPolicy, enabled: !!(c?.result || c?.scenario || (canManage && c?.state === 'ended')) });
  const card = policy.data?.desk.scorecard ?? [];
  const resultLabel = c?.result ? policy.data?.desk.outcomes.find((o) => o.key === c.result)?.label ?? c.result : undefined;
  const scenarioName = policy.data?.desk.scenarios.find((s) => s.key === c?.scenario?.key)?.name;
  // Whether there is more to say of the call than its lead does.
  const about = !!(c && (c.scenario || c.topic || c.incall?.csat || c.end_cause));
  return (
    <>
      <PageHeader title={t('calls.detail.title')} />
      <QueryState query={call}>
        {c && call.data && (
          <div className="flex min-w-0 flex-col gap-6">
            <Lead
              title={<span className="tabular-nums">{c.counterpart_e164 ?? c.counterpart}</span>}
              state={<Badge tone={c.outcome === 'connected' ? 'success' : c.state === 'ended' ? 'neutral' : 'primary'}>{c.outcome ? resultLabel ?? t(`calls.outcomes.${c.outcome}`) : t(`calls.states.${c.state}`)}</Badge>}
              line={[t(`calls.purposes.${c.purpose}`), formatDateTime(c.started_at), duration(c.duration_s)].join(' · ')}
            >
              {c.summary && <p className="max-w-3xl whitespace-pre-wrap text-base leading-7 [overflow-wrap:anywhere]">{c.summary}</p>}
              {c.state === 'planned' && (
                <div className="flex flex-wrap items-center justify-between gap-4 border-t border-border pt-5">
                  <p className="font-medium text-warning">{t('calls.detail.awaiting')}</p>
                  <Approval id={c.id} />
                </div>
              )}
            </Lead>
            <div className="grid min-w-0 items-start gap-6 lg:grid-cols-[minmax(0,1.7fr)_minmax(0,1fr)] lg:grid-rows-[auto_auto_auto_1fr]">
            <Card className="lg:row-span-4">
              <CardHeader>
                <CardTitle className="text-base font-semibold">{t(call.data.dial ? 'calls.dial.title' : 'calls.detail.turns')}</CardTitle>
              </CardHeader>
              <CardContent>
                {call.data.dial ? <DialCard number={call.data.dial} /> : <Timeline turns={call.data.turns} />}
              </CardContent>
            </Card>
            {(canManage || byHand) && !c.outcome && c.state !== 'planned' && (
              <Card>
                <CardHeader>
                  <CardTitle className="text-base font-semibold">{t(byHand ? 'calls.dial.how' : 'calls.detail.endTitle')}</CardTitle>
                </CardHeader>
                <CardContent>
                  <EndForm call={c} />
                </CardContent>
              </Card>
            )}
            <OwnFields module="calls" record={c.id} className="rounded-xl border border-border bg-surface p-4" />
            {(about || (canManage && c.recording_stored) || (c.latency && c.latency.turns > 0)) && <Card>
              <CardContent className="pt-5">
                {about && <dl className="grid grid-cols-[minmax(0,0.7fr)_minmax(0,1fr)] gap-x-4 gap-y-3 text-sm">
                  {c.scenario && (
                    <>
                      <dt className="text-muted-foreground">{t('calls.desk.scenario')}</dt>
                      <dd className="break-words">{scenarioName ?? c.scenario.key} · v{c.scenario.version}</dd>
                    </>
                  )}
                  {c.topic && (
                    <>
                      <dt className="text-muted-foreground">{t('calls.desk.topic')}</dt>
                      <dd className="break-words">{c.topic}</dd>
                    </>
                  )}
                  {(c.scenario?.fields ?? []).filter((f) => c.fields?.[f.key] !== undefined).map((f) => {
                    const value = c.fields?.[f.key];
                    return (
                      <Fragment key={f.key}>
                        <dt className="text-muted-foreground">{f.label}</dt>
                        <dd className="break-words">{typeof value === 'boolean' ? t(value ? 'calls.desk.yes' : 'calls.desk.no') : String(value)}</dd>
                      </Fragment>
                    );
                  })}
                  {c.incall?.csat && (
                    <>
                      <dt className="text-muted-foreground">{t('calls.detail.csat')}</dt>
                      <dd className="break-words">
                        <span aria-label={`${c.incall.csat.score}/5`} className="tracking-wider text-amber-500">
                          {'★'.repeat(c.incall.csat.score)}
                          <span className="text-muted-foreground/40">{'★'.repeat(5 - c.incall.csat.score)}</span>
                        </span>
                        {c.incall.csat.comment && ` · ${c.incall.csat.comment}`}
                      </dd>
                    </>
                  )}
                  {c.end_cause && (
                    <>
                      <dt className="text-muted-foreground">{t('calls.detail.endCause')}</dt>
                      <dd className="break-words">
                        {t(`calls.causes.${c.end_cause.cause}`, { defaultValue: c.end_cause.cause })}
                        {c.end_cause.detail && ` · ${c.end_cause.cause === 'failed' ? failureText(t, c.end_cause.detail) : c.end_cause.detail}`}
                      </dd>
                    </>
                  )}
                </dl>}
                {canManage && c.recording_stored && <div className={cn(!about && '[&>div]:mt-0 [&>div]:border-t-0 [&>div]:pt-0')}><Recording callId={c.id} /></div>}
                {c.latency && c.latency.turns > 0 && <More open={c.latency.alerts.length > 0} title={t('calls.detail.latencyTitle')} className="mt-4 border-t border-border pt-2"><Latency latency={c.latency} /></More>}
              </CardContent>
            </Card>}
            {(c.review || (canManage && c.state === 'ended' && c.answered_at && card.length > 0)) && (
              <Card>
                <CardHeader>
                  <CardTitle className="text-base font-semibold">{t('calls.review.title')}</CardTitle>
                </CardHeader>
                <CardContent>
                  <CallReview callId={c.id} card={card} review={c.review} target={policy.data?.targets?.quality ?? 80} canReview={canManage} />
                </CardContent>
              </Card>
            )}
            </div>
          </div>
        )}
      </QueryState>
    </>
  );
}
