import { useRef, useState } from 'react';
import { useInfiniteQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowRight, BadgeCheck, CheckCircle2, Ear, Plus, ShieldCheck, Wallet, XCircle } from 'lucide-react';
import {
  answerApproval, cancelOrder, listOrders, moveOrder, openOrder, payOrder, recordCustomerAnswer, setHeardFrom, setStages, HEARD_FROM,
  type ApprovalAnswer, type Blocker, type CameBy, type HeardFrom, type ListedStage, type OrderOut, type StageRow, type StagesOut,
} from '@/api/sales';
import { isApiError } from '@/api/client';
import { OwnFields } from '@/components/OwnFields';
import { QueryState } from '@/components/QueryState';
import { say } from '@/lib/said';
import {
  Badge, Button, EmptyState, Input, LoadMore, PageHeader, Progress, SegmentedControl, Sheet, SheetContent, SheetHeader, SheetTitle, cn, toast,
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { AskCustomers, OrderThanks, ReviewList } from './sales/OrderThanks';
import { formatDateTime, formatMoney, minorDigits, parseMinor } from '@/lib/format';
import { SCREEN_REFRESH_MS } from '@/lib/refresh';

/** How often the board reads again: an order an agent moves shows up without a reload. */
export const ordersKey = (all: boolean) => ['sales-orders', all] as const;

const BLOCKER_ICON: Record<Blocker, typeof Wallet> = {
  needs_approval: ShieldCheck, needs_payment: Wallet, needs_full_payment: BadgeCheck,
};

const CHANNEL_NAMES: Record<string, string> = {
  whats_app: 'WhatsApp', whatsapp: 'WhatsApp', messenger: 'Messenger', instagram_dm: 'Instagram', instagram: 'Instagram',
};

const REFUSALS = [
  'skipped_stage', 'needs_approval', 'needs_payment', 'needs_full_payment', 'overpaid', 'closed', 'stage_in_use', 'already_answered', 'out_of_range',
] as const;

/** The rules a stage holds, as small marks. */
function StageRules({ stage }: { stage: StageRow }) {
  const { t } = useTranslation();
  const marks: [boolean, typeof Wallet, string][] = [
    [stage.needs_approval, ShieldCheck, t('sales.stageRules.approval')],
    [stage.needs_payment, Wallet, t('sales.stageRules.payment')],
    [stage.needs_full_payment, BadgeCheck, t('sales.stageRules.full')],
  ];
  return (
    <span className="inline-flex gap-1">
      {marks.filter(([on]) => on).map(([, Icon, label]) => (
        <Icon key={label} aria-label={label} className="h-3.5 w-3.5 text-muted-foreground" />
      ))}
    </span>
  );
}

/** A refusal in the language of the page: the server names its rule in `details.reason`. */
export function useRefusal() {
  const { t } = useTranslation();
  return (e: unknown) => {
    const reason = isApiError(e) ? (e.details as { reason?: string })?.reason : undefined;
    const known = REFUSALS.find((r) => r === reason);
    toast.error(known ? t(`sales.refused.${known}`) : errorMessage(t, e));
  };
}

/** The ready stage lists, one tap each; `onChosen` runs once the board has the choice. */
export function Templates({ stages, onChosen }: { stages: StagesOut; onChosen?: () => Promise<unknown> }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const refused = useRefusal();
  const choose = useMutation({
    mutationFn: (template: string) => setStages({ template }),
    onSuccess: async () => { await client.invalidateQueries({ queryKey: ['sales-orders'] }); await onChosen?.(); },
    onError: refused,
  });
  return (
    <section aria-label={t('sales.chooseStages')} className="grid gap-3 sm:grid-cols-2">
      {stages.templates.map((tpl) => (
        <button
          key={tpl.key} type="button" disabled={choose.isPending} onClick={() => choose.mutate(tpl.key)}
          className="rounded-lg border border-border bg-surface p-4 text-left hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <p className="font-semibold">{tpl.label}</p>
          <ol className="mt-2 flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
            {tpl.stages.map((s, i) => (
              <li key={s.key} className="inline-flex items-center gap-1">
                {i > 0 && <ArrowRight aria-hidden="true" className="h-3 w-3" />}
                <span className="rounded bg-surface-muted px-1.5 py-0.5">{s.label}</span>
                <StageRules stage={s} />
              </li>
            ))}
          </ol>
        </button>
      ))}
    </section>
  );
}

/** "Where did you hear about us?" and its answer. */
function Heard({ value, disabled, onChange }: { value: HeardFrom | ''; disabled?: boolean; onChange: (from: HeardFrom) => void }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1 text-sm">
      <span className="font-medium">{t('sales.heard.title')}</span>
      <Select value={value} disabled={disabled} onValueChange={(v) => onChange(v as HeardFrom)}>
        <SelectTrigger aria-label={t('sales.heard.title')}><SelectValue placeholder={t('sales.heard.notAsked')} /></SelectTrigger>
        <SelectContent>
          {HEARD_FROM.map((from) => <SelectItem key={from} value={from}>{t(`sales.heard.from.${from}`)}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
  );
}

export function OrderCard({ item, stages, onOpen }: { item: OrderOut; stages: ListedStage[]; onOpen: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const refused = useRefusal();
  const { order } = item;
  const next = stages.find((s) => s.key === item.next);
  const move = useMutation({
    mutationFn: (to: ListedStage) => moveOrder(order.id, to.key),
    onSuccess: (_, to) => { say(t('said.movedTo', { stage: to.label })); return client.invalidateQueries({ queryKey: ['sales-orders'] }); },
    onError: refused,
  });
  const share = order.amount_minor > 0 ? Math.round((order.paid_minor / order.amount_minor) * 100) : 0;
  const Blocked = item.blocked_by ? BLOCKER_ICON[item.blocked_by] : null;
  return (
    <li className="overflow-hidden rounded-lg border border-border bg-surface text-sm shadow-xs transition hover:border-border-strong hover:shadow-sm">
      <button type="button" onClick={onOpen} className="w-full p-3 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <p className="font-medium leading-5">{order.product}</p>
        <p className="mt-2 flex items-baseline justify-between gap-2"><span className="text-base font-semibold">{formatMoney(order.amount_minor, order.currency)}</span><span className="shrink-0 whitespace-nowrap text-xs text-muted-foreground">{t('sales.paidShare', { share })}</span></p>
        <Progress value={share} tone={share >= 100 ? 'success' : 'primary'} className="mt-1.5 h-1" />
        <p className="mt-2 flex items-center gap-1 text-xs text-muted-foreground">
          <Ear aria-label={t('sales.heard.title')} className="h-3.5 w-3.5" />{t(order.heard_from ? `sales.heard.from.${order.heard_from}` : 'sales.heard.notAsked')}
        </p>
      </button>
      {(item.blocked_by || next) && <div className="border-t border-border">
        {Blocked && item.blocked_by
          // What unblocks it is one tap away: the order opens on its payment and its approval.
          ? <button type="button" onClick={onOpen} className="flex w-full items-center gap-1.5 px-3 py-2 touch:min-h-11 text-xs font-medium bg-warning-subtle text-warning hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <Blocked aria-hidden="true" className="h-3.5 w-3.5" /><span className="flex-1 text-left">{t(`sales.blocked.${item.blocked_by}`)}</span><span className="text-primary underline-offset-2">{t(item.blocked_by === 'needs_approval' ? 'sales.enterAnswer' : 'sales.enterPayment')}</span>
          </button>
          : null}
        {next && !item.blocked_by && (
          <div className="p-2"><Button
            size="sm" variant="outline" className="h-8 w-full justify-center px-2 text-caption text-primary" disabled={!!item.blocked_by || move.isPending}
            aria-label={t('sales.moveTo', { stage: next.label })} onClick={() => move.mutate(next)}
          >
            {t('sales.toStage', { stage: next.label })}<ArrowRight aria-hidden="true" className="ms-1 h-3.5 w-3.5" />
          </Button></div>
        )}
      </div>}
    </li>
  );
}

/** "Instagram · Yılbaşı figürü": the channel and the words of what the customer came through. */
const cameBy = (c: CameBy) => [CHANNEL_NAMES[c.channel] ?? c.channel, c.headline].filter(Boolean).join(' · ');

function OrderSheet({ item, stages, onClose }: { item: OrderOut | null; stages: ListedStage[]; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const refused = useRefusal();
  const [amount, setAmount] = useState('');
  const [reason, setReason] = useState('');
  const done = () => client.invalidateQueries({ queryKey: ['sales-orders'] });
  const pay = useMutation({
    mutationFn: ({ id, minor }: { id: string; minor: number }) => payOrder(id, minor),
    onSuccess: () => { setAmount(''); say(t('said.paymentRecorded')); return done(); },
    onError: refused,
  });
  const cancel = useMutation({
    mutationFn: ({ id, note }: { id: string; note: string }) => cancelOrder(id, note),
    onSuccess: () => { setReason(''); onClose(); say(t('said.orderCancelled')); return done(); },
    onError: refused,
  });
  const heard = useMutation({
    mutationFn: ({ id, from }: { id: string; from: HeardFrom }) => setHeardFrom(id, from),
    onSuccess: () => { say(t('said.saved')); return done(); },
    onError: refused,
  });
  const answer = useMutation({
    mutationFn: ({ id, a }: { id: string; a: ApprovalAnswer }) => answerApproval(id, a),
    onSuccess: () => { say(t('said.answerRecorded')); return done(); },
    onError: refused,
  });
  // Nothing waits for an answer in Jeeta, yet the stage needs one: the customer saw it elsewhere.
  const byHand = !!item && item.blocked_by === 'needs_approval' && !item.approvals.some((a) => !a.answer);
  const said = useMutation({
    mutationFn: (a: ApprovalAnswer) => recordCustomerAnswer(item!.order.id, `v${item!.approvals.length + 1}`, a),
    onSuccess: () => say(t('said.answerRecorded')),
    // Asked but not answered still changed the order's approvals.
    onSettled: done,
    onError: refused,
  });
  const label = (key?: string) => stages.find((s) => s.key === key)?.label ?? key ?? '';
  const order = item?.order;
  const minor = order ? parseMinor(amount, minorDigits(order.currency)) : null;
  // An answer the order waits for comes before its payment.
  const asked = byHand || !!item?.approvals.some((a) => !a.answer);
  const payment = order && !order.closed_at && (
    <form
      className="flex items-end gap-2"
      onSubmit={(e) => { e.preventDefault(); if (minor && minor > 0) pay.mutate({ id: order.id, minor }); }}
    >
      <Input aria-label={t('sales.amount')} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
      <Button type="submit" variant={asked ? 'outline' : 'primary'} disabled={!minor || pay.isPending}><Wallet aria-hidden="true" className="me-1 h-4 w-4" />{t('sales.pay')}</Button>
    </form>
  );
  return (
    <Sheet open={!!item} onOpenChange={(open) => { if (!open) onClose(); }}>
      <SheetContent side="right" className="w-full sm:max-w-md">
        {item && order && (
          <>
            <SheetHeader>
              <SheetTitle>{order.product}</SheetTitle>
              <p className="text-sm text-muted-foreground">
                {item.stage_label} · {formatMoney(order.amount_minor, order.currency)}
              </p>
            </SheetHeader>
            {!asked && payment}
            {byHand && (
              <section aria-label={t('sales.blocked.needs_approval')} className="rounded-md border border-warning/40 bg-warning-subtle p-3">
                <p className="flex items-center gap-1.5 text-sm font-medium"><ShieldCheck aria-hidden="true" className="h-4 w-4 text-warning" />{item.stage_label}</p>
                <div className="mt-2 flex flex-wrap gap-2">
                  <Button size="sm" loading={said.isPending} onClick={() => said.mutate('approved')}>
                    <CheckCircle2 aria-hidden="true" className="me-1 h-3.5 w-3.5" />{t('sales.customerApproved')}
                  </Button>
                  <Button size="sm" variant="secondary" disabled={said.isPending} onClick={() => said.mutate('changes')}>{t('sales.customerChanges')}</Button>
                </div>
              </section>
            )}
            {item.approvals.length > 0 && (
              <section aria-label={t('sales.approvals')} className="space-y-2">
                <h3 className="text-sm font-semibold">{t('sales.approvals')}</h3>
                <ul className="space-y-2">
                  {item.approvals.map((a) => (
                    <li key={a.id} className="rounded-md border border-border p-2 text-sm">
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium">{a.version}</span>
                        <Badge size="sm" tone={a.answer === 'approved' ? 'success' : a.answer ? 'danger' : 'warning'}>
                          {t(`sales.answer.${a.answer ?? 'waiting'}`)}
                        </Badge>
                      </div>
                      {(a.note || a.question) && <p className="mt-1 text-muted-foreground">{a.note || a.question}</p>}
                      {!a.answer && !order.closed_at && (
                        <div className="mt-2 flex gap-2">
                          <Button size="sm" onClick={() => answer.mutate({ id: a.id, a: 'approved' })}>
                            <CheckCircle2 aria-hidden="true" className="me-1 h-3.5 w-3.5" />{t('sales.approve')}
                          </Button>
                          <Button size="sm" variant="secondary" onClick={() => answer.mutate({ id: a.id, a: 'changes' })}>{t('sales.changes')}</Button>
                        </div>
                      )}
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {asked && payment}
            <Heard value={order.heard_from ?? ''} disabled={heard.isPending} onChange={(from) => heard.mutate({ id: order.id, from })} />
            {item.came_by && (
              <p className="text-sm text-muted-foreground">
                {t('sales.cameBy')}{' '}
                {item.came_by.source_url
                  ? <a href={item.came_by.source_url} target="_blank" rel="noreferrer" className="text-primary underline-offset-2 hover:underline">{cameBy(item.came_by)}</a>
                  : <span className="text-foreground">{cameBy(item.came_by)}</span>}
              </p>
            )}
            <OwnFields module="sales" record={order.id} />
            {order.closed_at && !order.cancelled && <OrderThanks key={order.id} order={order} />}
            <section aria-label={t('sales.history')}>
              <h3 className="text-sm font-semibold">{t('sales.history')}</h3>
              <ol className="mt-2 space-y-1 border-s border-border ps-3 text-sm">
                {[...order.history].reverse().map((s, i) => (
                  <li key={i}>
                    <span className="font-medium">{t(`sales.step.${s.what}`, { defaultValue: s.what })}</span>
                    {s.to && <> · {label(s.to)}</>}
                    {s.amount_minor ? <> · {formatMoney(s.amount_minor, order.currency)}</> : null}
                    <span className="block text-xs text-muted-foreground">{formatDateTime(s.at)}{s.note ? ` · ${s.note}` : ''}</span>
                  </li>
                ))}
              </ol>
            </section>
            {!order.closed_at && (
              <form
                className="mt-auto flex items-end gap-2"
                onSubmit={(e) => { e.preventDefault(); if (reason.trim()) cancel.mutate({ id: order.id, note: reason.trim() }); }}
              >
                <Input aria-label={t('sales.cancelReason')} placeholder={t('sales.cancelReason')} value={reason} onChange={(e) => setReason(e.target.value)} />
                <Button type="submit" variant="destructive" disabled={!reason.trim() || cancel.isPending}>
                  <XCircle aria-hidden="true" className="me-1 h-4 w-4" />{t('sales.cancel')}
                </Button>
              </form>
            )}
          </>
        )}
      </SheetContent>
    </Sheet>
  );
}

const NEW_ORDER = { name: '', phone: '', email: '', product: '', amount: '', paid: '', code: '' };
/** The currency an order opened by hand is in: the server's own default (`OrderOpenInput::currency`). */
const CURRENCY = 'TRY';

/**
 * An order by hand (owner 2026-12-22: every module works without another): the customer is written
 * here, with no conversation behind the sale.
 */
export function OrderForm({ onOpened }: { onOpened: (id: string) => unknown }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const refused = useRefusal();
  const [form, setForm] = useState(NEW_ORDER);
  const [heard, setHeard] = useState<HeardFrom | ''>('');
  // One key per form: a second press answers the same order.
  const key = useRef(crypto.randomUUID());
  const digits = minorDigits(CURRENCY);
  const amount = parseMinor(form.amount, digits);
  const paid = form.paid.trim() ? parseMinor(form.paid, digits) : 0;
  // The server finds or opens the customer by one of the two.
  const reachable = !!form.phone.trim() || !!form.email.trim();
  const ready = !!form.name.trim() && reachable && !!form.product.trim() && !!amount && amount > 0 && paid !== null && paid <= amount;
  const save = useMutation({
    mutationFn: () => openOrder({
      customer: { name: form.name.trim(), phone: form.phone.trim() || undefined, email: form.email.trim() || undefined },
      product: form.product.trim(), amount_minor: amount!, currency: CURRENCY, paid_minor: paid || undefined, request_key: key.current,
      heard_from: heard || undefined, code: form.code.trim() || undefined,
    }),
    onSuccess: async (out) => {
      key.current = crypto.randomUUID();
      setForm(NEW_ORDER);
      setHeard('');
      await client.invalidateQueries({ queryKey: ['sales-orders'] });
      await onOpened(out.order.id);
    },
    onError: refused,
  });
  const field = (name: keyof typeof NEW_ORDER, extra: React.ComponentProps<typeof Input> = {}) => (
    <label className="block space-y-1 text-sm">
      <span className="font-medium">{t(`sales.new.${name}`)}</span>
      <Input value={form[name]} onChange={(e) => setForm({ ...form, [name]: e.target.value })} {...extra} />
    </label>
  );
  return (
    <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); if (ready && !save.isPending) save.mutate(); }}>
      {field('name', { required: true, maxLength: 200, autoComplete: 'off' })}
      <div className="grid gap-4 sm:grid-cols-2">
        {field('phone', { type: 'tel', autoComplete: 'off', required: !reachable, placeholder: t('sales.new.either') })}
        {field('email', { type: 'email', autoComplete: 'off', required: !reachable, placeholder: t('sales.new.either') })}
      </div>
      {field('product', { required: true, maxLength: 200 })}
      <div className="grid gap-4 sm:grid-cols-2">
        {field('amount', { required: true, inputMode: 'decimal' })}
        {field('paid', { inputMode: 'decimal' })}
      </div>
      {field('code', { maxLength: 40, autoComplete: 'off' })}
      <Heard value={heard} onChange={setHeard} />
      <Button type="submit" className="w-full" loading={save.isPending} disabled={!ready}>{t('sales.new.save')}</Button>
    </form>
  );
}

/** The form in a sheet the page holds, so a first order arriving meanwhile never takes away what is typed. */
function NewOrderSheet({ open, onOpenChange, onOpened }: { open: boolean; onOpenChange: (open: boolean) => void; onOpened: (id: string) => void }) {
  const { t } = useTranslation();
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full overflow-y-auto sm:max-w-md">
        <SheetHeader><SheetTitle>{t('sales.new.open')}</SheetTitle></SheetHeader>
        <OrderForm onOpened={(id) => { onOpenChange(false); onOpened(id); }} />
      </SheetContent>
    </Sheet>
  );
}

/** What the orders come to, each currency on its own; '' for none. */
function total(items: OrderOut[]): string {
  const by = new Map<string, number>();
  for (const { order } of items) by.set(order.currency, (by.get(order.currency) ?? 0) + order.amount_minor);
  return [...by].map(([currency, minor]) => formatMoney(minor, currency)).join(' + ');
}

export function SalesPage() {
  const { t } = useTranslation();
  const [all, setAll] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const query = useInfiniteQuery({
    queryKey: [...ordersKey(all), 'pages'],
    queryFn: ({ pageParam }) => listOrders(all, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    refetchInterval: SCREEN_REFRESH_MS,
  });
  const data = query.data && { items: query.data.pages.flatMap((page) => page.items), stages: query.data.pages[0].stages };
  const [adding, setAdding] = useState(false);
  const none = !all && data?.items.length === 0;
  const newOrder = <Button size="sm" onClick={() => setAdding(true)}><Plus aria-hidden="true" className="me-1 h-4 w-4" />{t('sales.new.open')}</Button>;
  const after = data?.stages.stages.filter((s) => !s.inbox) ?? [];
  const live = data?.items.filter((i) => !i.order.cancelled) ?? [];
  const opened = data?.items.find((i) => i.order.id === openId) ?? null;
  return (
    <div className="space-y-4">
      <PageHeader
        title={t('sales.title')}
        summary={data?.stages.set && [t('sales.summary', { count: live.length }), total(live)].filter(Boolean).join(' · ')}
        actions={data?.stages.set && (
          <div className="flex items-center gap-2">
          <SegmentedControl className="max-sm:hidden" aria-label={t('sales.title')} value={all ? 'closed' : 'open'} onChange={(v) => setAll(v === 'closed')} options={[{ value: 'open', label: t('sales.open') }, { value: 'closed', label: t('sales.closed') }]} />
          {!none && newOrder}
          </div>
        )}
      />
      {data?.stages.set && <SegmentedControl className="sm:hidden" aria-label={t('sales.title')} value={all ? 'closed' : 'open'} onChange={(v) => setAll(v === 'closed')} options={[{ value: 'open', label: t('sales.open') }, { value: 'closed', label: t('sales.closed') }]} />}
      {all && data?.stages.set && <AskCustomers on={!!data.stages.ask_customers} />}
      {all && data && <ReviewList items={data.items} onOpen={setOpenId} />}
      <QueryState query={query} keepOnError>
        {data && !data.stages.set && <Templates stages={data.stages} />}
        {data?.stages.set && (
          data.items.length === 0
            // The first step stands once: here, and in the header from the first order on.
            ? <EmptyState title={t('sales.empty')} description={none ? t('sales.emptyBody') : undefined} action={none && newOrder} />
            : (
              <div className="-mx-1 grid auto-cols-[minmax(13rem,1fr)] max-sm:auto-cols-[82%] grid-flow-col gap-3 overflow-x-auto px-1 pb-2" data-testid="sales-board">
                {after.map((stage) => {
                  const here = data.items.filter((i) => i.order.stage === stage.key && !i.order.cancelled);
                  return (
                    <section key={stage.key} aria-label={stage.label} className="min-w-0 rounded-lg bg-surface-muted p-2.5">
                      <header className="mb-3 px-1">
                        <p className="flex items-center justify-between gap-2 text-sm font-semibold">{stage.label}<span className="rounded-full bg-surface px-2 text-xs font-medium leading-5 text-muted-foreground">{here.length}</span></p>
                        <p className="text-xs leading-5 text-muted-foreground">{total(here) || '\u00a0'}</p>
                      </header>
                      <ul className="space-y-3">
                        {here.map((item) => (
                          <OrderCard key={item.order.id} item={item} stages={data.stages.stages} onOpen={() => setOpenId(item.order.id)} />
                        ))}
                      </ul>
                    </section>
                  );
                })}
                {all && data.items.some((i) => i.order.cancelled) && (
                  <section aria-label={t('sales.cancelled')} className={cn('min-w-0 opacity-70')}>
                    <header className="mb-2 px-1 text-sm font-semibold">{t('sales.cancelled')}</header>
                    <ul className="space-y-2">
                      {data.items.filter((i) => i.order.cancelled).map((item) => (
                        <OrderCard key={item.order.id} item={item} stages={data.stages.stages} onOpen={() => setOpenId(item.order.id)} />
                      ))}
                    </ul>
                  </section>
                )}
              </div>
            )
        )}
        {data?.stages.set && data.items.length > 0 && <LoadMore query={query} shown={data.items.length} />}
      </QueryState>
      <NewOrderSheet open={adding} onOpenChange={setAdding} onOpened={setOpenId} />
      <OrderSheet item={opened} stages={data?.stages.stages ?? []} onClose={() => setOpenId(null)} />
    </div>
  );
}

export default SalesPage;
