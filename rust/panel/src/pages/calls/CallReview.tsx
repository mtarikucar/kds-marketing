import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Check, Minus, ShieldAlert, Slash, X, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { CALL_MARKS, reviewCall, type CallMark, type CallReview as Review, type Criterion } from '@/api/calls';
import { Button, Field, Textarea, cn, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';

const LOOK: Record<CallMark, { icon: LucideIcon; on: string }> = {
  met: { icon: Check, on: 'border-success bg-success text-success-foreground' },
  partly: { icon: Minus, on: 'border-warning bg-warning text-warning-foreground' },
  missed: { icon: X, on: 'border-danger bg-danger text-danger-foreground' },
  not_applicable: { icon: Slash, on: 'border-border bg-surface-muted text-muted-foreground' },
};

/** What the marks come to, as `jt_calls::review` counts it; `null` while none of them counts. */
export function scoreOf(card: readonly Criterion[], marks: Record<string, CallMark | undefined>): number | null {
  const value = { met: 100, partly: 50, missed: 0, not_applicable: null } as const;
  let sum = 0;
  let weights = 0;
  for (const c of card) {
    const mark = marks[c.key];
    const v = mark ? value[mark] : null;
    if (v === null) continue;
    if (v === 0 && c.critical) return 0;
    sum += v * c.weight;
    weights += c.weight;
  }
  return weights ? Math.round(sum / weights) : null;
}

function Score({ value, target }: { value: number | null; target: number }) {
  const { t } = useTranslation();
  return (
    <span
      aria-label={t('calls.review.score')}
      className={cn('font-display text-h2 leading-none tabular-nums', value === null ? 'text-muted-foreground' : value < target ? 'text-danger' : 'text-success')}
    >
      {value ?? '—'}
    </span>
  );
}

/**
 * A call judged by the workspace's quality card: each point's mark, the score they come to and the
 * coaching note. A manager marks it; everyone else reads it.
 */
export function CallReview({ callId, card, review, target, canReview }: { callId: string; card: Criterion[]; review?: Review; target: number; canReview: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  // A judged call is read by the points it was judged by; it is judged again by the card as it is.
  const [editing, setEditing] = useState(!review);
  const [marks, setMarks] = useState<Record<string, CallMark | undefined>>(() => Object.fromEntries((review?.marks ?? []).map((m) => [m.key, m.mark])));
  const [note, setNote] = useState(review?.note ?? '');
  const open = canReview && editing && card.length > 0;
  const points: Criterion[] = open ? card : (review?.marks ?? []);
  const save = useMutation({
    mutationFn: () => reviewCall(callId, { marks: Object.fromEntries(card.map((c) => [c.key, marks[c.key] as CallMark])), note: note.trim() }),
    onSuccess: async () => {
      setEditing(false);
      await client.invalidateQueries({ queryKey: ['calls'] });
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const missed = card.some((c) => marks[c.key] === 'missed');
  const ready = card.every((c) => marks[c.key]) && scoreOf(card, marks) !== null && (!missed || note.trim() !== '');
  return (
    <div className="flex flex-col gap-4">
      <ul className="flex flex-col divide-y divide-border">
        {points.map((c) => {
          const given = open ? marks[c.key] : review?.marks.find((m) => m.key === c.key)?.mark;
          return (
            <li key={c.key} className="flex items-center gap-3 py-2 text-sm">
              <span className="flex min-w-0 flex-1 items-center gap-1.5 break-words">
                {c.label}
                {c.critical && <ShieldAlert className="h-4 w-4 shrink-0 text-danger" aria-label={t('calls.review.critical')} />}
              </span>
              <span className="flex shrink-0 gap-1" role={open ? 'radiogroup' : undefined} aria-label={open ? c.label : undefined}>
                {(open ? CALL_MARKS : CALL_MARKS.filter((m) => m === given)).map((m) => {
                  const { icon: Icon, on } = LOOK[m];
                  const label = t(`calls.review.marks.${m}`);
                  const shape = 'flex h-8 w-8 items-center justify-center rounded-md border';
                  return open ? (
                    <button
                      key={m}
                      type="button"
                      role="radio"
                      aria-checked={given === m}
                      aria-label={label}
                      title={label}
                      onClick={() => setMarks({ ...marks, [c.key]: m })}
                      className={cn(shape, 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', given === m ? on : 'border-border text-muted-foreground hover:bg-surface-muted')}
                    >
                      <Icon className="h-4 w-4" aria-hidden="true" />
                    </button>
                  ) : (
                    <span key={m} role="img" aria-label={label} title={label} className={cn(shape, on)}>
                      <Icon className="h-4 w-4" aria-hidden="true" />
                    </span>
                  );
                })}
              </span>
            </li>
          );
        })}
      </ul>
      {open ? (
        <Field label={t('calls.review.note')} required={missed}>
          {(ids) => <Textarea id={ids.id} rows={3} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />}
        </Field>
      ) : (
        review?.note && <p className="whitespace-pre-wrap border-l-2 border-primary pl-3 text-sm [overflow-wrap:anywhere]">{review.note}</p>
      )}
      <div className="flex items-center justify-between gap-3">
        <Score value={open ? scoreOf(card, marks) : (review?.score ?? null)} target={target} />
        {open ? (
          <Button loading={save.isPending} disabled={!ready} onClick={() => save.mutate()}>{t('common.save')}</Button>
        ) : (
          canReview && card.length > 0 && <Button variant="outline" onClick={() => setEditing(true)}>{t('calls.review.again')}</Button>
        )}
      </div>
    </div>
  );
}
