import { useState } from 'react';
import { ExternalLink, Plus, X } from 'lucide-react';
import * as api from '@/api/community';
import type { CommunityRecord, Contact, CrisisPlan, RecoveryContact, UpdateInput } from '@/api/community';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Disclosure, Field, IconButton, Input, Switch } from '@/components/ui';
import { can } from '@/lib/roles';
import { InboxTime, selectClass, useInboxMutation } from '../InboxShared';
import { AskText, fresh, Section, useSettings, type PartProps } from './shared';
import { fill, RECOVERY_PAGES, useWords } from './words';

const LEVELS = [1, 2, 3] as const;
const tone = (level: number) => (level >= 3 ? 'danger' : level === 0 ? 'success' : 'warning');

function OpenCrisis({ row, statements }: { row: CommunityRecord; statements: string[] }) {
  const w = useWords();
  const session = useSession();
  const [ending, setEnding] = useState(false);
  const [resume, setResume] = useState(false);
  const move = useInboxMutation((input: UpdateInput) => api.updateRecord(row.id, input), () => setEnding(false));
  const level = row.data.level ?? 1;
  // Letting posts go out again is the calendar's own right.
  const mayResume = !!row.data.posts_stopped && can(session.data, 'social.manage');
  return (
    <div className="space-y-3 p-4 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone={tone(level)}>{fill(w.crisis.level, { n: level })}</Badge>
        <span className="min-w-0 flex-1 basis-52 font-medium [overflow-wrap:anywhere]">{row.data.title}</span>
        {row.data.posts_stopped && <Badge tone="danger">{w.crisis.stopped}</Badge>}
        <InboxTime at={row.opened_at} />
      </div>
      {row.data.note && <p className="whitespace-pre-wrap text-muted-foreground">{row.data.note}</p>}
      {statements.length > 0 && (
        <Disclosure title={w.crisis.statement} defaultOpen>
          <ul className="space-y-2">{statements.map((text) => <li key={text} className="whitespace-pre-wrap rounded-md bg-surface-muted px-3 py-2">{text}</li>)}</ul>
        </Disclosure>
      )}
      <div className="flex flex-wrap gap-2">
        {LEVELS.filter((l) => l > level).map((l) => (
          <Button key={l} size="sm" variant="outline" disabled={move.isPending} onClick={() => move.mutate({ action: 'raise', level: l })}>{fill(w.crisis.raise, { n: l })}</Button>
        ))}
        <Button size="sm" disabled={move.isPending} onClick={() => { move.reset(); setResume(false); setEnding(true); }}>{w.crisis.end}</Button>
      </div>
      {!ending && <ErrorCallout error={move.error} />}
      <AskText
        open={ending} onOpenChange={setEnding} title={w.crisis.end} label={w.crisis.outcome} confirm={w.crisis.end}
        pending={move.isPending} error={move.error}
        onSubmit={(outcome) => move.mutate({ action: 'close', outcome, ...(resume ? { resume_posting: true } : {}) })}
      >
        {mayResume && <label className="flex min-h-11 items-center gap-3 text-sm"><Switch checked={resume} onCheckedChange={setResume} aria-label={w.crisis.resume} />{w.crisis.resume}</label>}
      </AskText>
    </div>
  );
}

function PastCrisis({ row }: { row: CommunityRecord }) {
  const w = useWords();
  const [writing, setWriting] = useState(false);
  const review = useInboxMutation((text: string) => api.updateRecord(row.id, { action: 'review', text }), () => setWriting(false));
  return (
    <li className="space-y-2 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Badge>{fill(w.crisis.level, { n: row.data.level ?? 1 })}</Badge>
        <span className="min-w-0 flex-1 basis-52 font-medium [overflow-wrap:anywhere]">{row.data.title}</span>
        <InboxTime at={row.closed_at!} />
      </div>
      {row.data.outcome && <p className="whitespace-pre-wrap">{row.data.outcome}</p>}
      {row.data.review
        ? <p className="whitespace-pre-wrap rounded-md bg-surface-muted px-3 py-2">{row.data.review}</p>
        : <Button size="sm" variant="outline" onClick={() => { review.reset(); setWriting(true); }}>{w.crisis.review}</Button>}
      <AskText open={writing} onOpenChange={setWriting} title={row.data.title} label={w.crisis.review} confirm={w.save} pending={review.isPending} error={review.error} onSubmit={(text) => review.mutate(text)} />
    </li>
  );
}

function ContactFields({ label, value, onChange }: { label: string; value: Contact; onChange: (next: Contact) => void }) {
  const w = useWords();
  return (
    <fieldset className="grid gap-2 sm:grid-cols-2">
      <legend className="mb-1 text-sm font-medium">{label}</legend>
      <Input aria-label={`${label}: ${w.crisis.name}`} placeholder={w.crisis.name} maxLength={100} value={value.name} onChange={(e) => onChange({ ...value, name: e.target.value })} />
      <Input aria-label={`${label}: ${w.crisis.phone}`} placeholder={w.crisis.phone} type="tel" maxLength={40} value={value.phone} onChange={(e) => onChange({ ...value, phone: e.target.value })} />
    </fieldset>
  );
}

const nobody: Contact = { name: '', phone: '' };
const named = (c: Contact) => (c.name.trim() ? { name: c.name.trim(), phone: c.phone.trim() } : null);

function Plan({ plan, mail }: { plan: CrisisPlan; mail: boolean }) {
  const w = useWords();
  const [levels, setLevels] = useState(plan.thresholds.map(String));
  const [stop, setStop] = useState(plan.stop_posts_from);
  const [decides, setDecides] = useState(plan.decides ?? nobody);
  const [backup, setBackup] = useState(plan.backup ?? nobody);
  const [told, setTold] = useState(mail);
  const save = useSettings();
  const numbers = levels.map(Number) as CrisisPlan['thresholds'];
  const rising = numbers.every((n) => Number.isInteger(n) && n > 0) && numbers[0] < numbers[1] && numbers[1] < numbers[2];
  return (
    <form className="space-y-4 p-4 text-sm" {...fresh(save)} onSubmit={(e) => {
      e.preventDefault();
      if (rising && !save.isPending) save.mutate({ mail: told, crisis: { thresholds: numbers, stop_posts_from: stop, decides: named(decides), backup: named(backup) } });
    }}>
      <div className="grid gap-3 sm:grid-cols-3">
        {LEVELS.map((l) => (
          <Field key={l} label={fill(w.crisis.from, { n: l })}>{({ id }) => (
            <Input id={id} type="number" min={1} max={10000} value={levels[l - 1]} onChange={(e) => setLevels(levels.map((v, i) => (i === l - 1 ? e.target.value : v)))} />
          )}</Field>
        ))}
      </div>
      <Field label={w.crisis.stop} className="sm:max-w-xs">{({ id }) => (
        <select id={id} className={selectClass} value={stop} onChange={(e) => setStop(Number(e.target.value))}>
          {LEVELS.map((l) => <option key={l} value={l}>{fill(w.crisis.at, { n: l })}</option>)}
          <option value={0}>{w.crisis.never}</option>
        </select>
      )}</Field>
      <ContactFields label={w.crisis.decides} value={decides} onChange={setDecides} />
      <ContactFields label={w.crisis.backup} value={backup} onChange={setBackup} />
      <label className="flex min-h-11 items-center gap-3"><Switch checked={told} onCheckedChange={setTold} aria-label={w.crisis.mail} />{w.crisis.mail}</label>
      <ErrorCallout error={save.error} />
      <Button type="submit" size="sm" loading={save.isPending} disabled={!rising}>{save.isSuccess ? w.saved : w.save}</Button>
    </form>
  );
}

const PLATFORMS = Object.keys(RECOVERY_PAGES);

function Recovery({ rows, manage }: { rows: RecoveryContact[]; manage: boolean }) {
  const w = useWords();
  const [list, setList] = useState<RecoveryContact[]>(rows.length ? rows : PLATFORMS.map((platform) => ({ platform, backup: '', note: '', two_step: false })));
  const save = useSettings();
  const change = (n: number, next: Partial<RecoveryContact>) => setList(list.map((r, i) => (i === n ? { ...r, ...next } : r)));
  const ready = list.every((r) => r.platform.trim());
  return (
    <form className="text-sm" {...fresh(save)} onSubmit={(e) => { e.preventDefault(); if (ready && !save.isPending) save.mutate({ recovery: list }); }}>
      <ul className="divide-y divide-border">
        {list.map((r, n) => (
          <li key={n} className="grid items-center gap-2 px-4 py-3 sm:grid-cols-[9rem_1fr_1fr_auto]">
            <Input aria-label={w.crisis.platform} placeholder={w.crisis.platform} maxLength={60} disabled={!manage} value={r.platform} onChange={(e) => change(n, { platform: e.target.value })} />
            <Input aria-label={`${r.platform}: ${w.crisis.backupAdmin}`} placeholder={w.crisis.backupAdmin} maxLength={100} disabled={!manage} value={r.backup} onChange={(e) => change(n, { backup: e.target.value })} />
            <Input aria-label={`${r.platform}: ${w.crisis.recoveryNote}`} placeholder={w.crisis.recoveryNote} maxLength={200} disabled={!manage} value={r.note} onChange={(e) => change(n, { note: e.target.value })} />
            <div className="flex items-center gap-1">
              {RECOVERY_PAGES[r.platform] && <Button size="sm" variant="outline" asChild><a href={RECOVERY_PAGES[r.platform]} target="_blank" rel="noreferrer"><ExternalLink className="h-4 w-4" aria-hidden="true" />{w.crisis.recover}</a></Button>}
              {manage && <IconButton type="button" aria-label={`${r.platform}: ${w.remove}`} onClick={() => setList(list.filter((_, i) => i !== n))}><X className="h-4 w-4" aria-hidden="true" /></IconButton>}
            </div>
            <label className="flex min-h-11 items-center gap-3 sm:col-span-4"><Switch checked={r.two_step} disabled={!manage} onCheckedChange={(two_step) => change(n, { two_step })} aria-label={`${r.platform}: ${w.crisis.twoStep}`} />{w.crisis.twoStep}</label>
          </li>
        ))}
      </ul>
      {manage && (
        <div className="space-y-2 border-t border-border p-4">
          <ErrorCallout error={save.error} />
          <div className="flex gap-2">
            <Button type="submit" size="sm" loading={save.isPending} disabled={!ready}>{save.isSuccess ? w.saved : w.save}</Button>
            <Button type="button" size="sm" variant="outline" disabled={list.length >= 20} onClick={() => setList([...list, { platform: '', backup: '', note: '', two_step: false }])}><Plus className="h-4 w-4" aria-hidden="true" />{w.add}</Button>
          </div>
        </div>
      )}
    </form>
  );
}

/** The state now, the open crisis with its approved statements, the plan, and the accounts' way back. */
export function Crisis({ data, manage }: PartProps) {
  const w = useWords();
  const [starting, setStarting] = useState(false);
  const [level, setLevel] = useState(1);
  const start = useInboxMutation((title: string) => api.openRecord({ kind: 'crisis', title, level }), () => setStarting(false));
  const open = data.crises.find((c) => !c.closed_at);
  const past = data.crises.filter((c) => c.closed_at);
  const statements = data.settings.replies.filter((r) => api.isCrisisSituation(r.situation) && r.approved).map((r) => r.text);
  const now = open?.data.level ?? data.signals.level;
  return (
    <div className="space-y-4">
      <Section
        title={w.tabs.crisis}
        action={!open && <Button size="sm" variant="outline" onClick={() => { start.reset(); setLevel(1); setStarting(true); }}>{w.crisis.open}</Button>}
      >
        <dl className="grid gap-4 border-b border-border p-4 text-sm sm:grid-cols-3">
          <div><dt className="sr-only">{w.tabs.crisis}</dt><dd><Badge tone={tone(now)}>{now ? fill(w.crisis.level, { n: now }) : w.crisis.calm}</Badge></dd></div>
          <div><dt className="text-xs text-muted-foreground">{w.crisis.voices}</dt><dd className="text-lg font-semibold tabular-nums">{data.signals.now}</dd></div>
          <div><dt className="text-xs text-muted-foreground">{w.crisis.usual}</dt><dd className="text-lg font-semibold tabular-nums">{data.signals.before}</dd></div>
        </dl>
        {open && <OpenCrisis row={open} statements={statements} />}
        {past.length > 0 && <div className="border-t border-border p-4"><Disclosure title={`${w.crisis.past} (${past.length})`}><ul className="divide-y divide-border">{past.map((row) => <PastCrisis key={row.id} row={row} />)}</ul></Disclosure></div>}
      </Section>
      {manage && <Section title={w.crisis.plan}><Plan plan={data.settings.crisis} mail={data.settings.mail} /></Section>}
      <Section title={w.crisis.recovery}><Recovery rows={data.settings.recovery} manage={manage} /></Section>
      <AskText open={starting} onOpenChange={setStarting} title={w.crisis.open} label={w.crisis.what} confirm={w.crisis.open} pending={start.isPending} error={start.error} onSubmit={(title) => start.mutate(title.slice(0, 200))}>
        <select className={selectClass} aria-label={fill(w.crisis.level, { n: '' }).trim()} value={level} onChange={(e) => setLevel(Number(e.target.value))}>
          {LEVELS.map((l) => <option key={l} value={l}>{fill(w.crisis.level, { n: l })}</option>)}
        </select>
      </AskText>
    </div>
  );
}
