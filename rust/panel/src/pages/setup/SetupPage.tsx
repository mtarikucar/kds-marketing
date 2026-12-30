import { useState, type FormEvent, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient, type UseMutationResult } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, useSearchParams } from 'react-router-dom';
import { AlertTriangle, Check, CircleDashed, ClipboardList, Clock, Download, PenLine, Plus } from 'lucide-react';
import { revokeKey } from '@/api/apiKeys';
import { listRoles } from '@/api/roles';
import { closeRequest, forgetIdle, getHandover, getSetup, handoverHref, openRequest, saveSetup, type AccountOwner, type DataRequest, type RequestKind, type SetupAccount, type SetupOut, type SetupSave } from '@/api/setup';
import { listTeam } from '@/api/team';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { WorkspaceHeader } from '@/components/WorkspaceHeader';
import { Badge, Button, Checkbox, cn, ConfirmDialog, Dialog, DialogContent, DialogDescription, DialogTitle, Field, Input, Progress, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Tabs, TabsContent, TabsList, TabsTrigger, Textarea } from '@/components/ui';
import { formatBytes, formatDate, formatWhen } from '@/lib/format';
import { modulePath, useModules } from '@/lib/modules';
import { can } from '@/lib/roles';
import { say } from '@/lib/said';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { kindLabel } from '@/lib/capabilities';
import { PageLinkButton } from '../posts/PageLink';
import { TwoStep } from './TwoStep';
import { useSetupWords } from './words';

const TABS = ['start', 'access', 'data', 'handover'] as const;
type Tab = (typeof TABS)[number];
const NOBODY = 'nobody';
type Save = UseMutationResult<SetupOut, Error, SetupSave>;

function Section({ title, aside, tour, children }: { title: string; aside?: ReactNode; tour?: string; children: ReactNode }) {
  return (
    <section data-tour={tour} aria-label={title} className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2"><h2 className="text-sm font-semibold">{title}</h2>{aside}</div>
      {children}
    </section>
  );
}

/** Where each step is done. */
const WHERE: Record<string, string> = { accounts: '/connect', managers: '/users', agent: '/agents', cards: '/knowledge', owners: '/setup?tab=access', two_step: '/setup?tab=access', plan: '/social', first_post: '/social', review: '/results' };

function CallDialog({ setup, save, onClose }: { setup: SetupOut; save: Save; onClose: () => void }) {
  const w = useSetupWords();
  const local = (iso: string) => { const d = new Date(iso); return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16); };
  const [at, setAt] = useState(() => local(setup.call?.at ?? new Date().toISOString()));
  const [notes, setNotes] = useState(setup.call?.notes ?? '');
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate({ call: { at: new Date(at).toISOString(), notes } }, { onSuccess: onClose }); };
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-w-lg">
        <DialogTitle>{w.callTitle}</DialogTitle>
        <DialogDescription>{w.callHint}</DialogDescription>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <Field label={w.callAt} required>{(ids) => <Input id={ids.id} type="datetime-local" required value={at} onChange={(e) => setAt(e.target.value)} />}</Field>
          <Field label={w.callNotes} required>{(ids) => <Textarea id={ids.id} rows={8} required maxLength={3500} value={notes} onChange={(e) => setNotes(e.target.value)} />}</Field>
          <ErrorCallout error={save.error} />
          <Button type="submit" loading={save.isPending}>{w.save}</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function StartTab({ setup, save, runs }: { setup: SetupOut; save: Save; runs: boolean }) {
  const w = useSetupWords();
  const client = useQueryClient();
  const modules = useModules();
  const [calling, setCalling] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const done = setup.steps.filter((s) => s.done).length;
  const materials = modules.data?.modules.find((m) => m.blueprint.id === 'materials');
  const link = runs && (
    <PageLinkButton<{ path: string | null }>
      copy={{ open: w.formSend, title: w.formTitle, body: w.formBody, link: w.formLink, whatsapp: w.whatsapp, message: w.formMessage, renew: w.renew, close: w.close, closed: w.closed, reopen: w.reopen }}
      permission="team.manage" icon={<ClipboardList aria-hidden="true" className="h-4 w-4" />}
      ask={async ({ what }) => {
        const out = await saveSetup({ link: { open: what !== 'close', renew: what === 'renew' } });
        client.setQueriesData({ queryKey: ['setup'] }, out);
        return { path: out.link };
      }}
    />
  );
  const action = (key: string, isDone: boolean): ReactNode => {
    if (key === 'intake') return setup.intake ? <Button size="sm" variant="ghost" onClick={() => setOpen(open === key ? null : key)} aria-expanded={open === key}>{w.answersOf(setup.intake.name)}</Button> : link;
    if (key === 'call') return runs && <Button size="sm" variant={isDone ? 'ghost' : 'outline'} onClick={() => setCalling(true)}><PenLine aria-hidden="true" className="h-4 w-4" />{isDone ? w.edit : w.callWrite}</Button>;
    const to = key === 'materials' ? materials && modulePath(materials) : WHERE[key];
    return !isDone && to && <Button size="sm" variant="outline" asChild><Link to={to}>{w.go}</Link></Button>;
  };
  return (
    <Section title={w.of30} tour="setup-days" aside={runs && <Button size="sm" variant={setup.started_on ? 'ghost' : 'outline'} loading={save.isPending && save.variables?.start} onClick={() => save.mutate({ start: true })}>{setup.started_on ? w.restart : w.startNow}</Button>}>
      <div className="mb-2 flex items-center gap-3"><Progress value={(done / setup.steps.length) * 100} aria-label={w.of30} className="flex-1" /><span className="text-sm tabular-nums text-muted-foreground">{done}/{setup.steps.length}</span></div>
      <ol>
        {setup.steps.map((s) => (
          <li key={s.key} className="border-t border-border py-2.5 first:border-t-0">
            <div className="flex min-h-9 flex-wrap items-center gap-x-3 gap-y-1">
              {s.done ? <Check aria-label={w.done} className="h-4 w-4 shrink-0 text-success" /> : s.late ? <Clock aria-hidden="true" className="h-4 w-4 shrink-0 text-warning" /> : <CircleDashed aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />}
              <span className={cn('min-w-0 flex-1', s.done && 'text-muted-foreground')}>
                {w.steps[s.key] ?? s.key}
                {!s.done && s.due && <span className={cn('block text-xs', s.late ? 'font-medium text-warning' : 'text-muted-foreground')}>{formatDate(s.due)}{s.late && ` · ${w.late}`}</span>}
              </span>
              {action(s.key, s.done)}
            </div>
            {open === s.key && setup.intake && (
              <div className="mt-2 rounded-lg bg-surface-muted p-3 text-sm">
                <dl className="space-y-3">{setup.questions.filter((q) => setup.intake?.answers[q]).map((q) => <div key={q}><dt className="font-medium">{w.questions[q]?.[0] ?? q}</dt><dd className="whitespace-pre-line text-muted-foreground [overflow-wrap:anywhere]">{setup.intake?.answers[q]}</dd></div>)}</dl>
                {link && <div className="mt-3">{link}</div>}
              </div>
            )}
          </li>
        ))}
      </ol>
      {calling && <CallDialog setup={setup} save={save} onClose={() => setCalling(false)} />}
    </Section>
  );
}

function AccountRow({ account: a, save, runs }: { account: SetupAccount; save: Save; runs: boolean }) {
  const w = useSetupWords();
  const { t } = useTranslation();
  const change = (c: Partial<SetupAccount>) => { const n = { ...a, ...c }; save.mutate({ account: { capability_id: n.capability_id, two_admins: n.two_admins, two_step: n.two_step, owner: n.owner } }); };
  const box = (label: string, key: 'two_admins' | 'two_step') => (
    <label className="flex min-h-9 items-center gap-2 text-sm"><Checkbox checked={a[key]} disabled={!runs || save.isPending} onCheckedChange={(v) => change({ [key]: v === true })} />{label}</label>
  );
  return (
    <li className="flex flex-wrap items-center gap-x-5 gap-y-1 border-t border-border py-2.5 first:border-t-0">
      <span className="min-w-40 flex-1">
        <span className="font-medium [overflow-wrap:anywhere]">{a.name || kindLabel(t, a.kind)}</span>
        <span className="block text-xs text-muted-foreground">{kindLabel(t, a.kind)}{a.owner_name && ` · ${w.ownerIs(a.owner_name)}`}</span>
        {!a.live && <Link to="/connect" className="text-xs font-medium text-warning hover:underline">{w.broken}</Link>}
      </span>
      {box(w.twoAdmins, 'two_admins')}
      {box(w.accountStep, 'two_step')}
      <Select value={a.owner ?? NOBODY} disabled={!runs || save.isPending} onValueChange={(v) => change({ owner: v === NOBODY ? null : (v as AccountOwner) })}>
        <SelectTrigger aria-label={`${a.name}: ${w.whose}`} className={cn('h-8 w-36', a.owner === 'agency' && 'border-warning')}><SelectValue /></SelectTrigger>
        <SelectContent><SelectItem value={NOBODY}>{w.whoseUnknown}</SelectItem><SelectItem value="business">{w.whoseOf.business}</SelectItem><SelectItem value="agency">{w.whoseOf.agency}</SelectItem></SelectContent>
      </Select>
      {a.owner === 'agency' && <p className="w-full text-xs text-warning">{w.agencyOwns}</p>}
    </li>
  );
}

function AccessTab({ setup, save, runs }: { setup: SetupOut; save: Save; runs: boolean }) {
  const w = useSetupWords();
  const { t } = useTranslation();
  const session = useSession().data;
  const client = useQueryClient();
  const modules = useModules();
  const workspace = session?.current_workspace;
  const team = useQuery({ queryKey: ['team', workspace], queryFn: listTeam });
  const roles = useQuery({ queryKey: ['roles', workspace], queryFn: listRoles });
  const [asking, setAsking] = useState(false);
  const [all, setAll] = useState(false);
  const idle = setup.agent_keys.filter((k) => k.idle);
  const revokes = can(session, 'api_keys.manage');
  const close = useMutation({
    mutationFn: async (ids: string[]) => { for (const id of ids) await revokeKey(id); },
    onSettled: () => { void client.invalidateQueries({ queryKey: ['setup'] }); void client.invalidateQueries({ queryKey: ['api-keys'] }); },
    onSuccess: (_, ids) => { setAsking(false); say(t('said.keysClosed', { count: ids.length })); },
  });
  const members = (team.data ?? []).filter((m) => m.status === 'active' && m.user_id);
  const run = new Set((roles.data ?? []).filter((r) => r.permissions.includes('team.manage')).map((r) => r.key));
  const managers = members.filter((m) => run.has(m.role_key));
  const nameOf = (id: string) => modules.data?.modules.find((m) => m.blueprint.id === id)?.blueprint.name ?? id;
  const empty = setup.modules.some((m) => !m.owner);
  const overdue = new Date(setup.access_due) <= new Date();
  return (
    <div className="grid min-w-0 gap-4 lg:grid-cols-2">
      <Section title={w.yours}><TwoStep /></Section>
      <Section title={w.people} aside={runs && <Button size="sm" variant={managers.length < 2 ? 'primary' : 'outline'} asChild><Link to="/users"><Plus aria-hidden="true" className="h-4 w-4" />{w.addManager}</Link></Button>}>
        {setup.managers < 2 && <p className="mb-2 flex gap-2 text-sm text-warning"><AlertTriangle aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0" />{w.oneManager}</p>}
        <ul className="text-sm">{managers.map((m) => <li key={m.membership_id} className="flex items-center gap-2 border-t border-border py-2 first:border-t-0"><span className="min-w-0 flex-1 truncate">{m.display_name || m.email}</span><Badge size="sm" tone={m.two_step ? 'success' : 'warning'}>{m.two_step ? w.stepOn : w.stepOff}</Badge></li>)}</ul>
      </Section>
      <div className="lg:col-span-2">
        <Section title={w.accounts} aside={<Button size="sm" variant="outline" asChild><Link to="/connect">{w.connect}</Link></Button>}>
          {setup.accounts.length === 0 ? <p className="text-sm text-muted-foreground">{w.noAccounts}</p> : <ul>{setup.accounts.map((a) => <AccountRow key={a.capability_id} account={a} save={save} runs={runs} />)}</ul>}
        </Section>
      </div>
      <Section title={w.keys} aside={idle.length > 1 && revokes && <Button size="sm" variant="outline" onClick={() => setAsking(true)}>{w.closeIdle(idle.length)}</Button>}>
        <ErrorCallout error={close.error} />
        {setup.agent_keys.length === 0 ? <p className="text-sm text-muted-foreground">{w.noKeys}</p> : (
          <ul className="text-sm">
            {(all ? setup.agent_keys : setup.agent_keys.slice(0, 6)).map((k) => (
              <li key={k.key_id} className="flex items-center gap-2 border-t border-border py-2 first:border-t-0">
                <span className="min-w-0 flex-1"><span className="block truncate">{k.name}</span><span className={cn('text-xs', k.idle ? 'text-warning' : 'text-muted-foreground')}>{k.seen_at ? `${w.lastSeen}: ${formatWhen(k.seen_at)}` : w.never}</span></span>
                {k.idle && revokes && <Button size="sm" variant="ghost" aria-label={`${k.name}: ${w.closeOne}`} loading={close.isPending && close.variables?.length === 1 && close.variables[0] === k.key_id} onClick={() => close.mutate([k.key_id])}>{w.closeOne}</Button>}
              </li>
            ))}
          </ul>
        )}
        {setup.agent_keys.length > 6 && !all && <Button size="sm" variant="ghost" onClick={() => setAll(true)}>{w.more} ({setup.agent_keys.length})</Button>}
        <ConfirmDialog open={asking} onOpenChange={setAsking} title={w.closeIdleTitle} description={w.closeIdleBody} confirmLabel={w.closeIdle(idle.length)} tone="danger" loading={close.isPending} onConfirm={() => close.mutate(idle.map((k) => k.key_id))} />
      </Section>
      <Section title={w.owners} aside={runs && empty && session && <Button size="sm" variant="outline" disabled={save.isPending} onClick={() => save.mutate({ module_owner: { module: '*', owner: session.user_id } })}>{w.allMine}</Button>}>
        <ul className="text-sm">
          {setup.modules.map((m) => (
            <li key={m.module} className="flex items-center gap-2 border-t border-border py-2 first:border-t-0">
              <span className="min-w-0 flex-1">{nameOf(m.module)}</span>
              <Select value={m.owner ?? NOBODY} disabled={!runs || save.isPending} onValueChange={(v) => save.mutate({ module_owner: { module: m.module, owner: v === NOBODY ? null : v } })}>
                <SelectTrigger aria-label={`${nameOf(m.module)}: ${w.owners}`} className={cn('h-8 w-44', !m.owner && 'text-warning')}><SelectValue /></SelectTrigger>
                <SelectContent><SelectItem value={NOBODY}>{w.nobody}</SelectItem>{members.map((x) => <SelectItem key={x.membership_id} value={x.user_id ?? ''}>{x.display_name || x.email}</SelectItem>)}</SelectContent>
              </Select>
            </li>
          ))}
        </ul>
      </Section>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-border bg-surface p-4 shadow-xs lg:col-span-2">
        <span className="min-w-0 flex-1 text-sm">
          <span className="font-medium">{w.checked}: </span>{setup.access_reviewed_at ? formatWhen(setup.access_reviewed_at) : w.neverChecked}
          <span className={cn('block text-xs', overdue ? 'text-warning' : 'text-muted-foreground')}>{w.checkDue}: {formatDate(setup.access_due.slice(0, 10))}</span>
        </span>
        {runs && <Button size="sm" variant={overdue ? 'primary' : 'outline'} loading={save.isPending && save.variables?.access_reviewed} onClick={() => save.mutate({ access_reviewed: true })}><Check aria-hidden="true" className="h-4 w-4" />{w.checkNow}</Button>}
      </div>
      <ErrorCallout error={team.error ?? roles.error} />
      <span className="sr-only">{t('nav.setup')}</span>
    </div>
  );
}

const KEEP = [0, 6, 12, 24, 36];

function RequestDialog({ onClose }: { onClose: () => void }) {
  const w = useSetupWords();
  const client = useQueryClient();
  const { t } = useTranslation();
  const [kind, setKind] = useState<RequestKind>('delete');
  const [note, setNote] = useState('');
  const open = useMutation({ mutationFn: openRequest, onSuccess: () => { void client.invalidateQueries({ queryKey: ['setup'] }); onClose(); say(t('said.requestOpened')); } });
  return (
    <Dialog open onOpenChange={(o) => { if (!o) onClose(); }}>
      <DialogContent className="max-w-md">
        <DialogTitle>{w.newRequest}</DialogTitle>
        <DialogDescription className="sr-only">{w.requests}</DialogDescription>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); open.mutate({ kind, note }); }}>
          <Field label={w.kind} required>
            {(ids) => (
              <Select value={kind} onValueChange={(v) => setKind(v as RequestKind)}>
                <SelectTrigger id={ids.id}><SelectValue /></SelectTrigger>
                <SelectContent>{(Object.keys(w.kinds) as RequestKind[]).map((k) => <SelectItem key={k} value={k}>{w.kinds[k]}</SelectItem>)}</SelectContent>
              </Select>
            )}
          </Field>
          <Field label={w.who} required>{(ids) => <Textarea id={ids.id} rows={3} required maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>
          <ErrorCallout error={open.error} />
          <Button type="submit" loading={open.isPending}>{w.save}</Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function DataTab({ setup, save, runs }: { setup: SetupOut; save: Save; runs: boolean }) {
  const w = useSetupWords();
  const session = useSession().data;
  const client = useQueryClient();
  const { t } = useTranslation();
  const manages = can(session, 'inbox.manage');
  const [writing, setWriting] = useState(false);
  const [erasing, setErasing] = useState<DataRequest | null>(null);
  const [forgetting, setForgetting] = useState(false);
  const onSuccess = (out: SetupOut) => { client.setQueriesData({ queryKey: ['setup'] }, out); setErasing(null); setForgetting(false); };
  const close = useMutation({ mutationFn: (q: { id: string; erase: boolean }) => closeRequest(q.id, q.erase), onSuccess: (out, q) => { onSuccess(out); say(t(q.erase ? 'said.personErased' : 'said.requestClosed')); } });
  const forget = useMutation({ mutationFn: forgetIdle, onSuccess: (out) => { onSuccess(out); say(t('said.pastErased')); } });
  const waiting = setup.requests.filter((q) => !q.closed_at);
  const answered = setup.requests.filter((q) => q.closed_at);
  const keep = setup.keep_months ?? 0;
  return (
    <div className="grid min-w-0 gap-4 lg:grid-cols-2">
      <Section title={w.requests} aside={can(session, 'inbox.work') && <Button size="sm" variant="outline" onClick={() => setWriting(true)}><Plus aria-hidden="true" className="h-4 w-4" />{w.newRequest}</Button>}>
        <ErrorCallout error={close.error} />
        {waiting.length === 0 && <p className="text-sm text-muted-foreground">{w.noRequests}</p>}
        <ul className="text-sm">
          {waiting.map((q) => (
            <li key={q.id} className="border-t border-border py-3 first:border-t-0">
              <p className="font-medium">{w.kinds[q.kind]}</p>
              <p className="whitespace-pre-line text-muted-foreground [overflow-wrap:anywhere]">{q.note}</p>
              <p className={cn('text-xs', new Date(q.due).getTime() - Date.now() < 10 * 86_400_000 ? 'font-medium text-warning' : 'text-muted-foreground')}>{w.lastDay}: {formatDate(q.due.slice(0, 10))}</p>
              <div className="mt-2 flex flex-wrap gap-2">
                {q.person_id && <Button size="sm" variant="outline" asChild><Link to={`/inbox?person=${encodeURIComponent(q.person_id)}`}>{w.person}</Link></Button>}
                {manages && (q.kind === 'delete' && q.person_id
                  ? <Button size="sm" variant="destructive" onClick={() => setErasing(q)}>{w.erase}</Button>
                  : <Button size="sm" variant="outline" loading={close.isPending && close.variables?.id === q.id} onClick={() => close.mutate({ id: q.id, erase: false })}><Check aria-hidden="true" className="h-4 w-4" />{w.closeRequest}</Button>)}
              </div>
            </li>
          ))}
          {answered.map((q) => <li key={q.id} className="flex items-center gap-2 border-t border-border py-2 text-muted-foreground"><Check aria-hidden="true" className="h-4 w-4 text-success" /><span className="min-w-0 flex-1">{w.kinds[q.kind]}</span><span className="text-xs">{w.answered}: {formatWhen(q.closed_at)}</span></li>)}
        </ul>
      </Section>
      <Section title={w.keep}>
        <Select value={String(keep)} disabled={!runs || save.isPending} onValueChange={(v) => save.mutate({ keep_months: Number(v) })}>
          <SelectTrigger aria-label={w.keep} className="w-44"><SelectValue /></SelectTrigger>
          <SelectContent>{[...new Set([...KEEP, keep])].sort((a, b) => a - b).map((n) => <SelectItem key={n} value={String(n)}>{n ? w.months(n) : w.keepAll}</SelectItem>)}</SelectContent>
        </Select>
        {setup.past_keep > 0 && <div className="mt-3 flex items-center gap-3 text-sm"><span className="flex-1">{w.past(setup.past_keep)}</span>{manages && <Button size="sm" variant="destructive" onClick={() => setForgetting(true)}>{w.forget}</Button>}</div>}
      </Section>
      {writing && <RequestDialog onClose={() => setWriting(false)} />}
      <ConfirmDialog open={!!erasing} onOpenChange={(o) => { if (!o) setErasing(null); }} title={w.eraseTitle} description={erasing?.note ? `${erasing.note} ${w.eraseBody}` : w.eraseBody} confirmLabel={w.erase} tone="danger" loading={close.isPending} onConfirm={() => erasing && close.mutate({ id: erasing.id, erase: true })} />
      <ConfirmDialog open={forgetting} onOpenChange={setForgetting} title={w.forgetTitle} description={w.forgetBody(setup.past_keep)} confirmLabel={w.forget} tone="danger" loading={forget.isPending} onConfirm={() => forget.mutate()} />
    </div>
  );
}

function HandoverTab({ setup, save }: { setup: SetupOut; save: Save }) {
  const w = useSetupWords();
  const workspace = useSession().data?.current_workspace;
  const pack = useQuery({ queryKey: ['setup-handover', workspace], queryFn: getHandover });
  return (
    <div className="grid min-w-0 gap-4 lg:grid-cols-2">
      <Section title={w.pack}>
        <QueryState query={pack}>
          {pack.data && (
            <>
              <p className="text-sm text-muted-foreground">{w.packBody}</p>
              <dl className="my-4 grid grid-cols-2 gap-3 sm:grid-cols-4">
                {(['posts', 'cards', 'reports', 'files'] as const).map((k) => <div key={k}><dd className="text-2xl font-semibold tabular-nums">{pack.data[k]}</dd><dt className="text-xs text-muted-foreground">{w[k]}</dt></div>)}
              </dl>
              <div className="flex flex-wrap gap-2">
                {pack.data.parts.map((p) => <Button key={p.part} asChild><a href={handoverHref(p.part)} download><Download aria-hidden="true" className="h-4 w-4" />{pack.data.parts.length > 1 ? w.part(p.part, pack.data.parts.length) : w.download}{p.bytes > 0 && ` (${formatBytes(p.bytes)})`}</a></Button>)}
              </div>
            </>
          )}
        </QueryState>
      </Section>
      <Section title={w.leaving} aside={setup.handed_over_at ? <Badge size="sm" tone="success">{w.handedOn}: {formatWhen(setup.handed_over_at)}</Badge> : <Button size="sm" variant="outline" loading={save.isPending} onClick={() => save.mutate({ handed_over: true })}>{w.handed}</Button>}>
        <ol className="list-decimal space-y-2 ps-5 text-sm">
          <li>{w.leave.pack}</li>
          <li><Link className="hover:underline" to="/setup?tab=access">{w.leave.accounts}</Link></li>
          <li><Link className="hover:underline" to="/setup?tab=access">{w.leave.keys}</Link></li>
          <li><Link className="hover:underline" to="/users">{w.leave.people}</Link></li>
        </ol>
      </Section>
    </div>
  );
}

/** `/setup`: how the business is started, who can reach what, personal data and handing it over. */
export function SetupPage() {
  const w = useSetupWords();
  const session = useSession().data;
  const client = useQueryClient();
  const { t } = useTranslation();
  const [params, setParams] = useSearchParams();
  const workspace = session?.current_workspace;
  const key = ['setup', workspace];
  const query = useQuery({ queryKey: key, queryFn: getSetup, enabled: !!workspace });
  const save = useMutation({ mutationFn: saveSetup, onSuccess: (out) => { client.setQueryData(key, out); void client.invalidateQueries({ queryKey: ['modules'] }); say(t('said.saved')); } });
  const runs = can(session, 'team.manage');
  const tabs = TABS.filter((x) => (x === 'handover' ? runs : x !== 'data' || can(session, 'inbox.work')));
  const asked = params.get('tab') as Tab | null;
  const tab = asked && tabs.includes(asked) ? asked : 'start';
  const waiting = query.data?.requests.filter((q) => !q.closed_at).length ?? 0;
  return (
    <>
      <WorkspaceHeader title={w.title} />
      <TourHere tour="setup" {...pageShown(query)} />
      <Tabs value={tab} onValueChange={(v) => { save.reset(); setParams(v === 'start' ? {} : { tab: v }, { replace: true }); }}>
        <TabsList data-tour="setup-tabs" className="mb-4 overflow-x-auto" aria-label={w.title}>
          {tabs.map((x) => <TabsTrigger key={x} value={x}>{w.tabs[x]}{x === 'data' && waiting > 0 && <span className="ms-1.5 tabular-nums text-warning">{waiting}</span>}</TabsTrigger>)}
        </TabsList>
        {tab !== 'start' || !save.variables?.call ? <ErrorCallout error={save.error} /> : null}
        <QueryState query={query} keepOnError>
          {query.data && (
            <>
              <TabsContent value="start"><StartTab setup={query.data} save={save} runs={runs} /></TabsContent>
              <TabsContent value="access"><AccessTab setup={query.data} save={save} runs={runs} /></TabsContent>
              <TabsContent value="data"><DataTab setup={query.data} save={save} runs={runs} /></TabsContent>
              <TabsContent value="handover"><HandoverTab setup={query.data} save={save} /></TabsContent>
            </>
          )}
        </QueryState>
      </Tabs>
    </>
  );
}
