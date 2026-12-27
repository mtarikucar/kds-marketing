import { useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { getBoard, putBoard, type BoardItem, type BoardKind, type FormField } from '@/api/board';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, Input, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Sheet, SheetContent, SheetHeader, SheetTitle, Textarea } from '@/components/ui';
import { boardWords } from './words';

const shown = (v: unknown): string => (Array.isArray(v) ? v.join('\n') : v == null ? '' : String(v));
/** What a person writes; the ids of other records are the agents' to set. */
const writable = (f: FormField) => !['id', 'ids', 'parts'].includes(f.shape);

function value(f: FormField, raw: string): unknown {
  const text = raw.trim();
  if (!text) return null;
  if (f.shape === 'lines') return text.split('\n').map((l) => l.trim()).filter(Boolean);
  return f.shape === 'number' ? Number(text) : text;
}

function Form({ kind, record, fields, onSaved }: { kind: BoardKind; record?: BoardItem; fields: FormField[]; onSaved: () => void }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const client = useQueryClient();
  const workspaceId = useSession().data?.current_workspace;
  const [title, setTitle] = useState(record?.title ?? '');
  const [draft, setDraft] = useState<Record<string, string>>({});
  // The writing rules are one record, and a channel is called what it is.
  const named = kind !== 'writing' && kind !== 'channel';
  const order = Object.keys(w.fields[kind]);
  const contest = ['prize', 'rules', 'permit', 'permit_why', 'draw_on', 'announced'];
  const type = draft.type ?? shown(record?.data.type);
  // A prize draw's and an event's own fields stand only on them.
  const fits = (key: string) => kind !== 'campaign' || (contest.includes(key) ? type === 'contest' : ['place', 'tasks'].includes(key) ? type === 'event' || type === 'live' : true);
  const list = fields.filter((f) => writable(f) && fits(f.key)).sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key));
  const now = (f: FormField) => draft[f.key] ?? shown(record?.data[f.key]);
  const ready = (!named || !!title.trim()) && list.every((f) => !f.required || !!now(f).trim());
  const save = useMutation({
    mutationFn: () => {
      const data: Record<string, unknown> = {};
      for (const f of list) {
        const v = value(f, now(f));
        if (draft[f.key] !== undefined && (v !== null || record?.data[f.key] !== undefined)) data[f.key] = v;
      }
      return putBoard({ ...(record ? { id: record.id } : { kind }), title: named ? title.trim() : kind === 'channel' && !record ? w.choices[draft.channel ?? ''] : undefined, data });
    },
    onSuccess: async () => { await client.invalidateQueries({ queryKey: ['board', workspaceId] }); onSaved(); },
  });
  const field = (label: string, input: ReactNode, key: string) => <label key={key} className="flex flex-col gap-1 text-sm font-medium">{label}{input}</label>;
  return (
    <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (ready && !save.isPending) save.mutate(); }}>
      {named && field(w.title, <Input required maxLength={160} value={title} onChange={(e) => setTitle(e.target.value)} className="font-normal" />, 'title')}
      {list.map((f) => {
        const label = w.fields[kind][f.key] ?? f.key;
        const set = (v: string) => setDraft((d) => ({ ...d, [f.key]: v }));
        if (f.shape === 'choice') {
          return (
            <div key={f.key} className="flex flex-col gap-1 text-sm font-medium">{label}
              <Select value={now(f)} onValueChange={set}>
                <SelectTrigger aria-label={label}><SelectValue /></SelectTrigger>
                <SelectContent>{(f.choices ?? []).map((c) => <SelectItem key={c} value={c}>{w.choices[c] ?? c}</SelectItem>)}</SelectContent>
              </Select>
            </div>
          );
        }
        if (f.shape === 'lines' || (f.shape === 'text' && (f.most ?? 0) >= 300)) {
          return field(label, <Textarea rows={f.shape === 'lines' ? 4 : 2} required={f.required} maxLength={f.shape === 'text' ? f.most : undefined} placeholder={f.shape === 'lines' ? w.lines : undefined} value={now(f)} onChange={(e) => set(e.target.value)} className="font-normal" />, f.key);
        }
        const type = f.shape === 'day' ? 'date' : f.shape === 'number' ? 'number' : f.shape === 'link' ? 'url' : 'text';
        return field(label, <Input type={type} required={f.required} max={f.shape === 'number' ? f.most : undefined} maxLength={f.shape === 'text' ? f.most : undefined} value={now(f)} onChange={(e) => set(e.target.value)} className="font-normal" />, f.key);
      })}
      <ErrorCallout error={save.error} />
      <Button type="submit" loading={save.isPending} disabled={!ready}>{w.save}</Button>
    </form>
  );
}

/** Writes a record or changes one: its fields are the server's own form for the kind. */
export function RecordSheet({ kind, record, onClose }: { kind: BoardKind; record?: BoardItem; onClose: () => void }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const workspaceId = useSession().data?.current_workspace;
  const form = useQuery({ queryKey: ['board-form', workspaceId, kind], queryFn: () => getBoard(kind), enabled: !!workspaceId, staleTime: Infinity });
  return (
    <Sheet open onOpenChange={(open) => { if (!open) onClose(); }}>
      <SheetContent className="sm:max-w-md" aria-describedby={undefined}>
        <SheetHeader><SheetTitle>{record ? (kind === 'writing' ? w.kinds.writing : record.title) : w.add[kind]}</SheetTitle></SheetHeader>
        <QueryState query={form}>{form.data?.form && <Form kind={kind} record={record} fields={form.data.form} onSaved={onClose} />}</QueryState>
      </SheetContent>
    </Sheet>
  );
}
