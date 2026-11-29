import { useTranslation } from 'react-i18next';
import type { HistoryItem, Money } from '@/api/postsStudio';
import { useSession } from '@/auth/useSession';
import { formatRelative } from '@/lib/format';
import { historyText, moneyWords, whoWord } from './words';

/**
 * "Nasıl üretildi" (design 2026-11-29 §8.2, §8.3): newest first, who did what with which model at
 * what declared cost; the node's cost and, at the bottom, the production's total.
 */
export function History({ items, cost, total }: { items: HistoryItem[]; cost: Money[]; total: Money[] }) {
  const { t, i18n } = useTranslation();
  const me = useSession().data?.display_name;
  const lang = i18n.language;
  // By time, newest first (two offsets or precisions of one instant sort as the instant).
  const list = [...items].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  const nodeCost = moneyWords(t, cost, lang);
  const sum = moneyWords(t, total, lang);
  return (
    <section aria-labelledby="studio-history" className="space-y-2 border-t border-border pt-4">
      <h3 id="studio-history" className="text-[15px] font-semibold">{t('postsStudio.history.title')}</h3>
      {list.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('postsStudio.history.empty')}</p>
      ) : (
        <ol className="divide-y divide-border">
          {list.map((item, i) => {
            const who = whoWord(t, item, me);
            const mine = item.who.kind === 'person' && (!me || item.who.name === me);
            const meta = [item.model, item.cost ? moneyWords(t, [item.cost], lang) : '', formatRelative(item.at, lang)].filter(Boolean).join(' · ');
            return (
              <li key={`${item.at}-${i}`} data-code={item.code} className="py-2.5">
                <p className="text-sm">
                  <span className="font-semibold">{who}</span>
                  <span aria-hidden="true" className="text-muted-foreground"> · </span>
                  <span className="[overflow-wrap:anywhere]">{historyText(t, item, mine, lang)}</span>
                </p>
                {meta && <p className="mt-0.5 text-xs text-muted-foreground">{meta}</p>}
              </li>
            );
          })}
        </ol>
      )}
      {(nodeCost || sum) && (
        <dl className="space-y-1 border-t border-border pt-2 text-sm">
          {nodeCost && (
            <div className="flex items-baseline justify-between gap-3">
              <dt className="text-muted-foreground">{t('postsStudio.history.node')}</dt>
              <dd className="tabular-nums">{nodeCost}</dd>
            </div>
          )}
          {sum && (
            <div className="flex items-baseline justify-between gap-3">
              <dt>{t('postsStudio.history.total')}</dt>
              <dd data-testid="studio-total" className="font-semibold tabular-nums">{sum}</dd>
            </div>
          )}
        </dl>
      )}
    </section>
  );
}
