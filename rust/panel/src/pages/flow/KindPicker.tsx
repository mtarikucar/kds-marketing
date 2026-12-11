import { FLOW_KINDS, useKindWords } from '@/lib/flow';
import { cn } from '@/components/ui';

/** Choose record kinds: each a toggle with its name and, as its title, what it is. */
export function KindPicker({ value, onChange, disabled, label }: { value: string[]; onChange: (next: string[]) => void; disabled?: boolean; label: string }) {
  const words = useKindWords();
  const toggle = (k: string) => onChange(value.includes(k) ? value.filter(v => v !== k) : [...value, k]);
  return <fieldset className="flex min-w-0 flex-col gap-2" disabled={disabled}>
    <legend className="mb-1 text-sm font-medium">{label}</legend>
    <div className="flex flex-wrap gap-2">
      {FLOW_KINDS.map(k => {
        const on = value.includes(k);
        return <button key={k} type="button" aria-pressed={on} title={words.hint(k)} onClick={() => toggle(k)}
          className={cn('min-h-9 rounded-full border px-3 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
            on ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border text-muted-foreground hover:text-foreground')}>
          {words.name(k)}
        </button>;
      })}
    </div>
  </fieldset>;
}
