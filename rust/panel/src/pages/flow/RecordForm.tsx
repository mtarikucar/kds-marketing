import { useRef, useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ChevronDown, Plus, Send } from 'lucide-react';
import { emitFlowRecord, giveFlowRecord, type FormatField } from '@/api/flow';
import type { WorkspaceModule } from '@/api/modules';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Checkbox, Disclosure, Input, Textarea, toast } from '@/components/ui';
import { fieldLabel, flowKey, useFlowGraph, useKindWords } from '@/lib/flow';
import { FormField } from '@/pages/modules/FormField';
import { useFlowCopy } from './copy';

const selectClass = 'h-10 w-full rounded-md border border-input bg-background px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

const lines = (text: string) => text.split('\n').map((l) => l.trim()).filter(Boolean);
/** `1.250,5` and `1250.5` alike; null when it is no number. */
export function numberOf(text: string): number | null {
  const raw = text.trim().replace(/\s/g, '');
  const plain = raw.includes(',') ? raw.replace(/\./g, '').replace(',', '.') : raw;
  return plain !== '' && Number.isFinite(Number(plain)) ? Number(plain) : null;
}

/** A field's value from what a person typed; undefined when it is empty or does not read as its type. */
export function valueOf(field: FormatField, typed: string): unknown {
  const text = typed.trim();
  if (!text) return undefined;
  switch (field.type) {
    case 'number': return numberOf(text) ?? undefined;
    case 'boolean': return text === 'true';
    case 'list': return lines(text);
    case 'object': {
      const pairs = lines(text).map((line) => {
        const at = line.indexOf(':');
        return at < 1 ? null : [line.slice(0, at).trim(), line.slice(at + 1).trim()] as const;
      });
      if (pairs.some((p) => !p || !p[1])) return undefined;
      return Object.fromEntries((pairs as (readonly [string, string])[]).map(([k, v]) => [k, numberOf(v) ?? v]));
    }
    default: return text;
  }
}

/** One field of a type, asked of a person. */
export function Field({ id, field, value, onChange }: { id: string; field: FormatField; value: string; onChange: (v: string) => void }) {
  const copy = useFlowCopy();
  const { tr } = useKindWords();
  const label = fieldLabel(field.name, tr);
  if (field.type === 'boolean') {
    return <label className="flex items-center gap-2 text-sm"><Checkbox checked={value === 'true'} onCheckedChange={(v) => onChange(v === true ? 'true' : '')} />{label}</label>;
  }
  const many = field.type === 'list' || field.type === 'object';
  return (
    <FormField label={label} htmlFor={id}>
      {many
        ? <Textarea id={id} rows={3} required={field.required} value={value} placeholder={copy(field.type === 'list' ? 'onePerLine' : 'pairPerLine')} onChange={(e) => onChange(e.target.value)} />
        : <Input id={id} type={field.type === 'date' ? 'date' : 'text'} inputMode={field.type === 'number' ? 'decimal' : undefined} required={field.required} value={value} autoComplete="off" onChange={(e) => onChange(e.target.value)} />}
    </FormField>
  );
}

/**
 * A record written by a person: `give` puts one into this module's inbox with no other module
 * behind it (owner 2026-12-22: every module works without another), `emit` sends one it produced.
 * The fields asked are the kind's own format, which the server checks.
 */
export function RecordForm({ mode, module, onSent }: { mode: 'give' | 'emit'; module: WorkspaceModule; onSent: () => void }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const graph = useFlowGraph();
  const kinds = (mode === 'give' ? module.blueprint.consumes : module.blueprint.produces) ?? [];
  const [kind, setKind] = useState(kinds[0] ?? '');
  const [title, setTitle] = useState('');
  const [summary, setSummary] = useState('');
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [open, setOpen] = useState(false);
  // One key per form: a second press answers the same record.
  const key = useRef(crypto.randomUUID());
  const fields = graph.data?.kinds.find((k) => k.key === kind)?.fields ?? [];
  const needed = fields.filter((f) => f.required);
  const optional = fields.filter((f) => !f.required && !f.name.endsWith('_id'));
  const data = Object.fromEntries(fields.map((f) => [f.name, valueOf(f, typed[f.name] ?? '')]).filter(([, v]) => v !== undefined));
  const ready = !graph.isLoading && !!title.trim() && needed.every((f) => f.name in data);
  const send = useMutation({
    mutationFn: () => (mode === 'give' ? giveFlowRecord : emitFlowRecord)({
      module_id: module.blueprint.id, kind, title: title.trim(), summary: summary.trim(), data, request_key: key.current,
    }),
    onSuccess: async (result) => {
      key.current = crypto.randomUUID();
      toast.success(mode === 'give' ? copy('given') : copy('sent', result.consumers.length));
      setTitle(''); setSummary(''); setTyped({}); setOpen(false);
      await Promise.all([
        client.invalidateQueries({ queryKey: ['flow-records', workspaceId] }),
        client.invalidateQueries({ queryKey: flowKey(workspaceId) }),
      ]);
      onSent();
    },
  });
  const id = `flow-${mode}`;
  const Icon = mode === 'give' ? Plus : Send;
  if (!open) return <Button variant="outline" className="justify-start" onClick={() => setOpen(true)}><Icon className="h-4 w-4" aria-hidden="true" />{copy(mode)}</Button>;
  const submit = (event: FormEvent) => { event.preventDefault(); if (ready && !send.isPending) send.mutate(); };
  const input = (f: FormatField) => <Field key={f.name} id={`${id}-${f.name}`} field={f} value={typed[f.name] ?? ''} onChange={(v) => setTyped((now) => ({ ...now, [f.name]: v }))} />;
  return (
    <form onSubmit={submit} aria-label={copy(mode)} className="flex min-w-0 flex-col gap-4 rounded-lg border border-border p-4">
      <button type="button" aria-expanded className="flex items-center justify-between text-sm font-medium" onClick={() => setOpen(false)}>{copy(mode)}<ChevronDown className="h-4 w-4 rotate-180" aria-hidden="true" /></button>
      {kinds.length > 1 && <FormField label={copy('kind')} htmlFor={`${id}-kind`}><select id={`${id}-kind`} className={selectClass} value={kind} onChange={(e) => { setKind(e.target.value); setTyped({}); }}>{kinds.map((k) => <option key={k} value={k}>{words.name(k)}</option>)}</select></FormField>}
      <FormField label={copy('recordTitle')} htmlFor={`${id}-title`}><Input id={`${id}-title`} value={title} onChange={(e) => setTitle(e.target.value)} required maxLength={200} autoComplete="off" /></FormField>
      {needed.map(input)}
      <FormField label={copy('summary')} htmlFor={`${id}-summary`}><Textarea id={`${id}-summary`} value={summary} onChange={(e) => setSummary(e.target.value)} maxLength={4000} rows={3} /></FormField>
      {optional.length > 0 && <Disclosure title={copy('moreFields')}><div className="flex flex-col gap-4">{optional.map(input)}</div></Disclosure>}
      <ErrorCallout error={send.error} />
      <Button type="submit" size="sm" className="self-start" loading={send.isPending} disabled={!ready}><Icon className="h-4 w-4" aria-hidden="true" />{copy(mode === 'give' ? 'give' : 'send')}</Button>
    </form>
  );
}
