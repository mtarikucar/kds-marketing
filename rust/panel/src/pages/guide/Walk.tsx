import { useEffect, type ComponentType } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { PartyPopper } from 'lucide-react';
import { closeGuide, type ModuleGuide } from '@/api/guide';
import { useSession } from '@/auth/useSession';
import { SetupSteps } from '@/components/setup/SetupSteps';
import { Button } from '@/components/ui';
import { guideKey } from '@/lib/guide';
import { moduleMissing, useModules } from '@/lib/modules';
import { ConnectStep } from './ConnectStep';
import { ContentResult, ContentStep } from './ContentPath';
import { useGuideDraft } from './draft';
import type { GuidedModule } from './Guided';
import { IdeasResult, IdeasStep } from './IdeasPath';
import { MaterialsResult, MaterialsStep } from './MaterialsPath';
import type { StepProps } from './parts';
import { ProspectsResult, ProspectsStep } from './ProspectsPath';
import { ResultsResult, ResultsStep } from './ResultsPath';
import { SalesResult, SalesStep } from './SalesPath';
import { SocialResult, SocialStep } from './SocialPath';
import { StrategyResult, StrategyStep } from './StrategyPath';
import { fill, useGuideWords } from './words';
import { useTabTitle } from '@/lib/tabTitle';

interface PathDef { Step: ComponentType<StepProps>; Result: ComponentType<{ onOpen: () => void }> }

/** Each module's own forms; the order of its steps and what proves them is the server's. */
const PATHS: Record<GuidedModule, PathDef> = {
  strategy: { Step: StrategyStep, Result: StrategyResult },
  ideas: { Step: IdeasStep, Result: IdeasResult },
  materials: { Step: MaterialsStep, Result: MaterialsResult },
  content: { Step: ContentStep, Result: ContentResult },
  prospects: { Step: ProspectsStep, Result: ProspectsResult },
  sales: { Step: SalesStep, Result: SalesResult },
  results: { Step: ResultsStep, Result: ResultsResult },
  social: { Step: SocialStep, Result: SocialResult },
};

/** The steps themselves, one question at a time, then the module's first result. */
export function Walk({ guide, name, onOpen }: { guide: ModuleGuide; name: string; onOpen: () => void }) {
  const copy = useGuideWords();
  const words = copy.paths[guide.module];
  useTabTitle(name);
  const { Step, Result } = PATHS[guide.module as GuidedModule];
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const modules = useModules();
  const draft = useGuideDraft(guide.module);
  const { clear } = draft;
  const finished = guide.next === null;
  // The words kept in this browser are the module's own records now.
  useEffect(() => { if (finished) clear(); }, [finished, clear]);
  const steps = [...guide.steps.map((s) => s.key), ...(words.steps.check ? ['check'] : [])].map((id) => ({ id, label: words.steps[id] }));
  const known = guide.steps.findIndex((s) => s.key === guide.next);
  // A step answered here and not recorded yet (what is written before anything is made of it).
  const here = guide.steps.findIndex((s) => s.key === draft.at);
  const at = Math.max(known, here);
  const leave = useMutation({
    mutationFn: () => closeGuide(guide.module, true),
    onSuccess: (out) => { client.setQueryData(guideKey(workspaceId), out); },
    onSettled: onOpen,
  });
  if (finished) {
    return (
      <SetupSteps label={fill(copy.steps, { module: name })} steps={steps} current={steps.length} title={words.result}
        mark={<PartyPopper aria-hidden="true" className="h-6 w-6 text-success" />}>
        <Result onOpen={onOpen} />
        <Button size="lg" className="self-start" onClick={onOpen}>{copy.open}</Button>
      </SetupSteps>
    );
  }
  const step = guide.steps[at].key;
  // Without its account the module opens on nothing: there is no way around that step.
  const shut = step === 'connect' && moduleMissing(modules.data, guide.module).length > 0;
  const done = () => client.invalidateQueries();
  return (
    <SetupSteps
      label={fill(copy.steps, { module: name })} steps={steps} current={at} title={words.titles[step]}
      onBack={here > known ? () => draft.goTo(guide.steps[at - 1]?.key) : undefined}
      aside={!shut && <Button variant="ghost" size="sm" loading={leave.isPending} onClick={() => leave.mutate()}>{copy.open}</Button>}
    >
      {step === 'connect' ? <ConnectStep account={guide.account ?? ''} done={done} /> : <Step key={step} step={step} draft={draft} account={guide.account} done={done} />}
    </SetupSteps>
  );
}
