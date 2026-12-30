import { KeepForm } from '@/lib/keepForm';
import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Plus, X } from 'lucide-react';
import * as api from '@/api/community';
import type { CommentRule, CommunitySettings, Guard } from '@/api/community';
import { getPerson } from '@/api/inbox';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, IconButton, Input, Switch, Textarea } from '@/components/ui';
import { putBack, useSayRemoved } from '@/lib/said';
import { useInboxKey, useInboxMutation } from '../InboxShared';
import { fresh, Section, useSettings, type PartProps } from './shared';
import { useWords } from './words';

function Blocked({ id, reason, onRemove }: { id: string; reason: string; onRemove?: () => void }) {
  const w = useWords();
  const key = useInboxKey();
  const person = useQuery({ queryKey: [...key, 'person', id], queryFn: () => getPerson(id) });
  const name = person.data?.person.display_name ?? '…';
  return (
    <li className="flex items-center gap-2 py-1">
      <span className="min-w-0 flex-1 [overflow-wrap:anywhere]"><span className="font-medium">{name}</span>{reason && <span className="text-muted-foreground"> · {reason}</span>}</span>
      {onRemove && <IconButton type="button" size="sm" aria-label={`${w.rules.unblock}: ${name}`} onClick={onRemove}><X className="h-4 w-4" aria-hidden="true" /></IconButton>}
    </li>
  );
}

function GuardForm({ guard, manage }: { guard: Guard; manage: boolean }) {
  const w = useWords();
  const [words, setWords] = useState(guard.words.join('\n'));
  const [rest, setRest] = useState(guard);
  const save = useSettings();
  return (
    <KeepForm className="space-y-4 p-4 text-sm" {...fresh(save)} onSubmit={(e) => { e.preventDefault(); if (!save.isPending) save.mutate({ guard: { ...rest, words: words.split('\n').map((x) => x.trim()).filter(Boolean) } }); }}>
      <fieldset disabled={!manage} className="space-y-4">
        <Field label={w.rules.words}>{({ id }) => <Textarea id={id} rows={4} placeholder={w.rules.wordsHint} value={words} onChange={(e) => setWords(e.target.value)} />}</Field>
        <label className="flex min-h-11 items-center gap-3"><Switch checked={rest.links} disabled={!manage} onCheckedChange={(links) => setRest({ ...rest, links })} aria-label={w.rules.links} />{w.rules.links}</label>
        <label className="flex min-h-11 items-center gap-3"><Switch checked={rest.hide_labelled} disabled={!manage} onCheckedChange={(hide_labelled) => setRest({ ...rest, hide_labelled })} aria-label={w.rules.labelled} />{w.rules.labelled}</label>
        <Field label={w.rules.rule}>{({ id }) => <Textarea id={id} rows={3} maxLength={1000} value={rest.rule} onChange={(e) => setRest({ ...rest, rule: e.target.value })} />}</Field>
        <div>
          <h3 className="mb-1 font-medium">{w.rules.people}</h3>
          {rest.people.length ? (
            <ul>{rest.people.map((p) => <Blocked key={p.person_id} id={p.person_id} reason={p.reason} onRemove={manage ? () => setRest({ ...rest, people: rest.people.filter((x) => x.person_id !== p.person_id) }) : undefined} />)}</ul>
          ) : <p className="text-muted-foreground">{w.rules.noPeople}</p>}
        </div>
      </fieldset>
      <ErrorCallout error={save.error} />
      {manage && <Button type="submit" size="sm" loading={save.isPending}>{save.isSuccess ? w.saved : w.save}</Button>}
    </KeepForm>
  );
}

const plain = ({ funnel: _, ...rule }: CommentRule & { funnel?: unknown }): CommentRule => rule;

function RuleEditor({ rule, all, onRemoved, onClose }: { rule: CommentRule | null; all: CommentRule[]; onRemoved: (rule: CommentRule, at: number) => void; onClose: () => void }) {
  const w = useWords();
  const [name, setName] = useState(rule?.key ?? '');
  const [keywords, setKeywords] = useState(rule?.keywords.join(', ') ?? '');
  const [privateText, setPrivate] = useState(rule?.private_text ?? '');
  const [publicText, setPublic] = useState(rule?.public_text ?? '');
  const [auto, setAuto] = useState(rule?.auto ?? false);
  const save = useInboxMutation((rules: CommentRule[]) => api.setCommentRules(rules), onClose, w.saved);
  const remove = useInboxMutation(() => api.setCommentRules(all.filter((r) => r.key !== rule?.key)), () => {
    onClose();
    if (rule) onRemoved(rule, all.findIndex((r) => r.key === rule.key));
  });
  // Both write the whole list, so one waits for the other.
  const busy = save.isPending || remove.isPending;
  const list = keywords.split(',').map((k) => k.trim()).filter(Boolean);
  const ready = !!name.trim() && !!list.length && !!privateText.trim() && !busy;
  const submit = () => {
    if (!ready) return;
    const next: CommentRule = { ...(rule ?? { active: true }), key: name.trim(), keywords: list, private_text: privateText.trim(), public_text: publicText.trim() || undefined, auto };
    save.mutate(rule ? all.map((r) => (r.key === rule.key ? next : r)) : [...all, next]);
  };
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!busy}>
        <KeepForm className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); submit(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{rule ? rule.key : w.rules.addRule}</DialogTitle></DialogHeader>
          <Field label={w.rules.name}>{({ id }) => <Input id={id} maxLength={60} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
          <Field label={w.rules.keywords}>{({ id }) => <Input id={id} value={keywords} onChange={(e) => setKeywords(e.target.value)} />}</Field>
          <Field label={w.rules.privateText}>{({ id }) => <Textarea id={id} rows={3} maxLength={1000} value={privateText} onChange={(e) => setPrivate(e.target.value)} />}</Field>
          <Field label={w.rules.publicText}>{({ id }) => <Textarea id={id} rows={2} maxLength={300} value={publicText} onChange={(e) => setPublic(e.target.value)} />}</Field>
          <label className="flex min-h-11 items-center gap-3 text-sm"><Switch checked={auto} onCheckedChange={setAuto} aria-label={w.rules.auto} />{w.rules.auto}</label>
          <ErrorCallout error={save.error ?? remove.error} />
          <DialogFooter>
            {rule && <Button type="button" variant="ghost" className="text-danger" loading={remove.isPending} disabled={busy} onClick={() => remove.mutate()}>{w.remove}</Button>}
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" loading={save.isPending} disabled={!ready}>{w.save}</Button>
          </DialogFooter>
        </KeepForm>
      </DialogContent>
    </Dialog>
  );
}

export function KeywordRules({ manage }: { manage: boolean }) {
  const w = useWords();
  const key = useInboxKey();
  const query = useQuery({ queryKey: [...key, 'comment-rules'], queryFn: api.listCommentRules });
  const rules = (query.data?.rules ?? []).map(plain);
  const [editing, setEditing] = useState<CommentRule | 'new' | null>(null);
  const save = useInboxMutation((next: CommentRule[]) => api.setCommentRules(next), undefined, w.saved);
  const sayRemoved = useSayRemoved();
  // Put back into the list as it is by then; the first rule that fits answers, so its place counts.
  const restore = useInboxMutation(async ({ rule, at }: { rule: CommentRule; at: number }) => api.setCommentRules(putBack((await api.listCommentRules()).rules.map(plain), rule, at)));
  return (
    <Section title={w.rules.keyword} action={manage && query.data && <Button size="sm" onClick={() => setEditing('new')}><Plus className="h-4 w-4" aria-hidden="true" />{w.rules.addRule}</Button>}>
      <QueryState query={query}>
        {rules.length === 0 ? <p className="p-4 text-sm text-muted-foreground">{w.rules.noKeyword}</p> : (
          <ul className="divide-y divide-border">
            {rules.map((r) => (
              <li key={r.key} className="flex flex-wrap items-center gap-2 px-4 py-3 text-sm">
                <button type="button" disabled={!manage} className="min-w-0 flex-1 basis-52 rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => setEditing(r)}>
                  <span className="block font-medium">{r.key}</span>
                  <span className="block truncate text-muted-foreground">{r.keywords.join(', ')}</span>
                </button>
                {r.auto && <Badge tone="info">{w.rules.auto}</Badge>}
                <Switch checked={r.active} disabled={!manage || save.isPending} aria-label={`${r.key}: ${w.rules.active}`} onCheckedChange={(active) => save.mutate(rules.map((x) => (x.key === r.key ? { ...x, active } : x)))} />
              </li>
            ))}
          </ul>
        )}
      </QueryState>
      {save.error && <div className="p-4"><ErrorCallout error={save.error} /></div>}
      {editing && <RuleEditor rule={editing === 'new' ? null : editing} all={rules} onRemoved={(rule, at) => sayRemoved(rule.key, () => restore.mutateAsync({ rule, at }))} onClose={() => setEditing(null)} />}
    </Section>
  );
}

function Places({ settings, manage }: { settings: CommunitySettings; manage: boolean }) {
  const w = useWords();
  const [list, setList] = useState(settings.review_places);
  const save = useSettings();
  const ready = list.every((p) => p.platform.trim() && /^https?:\/\/\S+$/.test(p.url.trim())) && !save.isPending;
  return (
    <KeepForm className="space-y-3 p-4 text-sm" {...fresh(save)} onSubmit={(e) => { e.preventDefault(); if (ready) save.mutate({ review_places: list.map((p) => ({ platform: p.platform.trim(), url: p.url.trim() })) }); }}>
      {list.length === 0 && <p className="text-muted-foreground">{w.rules.noPlaces}</p>}
      {list.map((p, n) => (
        <div key={n} className="flex items-center gap-2">
          <Input className="max-w-40" aria-label={w.rules.place} placeholder={w.rules.place} maxLength={60} disabled={!manage} value={p.platform} onChange={(e) => setList(list.map((x, i) => (i === n ? { ...x, platform: e.target.value } : x)))} />
          <Input aria-label={w.rules.url} placeholder="https://" type="url" maxLength={500} disabled={!manage} value={p.url} onChange={(e) => setList(list.map((x, i) => (i === n ? { ...x, url: e.target.value } : x)))} />
          {manage && <IconButton type="button" size="sm" aria-label={`${w.remove}: ${p.platform}`} onClick={() => setList(list.filter((_, i) => i !== n))}><X className="h-4 w-4" aria-hidden="true" /></IconButton>}
        </div>
      ))}
      <ErrorCallout error={save.error} />
      {manage && (
        <div className="flex gap-2">
          <Button type="submit" size="sm" loading={save.isPending} disabled={!ready}>{save.isSuccess ? w.saved : w.save}</Button>
          <Button type="button" size="sm" variant="outline" disabled={list.length >= 20} onClick={() => setList([...list, { platform: '', url: '' }])}><Plus className="h-4 w-4" aria-hidden="true" />{w.add}</Button>
        </div>
      )}
    </KeepForm>
  );
}

function Pace({ settings, manage }: { settings: CommunitySettings; manage: boolean }) {
  const w = useWords();
  const [engage, setEngage] = useState(String(settings.engage_per_day));
  const [follow, setFollow] = useState(String(settings.follow_up_days));
  const save = useSettings();
  const whole = (text: string, max: number) => /^\d+$/.test(text) && Number(text) <= max;
  const ready = whole(engage, 20) && whole(follow, 7) && !save.isPending;
  return (
    <KeepForm className="space-y-3 p-4 text-sm" {...fresh(save)} onSubmit={(e) => { e.preventDefault(); if (ready) save.mutate({ engage_per_day: Number(engage), follow_up_days: Number(follow) }); }}>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={w.rules.engage} hint={w.rules.off}>{({ id }) => <Input id={id} type="number" min={0} max={20} disabled={!manage} value={engage} onChange={(e) => setEngage(e.target.value)} />}</Field>
        <Field label={w.rules.follow} hint={w.rules.off}>{({ id }) => <Input id={id} type="number" min={0} max={7} disabled={!manage} value={follow} onChange={(e) => setFollow(e.target.value)} />}</Field>
      </div>
      <ErrorCallout error={save.error} />
      {manage && <Button type="submit" size="sm" loading={save.isPending} disabled={!ready}>{save.isSuccess ? w.saved : w.save}</Button>}
    </KeepForm>
  );
}

/** What is hidden by itself, what is answered by itself, where reviews are read and how much a day. */
export function Rules({ data, manage }: PartProps) {
  const w = useWords();
  return (
    <div className="space-y-4">
      <Section title={w.rules.guard}><GuardForm guard={data.settings.guard} manage={manage} /></Section>
      <KeywordRules manage={manage} />
      <Section title={w.rules.places}><Places settings={data.settings} manage={manage} /></Section>
      <Section title={w.rules.pace}><Pace settings={data.settings} manage={manage} /></Section>
    </div>
  );
}
