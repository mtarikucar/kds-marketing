import { useContext, type ReactNode } from 'react';
import { useLocation, useSearchParams } from 'react-router-dom';
import { PageFrameContext, PageHeader, cn, lineTab } from '@/components/ui';
import { modulePath, useModules } from '@/lib/modules';
import { VIEW, useOwnAt } from '@/lib/ownCode';
import { OwnAlerts } from './OwnAlerts';
import { OwnScreen } from './OwnScreen';
import { useOwnWords } from './words';

/**
 * A built-in module's page with what the business's own modules add to it: their screens as
 * further tabs, and what they call for. Without any, the page is exactly as it was.
 */
export function OwnTabs({ moduleId, children }: { moduleId: string; children: ReactNode }) {
  const copy = useOwnWords();
  const framed = useContext(PageFrameContext);
  const { pathname } = useLocation();
  const [params, setParams] = useSearchParams();
  const module = useModules().data?.modules.find((m) => m.blueprint.id === moduleId);
  const { screens, alerts } = useOwnAt(module ? modulePath(module) : '');
  if (!module || (!screens.length && !alerts.length)) return <>{children}</>;
  const { name } = module.blueprint;
  const at = screens.find((s) => `${s.module}.${s.name}` === params.get(VIEW));
  const go = (to: string | null) => setParams(to ? { [VIEW]: to } : {});
  return (
    <>
      {screens.length > 0 && <div role="group" data-page-header="" aria-label={copy.views} className={cn('flex shrink-0 gap-5 overflow-x-auto border-b border-border bg-surface px-4 max-md:pl-14 md:px-6', framed && '-mx-4 -mb-5 md:-mx-6')}>
        <button type="button" aria-pressed={!at} onClick={() => go(null)} className={cn(lineTab(!at), 'h-11 max-md:h-16')}>{name}</button>
        {screens.map((s) => (
          <button key={`${s.module}.${s.name}`} type="button" aria-pressed={s === at} onClick={() => go(`${s.module}.${s.name}`)} className={cn(lineTab(s === at), 'h-11 max-md:h-16')}>{s.title}</button>
        ))}
      </div>}
      {at ? (
        <section aria-label={at.title} className={cn('flex flex-col gap-5', !framed && 'p-4 md:p-6')}>
          <PageHeader title={at.title} up={{ name, to: pathname }} />
          <OwnAlerts alerts={alerts.filter((a) => a.module === at.module)} />
          <OwnScreen key={`${at.module}.${at.name}`} module={at.module} name={at.name} />
        </section>
      ) : <>
        <OwnAlerts alerts={alerts} className={cn('shrink-0', framed ? (screens.length ? 'mt-5' : 'max-md:mt-14 md:mt-4') : 'px-4 py-3 max-md:pl-14 md:px-6')} />
        {children}
      </>}
    </>
  );
}
