import { useState } from 'react';
import { Check, Copy, ExternalLink, Plus } from 'lucide-react';
import * as api from '@/api/community';
import { HAND_JOBS, type CommunityRecord, type HandJob } from '@/api/community';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, Input, Textarea } from '@/components/ui';
import { InboxTime, selectClass, useInboxMutation } from '../InboxShared';
import { Section, type PartProps } from './shared';
import { useWords } from './words';

const isUrl = (text: string) => /^https?:\/\/\S+$/.test(text);

function NewHand({ onClose }: { onClose: () => void }) {
  const w = useWords();
  const [job, setJob] = useState<HandJob>('pin');
  const [title, setTitle] = useState('');
  const [url, setUrl] = useState('');
  const [reply, setReply] = useState('');
  const save = useInboxMutation(
    () => api.openRecord({ kind: 'hand', job, title: title.trim(), url: url.trim() || undefined, reply: reply.trim() || undefined }),
    onClose,
  );
  const ready = !!title.trim() && (!url.trim() || isUrl(url.trim())) && !save.isPending;
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!save.isPending}>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (ready) save.mutate(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{w.hands.add}</DialogTitle></DialogHeader>
          <Field label={w.hands.job}>{({ id }) => (
            <select id={id} className={selectClass} value={job} onChange={(e) => setJob(e.target.value as HandJob)}>
              {HAND_JOBS.map((j) => <option key={j} value={j}>{w.hands.jobs[j]}</option>)}
            </select>
          )}</Field>
          <Field label={w.hands.what}>{({ id }) => <Input id={id} maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} />}</Field>
          <Field label={w.hands.url}>{({ id }) => <Input id={id} type="url" inputMode="url" placeholder="https://" maxLength={500} value={url} onChange={(e) => setUrl(e.target.value)} />}</Field>
          {(job === 'engage' || job === 'reply') && <Field label={w.hands.reply}>{({ id }) => <Textarea id={id} rows={3} maxLength={1000} value={reply} onChange={(e) => setReply(e.target.value)} />}</Field>}
          <ErrorCallout error={save.error} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" loading={save.isPending} disabled={!ready}>{w.add}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function HandRow({ row }: { row: CommunityRecord }) {
  const w = useWords();
  const [copied, setCopied] = useState(false);
  const done = useInboxMutation(() => api.updateRecord(row.id, { action: 'close' }));
  const { data } = row;
  return (
    <li className="space-y-2 px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone="info">{w.hands.jobs[data.job ?? 'other']}</Badge>
        <span className="min-w-0 flex-1 basis-52 font-medium [overflow-wrap:anywhere]">{data.title}</span>
        {data.platform && <Badge>{data.platform}</Badge>}
        <InboxTime at={row.opened_at} />
      </div>
      {data.reply && <p className="whitespace-pre-wrap rounded-md bg-surface-muted px-3 py-2">{data.reply}</p>}
      <div className="flex flex-wrap gap-2">
        {data.reply && (
          <Button size="sm" variant="outline" onClick={() => void navigator.clipboard?.writeText(data.reply!).then(() => setCopied(true))}>
            {copied ? <Check className="h-4 w-4" aria-hidden="true" /> : <Copy className="h-4 w-4" aria-hidden="true" />}{copied ? w.hands.copied : w.hands.copy}
          </Button>
        )}
        {data.url && <Button size="sm" variant="outline" asChild><a href={data.url} target="_blank" rel="noreferrer"><ExternalLink className="h-4 w-4" aria-hidden="true" />{w.hands.look}</a></Button>}
        <Button size="sm" loading={done.isPending} onClick={() => done.mutate()}>{w.hands.done}</Button>
      </div>
      <ErrorCallout error={done.error} />
    </li>
  );
}

/** What no platform lets Jeeta do, ready to be finished with one tap each on a phone. */
export function Hands({ data }: PartProps) {
  const w = useWords();
  const [adding, setAdding] = useState(false);
  const open = data.hands.filter((h) => !h.closed_at);
  return (
    <>
      <Section title={w.tabs.hands} action={<Button size="sm" onClick={() => setAdding(true)}><Plus className="h-4 w-4" aria-hidden="true" />{w.hands.add}</Button>}>
        {open.length
          ? <ul className="divide-y divide-border">{open.map((row) => <HandRow key={row.id} row={row} />)}</ul>
          : <p className="p-4 text-sm text-muted-foreground">{w.hands.none}</p>}
      </Section>
      {adding && <NewHand onClose={() => setAdding(false)} />}
    </>
  );
}
