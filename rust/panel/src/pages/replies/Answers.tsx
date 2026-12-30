import { KeepForm } from '@/lib/keepForm';
import { useState } from 'react';
import { Link } from 'react-router-dom';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import { getCommunity, isCrisisSituation, setCommunity, SITUATIONS, type SavedReply, type Situation } from '@/api/community';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, IconButton, Switch, Textarea } from '@/components/ui';
import { putBack, useSayRemoved } from '@/lib/said';
import { selectClass, useInboxMutation } from '../InboxShared';
import { fresh, Section, useSettings, type PartProps } from './shared';
import { starterReplies, useWords } from './words';

/** Enough of a reply's words to tell it from the others. */
const shortly = (r: SavedReply) => r.text.slice(0, 40);

function Editor({ reply, all, onClose }: { reply: SavedReply | null; all: SavedReply[]; onClose: () => void }) {
  const w = useWords();
  const [situation, setSituation] = useState<Situation>(reply?.situation ?? 'question');
  const [text, setText] = useState(reply?.text ?? '');
  const save = useSettings(onClose, w.saved);
  const submit = () => {
    if (!text.trim() || save.isPending) return;
    // Whoever writes the words here is a person: a crisis statement they save is approved.
    const next: SavedReply = { key: reply?.key ?? crypto.randomUUID(), situation, text: text.trim(), approved: isCrisisSituation(situation) };
    save.mutate({ replies: reply ? all.map((r) => (r.key === reply.key ? next : r)) : [...all, next] });
  };
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!save.isPending}>
        <KeepForm className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); submit(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{reply ? w.edit : w.answers.add}</DialogTitle></DialogHeader>
          <Field label={w.answers.situation}>{({ id }) => (
            <select id={id} className={selectClass} value={situation} onChange={(e) => setSituation(e.target.value as Situation)}>
              {SITUATIONS.map((s) => <option key={s} value={s}>{w.answers.situations[s]}</option>)}
            </select>
          )}</Field>
          <Field label={w.answers.text}>{({ id }) => <Textarea id={id} rows={5} maxLength={1000} value={text} onChange={(e) => setText(e.target.value)} />}</Field>
          <ErrorCallout error={save.error} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" loading={save.isPending} disabled={!text.trim()}>{w.save}</Button>
          </DialogFooter>
        </KeepForm>
      </DialogContent>
    </Dialog>
  );
}

function AwayText({ away, hoursSet }: { away: { on: boolean; text: string }; hoursSet: boolean }) {
  const w = useWords();
  const [on, setOn] = useState(away.on);
  const [text, setText] = useState(away.text);
  const save = useSettings();
  const ready = (!on || !!text.trim()) && !save.isPending;
  return (
    <KeepForm className="space-y-3 p-4 text-sm" {...fresh(save)} onSubmit={(e) => { e.preventDefault(); if (ready) save.mutate({ away: { on, text: text.trim() } }); }}>
      <label className="flex min-h-11 items-center gap-3"><Switch checked={on} onCheckedChange={setOn} aria-label={w.answers.awayOn} />{w.answers.awayOn}</label>
      <Textarea aria-label={w.answers.away} rows={3} maxLength={1000} value={text} onChange={(e) => setText(e.target.value)} />
      <ErrorCallout error={save.error} />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" loading={save.isPending} disabled={!ready}>{save.isSuccess ? w.saved : w.save}</Button>
        {on && !hoursSet && <Button asChild size="sm" variant="outline"><Link to="/capabilities">{w.answers.setHours}</Link></Button>}
      </div>
    </KeepForm>
  );
}

/** The answers the business would give, by situation; the crisis statements carry their approval. */
export function Answers({ data, manage }: PartProps) {
  const w = useWords();
  const all = data.settings.replies;
  const [editing, setEditing] = useState<SavedReply | 'new' | null>(null);
  const save = useSettings();
  const sayRemoved = useSayRemoved();
  const remove = useInboxMutation((r: SavedReply) => setCommunity({ replies: all.filter((x) => x.key !== r.key) }));
  const restore = useInboxMutation(async ({ reply, at }: { reply: SavedReply; at: number }) => setCommunity({ replies: putBack((await getCommunity()).settings.replies, reply, at) }));
  const takeAway = (r: SavedReply) => {
    const at = all.indexOf(r);
    void remove.mutateAsync(r).then(() => sayRemoved(shortly(r), () => restore.mutateAsync({ reply: r, at })), () => undefined);
  };
  const busy = save.isPending || remove.isPending;
  return (
    <div className="space-y-4">
      <Section title={w.tabs.answers} action={manage && all.length > 0 && <Button size="sm" onClick={() => setEditing('new')}><Plus className="h-4 w-4" aria-hidden="true" />{w.answers.add}</Button>}>
        {all.length === 0 ? (
          <div className="space-y-3 p-4 text-sm">
            <p className="text-muted-foreground">{w.answers.none}</p>
            {manage && (
              <div className="flex flex-wrap gap-2">
                <Button size="sm" loading={save.isPending} onClick={() => save.mutate({ replies: starterReplies() })}>{w.answers.start}</Button>
                <Button size="sm" variant="outline" onClick={() => setEditing('new')}>{w.answers.add}</Button>
              </div>
            )}
          </div>
        ) : SITUATIONS.filter((s) => all.some((r) => r.situation === s)).map((s) => (
          <div key={s} className="border-b border-border p-4 last:border-b-0">
            <h3 className="mb-2 text-xs font-semibold text-muted-foreground">{w.answers.situations[s]}</h3>
            <ul className="space-y-2">
              {all.filter((r) => r.situation === s).map((r) => (
                <li key={r.key} className="flex items-start gap-2 text-sm">
                  <p className="min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere]">{r.text}</p>
                  {isCrisisSituation(s) && (r.approved
                    ? <Badge tone="success">{w.answers.approved}</Badge>
                    : manage
                      ? <Button size="sm" disabled={busy} onClick={() => save.mutate({ replies: all.map((x) => (x.key === r.key ? { ...x, approved: true } : x)) })}>{w.answers.approve}</Button>
                      : <Badge tone="warning">{w.answers.waiting}</Badge>)}
                  {manage && <>
                    <IconButton size="sm" aria-label={`${w.edit}: ${shortly(r)}`} onClick={() => setEditing(r)}><Pencil className="h-4 w-4" aria-hidden="true" /></IconButton>
                    <IconButton size="sm" aria-label={`${w.remove}: ${shortly(r)}`} disabled={busy} onClick={() => takeAway(r)}><Trash2 className="h-4 w-4" aria-hidden="true" /></IconButton>
                  </>}
                </li>
              ))}
            </ul>
          </div>
        ))}
        {(save.error ?? remove.error) && <div className="p-4"><ErrorCallout error={save.error ?? remove.error} /></div>}
      </Section>
      {manage && <Section title={w.answers.away}><AwayText away={data.settings.away} hoursSet={data.hours_set} /></Section>}
      {editing && <Editor reply={editing === 'new' ? null : editing} all={all} onClose={() => setEditing(null)} />}
    </div>
  );
}
