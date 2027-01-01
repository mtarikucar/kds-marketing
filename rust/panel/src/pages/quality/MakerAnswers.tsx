import { useTranslation } from 'react-i18next';
import type { MakerAnswer, QualityAnswer, QualityState } from '@/api/quality';
import { Field, SegmentedControl, Textarea } from '@/components/ui';

export type Given = Record<string, { state?: QualityState; why: string }>;
const STATES: QualityState[] = ['met', 'partly', 'missing', 'unproven'];

/** The questions answered in full. */
export function answered(questions: QualityAnswer[], given: Given): Record<string, MakerAnswer> {
  const all: Record<string, MakerAnswer> = {};
  for (const { question } of questions) {
    const a = given[question];
    if (a?.state && a.why.trim()) all[question] = { state: a.state, why: a.why.trim() };
  }
  return all;
}

/** What was answered in full; `null` while a question is open. */
export function complete(questions: QualityAnswer[], given: Given): Record<string, MakerAnswer> | null {
  const all = answered(questions, given);
  return Object.keys(all).length === questions.length ? all : null;
}

/** The questions only who made the module can answer. */
export function MakerAnswers({ questions, given, onChange }: { questions: QualityAnswer[]; given: Given; onChange: (question: string, answer: Given[string]) => void }) {
  const { t } = useTranslation();
  if (!questions.length) return null;
  return (
    <fieldset className="min-w-0 space-y-5">
      <legend className="mb-3 text-sm font-semibold">{t('quality.yours')}</legend>
      {questions.map(({ question, asks }) => {
        const a = given[question] ?? { why: '' };
        return (
          <div key={question} className="space-y-2">
            <p className="text-sm font-medium">{asks}</p>
            <SegmentedControl aria-label={asks} className="max-w-full overflow-x-auto" value={a.state ?? ''} onChange={(state) => state && onChange(question, { ...a, state })} options={STATES.map((s) => ({ value: s as QualityState | '', label: t(`quality.answer.${s}`) }))} />
            {a.state && <Field label={t(a.state === 'met' ? 'quality.how' : 'quality.lacks')}>{({ id }) => <Textarea id={id} rows={2} maxLength={300} value={a.why} onChange={(e) => onChange(question, { ...a, why: e.target.value })} />}</Field>}
          </div>
        );
      })}
    </fieldset>
  );
}
