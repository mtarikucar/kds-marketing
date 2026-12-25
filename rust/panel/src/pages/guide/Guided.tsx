import { useContext, useEffect, useState, type ComponentType, type ReactNode } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useLocation } from 'react-router-dom';
import { PartyPopper } from 'lucide-react';
import { closeGuide, type ModuleGuide } from '@/api/guide';
import { useSession } from '@/auth/useSession';
import { SetupSteps } from '@/components/setup/SetupSteps';
import { Button, PageFrameContext, Skeleton } from '@/components/ui';
import { guideKey, guideOf, onTheWay, useGuide } from '@/lib/guide';
import { moduleMissing, modulePath, useModules } from '@/lib/modules';
import { currentMembership } from '@/lib/roles';
import { ConnectStep } from './ConnectStep';
import { ContentResult, ContentStep } from './ContentPath';
import { useGuideDraft } from './draft';
import { IdeasResult, IdeasStep } from './IdeasPath';
import { MaterialsResult, MaterialsStep } from './MaterialsPath';
import type { StepProps } from './parts';
import { ProspectsResult, ProspectsStep } from './ProspectsPath';
import { ResultsResult, ResultsStep } from './ResultsPath';
import { SalesResult, SalesStep } from './SalesPath';
import { SocialResult, SocialStep } from './SocialPath';
import { StrategyResult, StrategyStep } from './StrategyPath';
import { fill, useGuideWords } from './words';

/** How often the steps are read again while a person is on the way: an agent's work moves them on. */
const WALK_MS = 10_000;

interface PathDef { Step: ComponentType<StepProps>; Result: ComponentType<{ onOpen: () => void }> }

/** Each module's own forms; the order of its steps and what proves them is the server's. */
const PATHS: Record<string, PathDef> = {
  strategy: { Step: StrategyStep, Result: StrategyResult },
  ideas: { Step: IdeasStep, Result: IdeasResult },
  materials: { Step: MaterialsStep, Result: MaterialsResult },
  content: { Step: ContentStep, Result: ContentResult },
  prospects: { Step: ProspectsStep, Result: ProspectsResult },
  sales: { Step: SalesStep, Result: SalesResult },
  results: { Step: ResultsStep, Result: ResultsResult },
  social: { Step: SocialStep, Result: SocialResult },
};

/**
 * A module's screen, opened on its first steps while there are any (owner 2026-12-25: "in every
 * module people don't know what to do"): one question at a time until the person has seen the
 * module's first result, then the module itself. An address naming something in the module (a
 * file, a record, a filter) opens it at once, and so does whoever chose to work without the steps.
 */
export function Guided({ moduleId, skip = false, children }: { moduleId: string; skip?: boolean; children: ReactNode }) {
  // Kept per module, so a page two modules share stays the same page between them.
  const [decided, setDecided] = useState<{ module: string; walking: boolean } | null>(null);
  const walking = decided?.module === moduleId ? decided.walking : null;
  const guide = useGuide(walking ? WALK_MS : undefined);
  const active = currentMembership(useSession().data)?.workspace_status === 'active';
  const module = useModules().data?.modules.find((m) => m.blueprint.id === moduleId);
  const { pathname, search, hash } = useLocation();
  const framed = useContext(PageFrameContext);
  const mine = guideOf(guide.data, moduleId);
  const asked = !!PATHS[moduleId] && active && !skip && !search && !hash && !!module && pathname === modulePath(module);
  // Decided once the module's own answer is there (one just added comes with the next read), and
  // kept: the last step's result is shown before the module.
  const starts = asked && onTheWay(mine);
  useEffect(() => {
    if (walking === null && asked && (mine || guide.isError)) setDecided({ module: moduleId, walking: starts });
  }, [walking, mine, guide.isError, asked, starts, moduleId]);
  if (walking === null && asked && !mine && guide.isFetching) {
    return <div role="status" className="mx-auto flex w-full max-w-4xl flex-col gap-8 py-4"><Skeleton className="h-8 w-full" /><Skeleton className="h-64 w-full rounded-2xl" /></div>;
  }
  if (!mine || !asked || !(walking ?? starts)) return <>{children}</>;
  const walk = <Walk key={moduleId} guide={mine} name={module!.blueprint.name} onOpen={() => setDecided({ module: moduleId, walking: false })} />;
  // A module whose own page fills the area edge to edge has no margins to stand in.
  // On a phone the menu button floats over the top corner.
  return <div className={framed ? 'max-md:pt-10' : 'p-4 max-md:pt-14'}>{walk}</div>;
}

function Walk({ guide, name, onOpen }: { guide: ModuleGuide; name: string; onOpen: () => void }) {
  const copy = useGuideWords();
  const words = copy.paths[guide.module];
  const { Step, Result } = PATHS[guide.module];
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
