import { ConnectorHealthBadge } from '@/components/ConnectorHealthBadge';
import { healthView } from '@/lib/connectors';
import { WorkspaceHeader } from '@/components/WorkspaceHeader';
import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ChevronRight, Plus } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, useSearchParams } from 'react-router-dom';
import { listCapabilities, listGroups } from '@/api/capabilities';
import { connectorHealth } from '@/api/connectors';
import type { CapabilityOut } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import {
  Button,
  EmptyState,
  Input,
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui';
import { CAPABILITY_GOALS, matchesGoal, needsCapabilityAttention, type CapabilityGoal } from '@/lib/capabilityGoals';
import { kindLabel } from '@/lib/capabilities';
import { can } from '@/lib/roles';
import { isConnectable } from '@/lib/connectors';
import { requirementKinds } from '@/lib/requirements';
import { moduleSettingsPath, useModules } from '@/lib/modules';
import { useAbilityCopy } from './capabilities/abilityCopy';
import { DeclareDialog } from './capabilities/dialogs';
import { GroupsPanel } from './capabilities/GroupsPanel';
import { PairBridgePanel } from './capabilities/PhoneCard';
import { WebhookPanel } from './capabilities/WebhookPanel';
import { CAPABILITIES_KEY, CONNECTOR_HEALTH_KEY, GROUPS_KEY, PHONE_REFRESH_MS } from './capabilities/queries';
import { KindMark } from './connect/brands';
import { ConnectionDetail, StandingMark, standingOf } from './connections/ConnectionDetail';
import { NewConnection } from './connections/NewConnection';
import { ProviderSetup } from './ProviderSetup';
import { TourHere, pageShown } from '@/tour/TourProvider';
import { plain } from '@/lib/search';

const PER_PAGE = 20;

/**
 * Bağlantılar: every connection of the workspace (accounts, tools, devices, sources of its own)
 * as one list. A row opens the connection's own panel, the same one the canvas shows
 * (`ConnectionDetail`); "Yeni bağlantı" opens the same picker the canvas does (`NewConnection`).
 * `?open=<id>` opens a connection, `?new=1` (or `?new=<kind>`) starts one, `&for=<module>` offers
 * only what that module needs.
 */
export function CapabilitiesPage() {
  const { t } = useTranslation();
  const copy = useAbilityCopy();
  const modules = useModules();
  const installedModules = modules.data?.modules.filter((module) => module.installed) ?? [];
  const session = useSession();
  const canManage = can(session.data, 'capabilities.manage');
  const canProbe = can(session.data, 'workspace.read');
  const canPair = can(session.data, 'api_keys.manage') && can(session.data, 'devices.bridge');
  const [params, setParams] = useSearchParams();
  const requestedGoal = params.get('goal');
  const goal: CapabilityGoal = CAPABILITY_GOALS.includes(requestedGoal as CapabilityGoal) ? (requestedGoal as CapabilityGoal) : 'all';
  // `?capability=` is an older link to one connection (the canvas's, before 2026-12-15).
  const opened = params.get('open') ?? params.get('capability');
  const starting = params.get('new');
  const forModule = params.get('for');
  const needed = forModule === null ? [] : requirementKinds(modules.data?.modules.find((m) => m.blueprint.id === forModule)?.blueprint.requirements ?? []).filter(isConnectable);
  const [section, setSection] = useState('connections');
  const [search, setSearch] = useState('');
  const [moduleFilter, setModuleFilter] = useState('all');
  const [status, setStatus] = useState<'all' | 'attention' | 'verified' | 'retired'>('all');
  const [page, setPage] = useState(1);
  const [declaring, setDeclaring] = useState(false);
  const [pairing, setPairing] = useState(false);
  const setParam = (key: string, value: string | null) => setParams((previous) => {
    const next = new URLSearchParams(previous);
    if (value === null) next.delete(key);
    else next.set(key, value);
    if (key === 'new') next.delete('for');
    return next;
  });
  const chooseGoal = (next: CapabilityGoal) => { setPage(1); setParam('goal', next === 'all' ? null : next); };
  const open = (id: string | null) => setParams((previous) => {
    const next = new URLSearchParams(previous);
    next.delete('new');
    next.delete('for');
    next.delete('capability');
    if (id === null) next.delete('open');
    else next.set('open', id);
    return next;
  });

  // Phones' bridges register every heartbeat: while devices are shown, the list follows them.
  const listed = useQuery({
    queryKey: [...CAPABILITIES_KEY, 'all'],
    queryFn: () => listCapabilities(),
    refetchInterval: goal === 'devices' ? PHONE_REFRESH_MS : false,
  });
  const groups = useQuery({ queryKey: GROUPS_KEY, queryFn: listGroups });
  const health = useQuery({ queryKey: CONNECTOR_HEALTH_KEY, queryFn: connectorHealth, enabled: canProbe });
  const healthOf = (id: string) => health.data?.find((h) => h.capability_id === id);
  // A sign-in that ran out or a failed check says more than where the connection stands.
  const warned = (item: CapabilityOut) => {
    const h = healthOf(item.capability.id);
    return h && item.capability.reach === 'connector' && item.effective_status !== 'retired' && !['ok', 'never'].includes(healthView(h).kind) ? h : null;
  };
  const asks = (item: CapabilityOut) => Number(standingOf(item, healthOf(item.capability.id)) === 'attention' || !!warned(item));
  const usedBy = (item: CapabilityOut) => installedModules.filter((module) => module.config.capability_ids.includes(item.capability.id));

  const needle = plain(search.trim());
  const items = (listed.data ?? [])
    .filter((item) => matchesGoal(item, goal))
    .filter((item) => moduleFilter === 'all' || (moduleFilter === 'unassigned'
      ? usedBy(item).length === 0
      : usedBy(item).some((module) => module.blueprint.id === moduleFilter)))
    .filter((item) => {
      if (status === 'attention' && !needsCapabilityAttention(item, healthOf(item.capability.id))) return false;
      if (status === 'verified' && item.effective_status !== 'verified') return false;
      // A removed connection is gone from the list; the status filter still shows them.
      if (status === 'retired' ? item.effective_status !== 'retired' : item.effective_status === 'retired') return false;
      return !needle || [item.capability.name, item.capability.external_id ?? '', item.capability.key_detail ?? '', item.capability.description ?? '', kindLabel(t, item.capability.kind_key)]
        .some((value) => plain(value).includes(needle));
    })
    // What needs the person comes first; the rest keep their order.
    .sort((a, b) => asks(b) - asks(a));
  const pageCount = Math.max(1, Math.ceil(items.length / PER_PAGE));
  const activePage = Math.min(page, pageCount);
  const visibleItems = items.slice((activePage - 1) * PER_PAGE, activePage * PER_PAGE);
  const firstConnection = listed.isSuccess && listed.data.every((c) => c.effective_status === 'retired');
  const hasMailbox = !!listed.data?.some((c) => c.capability.kind_key === 'mailbox' && c.effective_status !== 'retired') && can(session.data, 'inbox.work');
  const filtered = goal !== 'all' || status !== 'all' || moduleFilter !== 'all' || !!search;
  const select = 'h-10 min-w-0 max-sm:flex-1 max-sm:basis-24 rounded-md border border-input bg-surface px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
  const goalLabel = (value: CapabilityGoal) => value === 'custom' ? copy('customGoal') : value === 'all' ? copy('allAbilities') : t(`capabilities.workbench.goals.${value}.label`);

  return (
    <>
      <TourHere tour="capabilities" {...pageShown(listed, listed)} />
      <WorkspaceHeader scene={firstConnection ? undefined : 'connections'}
        title={copy('title')}
        description={copy('description')}
        actions={<>
          {hasMailbox && <Button asChild variant="ghost"><Link to="/settings/email">{t('email.title')}</Link></Button>}
          {canManage && <Button data-tour="capabilities-connect" onClick={() => setParam('new', '1')}>
            <Plus className="h-4 w-4" aria-hidden="true" />{t('connections.new')}
          </Button>}
        </>}
      />
      <Tabs value={section} onValueChange={setSection}>
        <TabsList aria-label={copy('title')} className="flex w-full flex-wrap">
          <TabsTrigger value="connections" className="min-h-11 px-3 sm:px-4">{copy('inventory')}</TabsTrigger>
          <TabsTrigger value="groups" className="min-h-11 px-3 sm:px-4">{t('capabilities.workbench.groupsTab')}</TabsTrigger>
          {canManage && <TabsTrigger value="technical" className="min-h-11 px-3 sm:px-4">{t('capabilities.workbench.technicalTab')}</TabsTrigger>}
        </TabsList>
        <TabsContent value="connections" className="space-y-4">
          <section data-tour="capabilities-inventory" id="capability-inventory" className="space-y-4">
            {!firstConnection && <div className="flex flex-wrap items-center gap-2">
              <Input aria-label={t('capabilities.workbench.search')} placeholder={t('capabilities.workbench.searchPlaceholder')} value={search}
                onChange={(e) => { setSearch(e.target.value); setPage(1); }} className="sm:max-w-xs" />
              <select data-tour="capabilities-goal" aria-label={t('capabilities.workbench.purposeLabel')} value={goal} onChange={(e) => chooseGoal(e.target.value as CapabilityGoal)} className={select}>
                {CAPABILITY_GOALS.map((value) => <option key={value} value={value}>{goalLabel(value)}</option>)}
              </select>
              <select aria-label={t('capabilities.workbench.statusLabel')} value={status} onChange={(e) => { setStatus(e.target.value as typeof status); setPage(1); }} className={select}>
                {(['all', 'attention', 'verified', 'retired'] as const).map((value) => <option key={value} value={value}>{t(`capabilities.workbench.${value === 'all' ? 'allStatus' : value}`)}</option>)}
              </select>
              {modules.isSuccess && <select aria-label={copy('moduleFilter')} value={moduleFilter} onChange={(e) => { setModuleFilter(e.target.value); setPage(1); }} className={`${select} sm:max-w-56`}>
                <option value="all">{copy('allModules')}</option>
                <option value="unassigned">{copy('unassigned')}</option>
                {installedModules.map((module) => <option key={module.blueprint.id} value={module.blueprint.id}>{module.blueprint.name}</option>)}
              </select>}
              {filtered && <Button variant="ghost" onClick={() => { setSearch(''); setStatus('all'); setModuleFilter('all'); chooseGoal('all'); }}>{t('capabilities.workbench.clear')}</Button>}
              {listed.isSuccess && <span className="text-caption text-muted-foreground sm:ms-auto" role="status">{items.length} {copy('countSuffix')}</span>}
            </div>}
            {(goal === 'devices' || firstConnection) && canPair && <PairBridgePanel />}
            <QueryState query={listed} keepOnError>
              {items.length === 0 ? (
                filtered && !firstConnection
                  ? <EmptyState title={t('capabilities.workbench.noMatch')} description={t('capabilities.workbench.noMatchBody')} />
                  : <EmptyState headingLevel="h2" title={copy('emptyTitle')} description={canManage ? copy('emptyBody') : t('capabilities.workbench.managerNeeded')}
                    action={canManage ? <Button onClick={() => setParam('new', '1')}><Plus className="h-4 w-4" aria-hidden="true" />{t('connections.new')}</Button> : undefined} />
              ) : (
                <ul className="divide-y divide-border border-y border-border">
                  {visibleItems.map((item) => {
                    const c = item.capability;
                    const h = healthOf(c.id);
                    const bad = warned(item);
                    const users = usedBy(item);
                    return <li key={c.id} data-capability-id={c.id}>
                      <button type="button" onClick={() => open(c.id)}
                        className="flex w-full min-w-0 items-center gap-3 px-1 py-3 text-start transition-colors hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                        <KindMark kind={c.kind_key} size="sm" />
                        <span className="flex min-w-0 flex-1 flex-col">
                          <span className="truncate text-sm font-medium" title={c.name}>{c.name}</span>
                          <span className="truncate text-caption text-muted-foreground">
                            {c.kind_key === 'other' ? copy('customLabel') : kindLabel(t, c.kind_key)}
                            {users.length > 0 && <> · {users.map((m) => m.blueprint.name).join(', ')}</>}
                          </span>
                        </span>
                        {bad ? <span className="min-w-0 max-w-[50%] shrink-0"><ConnectorHealthBadge health={bad} /></span> : <StandingMark standing={standingOf(item, h)} className="shrink-0" />}
                        <ChevronRight className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                      </button>
                    </li>;
                  })}
                </ul>
              )}
            </QueryState>
            {pageCount > 1 && <nav aria-label={t('capabilities.workbench.pagination')} className="flex items-center justify-between gap-3 pt-1">
              <Button variant="outline" disabled={activePage === 1} onClick={() => setPage(activePage - 1)}>{t('capabilities.workbench.previous')}</Button>
              <span className="text-caption text-muted-foreground">{t('capabilities.workbench.page', { current: activePage, total: pageCount })}</span>
              <Button variant="outline" disabled={activePage === pageCount} onClick={() => setPage(activePage + 1)}>{t('capabilities.workbench.next')}</Button>
            </nav>}
          </section>
        </TabsContent>
        <TabsContent value="groups">
          <QueryState query={groups}>
            <GroupsPanel groups={groups.data ?? []} capabilities={listed.data ?? []} canManage={canManage} />
          </QueryState>
        </TabsContent>
        {canManage && <TabsContent value="technical" className="space-y-4">
          <WebhookPanel />
          <ProviderSetup />
        </TabsContent>}
      </Tabs>

      <Sheet open={opened !== null} onOpenChange={(next) => !next && open(null)}>
        <SheetContent className="w-full sm:max-w-lg">
          <SheetHeader className="sr-only"><SheetTitle>{t('connections.detail')}</SheetTitle><SheetDescription>{t('connections.detail')}</SheetDescription></SheetHeader>
          {opened && <ConnectionDetail key={opened} capabilityId={opened} onRetired={() => open(null)}
            extra={(() => {
              const item = listed.data?.find((i) => i.capability.id === opened);
              const users = item ? usedBy(item) : [];
              return users.length > 0 && <div className="flex flex-wrap gap-2">{users.map((m) =>
                <Link key={m.blueprint.id} to={moduleSettingsPath(m.blueprint.id)} className="rounded-full border border-border px-2.5 py-0.5 text-sm hover:bg-surface-muted">{m.blueprint.name}</Link>)}</div>;
            })()} />}
        </SheetContent>
      </Sheet>

      <Sheet open={starting !== null && canManage} onOpenChange={(next) => !next && setParam('new', null)}>
        <SheetContent className="w-full sm:max-w-lg">
          <SheetHeader><SheetTitle>{t('connections.new')}</SheetTitle><SheetDescription className="sr-only">{t('connections.new')}</SheetDescription></SheetHeader>
          {starting !== null && <NewConnection key={`${starting}-${needed.length}`} compact initialKind={starting !== '1' ? starting : null}
            kinds={needed.length ? needed : undefined} module={needed.length ? forModule ?? undefined : undefined}
            modules={installedModules.map((m) => ({ id: m.blueprint.id, name: m.blueprint.name }))}
            onOpen={(id) => open(id)} onDone={(out) => open(out.capability.id)} />}
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 border-t border-border pt-3 text-sm">
            {canPair && <button type="button" className="tap text-muted-foreground underline-offset-4 hover:text-foreground hover:underline" onClick={() => { setParam('new', null); setPairing(true); }}>{t('capabilities.workbench.pairDevice')}</button>}
            <button type="button" className="tap text-muted-foreground underline-offset-4 hover:text-foreground hover:underline" onClick={() => { setParam('new', null); setDeclaring(true); }}>{copy('catalog')}</button>
          </div>
        </SheetContent>
      </Sheet>

      <Sheet open={pairing} onOpenChange={setPairing}>
        <SheetContent className="w-full sm:max-w-lg">
          <SheetHeader><SheetTitle>{t('capabilities.workbench.pairDevice')}</SheetTitle><SheetDescription className="sr-only">{t('capabilities.workbench.pairDevice')}</SheetDescription></SheetHeader>
          <PairBridgePanel />
        </SheetContent>
      </Sheet>
      {canManage && <DeclareDialog open={declaring} onOpenChange={setDeclaring} />}
    </>
  );
}
