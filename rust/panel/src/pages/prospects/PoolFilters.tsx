import { useEffect, useId, useState, type ReactNode } from 'react';
import { ArrowDown, ArrowDownUp, ArrowUp, Check, ChevronDown, Search, SlidersHorizontal, X } from 'lucide-react';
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
import { usePoolCopy } from './copy';
import type { FilterChoice } from './purpose';
import { sameSort, type PoolSort } from './view';

/** One order of the list, in the words of its field ("highest first"). */
export interface SortChoice {
  sort: PoolSort;
  label: string;
}

/** One thing the pool knows of a prospect: ordered by, narrowed by, or both. */
export interface PoolField {
  key: string;
  name: string;
  sorts: readonly SortChoice[];
  /** Nothing to choose from: only an order. */
  choices: readonly FilterChoice[];
  values: readonly string[];
  /** One value at a time, not any of several. */
  single?: boolean;
  onChange: (values: string[]) => void;
}

/** A menu with more choices than this has a search of its own. */
const SEARCHED_FROM = 9;
/** Choices of one class shown in the phone's sheet before "+N". */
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

/** Letters as a person means them in a search: `İ`, `I` and `ı` are all `i`, accents count for nothing. */
const plain = (text: string) =>
  text
    .toLocaleLowerCase('tr')
    .replace(/ı/g, 'i')
    .normalize('NFD')
    .replace(/\p{M}/gu, '');

/** The choices worth showing: those some prospect holds, and those chosen. */
const offered = (field: PoolField) => field.choices.filter((c) => c.count !== 0 || field.values.includes(c.value));

function toggled(field: PoolField, value: string): string[] {
  if (field.values.includes(value)) return field.values.filter((v) => v !== value);
  return field.single ? [value] : [...field.values, value];
}

/** What is chosen of a field, short: the first value's name and how many more. */
function chosenWords(field: PoolField): string {
  const label = (value: string) => field.choices.find((c) => c.value === value)?.label ?? value;
  const [first, ...more] = field.values;
  if (first === undefined) return '';
  return more.length ? `${label(first)} +${more.length}` : label(first);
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
    <div className="relative min-w-0 max-md:w-full md:w-52 md:shrink-0 xl:w-60">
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

/** One order as a line to press; the one in force is ticked. */
function SortLine({ choice, sort, onSort }: { choice: SortChoice; sort: PoolSort; onSort: (sort: PoolSort) => void }) {
  const on = sameSort(choice.sort, sort);
  const Arrow = choice.sort.descending ? ArrowDown : ArrowUp;
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={() => onSort(choice.sort)}
      className={cn(
        'flex min-h-11 w-full items-center gap-2 rounded-md px-2 text-start text-sm hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring md:min-h-8',
        on && 'font-medium text-primary',
      )}
    >
      <Arrow aria-hidden="true" className={cn('h-4 w-4 shrink-0', !on && 'text-muted-foreground')} />
      <span className="flex-1">{choice.label}</span>
      {on && <Check aria-hidden="true" className="h-4 w-4 shrink-0" />}
    </button>
  );
}

/** A field's menu: its orders, then its values with how many hold each, any number of them chosen. */
function FieldMenu({ field, sort, onSort }: { field: PoolField; sort: PoolSort; onSort: (sort: PoolSort) => void }) {
  const copy = usePoolCopy();
  const [text, setText] = useState('');
  const all = offered(field);
  const shown = text.trim() ? all.filter((c) => plain(c.label).includes(plain(text.trim()))) : all;
  return (
    <>
      {field.sorts.length > 0 && (
        <div role="group" aria-label={copy('sortGroup')} className={cn('p-1.5', field.choices.length > 0 && 'border-b border-border')}>
          {field.sorts.map((choice) => (
            <SortLine key={choice.label} choice={choice} sort={sort} onSort={onSort} />
          ))}
        </div>
      )}
      {field.choices.length > 0 && (
        <>
          {all.length >= SEARCHED_FROM && (
            <div className="border-b border-border p-1.5">
              <input
                type="search"
                aria-label={copy('fltSearch', { name: field.name })}
                placeholder={copy('fltSearchHint')}
                value={text}
                onChange={(e) => setText(e.target.value)}
                className="h-8 w-full rounded-md bg-surface-muted px-2.5 text-sm placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              />
            </div>
          )}
          <div role="group" aria-label={field.name} className="min-h-0 flex-1 overflow-y-auto p-1.5">
            {shown.map((c) => {
              const on = field.values.includes(c.value);
              return (
                <label key={c.value} className="flex min-h-8 cursor-pointer items-center gap-2.5 rounded-md px-2 py-1 text-sm hover:bg-surface-muted has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring">
                  <input type="checkbox" className="h-4 w-4 shrink-0 outline-none" checked={on} onChange={() => field.onChange(toggled(field, c.value))} />
                  <span className={cn('min-w-0 flex-1 break-words', on && 'font-medium')}>{c.label}</span>
                  {c.count !== null && <span className="shrink-0 tabular-nums text-muted-foreground">{c.count}</span>}
                </label>
              );
            })}
            {shown.length === 0 && <p className="px-2 py-1.5 text-sm text-muted-foreground">{copy('fltNone')}</p>}
          </div>
          {field.values.length > 0 && (
            <div className="border-t border-border p-1.5">
              <Button size="sm" variant="ghost" className="w-full" onClick={() => field.onChange([])}>
                {copy('fltClear')}
              </Button>
            </div>
          )}
        </>
      )}
    </>
  );
}

/** A field as one button: its name, what is chosen of it, and the order when the list goes by it. */
function FieldButton({ field, sort, onSort }: { field: PoolField; sort: PoolSort; onSort: (sort: PoolSort) => void }) {
  const copy = usePoolCopy();
  const [open, setOpen] = useState(false);
  const order = field.sorts.find((s) => sameSort(s.sort, sort));
  const Arrow = sort.descending ? ArrowDown : ArrowUp;
  const words = chosenWords(field);
  return (
    <span className="inline-flex max-w-full">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          className={cn(filterChip(!!words), 'min-w-0', words && 'rounded-e-none border-e-0 pe-1.5', !words && order && 'border-border-strong text-foreground')}
        >
          <span className="truncate">{words ? `${field.name}: ${words}` : field.name}</span>
          {order ? (
            <>
              <span className="sr-only">, {order.label}</span>
              <Arrow aria-hidden="true" className="h-3.5 w-3.5 shrink-0 text-primary" />
            </>
          ) : (
            <ChevronDown aria-hidden="true" className="h-3.5 w-3.5 shrink-0 opacity-60" />
          )}
        </PopoverTrigger>
        <PopoverContent
          align="start"
          aria-label={field.name}
          className="flex max-h-[min(28rem,var(--radix-popover-content-available-height))] w-64 flex-col p-0"
        >
          <FieldMenu
            field={field}
            sort={sort}
            onSort={(next) => {
              onSort(next);
              setOpen(false);
            }}
          />
        </PopoverContent>
      </Popover>
      {words && (
        <button
          type="button"
          aria-label={copy('fltRemove', { label: field.name })}
          onClick={() => field.onChange([])}
          className={cn(filterChip(true), 'rounded-s-none border-s-0 px-1.5')}
        >
          <X aria-hidden="true" className="h-3.5 w-3.5" />
        </button>
      )}
    </span>
  );
}

/** One class in the phone's sheet: its choices as buttons, a long list folded. */
function FieldGroup({ field }: { field: PoolField }) {
  const copy = usePoolCopy();
  const heading = useId();
  const [all, setAll] = useState(false);
  const open = offered(field);
  if (open.length === 0) return null;
  const shown = all ? open : open.filter((c, i) => i < CHOICES_SHOWN || field.values.includes(c.value));
  return (
    <div role="group" aria-labelledby={heading} className="flex flex-col gap-2 border-b border-border py-3 first:pt-0 last:border-b-0">
      <h3 id={heading} className="text-sm font-semibold">{field.name}</h3>
      <div className="flex flex-wrap gap-1.5">
        {shown.map((c) => {
          const on = field.values.includes(c.value);
          return (
            <button key={c.value} type="button" aria-pressed={on} onClick={() => field.onChange(toggled(field, c.value))} className={cn(filterChip(on), 'h-10 max-w-full')}>
              <span className="truncate">{c.label}</span>
              {c.count !== null && <span className="font-normal tabular-nums text-muted-foreground"> {c.count}</span>}
            </button>
          );
        })}
        {(all || shown.length < open.length) && (
          <button type="button" onClick={() => setAll((v) => !v)} className="h-10 px-2 text-caption font-medium text-primary hover:underline">
            {all ? copy('showLess') : copy('fltMore', { n: open.length - shown.length })}
          </button>
        )}
      </div>
    </div>
  );
}

function BottomSheet({ title, trigger, open, onOpen, foot, children }: { title: string; trigger: ReactNode; open: boolean; onOpen: (open: boolean) => void; foot?: ReactNode; children: ReactNode }) {
  return (
    <Sheet open={open} onOpenChange={onOpen}>
      <SheetTrigger asChild>{trigger}</SheetTrigger>
      <SheetContent side="bottom" className="max-h-[85dvh] overflow-hidden rounded-t-xl" aria-describedby={undefined}>
        <SheetHeader>
          <SheetTitle>{title}</SheetTitle>
        </SheetHeader>
        <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
        {foot}
      </SheetContent>
    </Sheet>
  );
}

interface Props {
  search: string;
  onSearch: (value: string) => void;
  fields: readonly PoolField[];
  sort: PoolSort;
  onSort: (sort: PoolSort) => void;
  /** How many prospects everything chosen leaves; `null` while not counted. */
  total: number | null;
  onClear: () => void;
}

/** On a phone: the search, one sheet for the order, one for every filter, and what is chosen. */
function PhoneBar({ search, onSearch, fields, sort, onSort, total, onClear }: Props) {
  const copy = usePoolCopy();
  const [sheet, setSheet] = useState<'sort' | 'filter' | null>(null);
  const sorts = fields.filter((f) => f.sorts.length > 0);
  const by = sorts.find((f) => f.sorts.some((s) => sameSort(s.sort, sort)));
  const chosen = fields.filter((f) => f.values.length > 0);
  const Arrow = sort.descending ? ArrowDown : ArrowUp;
  return (
    <>
      <NameSearch value={search} onChange={onSearch} />
      <div data-tour="prospects-status" className="grid grid-cols-2 gap-2">
        <BottomSheet
          title={copy('sort')}
          open={sheet === 'sort'}
          onOpen={(open) => setSheet(open ? 'sort' : null)}
          trigger={
            <Button variant="outline" className="h-10 min-w-0 gap-2 px-3">
              <ArrowDownUp className="h-4 w-4 shrink-0" aria-hidden="true" />
              <span className="sr-only">{copy('sort')}: </span>
              <span className="truncate">{by?.name}</span>
              <Arrow className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            </Button>
          }
        >
          {sorts.map((f) => (
            <div key={f.key} role="group" aria-label={f.name} className="border-b border-border py-2 first:pt-0 last:border-b-0">
              <h3 className="px-2 text-xs font-medium text-muted-foreground">{f.name}</h3>
              <div className="grid grid-cols-2">
                {f.sorts.map((choice) => (
                  <SortLine
                    key={choice.label}
                    choice={choice}
                    sort={sort}
                    onSort={(next) => {
                      onSort(next);
                      setSheet(null);
                    }}
                  />
                ))}
              </div>
            </div>
          ))}
        </BottomSheet>
        <BottomSheet
          title={copy('filters')}
          open={sheet === 'filter'}
          onOpen={(open) => setSheet(open ? 'filter' : null)}
          trigger={
            <Button variant="outline" className={cn('h-10 gap-2 px-3', chosen.length > 0 && 'border-primary text-primary')}>
              <SlidersHorizontal className="h-4 w-4" aria-hidden="true" />
              {copy('filter')}
              {chosen.length > 0 && (
                <span className="flex h-5 min-w-5 items-center justify-center rounded-full bg-primary px-1 text-xs tabular-nums text-primary-foreground">{chosen.length}</span>
              )}
            </Button>
          }
          foot={
            <div className="flex items-center justify-between gap-2 border-t border-border pt-3">
              <Button variant="ghost" disabled={chosen.length === 0} onClick={onClear}>
                {copy('fltClearAll')}
              </Button>
              <Button onClick={() => setSheet(null)}>{total === null ? copy('fltDone') : copy('fltShow', { n: total })}</Button>
            </div>
          }
        >
          {fields.map((f) => (
            <FieldGroup key={f.key} field={f} />
          ))}
        </BottomSheet>
      </div>
      {chosen.length > 0 && (
        <div role="group" aria-label={copy('fltChosen')} className="flex min-w-0 flex-wrap items-center gap-1.5">
          {chosen.map((f) => (
            <button key={f.key} type="button" aria-label={copy('fltRemove', { label: `${f.name}: ${chosenWords(f)}` })} onClick={() => f.onChange([])} className={cn(filterChip(true), 'h-9 max-w-full')}>
              <span className="truncate">{`${f.name}: ${chosenWords(f)}`}</span>
              <X aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
            </button>
          ))}
        </div>
      )}
    </>
  );
}

/**
 * What the list goes by, in one bar: the search by name and one button for everything the pool
 * knows of a prospect. A field's button opens its orders and its values, and says what is chosen.
 */
export function PoolFilters({ className, ...props }: Props & { className?: string }) {
  const copy = usePoolCopy();
  const phone = usePhone();
  const { search, onSearch, fields, sort, onSort, onClear } = props;
  return (
    <div className={cn('flex min-w-0 gap-2 border-b border-border bg-surface px-4 py-2.5 md:px-6', phone ? 'flex-col' : 'items-start', className)}>
      {phone ? (
        <PhoneBar {...props} />
      ) : (
        <>
          <NameSearch value={search} onChange={onSearch} />
          <div data-tour="prospects-status" role="group" aria-label={copy('fields')} className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
            {fields.map((f) => (
              <FieldButton key={f.key} field={f} sort={sort} onSort={onSort} />
            ))}
            {fields.some((f) => f.values.length > 0) && (
              <Button size="sm" variant="ghost" className="h-8 px-2 text-xs" onClick={onClear}>
                {copy('fltClearAll')}
              </Button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
