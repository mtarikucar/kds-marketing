import { useState } from 'react';
import { Link } from 'react-router-dom';
import { ExternalLink, Plus } from 'lucide-react';
import * as api from '@/api/community';
import type { CommunityRecord, UpdateInput } from '@/api/community';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Badge, Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Disclosure, Field, Input, Textarea } from '@/components/ui';
import { Deadline, InboxTime, useInboxMutation, useMemberName } from '../InboxShared';
import { AskText, Section, type PartProps } from './shared';
import { fill, useWords } from './words';

function NewCase({ onClose }: { onClose: () => void }) {
  const w = useWords();
  const [title, setTitle] = useState('');
  const [topic, setTopic] = useState('');
  const [note, setNote] = useState('');
  const save = useInboxMutation(
    () => api.openRecord({ kind: 'case', title: title.trim(), topic: topic.trim() || undefined, note: note.trim() || undefined }),
    onClose,
  );
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !save.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!save.isPending}>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (title.trim() && !save.isPending) save.mutate(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{w.cases.add}</DialogTitle></DialogHeader>
          <Field label={w.cases.what}>{({ id }) => <Input id={id} maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} />}</Field>
          <Field label={w.cases.topic}>{({ id }) => <Input id={id} maxLength={80} placeholder={w.cases.topicHint} value={topic} onChange={(e) => setTopic(e.target.value)} />}</Field>
          <Field label={w.cases.note}>{({ id }) => <Textarea id={id} rows={3} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>
          <ErrorCallout error={save.error} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={save.isPending} onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" loading={save.isPending} disabled={!title.trim()}>{w.add}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function CaseRow({ row }: { row: CommunityRecord }) {
  const w = useWords();
  const member = useMemberName();
  const [ending, setEnding] = useState(false);
  const move = useInboxMutation((input: UpdateInput) => api.updateRecord(row.id, input), () => setEnding(false));
  const open = !row.closed_at;
  const { data } = row;
  return (
    <li className="space-y-2 px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 basis-60 font-medium [overflow-wrap:anywhere]">{data.title}</span>
        {data.topic && <Badge>{data.topic}</Badge>}
        {open && (data.replied_at ? <Badge tone="success">{w.cases.answered}</Badge> : <Badge tone="warning">{w.cases.waiting}</Badge>)}
        {open && !data.replied_at && row.due_at && <Deadline at={row.due_at} />}
        <InboxTime at={row.opened_at} />
      </div>
      {data.note && <p className="whitespace-pre-wrap text-muted-foreground">{data.note}</p>}
      {data.outcome && <p className="whitespace-pre-wrap">{data.outcome}</p>}
      <div className="flex flex-wrap items-center gap-2">
        {row.conversation_id && (
          <Button size="sm" variant="outline" asChild>
            <Link to={data.item_id ? `/replies/${row.conversation_id}` : `/inbox/${row.conversation_id}`}>{w.cases.conversation}</Link>
          </Button>
        )}
        {data.owner
          ? <span className="text-xs text-muted-foreground">{w.cases.owner}: {member(data.owner)}</span>
          : open && <Button size="sm" variant="ghost" disabled={move.isPending} onClick={() => move.mutate({ action: 'take' })}>{w.cases.take}</Button>}
        {open && !data.replied_at && <Button size="sm" variant="ghost" disabled={move.isPending} onClick={() => move.mutate({ action: 'replied' })}>{w.cases.replied}</Button>}
        {open && <Button size="sm" variant="ghost" disabled={move.isPending} onClick={() => { move.reset(); setEnding(true); }}>{w.cases.end}</Button>}
      </div>
      {!ending && <ErrorCallout error={move.error} />}
      <AskText
        open={ending} onOpenChange={setEnding} title={data.title} label={w.cases.outcome} confirm={w.cases.end}
        pending={move.isPending} error={move.error} onSubmit={(outcome) => move.mutate({ action: 'close', outcome })}
      />
    </li>
  );
}

function OutsideRow({ row }: { row: CommunityRecord }) {
  const w = useWords();
  const answered = useInboxMutation(() => api.updateRecord(row.id, { action: 'replied' }));
  const { data } = row;
  return (
    <li className="space-y-2 px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 basis-60 [overflow-wrap:anywhere]">{data.title}</span>
        {data.platform && <Badge>{data.platform}</Badge>}
        {data.rating && <Badge tone={data.rating <= 2 ? 'danger' : 'neutral'}>{fill(w.cases.stars, { n: data.rating })}</Badge>}
        {data.label && <Badge tone={data.label === 'complaint' ? 'warning' : 'neutral'}>{w.labels[data.label]}</Badge>}
        {row.closed_at && <Badge tone="success">{w.cases.answered}</Badge>}
        <InboxTime at={row.opened_at} />
      </div>
      {data.reply && <p className="whitespace-pre-wrap rounded-md bg-surface-muted px-3 py-2">{data.reply}</p>}
      <div className="flex flex-wrap gap-2">
        {data.url && <Button size="sm" variant="outline" asChild><a href={data.url} target="_blank" rel="noreferrer"><ExternalLink className="h-4 w-4" aria-hidden="true" />{w.cases.look}</a></Button>}
        {!row.closed_at && <Button size="sm" variant="ghost" loading={answered.isPending} onClick={() => answered.mutate()}>{w.cases.replied}</Button>}
      </div>
      <ErrorCallout error={answered.error} />
    </li>
  );
}

/** Complaints with who answers for them and how they ended, and what was read on other sites. */
export function Cases({ data }: PartProps) {
  const w = useWords();
  const [adding, setAdding] = useState(false);
  const open = data.cases.filter((c) => !c.closed_at);
  const ended = data.cases.filter((c) => c.closed_at);
  return (
    <div className="space-y-4">
      <Section title={w.tabs.cases} action={<Button size="sm" onClick={() => setAdding(true)}><Plus className="h-4 w-4" aria-hidden="true" />{w.cases.add}</Button>}>
        {open.length
          ? <ul className="divide-y divide-border">{open.map((row) => <CaseRow key={row.id} row={row} />)}</ul>
          : <p className="p-4 text-sm text-muted-foreground">{w.cases.none}</p>}
        {ended.length > 0 && (
          <div className="border-t border-border p-4">
            <Disclosure title={`${w.cases.ended} (${ended.length})`}><ul className="divide-y divide-border">{ended.map((row) => <CaseRow key={row.id} row={row} />)}</ul></Disclosure>
          </div>
        )}
      </Section>
      <Section title={w.cases.elsewhere}>
        {data.outside.length
          ? <ul className="divide-y divide-border">{data.outside.map((row) => <OutsideRow key={row.id} row={row} />)}</ul>
          : <p className="p-4 text-sm text-muted-foreground">{w.cases.noElsewhere}</p>}
      </Section>
      {adding && <NewCase onClose={() => setAdding(false)} />}
    </div>
  );
}
