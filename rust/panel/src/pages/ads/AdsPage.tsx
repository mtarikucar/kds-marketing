import { useState } from 'react';
import { Plus } from 'lucide-react';
import { useSearchParams } from 'react-router-dom';
import { CampaignQueue } from './CampaignQueue';
import { CampaignPage } from './CampaignPage';
import { AdBook } from './AdBook';
import { FormLeads } from './FormLeads';
import { Button } from '@/components/ui';
import { ModuleStatusLine } from '@/components/ModuleStatusLine';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import * as api from '@/api/studio';
import { useSession } from '@/auth/useSession';
import { WorkspaceHeader } from '@/components/WorkspaceHeader';
import { EmptyState } from '@/components/ui';
import { can } from '@/lib/roles';
import { StudioReadStatus, useOverviewWindow, useStudioKey } from '../StudioShared';
import { PaidActions } from './PaidActions';
import { PendingBudgetMoves } from './PendingBudgetMoves';

const TAB = (on: boolean) => `-mb-px min-h-10 touch:min-h-11 border-b-2 text-sm font-medium ${on ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'}`;

export function AdsPage() {
  const { t } = useTranslation();
  const session = useSession();
  const [params, setParams] = useSearchParams();
  const [creating, setCreating] = useState(false);
  const legacy = params.get('tab') === 'external';
  const campaign = params.get('campaign');
  const key = useStudioKey();
  const allowed = can(session.data, 'ads.work');
  const manage = can(session.data, 'ads.manage');
  const query: api.Query = { ...useOverviewWindow(), lane: 'paid' };
  const overview = useQuery({ queryKey: [...key, 'overview', query], queryFn: () => api.overview(query), enabled: allowed && legacy, refetchInterval: 60_000 });
  const data = overview.data;
  return <div className="space-y-6">
    <WorkspaceHeader title={t('modulePages.ads')} actions={allowed && manage && !legacy && !campaign ? <Button onClick={() => setCreating(true)}><Plus className="h-4 w-4" aria-hidden="true" />{t('adCampaigns.open')}</Button> : undefined} />
    {!allowed ? <p role="alert">{t('studio.forbidden')}</p> : <>
      <ModuleStatusLine module="ads" />
      {campaign ? <CampaignPage key={campaign} id={campaign} manage={manage} /> : <>
      <nav data-tour="ads-tabs" className="flex flex-wrap gap-5 border-b border-border" aria-label={t('modulePages.ads')}>
        <button type="button" className={TAB(!legacy)} aria-pressed={!legacy} onClick={() => setParams({})}>{t('adCampaigns.queue')}</button>
        <button type="button" className={TAB(legacy)} aria-pressed={legacy} onClick={() => setParams({ tab: 'external' })}>{t('adCampaigns.legacy')}</button>
      </nav>
      {!legacy ? <><CampaignQueue creating={creating} setCreating={setCreating} /><FormLeads /><AdBook manage={manage} /></> : <>
      <StudioReadStatus query={overview} />
      {data && <>
        {data.lane_support.paid.visible ? <>
          <PaidActions data={data} manage={manage} />

        </> : <EmptyState title={t('modulePages.ads')} description={t('modulePages.paidUnavailable')} />}
        <PendingBudgetMoves data={data} manage={manage} />
      </>}
      </>}
      </>}
    </>}
  </div>;
}
