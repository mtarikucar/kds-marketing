import { useRef, useState, type FormEvent } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Bot, Building2, Check, Clock, Globe, Phone, Scale, Search, UserRound, UserSearch, X } from 'lucide-react';
import { createProspect, decideProspect, getProspect, listProspects } from '@/api/prospects';
import { createTask, listTasks } from '@/api/research';
import type { ProspectRow, RejectReason } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { WayCard } from '@/components/setup/WayCard';
import { Badge, Button } from '@/components/ui';
import { createBody, draftOf, problemsOf, websiteOf, type ProspectDraft } from '../prospects/form';
import { AgentWaits, formClass, Line, type StepProps } from './parts';
import { useGuideWords } from './words';

/** How many an agent's first search brings: enough to choose from, few enough to look at. */
const FIRST_SEARCH = { target_count: 20, daily_cap: 10 };

function usePool() {
  const workspaceId = useSession().data?.current_workspace;
  return useQuery({ queryKey: ['guide-prospects', workspaceId], queryFn: () => listProspects({ limit: 20 }), enabled: !!workspaceId });
}

export function ProspectsStep({ step, draft, done }: StepProps) {
  const words = useGuideWords();
  if (step === 'seek') {
    const ready = !!draft.value('sector').trim() && !!draft.value('city').trim();
    return (
      <form className={formClass} onSubmit={(e) => { e.preventDefault(); if (ready) draft.goTo('find'); }}>
        <div className="grid gap-4 sm:grid-cols-2">
          <Line label={words.prospects.sector} placeholder={words.prospects.sectorHint} maxLength={80} value={draft.value('sector')} onChange={(e) => draft.set('sector', e.target.value)} />
          <Line label={words.prospects.city} placeholder={words.prospects.cityHint} maxLength={80} value={draft.value('city')} onChange={(e) => draft.set('city', e.target.value)} />
        </div>
        <Button type="submit" size="lg" className="self-end" disabled={!ready}>{words.next}</Button>
      </form>
    );
  }
  return step === 'find' ? <Find draft={draft} done={done} /> : <Decide done={done} />;
}

function Find({ draft, done }: Omit<StepProps, 'step'>) {
  const copy = useGuideWords().prospects;
  const workspaceId = useSession().data?.current_workspace;
  const [own, setOwn] = useState(false);
  const key = useRef(crypto.randomUUID());
  const tasks = useQuery({ queryKey: ['guide-tasks', workspaceId], queryFn: () => listTasks({ limit: 20 }), enabled: !!workspaceId });
  const open = tasks.data?.items.find((i) => i.task.closed_at === null)?.task;
  const sector = draft.value('sector').trim();
  const city = draft.value('city').trim();
  const search = useMutation({
    mutationFn: () => createTask({
      brief: { segment_key: null, sectors: [sector], areas: [{ city, district: null }], signals: [], exclusions: [], size_hint: '', language: null, note: '' },
      ...FIRST_SEARCH, request_key: key.current,
    }),
    onSuccess: async () => { await tasks.refetch(); await done(); },
  });
  if (own) return <OwnProspect sector={sector} city={city} done={done} />;
  return (
    <QueryState query={tasks}>
      {open ? (
        <AgentWaits need="research" title={copy.waiting} words={copy} onInstead={() => setOwn(true)}
          what={[...open.brief.sectors, ...open.brief.areas.map((a) => a.city)].join(' · ')} />
      ) : (
        <div className="flex flex-col gap-4">
          <div className="grid gap-4 md:grid-cols-2">
            <WayCard
              title={copy.self} primary action={copy.selfDo} onChoose={() => setOwn(true)}
              mark={<UserRound aria-hidden="true" className="h-6 w-6 text-primary" />}
              gives={[UserRound, Check, Clock].map((icon, i) => ({ key: String(i), icon, label: copy.selfGives[i], has: true }))}
            />
            <WayCard
              title={copy.agent} action={copy.agentDo} loading={search.isPending} disabled={!sector || !city} onChoose={() => search.mutate()}
              mark={<Bot aria-hidden="true" className="h-6 w-6 text-primary" />}
              gives={[Search, Phone, Scale].map((icon, i) => ({ key: String(i), icon, label: copy.agentGives[i], has: true }))}
            />
          </div>
          <ErrorCallout error={search.error} />
        </div>
      )}
    </QueryState>
  );
}

function OwnProspect({ sector, city, done }: { sector: string; city: string; done: () => Promise<unknown> }) {
  const copy = useGuideWords().prospects;
  const key = useRef(crypto.randomUUID());
  const [form, setForm] = useState<ProspectDraft>(() => ({ ...draftOf(undefined, copy.sourceHint), sector, city }));
  const ready = Object.keys(problemsOf(form, 'create')).length === 0;
  const save = useMutation({ mutationFn: () => createProspect(createBody(form, new Date().toISOString(), key.current)), onSuccess: done });
  const submit = (e: FormEvent) => { e.preventDefault(); if (ready && !save.isPending) save.mutate(); };
  const line = (field: 'business_name' | 'phone' | 'email' | 'website' | 'source', label: string, type = 'text') => (
    <Line label={label} type={type} value={form[field]} onChange={(e) => setForm({ ...form, [field]: e.target.value })} />
  );
  return (
    <form className={formClass} onSubmit={submit}>
      {line('business_name', copy.name)}
      <div className="grid gap-4 sm:grid-cols-2">
        {line('phone', copy.phone, 'tel')}
        {line('email', copy.email, 'email')}
        {line('website', copy.website)}
        {line('source', copy.source)}
      </div>
      <ErrorCallout error={save.error} />
      <Button type="submit" size="lg" className="self-end" disabled={!ready} loading={save.isPending}>{copy.save}</Button>
    </form>
  );
}

function Decide({ done }: { done: () => Promise<unknown> }) {
  const copy = useGuideWords().prospects;
  const pool = usePool();
  const row = pool.data?.items.find((p) => p.status === 'new');
  const [no, setNo] = useState(false);
  const decide = useMutation({
    mutationFn: async (reason: RejectReason | null) => {
      const { prospect } = await getProspect(row!.id);
      return decideProspect(row!.id, { decision: reason ? 'reject' : 'qualify', ...(reason ? { reason } : {}), expected_revision: prospect.revision });
    },
    onSuccess: async () => { await pool.refetch(); await done(); },
  });
  return (
    <QueryState query={pool}>
      {row && (
        <div className={formClass}>
          <ProspectLines id={row.id} row={row} />
          <ErrorCallout error={decide.error} />
          {no ? (
            <div role="group" aria-label={copy.no} className="flex flex-wrap gap-2">
              {Object.entries(copy.reasons).map(([reason, label]) => <Button key={reason} variant="outline" disabled={decide.isPending} onClick={() => decide.mutate(reason as RejectReason)}>{label}</Button>)}
            </div>
          ) : (
            <div className="grid gap-3 sm:grid-cols-2">
              <Button size="lg" loading={decide.isPending} onClick={() => decide.mutate(null)}><Check aria-hidden="true" className="h-4 w-4" />{copy.yes}</Button>
              <Button size="lg" variant="outline" disabled={decide.isPending} onClick={() => setNo(true)}><X aria-hidden="true" className="h-4 w-4" />{copy.no}</Button>
            </div>
          )}
        </div>
      )}
    </QueryState>
  );
}

function ProspectLines({ id, row }: { id: string; row: ProspectRow }) {
  const detail = useQuery({ queryKey: ['guide-prospect', id], queryFn: () => getProspect(id) });
  const contact = detail.data?.prospect.contact;
  const site = contact?.website?.value;
  const facts = [row.sector, row.city, contact?.phone?.value, contact?.email?.value].filter(Boolean);
  return (
    <div className="flex min-w-0 items-start gap-4">
      <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-primary-50 dark:bg-primary-950 text-primary"><Building2 className="h-5 w-5" /></span>
      <div className="min-w-0">
        <p className="text-h3 [overflow-wrap:anywhere]">{row.business_name}</p>
        <p className="mt-1 text-sm text-muted-foreground [overflow-wrap:anywhere]">{facts.join(' · ')}</p>
        {site && <a href={websiteOf(site)} target="_blank" rel="noreferrer" className="mt-1 inline-flex items-center gap-1 text-sm text-primary underline underline-offset-4"><Globe aria-hidden="true" className="h-3.5 w-3.5" />{site}</a>}
      </div>
    </div>
  );
}

export function ProspectsResult() {
  const copy = useGuideWords().prospects;
  const pool = usePool();
  const row = pool.data?.items.find((p) => p.status === 'qualified') ?? pool.data?.items.find((p) => p.status !== 'new');
  return (
    <QueryState query={pool}>
      {row && (
        <div className={formClass}>
          <ProspectLines id={row.id} row={row} />
          {row.status === 'rejected'
            ? <Badge tone="neutral" className="self-start">{copy.rejected}</Badge>
            : <Badge tone="success" className="self-start"><UserSearch aria-hidden="true" className="me-1 h-3.5 w-3.5" />{copy.yes}</Badge>}
        </div>
      )}
    </QueryState>
  );
}
