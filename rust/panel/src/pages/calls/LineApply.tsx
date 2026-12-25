import { useMutation, useQueryClient } from '@tanstack/react-query';
import { CheckCircle2, Contact, ExternalLink, FileSignature, FileText, Landmark, PhoneCall, Receipt, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { setCallLine, type LineOut, type LinePaper, type LineRecipe } from '@/api/callLine';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button } from '@/components/ui';
import { formatRelative } from '@/lib/format';
import { keepLine } from './useCallLine';

const PAPER_ICON: Record<LinePaper, LucideIcon> = {
  id_card: Contact,
  tax_certificate: Receipt,
  signature_circular: FileSignature,
  e_devlet: Landmark,
};

/**
 * Getting a number from the provider, for who has none: what it asks for, its application page,
 * and that the application was made. A number takes a day or more, so the setup keeps the answer
 * and is found where it was left.
 */
export function LineApply({ recipe, setup }: { recipe: LineRecipe; setup: NonNullable<LineOut['setup']> }) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const mark = useMutation({
    mutationFn: (stage: 'chosen' | 'applied') => setCallLine({ kind: recipe.kind, stage }),
    onSuccess: (next) => keepLine(client, next),
  });
  const applied = setup.stage === 'applied';
  return (
    <section aria-label={t('calls.line.apply.title')} data-stage={setup.stage} className="flex flex-col gap-5 rounded-lg border border-border bg-surface p-5">
      <h3 className="text-h3">{t(applied ? 'calls.line.apply.made' : 'calls.line.apply.title')}</h3>
      <ErrorCallout error={mark.error} />
      {applied ? (
        <div className="flex flex-1 flex-col items-start gap-4">
          <p className="flex items-center gap-3 text-body font-medium">
            <CheckCircle2 aria-hidden="true" className="h-6 w-6 shrink-0 text-success" />
            {t('calls.line.apply.waiting', { when: formatRelative(setup.at, i18n.language) })}
          </p>
          <Button variant="ghost" size="sm" className="-ms-2" loading={mark.isPending} onClick={() => mark.mutate('chosen')}>{t('calls.line.apply.undo')}</Button>
        </div>
      ) : (
        <>
          <ul aria-label={t('calls.line.apply.papers')} className="flex flex-1 flex-col gap-2.5">
            {recipe.papers.map((paper) => {
              const Icon = PAPER_ICON[paper] ?? FileText;
              return <li key={paper} className="flex items-center gap-2.5 text-sm"><Icon aria-hidden="true" className="h-4 w-4 shrink-0" />{t(`calls.line.papers.${paper}`)}</li>;
            })}
          </ul>
          {/* A call from one's own mobile rings it first, then the customer: two lines at once. */}
          {recipe.lines === 1 && <p className="flex items-center gap-2.5 text-sm font-medium"><PhoneCall aria-hidden="true" className="h-4 w-4 shrink-0 text-warning" />{t('calls.line.apply.twoLines')}</p>}
          <div className="flex flex-wrap gap-3">
            <Button asChild>
              <a href={recipe.apply_url} target="_blank" rel="noreferrer"><ExternalLink aria-hidden="true" className="h-4 w-4" />{t('calls.line.apply.open')}</a>
            </Button>
            <Button variant="outline" loading={mark.isPending} onClick={() => mark.mutate('applied')}>{t('calls.line.apply.done')}</Button>
          </div>
        </>
      )}
    </section>
  );
}
