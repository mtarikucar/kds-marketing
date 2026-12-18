import { Plus, X } from 'lucide-react';
import type { FormatField } from '@/api/flow';
import { cn, Input } from '@/components/ui';
import { useKindWords } from '@/lib/flow';
import { useFlowCopy } from './copy';

const TYPES: FormatField['type'][] = ['text', 'number', 'date', 'boolean', 'list', 'object', 'any'];

/** A field's name as the server keeps it: lowercase letters, digits and _. */
export function fieldNameOf(text: string): string {
  return text.trim().toLocaleLowerCase('tr').replace(/[çğıöşü]/g, c => ({ ç: 'c', ğ: 'g', ı: 'i', ö: 'o', ş: 's', ü: 'u' })[c] ?? c)
    .replace(/[^a-z0-9]+/g, '_').replace(/^[^a-z]+/, '').slice(0, 40);
}

/**
 * The format of a kind a module brings: its fields, each a name, a type and whether a record must
 * carry it. Whatever gives records in this format may connect where this kind goes.
 */
export function FormatEditor({ kind, value, onChange, disabled }: { kind: string; value: FormatField[]; onChange: (next: FormatField[]) => void; disabled?: boolean }) {
  const copy = useFlowCopy();
  const words = useKindWords();
  const set = (i: number, f: Partial<FormatField>) => onChange(value.map((x, j) => (j === i ? { ...x, ...f } : x)));
  return <fieldset className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-3" disabled={disabled} aria-label={copy('formatOf', words.name(kind))}>
    <legend className="px-1 text-sm font-medium">{copy('formatOf', words.name(kind))}</legend>
    {value.map((f, i) => <div key={i} className="flex items-center gap-2">
      <Input aria-label={copy('fieldName')} placeholder={copy('fieldName')} value={f.name} maxLength={40} className="h-9 min-w-0 flex-1"
        onChange={e => set(i, { name: fieldNameOf(e.target.value) })} />
      <select aria-label={copy('fieldType')} value={f.type} onChange={e => set(i, { type: e.target.value as FormatField['type'] })}
        className="h-9 rounded-md border border-border bg-background px-2 text-sm">
        {TYPES.map(t => <option key={t} value={t}>{copy(`type_${t}`)}</option>)}
      </select>
      <button type="button" aria-pressed={!!f.required} title={copy('fieldRequired')} onClick={() => set(i, { required: !f.required })}
        className={cn('h-9 rounded-full border px-3 text-xs', f.required ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border text-muted-foreground')}>{copy('fieldRequired')}</button>
      <button type="button" aria-label={copy('removeField')} onClick={() => onChange(value.filter((_, j) => j !== i))}
        className="rounded p-1 text-muted-foreground hover:text-foreground"><X className="h-4 w-4" aria-hidden="true" /></button>
    </div>)}
    <button type="button" onClick={() => onChange([...value, { name: '', type: 'text', required: value.length === 0 }])}
      className="inline-flex h-9 items-center gap-1 self-start rounded-full border border-dashed border-border-strong px-3 text-sm text-muted-foreground hover:text-foreground">
      <Plus className="h-4 w-4" aria-hidden="true" />{copy('addField')}
    </button>
  </fieldset>;
}
