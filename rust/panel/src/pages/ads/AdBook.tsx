import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { getAdBook, saveAdInvoice, setAdTax, type AdBook as Book, type AdMonth, type AdSignals } from '@/api/ads';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, cn, Input } from '@/components/ui';
import { formatMoney, formatNumber } from '@/lib/format';
import { say } from '@/lib/said';
import { AD_PLATFORM_NAMES, useAdsKey } from './CampaignShared';
import { useAdsCopy } from './words';

const monthName = (month: string) =>
  new Intl.DateTimeFormat('en-GB', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}T00:00:00Z`));
/** `1.234,50` and `1234.50` alike, in minor units; `null` when it is no amount. */
export function minorOf(text: string): number | null {
  const clean = text.replace(/\s/g, '');
  const cents = /[.,](\d{1,2})$/.exec(clean);
  const whole = (cents ? clean.slice(0, cents.index) : clean).replace(/[.,]/g, '');
  if (!/^\d+$/.test(whole)) return null;
  return Number(whole) * 100 + (cents ? Number(cents[1].padEnd(2, '0')) : 0);
}

function Tax({ book, manage, keep }: { book: Book; manage: boolean; keep: (b: Book) => void }) {
  const copy = useAdsCopy();
  const { t } = useTranslation();
  const [value, setValue] = useState(book.tax_percent === null ? '' : String(book.tax_percent));
  const save = useMutation({ mutationFn: () => setAdTax(value.trim() === '' ? null : Number(value)), onSuccess: (b) => { keep(b); say(t('said.saved'), undefined); } });
  const changed = value.trim() !== (book.tax_percent === null ? '' : String(book.tax_percent));
  const good = value.trim() === '' || (/^\d{1,2}$/.test(value.trim()) && Number(value) <= 50);
  return (
    <form className="flex items-center gap-2 text-sm" onSubmit={(e) => { e.preventDefault(); if (good) save.mutate(); }}>
      <label className="flex items-center gap-2">
        {copy.tax} %
        <Input className="h-8 w-16 text-right" inputMode="numeric" value={value} disabled={!manage} placeholder="—" aria-invalid={!good} onChange={(e) => setValue(e.target.value)} />
      </label>
      {changed && <Button type="submit" size="sm" disabled={!good || save.isPending}>{copy.save}</Button>}
      <ErrorCallout error={save.error} />
    </form>
  );
}

function BillForm({ month: m, taxPercent, keep, close }: { month: AdMonth; taxPercent: number | null; keep: (b: Book) => void; close: () => void }) {
  const copy = useAdsCopy();
  const { t } = useTranslation();
  const text = (minor: number) => new Intl.NumberFormat('en-GB', { minimumFractionDigits: 2, useGrouping: false }).format(minor / 100);
  const amount0 = m.invoice?.amount_minor ?? m.spent_minor;
  const [number, setNumber] = useState(m.invoice?.number ?? '');
  const [amount, setAmount] = useState(text(amount0));
  const [tax, setTax] = useState(text(m.invoice?.tax_minor ?? Math.round((amount0 * (taxPercent ?? 0)) / 100)));
  const [link, setLink] = useState(m.invoice?.link ?? '');
  const amountMinor = minorOf(amount);
  const taxMinor = minorOf(tax);
  const ready = number.trim() !== '' && amountMinor !== null && amountMinor > 0 && taxMinor !== null;
  const save = useMutation({
    mutationFn: () => saveAdInvoice({ month: m.month, platform: m.platform, currency: m.currency, number: number.trim(), amount_minor: amountMinor!, tax_minor: taxMinor!, link: link.trim() || null }),
    onSuccess: (b) => { keep(b); close(); say(t('said.billSaved', { number: number.trim() }), undefined); },
  });
  const field = 'flex min-w-0 flex-col gap-1 text-xs text-muted-foreground';
  return (
    <form className="grid gap-3 pt-3 sm:grid-cols-4" onSubmit={(e: FormEvent) => { e.preventDefault(); if (ready) save.mutate(); }}>
      <label className={field}>{copy.number}<Input value={number} maxLength={80} autoFocus onChange={(e) => setNumber(e.target.value)} /></label>
      <label className={field}>{copy.amount}<Input value={amount} inputMode="decimal" onChange={(e) => setAmount(e.target.value)} /></label>
      <label className={field}>{copy.taxAmount}<Input value={tax} inputMode="decimal" onChange={(e) => setTax(e.target.value)} /></label>
      <label className={field}>{copy.link}<Input value={link} type="url" placeholder="https://" onChange={(e) => setLink(e.target.value)} /></label>
      <div className="flex gap-2 sm:col-span-4">
        <Button type="submit" size="sm" disabled={!ready || save.isPending}>{copy.save}</Button>
        <Button type="button" size="sm" variant="ghost" onClick={close}>{copy.cancel}</Button>
      </div>
      <div className="sm:col-span-4"><ErrorCallout error={save.error} /></div>
    </form>
  );
}

function Month({ month: m, book, keep }: { month: AdMonth; book: Book; keep: (b: Book) => void }) {
  const copy = useAdsCopy();
  const [open, setOpen] = useState(false);
  const money = (n: number) => formatMoney(n, m.currency);
  return (
    <li className="px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <span className="min-w-36 font-medium">{monthName(m.month)}</span>
        <span className="text-muted-foreground">{AD_PLATFORM_NAMES[m.platform]}</span>
        <span className="tabular-nums">{money(m.spent_minor)}</span>
        {m.paid_minor !== null && <span className="tabular-nums text-muted-foreground">{copy.withTax} {money(m.paid_minor)}</span>}
        <span className="ms-auto flex items-center gap-2">
          {m.invoice
            ? <>{m.invoice.link ? <a className="text-primary underline underline-offset-4" href={m.invoice.link} target="_blank" rel="noreferrer">{m.invoice.number}</a> : <span>{m.invoice.number}</span>}<span className="tabular-nums text-muted-foreground">{money(m.invoice.amount_minor + m.invoice.tax_minor)}</span></>
            : m.missing && <span className="rounded-full bg-warning-subtle px-2 py-0.5 text-xs font-medium text-warning">{copy.noBill}</span>}
          {!open && <Button size="sm" variant="ghost" onClick={() => setOpen(true)}>{m.invoice ? copy.editBill : copy.addBill}</Button>}
        </span>
      </div>
      {open && <BillForm month={m} taxPercent={book.tax_percent} keep={keep} close={() => setOpen(false)} />}
    </li>
  );
}

function Signals({ of }: { of: AdSignals }) {
  const copy = useAdsCopy();
  const n = (v: number) => formatNumber(v);
  return (
    <ul className="divide-y divide-border rounded-lg border border-border bg-surface text-sm">
      {of.pixels.flatMap((p) => p.events.map((e) => (
        <li key={`${p.id}:${e.event}`} className="flex flex-wrap items-baseline gap-x-4 gap-y-1 px-4 py-2">
          <span className="min-w-40 font-medium">{copy.events[e.event] ?? e.event}</span>
          <span className="text-muted-foreground">{n(e.browser)} {copy.browser} · {n(e.server)} {copy.server}</span>
          {e.match_score !== null && <span className={cn('ms-auto tabular-nums', of.weak.includes(e.event) ? 'text-warning' : 'text-success')}>{copy.match} {n(e.match_score / 10)}/10</span>}
        </li>
      )))}
      {of.missing.map((e) => (
        <li key={e} className="flex items-baseline gap-4 px-4 py-2">
          <span className="min-w-40 font-medium">{copy.events[e] ?? e}</span>
          <span className="rounded-full bg-warning-subtle px-2 py-0.5 text-xs font-medium text-warning">{copy.none}</span>
        </li>
      ))}
    </ul>
  );
}

/** What the advertising really cost month by month, its bills, and the website's signals. */
export function AdBook({ manage }: { manage: boolean }) {
  const copy = useAdsCopy();
  const key = [...useAdsKey(), 'book'];
  const client = useQueryClient();
  const book = useQuery({ queryKey: key, queryFn: getAdBook });
  const keep = (b: Book) => client.setQueryData(key, b);
  const data = book.data;
  if (!data) return null;
  return (
    <>
      {data.months.length > 0 && (
        <section aria-label={copy.costs} className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="text-sm font-semibold">{copy.costs}</h2>
            <Tax key={data.tax_percent ?? 'none'} book={data} manage={manage} keep={keep} />
          </div>
          <ul className="divide-y divide-border rounded-lg border border-border bg-surface">
            {data.months.map((m) => <Month key={`${m.month}:${m.platform}:${m.currency}`} month={m} book={data} keep={keep} />)}
          </ul>
        </section>
      )}
      {data.signals.map((s) => (
        <section key={s.capability_id} aria-label={copy.site} className="space-y-2">
          <h2 className="text-sm font-semibold">{copy.site} <span className="font-normal text-muted-foreground">· {copy.weekEvents}</span></h2>
          <Signals of={s} />
        </section>
      ))}
    </>
  );
}
