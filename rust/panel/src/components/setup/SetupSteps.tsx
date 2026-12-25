import type { ReactNode } from 'react';
import { ChevronLeft } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button, Stepper, type StepperStep } from '@/components/ui';

/** The frame of a module's setup: where the person is, one job at a time, and a way back. */
export function SetupSteps({ label, steps, current, title, onBack, mark, aside, children }: {
  label: string;
  steps: StepperStep[];
  current: number;
  title: string;
  onBack?: () => void;
  /** Beside the title: what stands for the page (a finished setup). */
  mark?: ReactNode;
  /** At the far end of the title's row: the way out. */
  aside?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <section aria-label={label} className="mx-auto flex w-full max-w-4xl flex-col gap-8 py-4">
      <Stepper aria-label={label} steps={steps} current={current} />
      <div className="flex flex-col gap-6">
        <div className="flex items-center gap-2">
          {onBack && (
            <Button variant="ghost" size="sm" className="-ms-2" onClick={onBack}>
              <ChevronLeft aria-hidden="true" className="h-4 w-4" />
              {t('setup.back')}
            </Button>
          )}
          {mark}
          <h2 className="min-w-0 flex-1 text-h2">{title}</h2>
          {aside}
        </div>
        {children}
      </div>
    </section>
  );
}
