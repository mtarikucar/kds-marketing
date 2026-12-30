import { useState } from 'react';
import { ArrowRight, Hammer, Plus } from 'lucide-react';
import { Trans, useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import type { WantedWork } from '@/api/showcase';
import { Button, cn } from '@/components/ui';
import { useKindWords } from '@/lib/flow';
import { formatRelative } from '@/lib/format';
import { useModules } from '@/lib/modules';
import { Maker, Status, between, byUse, fits, isNew, itemPage, running, type Item } from './items';
import { useCanDeal } from './shared';

// The front of the store: what goes on from this flow, what came this week and what most
// businesses use. Only what was really counted is shown; a shelf with nothing on it is not there.

export interface Shelves { fits: Item[]; fresh: Item[]; used: Item[] }

export function shelvesOf(items: Item[], flows: Set<string>): Shelves {
  return {
    fits: items.filter((m) => fits(m, flows)).sort(byUse).slice(0, 3),
    fresh: items.filter(isNew).sort((a, b) => Date.parse(b.since!) - Date.parse(a.since!)).slice(0, 4),
    used: items.filter((m) => m.businesses).sort(byUse).slice(0, 8),
  };
}

/** How big the store is. */
export function Size({ items }: { items: Item[] }) {
  const strong = { b: <b className="font-semibold text-foreground" /> };
  const makers = new Set(items.map((m) => m.seller)).size;
  const fresh = items.filter(isNew).length;
  return (
    <p className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-muted-foreground">
      <span><Trans i18nKey="showcase.countModules" count={items.length} components={strong} /></span>
      {makers > 1 && <span><Trans i18nKey="showcase.countMakers" count={makers} components={strong} /></span>}
      {fresh > 0 && <span className="inline-flex items-center gap-1.5 text-primary"><span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-primary" /><span><Trans i18nKey="showcase.countNew" count={fresh} components={{ b: <b className="font-semibold" /> }} /></span></span>}
    </p>
  );
}

/** A module's sign: Jeeta's own icon, or the first letter of one a business made. */
export function Sign({ item, className }: { item: Item; className: string }) {
  return item.seller !== null ? <span aria-hidden="true" className="font-semibold leading-none">{item.name.trim().slice(0, 1).toLocaleUpperCase()}</span> : <item.Icon className={className} aria-hidden="true" />;
}

function Box({ item, own, bare }: { item: Item; own?: boolean; bare?: boolean }) {
  return (
    <span title={item.name} className={cn('flex h-8 min-w-0 items-center gap-1.5 rounded-md border bg-surface px-2 text-xs font-medium', bare && 'w-8 shrink-0 justify-center px-0', own ? 'border-2 border-primary text-primary' : 'border-border text-muted-foreground')}>
      <Sign item={item} className="h-4 w-4 shrink-0" />
      <span className={bare ? 'sr-only' : 'truncate'}>{item.name}</span>
    </span>
  );
}

function Wire({ kind }: { kind: string }) {
  const words = useKindWords();
  return (
    <span className="flex min-w-10 flex-1 flex-col items-center">
      <span className="max-w-full truncate text-[11px] leading-3 text-muted-foreground">{words.name(kind)}</span>
      <span aria-hidden="true" className="relative h-px w-full bg-primary/50"><ArrowRight className="absolute -end-1 -top-1.5 h-3 w-3 text-primary/70" /></span>
      <span className="h-3" />
    </span>
  );
}

/** Where a module would stand here: what it goes on from, itself, and what goes on from it. */
export function Place({ item, wide }: { item: Item; /** There is room for every name. */ wide?: boolean }) {
  const here = running(useModules().data).filter((m) => m.id !== item.id && m.id !== item.mine && m.id !== item.offer?.taken?.module_id);
  const before = here.find((m) => between(m, item));
  const after = here.find((m) => m !== before && between(item, m));
  if (!before && !after) return null;
  return (
    <div className="flex min-w-0 items-center gap-1.5 rounded-lg bg-surface-muted p-3">
      {before && <><Box item={before} /><Wire kind={between(before, item)!} /></>}
      <Box item={item} own bare={!wide} />
      {after && <><Wire kind={between(item, after)!} /><Box item={after} bare={!wide} /></>}
    </div>
  );
}

export const tile = 'flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-lg text-primary';

/** The name opens the module from anywhere on its row or card. */
function Name({ item }: { item: Item }) {
  const look = 'block max-w-full truncate text-start font-medium after:absolute after:inset-0 after:rounded-lg focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring';
  return <Link to={itemPage(item.id)} className={look}>{item.name}</Link>;
}

export function Row({ item, place, note }: { item: Item; place?: number; note?: string }) {
  return (
    <li className="relative flex min-w-0 items-center gap-3 py-2.5">
      {place && <span aria-hidden="true" className="w-4 shrink-0 text-center text-sm font-semibold tabular-nums text-muted-foreground">{place}</span>}
      <span className={tile}><Sign item={item} className="h-5 w-5" /></span>
      <div className="min-w-0 flex-1"><Name item={item} /><Maker item={item} note={note} /></div>
      <Status item={item} />
    </li>
  );
}

function Shelf({ title, onAll, children }: { title: string; /** Absent when nothing was left out. */ onAll?: () => void; children: React.ReactNode }) {
  const { t } = useTranslation();
  return (
    <section aria-label={title} className="min-w-0">
      <div className="mb-3 flex items-baseline justify-between gap-3">
        <h2 className="text-base font-semibold">{title}</h2>
        {onAll && <button type="button" onClick={onAll} aria-label={`${t('showcase.seeAll')}: ${title}`} className="shrink-0 rounded text-caption font-medium text-primary hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{t('showcase.seeAll')}</button>}
      </div>
      {children}
    </section>
  );
}

/** How much of the wanted work is shown before the rest is asked for. */
const SOME = 6;

/** Work that flows wait for and nobody has made a module for: each can be made here. */
export function Wanted({ work }: { work: WantedWork[] }) {
  const { t } = useTranslation();
  const words = useKindWords();
  const canDeal = useCanDeal();
  const [every, setEvery] = useState(false);
  if (work.length === 0) return null;
  return (
    <Shelf title={t('showcase.wanted')} onAll={!every && work.length > SOME ? () => setEvery(true) : undefined}>
      <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {(every ? work : work.slice(0, SOME)).map((w) => (
          <li key={w.kind} className="flex min-w-0 items-center gap-3 rounded-xl border border-dashed border-border-strong p-4">
            <span aria-hidden="true" className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-dashed border-border-strong text-muted-foreground"><Plus className="h-5 w-5" /></span>
            <div className="min-w-0 flex-1">
              <p className="break-words font-medium" title={words.hint(w.kind)}>{words.name(w.kind)}</p>
              <p className="text-caption text-muted-foreground">{t('showcase.waitsFor', { count: w.businesses, names: w.waited_by.join(', ') })}</p>
            </div>
            {canDeal && <Button asChild size="sm" variant="secondary"><Link to={`/showcase?tab=own&build=${encodeURIComponent(w.kind)}`} aria-label={`${t('showcase.buildIt')}: ${words.name(w.kind)}`}><Hammer className="h-4 w-4" aria-hidden="true" />{t('showcase.buildIt')}</Link></Button>}
          </li>
        ))}
      </ul>
    </Shelf>
  );
}

/** Rows of modules under each other. */
export const list = 'divide-y divide-border rounded-xl border border-border bg-surface px-4';

export function Front({ shelves, wanted, onShow }: { shelves: Shelves; wanted: WantedWork[]; onShow: (show: string) => void }) {
  const { t } = useTranslation();
  // Beside what is new it is one column; alone it has the whole width.
  const beside = shelves.fresh.length > 0;
  const used = shelves.used.slice(0, beside ? 4 : 8);
  return (
    <div className="flex min-w-0 flex-col gap-8">
      {shelves.fits.length > 0 && (
        <Shelf title={t('showcase.fitsYours')} onAll={() => onShow('fits')}>
          <ul className="grid gap-4 lg:grid-cols-3">
            {shelves.fits.map((m) => (
              <li key={m.id} className="relative flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-surface p-4 transition hover:border-border-strong hover:shadow-sm">
                <Place item={m} />
                <div className="flex min-w-0 items-center gap-3">
                  <span className={tile}><Sign item={m} className="h-5 w-5" /></span>
                  <div className="min-w-0 flex-1"><Name item={m} /><Maker item={m} /></div>
                  <Status item={m} />
                </div>
                <p className="line-clamp-2 text-sm text-muted-foreground">{m.text}</p>
              </li>
            ))}
          </ul>
        </Shelf>
      )}
      <div className={cn('grid min-w-0 gap-8 lg:gap-10', beside && used.length > 0 && 'lg:grid-cols-2')}>
        {beside && (
          <Shelf title={t('showcase.newHere')} onAll={() => onShow('new')}>
            <ul className={list}>{shelves.fresh.map((m) => <Row key={m.id} item={m} note={formatRelative(m.since!)} />)}</ul>
          </Shelf>
        )}
        {used.length > 0 && (
          <Shelf title={t('showcase.mostUsed')} onAll={() => onShow('used')}>
            <ol className={beside || used.length < 5 ? list : 'grid gap-x-10 rounded-xl border border-border bg-surface px-4 lg:grid-flow-col lg:grid-rows-4 lg:grid-cols-2'}>{used.map((m, i) => <Row key={m.id} item={m} place={i + 1} />)}</ol>
          </Shelf>
        )}
      </div>
      <Wanted work={wanted} />
    </div>
  );
}
