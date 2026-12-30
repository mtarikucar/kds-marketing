import { useState, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, Navigate, useParams } from 'react-router-dom';
import { ArrowRight, Check, Share2, Store } from 'lucide-react';
import { getOffer } from '@/api/showcase';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, EmptyState, PageHeader, toast } from '@/components/ui';
import { copyText } from '@/lib/clipboard';
import { moduleMissing, useModules } from '@/lib/modules';
import { Place, Row, Sign, list, tile } from './Front';
import { Needs, NextStep, OfferMore, oneButton } from './Offer';
import { Maker, Status, between, byUse, itemPage, useItems, type Item } from './items';
import { Kinds, Steps, useCanDeal, usePrice, useShowcase } from './shared';

/** Copies the address of a module's page; whoever opens it signs in first and lands on it. */
export function Share({ id, name, small }: { id: string; name: string; small?: boolean }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  const share = async () => {
    if (!(await copyText(`${window.location.origin}${itemPage(id)}`))) { toast.error(t('common.copyFailed')); return; }
    setCopied(true);
    toast.success(t('showcase.linkCopied'));
  };
  const Icon = copied ? Check : Share2;
  return <Button variant={small ? 'outline' : 'ghost'} size={small ? 'sm' : undefined} aria-label={small ? `${t('showcase.share')}: ${name}` : undefined} onClick={() => void share()}><Icon className="h-4 w-4" aria-hidden="true" />{t('showcase.share')}</Button>;
}

/** What is known of the module in numbers; one that says nothing yet is not there. */
function Facts({ item, next }: { item: Item; next: number }) {
  const { t } = useTranslation();
  const price = usePrice();
  const { businesses = 0, lately = 0, pricing, offer } = item;
  const facts: [string | number, string][] = [
    ...(businesses ? [[businesses, t('showcase.facts.use', { count: businesses })] as [number, string]] : []),
    ...(lately ? [[`+${lately}`, t('showcase.facts.lately')] as [string, string]] : []),
    ...(next ? [[next, t('showcase.facts.next', { count: next })] as [number, string]] : []),
    [pricing.kind === 'quote' ? t('showcase.byQuote') : price(pricing.kind === 'price' ? pricing.price_minor : 0, 'TRY'), t('showcase.facts.price')],
    ...(offer ? [[offer.version, t('showcase.facts.version')] as [number, string]] : []),
  ];
  return (
    <dl className="flex flex-wrap gap-x-6 gap-y-4">
      {facts.map(([value, label]) => (
        <div key={label} className="flex flex-col-reverse border-border sm:pe-6 sm:[&:not(:last-child)]:border-e">
          <dt className="text-caption text-muted-foreground">{label}</dt>
          <dd className="text-h3 font-semibold tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Beside({ title, items }: { title: string; items: Item[] }) {
  if (items.length === 0) return null;
  return <section aria-label={title} className="min-w-0"><h2 className="mb-3 text-base font-semibold">{title}</h2><ul className={list}>{items.map((m) => <Row key={m.id} item={m} />)}</ul></section>;
}

/** The page's one shape, whoever made the module. */
function Shape({ item, items, action, step, steps, more, needs }: { item: Item; items: Item[]; action: ReactNode; step?: ReactNode; steps: string[]; more?: ReactNode; needs: ReactNode }) {
  const { t } = useTranslation();
  const others = items.filter((m) => m.id !== item.id).sort(byUse);
  const next = others.filter((m) => between(item, m));
  // Jeeta makes too many for them to say something about this one.
  const same = item.seller ? others.filter((m) => m.seller === item.seller && !next.slice(0, 4).includes(m)) : [];
  return (
    <>
      <PageHeader up={{ name: t('showcase.title'), to: '/showcase' }} title={item.name} actions={<><Share id={item.id} name={item.name} />{action}</>} />
      <div className="flex min-w-0 items-center gap-4">
        <span className={tile}><Sign item={item} className="h-5 w-5" /></span>
        <div className="min-w-0"><p className="break-words text-sm">{item.text}</p><Maker item={{ ...item, businesses: undefined }} /></div>
      </div>
      <Facts item={item} next={next.length} />
      <div className="sm:hidden"><Place item={item} /></div>
      <div className="max-sm:hidden"><Place item={item} wide /></div>
      {/* On a phone the next step comes before the long read, and the other modules after it. */}
      <div className="grid min-w-0 gap-8 lg:grid-cols-[minmax(0,1fr)_minmax(0,24rem)] lg:grid-rows-[auto_1fr] lg:gap-x-12">
        {step && <section aria-label={t('showcase.nextStep')} className="min-w-0 rounded-xl border border-border bg-surface p-4 lg:col-start-2">{step}</section>}
        <div className="flex min-w-0 flex-col gap-8 lg:col-start-1 lg:row-span-2 lg:row-start-1">
          {steps.length > 0 && <section><h2 className="mb-1 text-base font-semibold">{t('showcase.steps')}</h2><Steps steps={steps} /></section>}
          {more}
          <Kinds consumes={item.takes} produces={item.gives} />
          {needs}
        </div>
        <div className="flex min-w-0 flex-col gap-8 lg:col-start-2"><Beside title={t('showcase.goesOn')} items={next.slice(0, 4)} /><Beside title={t('showcase.sameMaker', { seller: item.seller })} items={same.slice(0, 4)} /></div>
      </div>
    </>
  );
}

function OfferPage({ item, items }: { item: Item; items: Item[] }) {
  const deal = useCanDeal();
  const offer = useQuery({ queryKey: ['showcase', 'offer', item.id], queryFn: () => getOffer(item.id), refetchInterval: 20_000 });
  const data = offer.data;
  const button = !!data && oneButton(data, deal);
  const step = data && <NextStep offer={data} />;
  return (
    <>
      <Shape item={item} items={items} action={button && step} step={!button && step} steps={data?.steps ?? []}
        more={data && <OfferMore offer={data} />} needs={data && <Needs requirements={data.requirements} missing={data.missing} />} />
      {!data && <QueryState query={offer}>{null}</QueryState>}
    </>
  );
}

/** One whose steps are read here already: Jeeta's, or one this workspace offers. */
function KnownPage({ item, items }: { item: Item; items: Item[] }) {
  const { t } = useTranslation();
  const modules = useModules().data;
  const blueprint = modules?.modules.find((m) => m.blueprint.id === (item.mine ?? item.id))?.blueprint;
  // Its maker reads the page as the others do, and goes on from their own modules.
  const action = item.mine ? <Button asChild variant="outline"><Link to="/showcase?tab=own">{t('showcase.own')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button> : item.opens ? <Button asChild variant="outline"><Link to={item.opens}>{t('showcase.openModule')}<ArrowRight className="h-4 w-4" aria-hidden="true" /></Link></Button> : <Status item={item} />;
  return <Shape item={item} items={items} action={action} steps={blueprint?.workflow ?? []} needs={<Needs requirements={blueprint?.requirements ?? []} missing={moduleMissing(modules, item.mine ?? item.id)} />} />;
}

/** The page of one module of the showcase: what it does, where it would stand here and how to have it. */
export function ShowcaseModulePage() {
  const { t } = useTranslation();
  const { id = '' } = useParams();
  const showcase = useShowcase();
  const modules = useModules();
  const items = useItems(showcase.data ?? {}, modules.data);
  const item = items.find((m) => m.id === id);
  const loading = showcase.isPending || modules.isPending;
  // One that is not listed is only among its maker's own modules.
  if (!item && showcase.data?.own.some((o) => o.offer_id === id)) return <Navigate to="/showcase?tab=own" replace />;
  return (
    <div className="flex min-w-0 flex-col gap-6">
      {item ? (item.offer ? <OfferPage key={id} item={item} items={items} /> : <KnownPage key={id} item={item} items={items} />)
        : (
          <>
            <PageHeader up={{ name: t('showcase.title'), to: '/showcase' }} title={t('showcase.title')} />
            {loading ? <QueryState query={showcase.isPending ? showcase : modules}>{null}</QueryState>
              : showcase.error || modules.error ? <ErrorCallout error={showcase.error ?? modules.error} />
              : <EmptyState icon={<Store className="h-8 w-8" />} title={t('showcase.notThere')} action={<Button asChild variant="outline"><Link to="/showcase">{t('showcase.toFront')}</Link></Button>} />}
          </>
        )}
    </div>
  );
}
