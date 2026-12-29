import type { ReactNode } from 'react';
import { Link, Navigate, useLocation } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { useQueryClient } from '@tanstack/react-query';
import { Layers, Plug } from 'lucide-react';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import { Button, EmptyState } from '@/components/ui';
import { moduleMissing, modulePath, useModules } from '@/lib/modules';
import { requirementLabel } from '@/lib/requirements';
import { can } from '@/lib/roles';
import { ConnectStep } from '@/pages/guide/ConnectStep';
import { Guided } from '@/pages/guide/Guided';
import { fill, useGuideWords } from '@/pages/guide/words';
import { OwnTabs } from '@/pages/own/OwnTabs';

/**
 * Navigation availability: the module must be installed and its capability requirements met
 * (spec 2026-11-10 module gating). The server refuses the module's use cases on its own too.
 */
export function ModuleGate({ moduleId, instead, anyway = false, children }: {
  moduleId: string | string[];
  /**
   * Other modules whose screen shows the same places: an address naming one (a file, an account)
   * opens there when this module is not installed, so no module's link leads nowhere (owner
   * 2026-12-22: every module works without another).
   */
  instead?: string[];
  /** Opens without the module's account: the page has something to show or set without one. */
  anyway?: boolean;
  children: ReactNode;
}) {
  const query = useModules();
  const { pathname, search, hash } = useLocation();
  const { i18n } = useTranslation();
  const tr = i18n.language.startsWith('tr');
  if (!query.data) return <QueryState query={query} />;
  // Several ids: the page opens when any of them is installed and ready (their requirements are
  // judged together); with none installed, the first is offered; with none ready, the first
  // installed one says what it needs.
  const ids = Array.isArray(moduleId) ? moduleId : [moduleId];
  const installed = ids.map(id => query.data.modules.find(m => m.blueprint.id === id)).filter((m): m is NonNullable<typeof m> => !!m?.installed);
  const ready = installed.find(m => moduleMissing(query.data, m.blueprint.id).length === 0);
  // The page's own module is asked for its account first, though another could open the page.
  const own = !search && !hash ? installed.find(m => m.blueprint.id === ids[0] && modulePath(m) === pathname) : undefined;
  const module = own ?? ready ?? installed[0] ?? query.data.modules.find(m => m.blueprint.id === ids[0]);
  const gateId = module?.blueprint.id ?? ids[0];
  const other = !module?.installed && (search || hash)
    ? instead?.map(id => query.data.modules.find(m => m.blueprint.id === id)).find(m => m?.installed)
    : undefined;
  if (other) return <Navigate replace to={`${modulePath(other)}${search}${hash}`} />;
  if (!module?.installed) return <EmptyState
    headingLevel="h1"
    icon={<Layers className="h-8 w-8" />}
    title={tr ? 'Bu modül çalışma alanına eklenmemiş' : 'This module is not installed'}
    description={tr ? 'Soldaki listeden eklediğinde açılır; eski kayıtların duruyor.' : 'It opens once you add it from the list on the left; your earlier records are kept.'}
    action={<Button asChild><Link to={`/modules/${encodeURIComponent(gateId)}`}>{tr ? 'Modülü incele' : 'View module'}</Link></Button>}
  />;
  const missing = moduleMissing(query.data, gateId);
  // Aramalar opens on its own line setup, which is how its missing line gets there.
  const shut = missing.length > 0 && gateId !== 'calls' && !anyway;
  return <OwnTabs moduleId={gateId}><Guided moduleId={gateId}>{shut ? <ConnectFirst name={module.blueprint.name} missing={missing} /> : children}</Guided></OwnTabs>;
}

/**
 * A module without the account it works through, for whoever is past its first steps: the accounts
 * it takes, connected right here. A member who may not connect one reads what is needed.
 */
function ConnectFirst({ name, missing }: { name: string; missing: string[] }) {
  const { t, i18n } = useTranslation();
  const copy = useGuideWords();
  const client = useQueryClient();
  const title = fill(copy.connectTitle, { module: name });
  if (!can(useSession().data, 'capabilities.manage')) {
    return <EmptyState headingLevel="h1" icon={<Plug className="h-8 w-8" />} title={title}
      description={<span data-testid="module-missing">{missing.map((line) => requirementLabel(t, line, i18n.language.startsWith('tr') ? 'veya' : 'or')).join(' · ')}</span>} />;
  }
  return (
    <section aria-label={title} className="mx-auto flex w-full max-w-4xl flex-col gap-6 p-4 max-md:pt-14" data-testid="module-missing">
      <h1 className="text-h2">{title}</h1>
      <ConnectStep account={missing.length === 1 ? missing[0] : missing.join('|')} done={() => client.invalidateQueries()} />
    </section>
  );
}
