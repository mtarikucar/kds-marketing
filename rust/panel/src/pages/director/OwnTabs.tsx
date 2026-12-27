import { useContext, type ReactNode } from 'react';
import { useLocation, useSearchParams } from 'react-router-dom';
import { Compass } from 'lucide-react';
import { PageFrameContext, PageHeader, cn, lineTab } from '@/components/ui';
import { screensAt, useOwnModules } from '@/lib/director';
import { useModules } from '@/lib/modules';
import { OwnScreen } from './OwnScreen';
import { useDirectorWords } from './words';

/** The address part naming the added screen that is open: `module.screen`. */
const PARAM = 'gorunum';

/**
 * A module's page with the screens the operations director added for this business as further
 * tabs. Without any, the page is exactly as it was.
 */
export function OwnTabs({ moduleId, children }: { moduleId: string; children: ReactNode }) {
  const copy = useDirectorWords();
  const framed = useContext(PageFrameContext);
  const { pathname } = useLocation();
  const [params, setParams] = useSearchParams();
  const own = screensAt(useOwnModules().data?.modules, moduleId);
  const name = useModules().data?.modules.find((m) => m.blueprint.id === moduleId)?.blueprint.name ?? moduleId;
  if (!own.length) return <>{children}</>;
  const at = own.find((s) => `${s.module}.${s.name}` === params.get(PARAM));
  const go = (to: string | null) => setParams(to ? { [PARAM]: to } : {});
  return (
    <>
      <div role="group" data-page-header="" aria-label={copy.views} className={cn('flex gap-5 overflow-x-auto border-b border-border bg-surface px-4 max-md:pl-14 md:px-6', framed && '-mx-4 -mb-5 md:-mx-6')}>
        <button type="button" aria-pressed={!at} onClick={() => go(null)} className={cn(lineTab(!at), 'h-11')}>{name}</button>
        {own.map((s) => (
          <button key={`${s.module}.${s.name}`} type="button" title={copy.own} aria-pressed={s === at} onClick={() => go(`${s.module}.${s.name}`)} className={cn(lineTab(s === at), 'h-11')}>
            <Compass className="h-3.5 w-3.5" aria-hidden="true" />{s.title}
          </button>
        ))}
      </div>
      {at ? (
        <section aria-label={at.title} className={cn('flex flex-col gap-5', !framed && 'p-4 md:p-6')}>
          <PageHeader title={at.title} up={{ name, to: pathname }} />
          <OwnScreen key={`${at.module}.${at.name}`} module={at.module} name={at.name} />
        </section>
      ) : children}
    </>
  );
}
