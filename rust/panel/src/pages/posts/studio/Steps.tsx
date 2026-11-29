import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Lock } from 'lucide-react';
import { stepEdit, type NodeStep, type StepEditBody } from '@/api/postsStudio';
import { Button, cn } from '@/components/ui';
import { useStudioWrite } from './queries';
import { PILL, stepName } from './words';

const field = 'w-full min-w-0 rounded-md border border-input bg-background px-3 py-2 text-base sm:text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
/** The steps whose `text` a person writes (§7.3): 7 the opening, 8 the script, 12 the caption. */
const TEXT_STEPS = new Set([7, 8, 12]);

/**
 * One step of the node: its short output and, for steps 7, 8 and 12, its text, edited in place
 * (`content.step_edit` with the report time the person saw). A step the person changed is
 * locked; the agent's differing report waits beside it as a proposal (`Uygula` / `Bırak`).
 */
function Step({ projectId, step, editable }: { projectId: string; step: NodeStep; editable: boolean }) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [output, setOutput] = useState(step.output ?? '');
  const [text, setText] = useState(step.text ?? '');
  const hasText = TEXT_STEPS.has(step.step);
  const write = useStudioWrite((body: StepEditBody) => stepEdit(projectId, step.step, { ...(step.at ? { expected_at: step.at } : {}), ...body }), () => setEditing(false));
  const open = () => {
    setOutput(step.output ?? '');
    setText(step.text ?? '');
    setEditing(true);
  };
  const save = () => {
    const body: StepEditBody = {};
    if (output.trim() !== (step.output ?? '')) body.output = output.trim();
    if (hasText && text !== (step.text ?? '')) body.text = text;
    if (body.output === undefined && body.text === undefined) { setEditing(false); return; }
    write.mutate(body);
  };
  const name = stepName(t, step.step);
  return (
    <li data-step={step.step} className="space-y-2 rounded-xl border border-border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <h4 className="text-[13px] font-semibold text-muted-foreground">{name}</h4>
        {step.edited && (
          <span className={cn('inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-semibold', PILL.amber)}>
            <Lock aria-hidden="true" className="h-3 w-3" />{t('postsStudio.step.edited')}
          </span>
        )}
        {editable && !editing && (
          <Button size="sm" variant="ghost" className="ms-auto px-1.5 underline underline-offset-4" aria-label={`${name}: ${t('postsStudio.step.edit')}`} onClick={open}>
            {t('postsStudio.step.edit')}
          </Button>
        )}
      </div>
      {editing ? (
        <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); save(); }}>
          <label className="block space-y-1 text-sm">
            <span className="text-muted-foreground">{t('postsStudio.step.output')}</span>
            <input className={`${field} min-h-11`} maxLength={240} value={output} onChange={(e) => setOutput(e.target.value)} autoFocus />
          </label>
          {hasText && (
            <label className="block space-y-1 text-sm">
              <span className="text-muted-foreground">{t('postsStudio.step.text')}</span>
              <textarea className={`${field} min-h-32`} maxLength={5000} value={text} onChange={(e) => setText(e.target.value)} />
            </label>
          )}
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" size="sm" variant="ghost" onClick={() => setEditing(false)}>{t('postsStudio.step.cancel')}</Button>
            <Button type="submit" size="sm" loading={write.isPending}>{t('postsStudio.step.save')}</Button>
          </div>
        </form>
      ) : (
        <>
          {step.output && <p className="text-sm [overflow-wrap:anywhere]">{step.output}</p>}
          {step.text && <p className="whitespace-pre-wrap text-sm leading-relaxed text-foreground/90 [overflow-wrap:anywhere]">{step.text}</p>}
        </>
      )}
      {step.proposal && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-info-subtle px-3 py-2.5 text-sm">
          <p className="min-w-0 flex-[1_1_12rem] [overflow-wrap:anywhere]">
            <span className="font-medium">{t('postsStudio.proposal.lead')}</span> {step.proposal.output ?? step.proposal.text}
          </p>
          {editable && (
            <div className="flex gap-2">
              <Button size="sm" loading={write.isPending} onClick={() => write.mutate({ proposal: 'accept' })}>{t('postsStudio.proposal.apply')}</Button>
              <Button size="sm" variant="outline" onClick={() => write.mutate({ proposal: 'dismiss' })}>{t('postsStudio.proposal.dismiss')}</Button>
            </div>
          )}
        </div>
      )}
      {editable && step.edited && !editing && (
        <Button size="sm" variant="ghost" className="px-1.5 underline underline-offset-4" onClick={() => write.mutate({ unlock: true })}>{t('postsStudio.step.unlock')}</Button>
      )}
    </li>
  );
}

/**
 * The node's steps (§7.3): the read gives every step of the node's span, reported or not; the
 * reported ones show, and where the person may write, the step that completes the node too, so
 * it can be written by hand before the agent gets to it. The person may edit `editable` ones.
 */
export function Steps({ projectId, steps, editable }: { projectId: string; steps: NodeStep[]; editable: readonly number[] }) {
  const reported = steps.filter((s) => s.at || s.output || s.text || s.proposal);
  const last = steps.at(-1);
  const shown = last && editable.includes(last.step) && !reported.includes(last) ? [...reported, last] : reported;
  if (!shown.length) return null;
  return (
    <ol className="space-y-2">
      {shown.map((s) => <Step key={s.step} projectId={projectId} step={s} editable={editable.includes(s.step)} />)}
    </ol>
  );
}
