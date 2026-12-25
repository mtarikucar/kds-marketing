import type { ReactNode } from 'react';
import { Link, Navigate, useLocation } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { Layers, Lock } from 'lucide-react';
import { QueryState } from '@/components/QueryState';
import { Button, EmptyState } from '@/components/ui';
import { moduleMissing, modulePath, useModules } from '@/lib/modules';
import { Guided } from '@/pages/guide/Guided';
import { connectForModule, requirementLabel } from '@/lib/requirements';

/**
 * Navigation availability: the module must be installed and its capability requirements met
 * (spec 2026-11-10 module gating). The server refuses the module's use cases on its own too.
 */
export function ModuleGate({ moduleId, instead, children }: {
  moduleId: string | string[];
  /**
   * Other modules whose screen shows the same places: an address naming one (a file, an account)
   * opens there when this module is not installed, so no module's link leads nowhere (owner
   * 2026-12-22: every module works without another).
   */
  instead?: string[];
  children: ReactNode;
}) {
  const query = useModules();
  const { search, hash } = useLocation();
  const { t, i18n } = useTranslation();
  const tr = i18n.language.startsWith('tr');
  if (!query.data) return <QueryState query={query} />;
  // Several ids: the page opens when any of them is installed and ready (their requirements are
  // judged together); with none installed, the first is offered; with none ready, the first
  // installed one says what it needs.
  const ids = Array.isArray(moduleId) ? moduleId : [moduleId];
  const installed = ids.map(id => query.data.modules.find(m => m.blueprint.id === id)).filter((m): m is NonNullable<typeof m> => !!m?.installed);
  const ready = installed.find(m => moduleMissing(query.data, m.blueprint.id).length === 0);
  const module = ready ?? installed[0] ?? query.data.modules.find(m => m.blueprint.id === ids[0]);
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
  if (missing.length && gateId !== 'calls') {
    const or = tr ? 'veya' : 'or';
    return <EmptyState
      headingLevel="h1"
      icon={<Lock className="h-8 w-8" />}
      title={tr ? `${module.blueprint.name} için bir hesap bağla` : `Connect an account for ${module.blueprint.name}`}
      description={<span className="flex flex-col gap-2">
        <span className="flex flex-col gap-1" data-testid="module-missing">
          {missing.map(line => <span key={line} className="font-medium text-foreground">{requirementLabel(t, line, or)}</span>)}
        </span>
      </span>}
      action={<div className="flex flex-wrap justify-center gap-2">
        <Button asChild><Link to={connectForModule(gateId)}>{tr ? 'Hesap bağla' : 'Connect an account'}</Link></Button>
        <Button asChild variant="outline"><Link to="/capabilities">{tr ? 'Bağlantılar' : 'Connections'}</Link></Button>
      </div>}
    />;
  }
  return <Guided key={gateId} moduleId={gateId}>{children}</Guided>;
}
