import type { ReactNode } from 'react';
import { Check, Minus, type LucideIcon } from 'lucide-react';
import { Button, cn } from '@/components/ui';

/** One thing a way may bring, there or not. */
export interface WayGives {
  key: string;
  label: string;
  icon: LucideIcon;
  has: boolean;
}

/**
 * One way to get what a module needs (a provider, an account of one's own), side by side with the
 * others: its mark, its price, what it brings and what it does not, and one button.
 */
export function WayCard({ mark, title, price, badge, gives, action, onChoose, loading, disabled, primary = false }: {
  mark: ReactNode;
  title: string;
  price?: string;
  badge?: string;
  gives: readonly WayGives[];
  action: string;
  onChoose: () => void;
  loading?: boolean;
  disabled?: boolean;
  primary?: boolean;
}) {
  return (
    <article aria-label={title} className={cn('flex min-w-0 flex-col gap-5 rounded-2xl border bg-surface p-5', primary ? 'border-brand-accent shadow-md' : 'border-border shadow-sm')}>
      <header className="flex items-start gap-3">
        {mark}
        <div className="min-w-0 flex-1">
          <h3 className="text-h3">{title}</h3>
          {price && <p className="text-sm text-muted-foreground">{price}</p>}
        </div>
        {badge && <span className="shrink-0 rounded-full bg-brand-accent-subtle px-2.5 py-1 text-caption font-medium text-brand-accent">{badge}</span>}
      </header>
      <ul className="flex flex-1 flex-col gap-2.5">
        {gives.map(({ key, label, icon: Icon, has }) => (
          <li key={key} data-has={has} className={cn('flex items-center gap-2.5 text-sm', !has && 'text-muted-foreground line-through decoration-muted-foreground/50')}>
            <Icon aria-hidden="true" className="h-4 w-4 shrink-0" />
            <span className="min-w-0 flex-1">{label}</span>
            {has ? <Check aria-hidden="true" className="h-4 w-4 text-success" strokeWidth={3} /> : <Minus aria-hidden="true" className="h-4 w-4" />}
          </li>
        ))}
      </ul>
      <Button variant={primary ? 'primary' : 'outline'} loading={loading} disabled={disabled} onClick={onChoose}>{action}</Button>
    </article>
  );
}
