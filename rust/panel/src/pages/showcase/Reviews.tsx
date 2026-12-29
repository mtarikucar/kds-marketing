import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { BadgeCheck, Check } from 'lucide-react';
import { getReviews, reviewOffer, type ShowcaseReview } from '@/api/showcase';
import { QueryState } from '@/components/QueryState';
import { Button, Disclosure, EmptyState, Field, Input } from '@/components/ui';
import { PriceBadge, Steps, useDeal } from './shared';

function ReviewCard({ review }: { review: ShowcaseReview }) {
  const { t } = useTranslation();
  const [refusing, setRefusing] = useState(false);
  const [reason, setReason] = useState('');
  const answer = useDeal(
    (list: boolean) => reviewOffer(review.offer_id, { version: review.version, list, ...(list ? {} : { reason: reason.trim() }) }).then(() => list),
    (list) => t(list ? 'showcase.listed' : 'showcase.refusedDone'),
  );
  const { blueprint: b } = review;
  return (
    <li className="space-y-4 rounded-lg border border-border bg-surface p-4">
      <div className="space-y-1.5">
        <p className="flex flex-wrap items-center gap-2"><span className="min-w-0 break-words font-medium">{review.title}</span><PriceBadge pricing={review.pricing} /></p>
        <p className="text-caption text-muted-foreground">{review.seller} · {review.listed_version ? t('showcase.replaces', { n: review.listed_version }) : t('showcase.firstVersion')}</p>
        <p className="break-words text-sm">{review.summary}</p>
        {review.note && <p className="break-words text-sm text-muted-foreground">{review.note}</p>}
      </div>
      <Disclosure title={t('showcase.steps')} defaultOpen>
        {b.description && b.description !== review.summary && <p className="whitespace-pre-wrap break-words pb-2 text-sm">{b.description}</p>}
        <Steps steps={b.workflow} />
        {b.requirements.length > 0 && <p className="pt-2 text-caption text-muted-foreground">{t('showcase.needs')}: {b.requirements.join(', ')}</p>}
      </Disclosure>
      {refusing ? (
        <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (reason.trim()) answer.mutate(false); }}>
          <Field label={t('showcase.refuseWhy')}>{({ id }) => <Input id={id} maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} />}</Field>
          <div className="flex gap-2">
            <Button type="submit" size="sm" variant="destructive" disabled={!reason.trim() || answer.isPending}>{t('showcase.refuse')}</Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setRefusing(false)}>{t('common.cancel')}</Button>
          </div>
        </form>
      ) : (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" loading={answer.isPending} onClick={() => answer.mutate(true)}><Check className="h-4 w-4" aria-hidden="true" />{t('showcase.list')}</Button>
          <Button size="sm" variant="ghost" disabled={answer.isPending} onClick={() => setRefusing(true)}>{t('showcase.refuse')}</Button>
        </div>
      )}
    </li>
  );
}

/** What waits for the showcase's reviewer. */
export function Reviews() {
  const { t } = useTranslation();
  const reviews = useQuery({ queryKey: ['showcase', 'reviews'], queryFn: getReviews });
  return (
    <QueryState query={reviews}>
      {reviews.data && (reviews.data.waiting.length === 0
        ? <EmptyState icon={<BadgeCheck className="h-8 w-8" />} title={t('showcase.emptyReviews')} />
        : <ul className="space-y-3">{reviews.data.waiting.map((r) => <ReviewCard key={`${r.offer_id}:${r.version}`} review={r} />)}</ul>)}
    </QueryState>
  );
}
