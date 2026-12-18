import { useState } from 'react';
import { Plus } from 'lucide-react';
import { FLOW_KINDS, formatLine, kindKeyOf, useFlowGraph, useKindWords } from '@/lib/flow';
import { cn, Input } from '@/components/ui';
import { useFlowCopy } from './copy';

/**
 * Choose record kinds: each a toggle with its name and, as its title, what it is. Jeeta's kinds,
 * the ones the workspace's own modules named, and any new one typed here: the list is open.
 */
export function KindPicker({ value, onChange, disabled, label }: { value: string[]; onChange: (next: string[]) => void; disabled?: boolean; label: string }) {
  const words = useKindWords();
  const copy = useFlowCopy();
  const graph = useFlowGraph();
  const [typed, setTyped] = useState('');
  const own = (graph.data?.kinds ?? []).filter(k => k.own).map(k => k.key);
  const all = [...new Set<string>([...FLOW_KINDS, ...own, ...value])];
  const toggle = (k: string) => onChange(value.includes(k) ? value.filter(v => v !== k) : [...value, k]);
  const key = kindKeyOf(typed);
  const add = () => { if (key && !value.includes(key)) onChange([...value, key]); setTyped(''); };
  return <fieldset className="flex min-w-0 flex-col gap-2" disabled={disabled}>
    <legend className="mb-1 text-sm font-medium">{label}</legend>
    <div className="flex flex-wrap gap-2">
      {all.map(k => {
        const on = value.includes(k);
        const fields = formatLine(graph.data?.kinds.find(x => x.key === k)?.fields);
        return <button key={k} type="button" aria-pressed={on} title={[words.hint(k), fields].filter(Boolean).join('\n')} onClick={() => toggle(k)}
          className={cn('min-h-9 rounded-full border px-3 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
            on ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border text-muted-foreground hover:text-foreground')}>
          {words.name(k)}
        </button>;
      })}
      <span className="inline-flex items-center gap-1">
        <Input aria-label={copy('newKind')} placeholder={copy('newKind')} value={typed} maxLength={40} className="h-9 w-36"
          onChange={e => setTyped(e.target.value)} onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); add(); } }} />
        <button type="button" aria-label={copy('addKind')} title={copy('addKind')} disabled={!key} onClick={add}
          className="inline-flex h-9 w-9 items-center justify-center rounded-full border border-dashed border-border-strong text-muted-foreground hover:text-foreground disabled:opacity-40"><Plus className="h-4 w-4" aria-hidden="true" /></button>
      </span>
    </div>
  </fieldset>;
}
