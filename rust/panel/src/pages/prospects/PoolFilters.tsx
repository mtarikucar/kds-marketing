import { useEffect, useState, type ReactNode } from 'react';
import { Search, SlidersHorizontal, X } from 'lucide-react';
import type { ProspectStatus } from '@/api/types';
import {
  Button,
  cn,
  filterChip,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from '@/components/ui';
import { usePoolCopy, type PoolCopyKey } from './copy';
import type { FilterChoice } from './purpose';

/** One class the pool is narrowed by: its name, its choices and what is chosen (`''`: nothing). */
export interface Facet {
  name: string;
  /** What the group is called to a screen reader, when its short name says too little. */
  label: string;
  value: string;
  choices: readonly FilterChoice[];
  onChange: (value: string) => void;
}

/** The status tabs, in the order a prospect moves through them. */
const TABS: readonly { status: ProspectStatus | ''; label: PoolCopyKey }[] = [
  { status: '', label: 'tabAll' },
  { status: 'new', label: 'tabNew' },
  { status: 'qualified', label: 'tabQualified' },
  { status: 'promoted', label: 'tabContact' },
  { status: 'rejected', label: 'tabRejected' },
  { status: 'do_not_contact', label: 'tabBlocked' },
];

/** Choices of one class shown before "+N". */
const CHOICES_SHOWN = 8;
/** How long typing rests before the pool is searched. */
const SEARCH_REST_MS = 300;
const PHONE = '(max-width: 767px)';

function usePhone(): boolean {
  const [phone, setPhone] = useState(() => window.matchMedia(PHONE).matches);
  useEffect(() => {
    const list = window.matchMedia(PHONE);
    const read = () => setPhone(list.matches);
    list.addEventListener('change', read);
    return () => list.removeEventListener('change', read);
  }, []);
  return phone;
}

/** The search by name: what is typed goes up once typing rests; a cleared pool empties it. */
function NameSearch({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const copy = usePoolCopy();
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  useEffect(() => {
    if (text.trim() === value) return;
    const timer = window.setTimeout(() => onChange(text.trim()), SEARCH_REST_MS);
    return () => window.clearTimeout(timer);
    // `onChange` is made anew on every render; only what is typed restarts the wait.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text]);
  return (
    <div className="relative min-w-0 flex-1 md:w-60 md:flex-none">
      <Search aria-hidden="true" className="pointer-events-none absolute start-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
      <input
        type="search"
        aria-label={copy('searchLabel')}
        placeholder={copy('searchHint')}
        maxLength={120}
        value={text}
        onChange={(e) => setText(e.target.value)}
        className="h-10 w-full rounded-md border border-border-strong bg-surface pe-9 ps-9 text-base placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring md:h-8 md:text-sm [&::-webkit-search-cancel-button]:hidden"
      />
      {text && (
        <button
          type="button"
          aria-label={copy('searchClear')}
          onClick={() => {
            setText('');
            onChange('');
          }}
          className="absolute end-0 top-0 flex h-full w-9 items-center justify-center rounded-md text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <X aria-hidden="true" className="h-4 w-4" />
        </button>
      )}
    </div>
  );
}

/** One class in the panel: its choices as buttons, the empty ones left out, a long list folded. */
function FacetGroup({ facet }: { facet: Facet }) {
  const copy = usePoolCopy();
  const [all, setAll] = useState(false);
  const open = facet.choices.filter((c) => c.count !== 0 || c.value === facet.value);
  if (open.length === 0) return null;
  const shown = all ? open : open.filter((c, i) => i < CHOICES_SHOWN || c.value === facet.value);
  return (
    <div role="group" aria-label={facet.label} className="flex flex-col gap-2 border-b border-border py-3 first:pt-0 last:border-b-0">
      <h3 className="text-sm font-semibold">{facet.name}</h3>
      <div className="flex flex-wrap gap-1.5">
        {shown.map((c) => (
          <button
            key={c.value}
            type="button"
            aria-pressed={c.value === facet.value}
            onClick={() => facet.onChange(c.value === facet.value ? '' : c.value)}
            className={cn(filterChip(c.value === facet.value), 'max-w-full max-md:h-10')}
          >
            <span className="truncate">{c.label}</span>
            {c.count !== null && <span className="font-normal tabular-nums text-muted-foreground"> {c.count}</span>}
          </button>
        ))}
        {(all || shown.length < open.length) && (
          <button type="button" onClick={() => setAll((v) => !v)} className="h-8 px-2 text-caption font-medium text-primary hover:underline max-md:h-10">
            {all ? copy('showLess') : copy('fltMore', { n: open.length - shown.length })}
          </button>
        )}
      </div>
    </div>
  );
}

/** The one way into every class: a panel under the button, on a phone a sheet from the bottom. */
function FilterPanel({ facets, total, onClear }: { facets: readonly Facet[]; total: number | null; onClear: () => void }) {
  const copy = usePoolCopy();
  const phone = usePhone();
  const [open, setOpen] = useState(false);
  const chosen = facets.filter((f) => f.value).length;
  const trigger = (
    <Button variant="outline" className={cn('h-10 shrink-0 gap-2 px-3 md:h-8', chosen > 0 && 'border-primary text-primary')}>
      <SlidersHorizontal className="h-4 w-4" aria-hidden="true" />
      {copy('filter')}
      {chosen > 0 && <span className="flex h-5 min-w-5 items-center justify-center rounded-full bg-primary px-1 text-xs tabular-nums text-primary-foreground">{chosen}</span>}
    </Button>
  );
  const body: ReactNode = facets.map((f) => <FacetGroup key={f.name} facet={f} />);
  const foot = (
    <div className="flex items-center justify-between gap-2 border-t border-border pt-3">
      <Button variant="ghost" disabled={chosen === 0} onClick={onClear}>
        {copy('fltClearAll')}
      </Button>
      <Button onClick={() => setOpen(false)}>{total === null ? copy('fltDone') : copy('fltShow', { n: total })}</Button>
    </div>
  );
  if (phone) {
    return (
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetTrigger asChild>{trigger}</SheetTrigger>
        <SheetContent side="bottom" className="max-h-[85dvh] overflow-hidden rounded-t-xl" aria-describedby={undefined}>
          <SheetHeader>
            <SheetTitle>{copy('filters')}</SheetTitle>
          </SheetHeader>
          <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>
          {foot}
        </SheetContent>
      </Sheet>
    );
  }
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>{trigger}</PopoverTrigger>
      <PopoverContent
        align="end"
        aria-label={copy('filters')}
        className="flex max-h-[min(40rem,var(--radix-popover-content-available-height))] w-[34rem] max-w-[calc(100vw-2rem)] flex-col p-4"
      >
        <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>
        {foot}
      </PopoverContent>
    </Popover>
  );
}

/**
 * What narrows the pool, in one bar: the status with how many each holds, the search by name, the
 * panel with every other class, and under them what is chosen now, each let go with one press.
 */
export function PoolFilters({
  status,
  onStatus,
  countOf,
  search,
  onSearch,
  facets,
  total,
  onClear,
  className,
}: {
  status: ProspectStatus | '';
  onStatus: (status: ProspectStatus | '') => void;
  countOf: (status: ProspectStatus | '') => number | null;
  search: string;
  onSearch: (value: string) => void;
  facets: readonly Facet[];
  /** How many prospects everything chosen leaves; `null` while not counted. */
  total: number | null;
  onClear: () => void;
  className?: string;
}) {
  const copy = usePoolCopy();
  const chosen = facets.filter((f) => f.value);
  return (
    <div className={cn('flex min-w-0 flex-col gap-2.5 border-b border-border bg-surface px-4 py-2.5 md:px-6', className)}>
      <div className="flex min-w-0 flex-col gap-2.5 md:flex-row md:flex-wrap md:items-center md:justify-between">
        <div data-tour="prospects-status" role="group" aria-label={copy('tabs')} className="flex min-w-0 gap-1.5 overflow-x-auto max-md:-mx-4 max-md:px-4 max-md:[scrollbar-width:none]">
          {TABS.map(({ status: key, label }) => {
            const n = countOf(key);
            return (
              <button key={label} type="button" aria-pressed={status === key} onClick={() => onStatus(key)} className={cn(filterChip(status === key), 'max-md:h-9')}>
                {copy(label)}
                {n !== null && <span className="font-normal tabular-nums text-muted-foreground"> {n}</span>}
              </button>
            );
          })}
        </div>
        <div className="flex min-w-0 items-center gap-2 max-md:order-first">
          <NameSearch value={search} onChange={onSearch} />
          <FilterPanel facets={facets} total={total} onClear={onClear} />
        </div>
      </div>
      {chosen.length > 0 && (
        <div role="group" aria-label={copy('fltChosen')} className="flex min-w-0 flex-wrap items-center gap-1.5">
          {chosen.map((f) => {
            const text = `${f.name}: ${f.choices.find((c) => c.value === f.value)?.label ?? f.value}`;
            return (
              <button
                key={f.name}
                type="button"
                aria-label={copy('fltRemove', { label: text })}
                onClick={() => f.onChange('')}
                className={cn(filterChip(true), 'max-w-full max-md:h-9')}
              >
                <span className="truncate">{text}</span>
                <X aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
              </button>
            );
          })}
          <Button size="sm" variant="ghost" className="h-8 px-2 text-xs" onClick={onClear}>
            {copy('fltClear')}
          </Button>
        </div>
      )}
    </div>
  );
}
