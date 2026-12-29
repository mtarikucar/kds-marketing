import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  BellRing,
  Blocks,
  MoreHorizontal,
  BookOpen,
  Building2,
  Bot,
  ClipboardCheck,
  Plus,
  Layers,
  Lock,
  ChevronDown,
  LogOut,
  Menu,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Sparkles,
  Store,
  Users,
  Wallet,
  Workflow,
  type LucideIcon,
} from 'lucide-react';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { Link, NavLink, Outlet, useNavigate, useLocation } from 'react-router-dom';
import { logout } from '@/api/auth';
import type { MeOut } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { useSwitchWorkspace } from '@/auth/useSwitchWorkspace';
import { WorkspaceStatusBadge } from '@/components/StatusBadges';
import { QueryState } from '@/components/QueryState';
import {
  Button,
  EmptyState,
  LanguageSwitcher,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Sheet,
  SheetContent,
  SheetTitle,
  SheetTrigger,
  ThemeToggle,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  cn,
  PageFrameContext,
} from '@/components/ui';
import { currentMembership } from '@/lib/roles';
import { ownAt, useOwnCode, useOwnCodeState } from '@/lib/ownCode';
import { useOwnWords } from '@/pages/own/words';
import { TourButton, TourProvider } from '@/tour/TourProvider';
import { Brand } from './Brand';
import { MODULE_ICONS, PlaceContext, pageIcon, waitingWords, type Place } from './place';
import { ReleaseLine, ReleaseNews, useReleaseNews } from './ReleaseLine';
import { useModules, modulePath, modulesKey, moduleReady, moduleVisibleTo } from '@/lib/modules';
import { useFlowGraph } from '@/lib/flow';
import { installModule, type WorkspaceModule } from '@/api/modules';
import { guideOf, onTheWay, useGuide } from '@/lib/guide';
import { useAddAgency } from '@/pages/guide/AgencySetup';
import { fill, useGuideWords } from '@/pages/guide/words';
import { moduleGroups } from '@/pages/flow/flowLayout';

const SIDEBAR_KEY = 'jeeta.sidebar';
function readSidebarCollapsed(): boolean {
  try { return window.localStorage.getItem(SIDEBAR_KEY) === 'collapsed'; } catch { return false; }
}

type NavItem = { to: string; label: string; Icon: LucideIcon; locked?: boolean; ids?: string[]; waiting?: string; way?: { done: number; of: number }; alerts?: number };

/** Pages with no menu entry of their own, and the entry each belongs to. */
const PAGE_OWNERS: [string, string][] = [
  ['/team/distribution', '/users'],
  ['/connect', '/capabilities'],
  ['/settings/email', '/capabilities'],
];

/**
 * Whether the menu entry `to` (holding modules `ids`) is where `pathname` belongs although it is
 * not under it: lead distribution is the team's, the connecting and email pages the connections',
 * a module's settings (`/modules/<id>`) the module's own entry.
 */
export function ownsPage(to: string, ids: string[] | undefined, pathname: string): boolean {
  if (PAGE_OWNERS.some(([page, owner]) => owner === to && (pathname === page || pathname.startsWith(`${page}/`)))) return true;
  const settings = /^\/modules\/([^/]+)$/.exec(pathname);
  return !!settings && !!ids?.includes(decoded(settings[1])) && to !== pathname;
}

/** An address part decoded, or as typed when it is not valid percent-encoding (`/modules/100%`). */
function decoded(part: string): string {
  try { return decodeURIComponent(part); } catch { return part; }
}

/** The menu's entries; `collapsed` draws icons only (the label stays for screen readers and as a tooltip). */
function NavItems({ onNavigate, collapsed = false }: { onNavigate?: () => void; collapsed?: boolean }) {
  const { t, i18n } = useTranslation();
  const tr = i18n.language.startsWith('tr');
  const me = useSession().data;
  const modules = useModules();
  const graph = useFlowGraph();
  const client = useQueryClient();
  const guide = useGuide();
  const copy = useGuideWords();
  const navigate = useNavigate();
  const add = useMutation({
    mutationFn: (m: WorkspaceModule) => installModule(m.blueprint.id),
    // What was added opens: its first steps wait there.
    onSuccess: (out, m) => {
      client.setQueryData(modulesKey(me?.current_workspace), out);
      navigate(modulePath(m));
      onNavigate?.();
      void client.invalidateQueries();
    },
  });
  // The whole social media work in one choice, also for whoever started with another module.
  const agency = useAddAgency(modules.data?.modules ?? [], () => {
    navigate('/');
    onNavigate?.();
  });
  const adding = add.isPending || agency.add.isPending;
  const location = useLocation();
  /** How far the person is on the module's first steps; nothing once they are over. */
  const wayOf = (id: string): NavItem['way'] => {
    const g = guideOf(guide.data, id);
    return onTheWay(g) ? { done: g.steps.filter((s) => s.done).length, of: g.steps.length } : undefined;
  };
  const own = useOwnCode().data;
  const ownState = useOwnCodeState().data;
  const ownWords = useOwnWords();
  const alertsAt = (path: string) => ownAt(own, modules.data, path).alerts.length;
  // Whoever manages the modules finds here what the business had made for itself, once there is any.
  const ownModules: NavItem | null = ownState && (ownState.version || ownState.waiting.length || ownState.decided.length)
    ? { to: '/own-modules', label: ownWords.title, Icon: Blocks, waiting: ownState.waiting.length ? fill(ownWords.proposals, { n: ownState.waiting.length }) : '' }
    : null;
  const core: NavItem[] = [
    // Whoever runs several businesses sees them all on one page.
    ...((me?.memberships.length ?? 0) > 1 ? [{ to: '/customers', label: t('nav.customers'), Icon: Building2 }] : []),
    { to: '/', label: t('nav.flow'), Icon: Workflow },
    { to: '/knowledge', label: t('nav.knowledge'), Icon: BookOpen, way: wayOf('strategy'), alerts: alertsAt('/knowledge') },
  ];
  const management: NavItem[] = [
    { to: '/budget', label: t('nav.budget'), Icon: Wallet },
    { to: '/users', label: t('nav.users'), Icon: Users },
    { to: '/showcase', label: t('nav.showcase'), Icon: Store },
    { to: '/setup', label: t('nav.setup'), Icon: ClipboardCheck },
    { to: '/capabilities', label: t('nav.capabilities'), Icon: Plug },
    { to: '/agents', label: t('nav.agents'), Icon: Bot },
  ];
  const lockedLabel = tr ? 'Kilitli: gerekli yetenek bağlı değil' : 'Locked: its capability is not connected';
  const linkClass = (isActive: boolean) => cn(
    'relative flex min-h-11 items-center gap-2.5 rounded-md px-2.5 py-1.5 text-sm font-medium transition-colors md:min-h-8',
    collapsed && 'justify-center px-0',
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
    isActive
      ? 'bg-primary text-primary-foreground [&_span]:text-primary-foreground'
      : 'text-foreground hover:bg-surface-muted [&_svg]:text-muted-foreground',
  );
  const link = ({ to, label, Icon, locked, ids, waiting, way, alerts }: NavItem) => {
    const body = <>
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
      <span className={collapsed ? 'sr-only' : 'min-w-0 break-words [overflow-wrap:anywhere]'}>{label}</span>
      {!!waiting && !way && !locked && !collapsed && <span className="ms-auto shrink-0 whitespace-nowrap text-xs font-medium tabular-nums text-warning">{waiting}</span>}
      {locked && !way && !collapsed && <Lock className="ms-auto h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-label={lockedLabel} />}
      {way && !collapsed && <span role="img" aria-label={fill(copy.left, { n: way.of - way.done })} title={fill(copy.left, { n: way.of - way.done })} className="ms-auto shrink-0 text-xs font-medium tabular-nums text-muted-foreground">{way.done}/{way.of}</span>}
      {!!alerts && !collapsed && <span role="img" aria-label={fill(ownWords.alertCount, { n: alerts })} title={fill(ownWords.alertCount, { n: alerts })} className={cn('inline-flex shrink-0 items-center gap-0.5 text-xs font-medium tabular-nums text-warning', !(waiting && !locked) && !locked && !way && 'ms-auto')}><BellRing className="h-3.5 w-3.5 !text-current" aria-hidden="true" />{alerts}</span>}
    </>;
    // A page with no entry of its own lights the entry it belongs to.
    if (ownsPage(to, ids, location.pathname)) {
      return <Link key={to} to={to} onClick={onNavigate} title={collapsed ? label : undefined} aria-current="page" className={linkClass(true)}>{body}</Link>;
    }
    return (
      <NavLink key={to} to={to} end={to === '/'} onClick={onNavigate} title={collapsed ? label : undefined}
        className={({ isActive }) => linkClass(isActive)}>
        {body}
      </NavLink>
    );
  };
  const items = (modules.data?.modules ?? []).filter(m => m.installed && !m.required && moduleVisibleTo(m, me)).map(m => ({
    to: modulePath(m),
    label: m.blueprint.name,
    Icon: (m.blueprint.builtin && MODULE_ICONS[m.blueprint.id]) || Layers,
    // Aramalar leads to its own line: nothing about it is shut.
    locked: m.blueprint.id !== 'calls' && !moduleReady(modules.data, m.blueprint.id),
    way: wayOf(m.blueprint.id),
    ids: [m.blueprint.id],
    alerts: alertsAt(modulePath(m)),
    waiting: waitingWords(t, (graph.data?.nodes ?? []).filter(n => n.id === m.blueprint.id)),
  // Two modules on one screen are one entry: listed once, locked only when none opens.
  })).reduce<NavItem[]>((acc, item) => {
    const same = acc.find(i => i.to === item.to);
    if (same) { same.locked = same.locked && item.locked; same.ids = [...(same.ids ?? []), ...(item.ids ?? [])]; const ids = same.ids; same.waiting = waitingWords(t, (graph.data?.nodes ?? []).filter(n => ids.includes(n.id))); }
    else acc.push(item);
    return acc;
  }, []);
  // Modules that hand records to each other stand together, in step order, as on the map.
  const groups = (() => {
    const g = graph.data;
    if (!g) return [{ island: null as number | null, items }];
    const order = moduleGroups(g.nodes.filter(n => n.installed).map(n => n.id), g.edges.map(e => ({ from: e.from, to: e.to, feedback: !!e.feedback })));
    const placed = new Set<NavItem>();
    const out = order.map(grp => ({ island: grp.island, items: grp.members.flatMap(id => items.filter(it => !placed.has(it) && it.ids?.includes(id) && placed.add(it))) }));
    const rest = items.filter(it => !placed.has(it));
    if (rest.length) out.push({ island: null, items: rest });
    return out.filter(grp => grp.items.length > 0);
  })();
  // What can still be added: each with its + to add it here.
  const addable = (modules.data?.modules ?? []).filter(m => !m.installed && !m.required && !own?.closed.includes(m.blueprint.id));
  return <>
    <div className="space-y-0.5">{core.map(link)}</div>
    <div className="space-y-0.5">
      {collapsed ? <div className="mx-2 border-t border-border pt-3" /> : <div className="flex items-center justify-between pb-1 pl-2.5 pr-1"><p className="text-xs font-medium text-muted-foreground">{t('place.modules')}</p><Link to="/?add=module" onClick={onNavigate} aria-label={t('place.addModule')} title={t('place.addModule')} className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-surface-muted hover:text-foreground"><Plus className="h-4 w-4" aria-hidden="true" /></Link></div>}
      {modules.isPending && <p className="px-3 py-2 text-xs text-muted-foreground" role="status">{t('common.loading')}</p>}
      {modules.isError && <button className="px-3 py-2 text-left text-xs text-destructive underline" onClick={() => void modules.refetch()}>{tr ? 'Modüller yüklenemedi. Yeniden dene' : 'Modules unavailable. Retry'}</button>}
      {groups.map((g, gi) => <div key={gi} className={cn('space-y-0.5', gi > 0 && '!mt-2 border-t border-border pt-2')}>{g.items.map(link)}</div>)}
      {ownModules && <div className="!mt-2 border-t border-border pt-2">{link(ownModules)}</div>}
    </div>
    {!collapsed && addable.length > 0 && <div className="space-y-0.5">
      <p className="px-2.5 pb-1 text-xs font-medium text-muted-foreground">{t('place.available')}</p>
      {agency.offered && items.length > 0 && <button type="button" disabled={adding} onClick={() => agency.add.mutate()}
        className="flex min-h-11 w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-start text-sm font-medium text-foreground hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 md:min-h-8">
        <Sparkles className="h-4 w-4 shrink-0 text-primary" aria-hidden="true" />
        <span className="min-w-0 break-words">{copy.start.agency}</span>
      </button>}
      {addable.map(m => <button key={m.blueprint.id} type="button" disabled={adding} onClick={() => add.mutate(m)}
        title={m.blueprint.description}
        className="flex min-h-11 w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-start text-sm text-muted-foreground hover:bg-surface-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 md:min-h-8">
        <Plus className="h-4 w-4 shrink-0" aria-hidden="true" />
        <span className="min-w-0 break-words">{m.blueprint.name}</span>
      </button>)}
    </div>}
    {collapsed ? <div className="space-y-1 border-t border-border pt-3">{management.map(link)}</div> : <details className="group border-t border-border pt-3" open={management.some(item => location.pathname.startsWith(item.to) || ownsPage(item.to, item.ids, location.pathname))}>
      <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between rounded-md px-2.5 text-xs font-medium text-muted-foreground md:min-h-8 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        {t('place.manage')}<ChevronDown aria-hidden="true" className="h-4 w-4 transition-transform group-open:rotate-180" />
      </summary>
      <div className="space-y-1">{management.map(link)}</div>
    </details>}
  </>;
}

function WorkspaceSwitcher({ me }: { me: MeOut }) {
  const { t } = useTranslation();
  const switching = useSwitchWorkspace();
  const current = currentMembership(me);
  // A choice is offered whenever there is one to make: several workspaces, or memberships but no
  // current workspace (e.g. after accepting an invitation while signed in elsewhere), which would
  // otherwise leave the user with nothing to open.
  const canChoose = me.memberships.length > 1 || (current == null && me.memberships.length > 0);

  if (!canChoose) {
    return (
      <span className="truncate text-sm font-medium text-foreground">
        {current?.workspace_name ?? t('shell.noWorkspace')}
      </span>
    );
  }
  return (
    <Select
      value={current?.workspace_id}
      onValueChange={(id) => switching.mutate(id)}
      disabled={switching.isPending}
    >
      <SelectTrigger aria-label={t('shell.switchWorkspace')} className="h-9 w-full">
        <SelectValue placeholder={t('shell.noWorkspace')} />
      </SelectTrigger>
      <SelectContent>
        {me.memberships.map((m) => (
          <SelectItem key={m.workspace_id} value={m.workspace_id}>
            {m.workspace_name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** The signed-in frame: header (workspace, status, language, theme, sign out), menu, page. */
/**
 * Every other page: no outer margin, the page title as a full-width bar under the header (the
 * first PageHeader, drawn edge to edge with a bottom rule), the content using the full width with
 * a 16px gutter so text never touches the sidebar's rule.
 */
const PAGE_FRAME = 'gap-5 px-4 pb-6 md:px-6 [&:not(:has([data-page-header]))]:pt-4';

/** Workspace screens that fill the whole content area edge to edge, under the 61px header. */
function isFullBleed(pathname: string): boolean {
  if (pathname === '/' || pathname === '/inbox' || (pathname.startsWith('/inbox/') && pathname !== '/inbox/merges')) return true;
  // The prospect pool and a prospect in it; its research tasks are an ordinary page.
  return pathname === '/prospects' || (pathname.startsWith('/prospects/') && pathname !== '/prospects/tasks');
}

/** The page's mark, what waits in it and its neighbours on the map. */
function placeOf(pathname: string, t: TFunction, g: ReturnType<typeof useFlowGraph>['data'], mods: ReturnType<typeof useModules>['data']): Place {
  const all = (mods?.modules ?? []).filter(m => m.installed);
  const here = all.find(m => { const p = modulePath(m); return pathname === p || pathname.startsWith(`${p}/`) || pathname === `/modules/${m.blueprint.id}`; });
  const id = here?.blueprint.id;
  const nodes = (g?.nodes ?? []).filter(n => (pathname === '/' ? n.installed : n.id === id));
  const near = (ids: string[]) => [...new Set(ids)].flatMap(n => { const m = all.find(x => x.blueprint.id === n); const by = m ? undefined : g?.outside?.find(o => o.id === n)?.name; return m ? [{ id: n, name: m.blueprint.name, to: modulePath(m) }] : by ? [{ id: n, name: by, to: '/flow' }] : []; });
  const edges = (g?.edges ?? []);
  const loose = (side: 'input' | 'output') => (g?.loose ?? []).filter(l => l.module === id && l.side === side).map(l => l.kind);
  return {
    up: here && pathname.startsWith(`${modulePath(here)}/`) ? { id: here.blueprint.id, name: here.blueprint.name, to: modulePath(here) } : null,
    Icon: (id && MODULE_ICONS[id]) || pageIcon(pathname), waiting: g && (id || pathname === '/') ? waitingWords(t, nodes) : null,
    from: near(id ? edges.filter(e => e.to === id).map(e => e.from) : []), next: near(id ? edges.filter(e => e.from === id).map(e => e.to) : []),
    module: id, unfed: loose('input'), untaken: loose('output'),
  };
}

export function Shell() {
  const { t } = useTranslation();
  const graph = useFlowGraph();
  const modules = useModules();
  const session = useSession();
  const news = useReleaseNews(!!session.data);
  const { pathname } = useLocation();
  const [menuOpen, setMenuOpen] = useState(false);
  // On a wide screen the side menu can be narrowed to its icons; the choice is kept on this browser.
  const [collapsed, setCollapsed] = useState(readSidebarCollapsed);
  const toggleSidebar = () => setCollapsed((value) => {
    try { window.localStorage.setItem(SIDEBAR_KEY, value ? 'open' : 'collapsed'); } catch { /* a convenience only */ }
    return !value;
  });
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const signOut = useMutation({
    mutationFn: () => logout(),
    onSettled: () => {
      queryClient.clear();
      navigate('/login', { replace: true });
    },
  });

  if (!session.data) {
    return (
      <main id="main-content" tabIndex={-1} className="flex min-h-screen items-center justify-center bg-background p-6">
        <QueryState query={session} />
      </main>
    );
  }

  const me = session.data;
  const current = currentMembership(me);
  const place = placeOf(pathname, t, graph.data, modules.data);

  return (
    <TourProvider person={me.user_id}>
      <div className="flex min-h-screen bg-background">
        <aside data-testid="sidebar" data-collapsed={collapsed ? 'true' : 'false'} className={cn('sticky top-0 hidden h-screen shrink-0 flex-col border-e border-border bg-surface transition-[width] duration-base md:flex', collapsed ? 'w-16' : 'w-60')}>
          <Brand className={collapsed ? 'h-14 justify-center px-0 [&>span]:sr-only' : 'h-14 px-5'} />
          <nav aria-label={t('nav.label')} className={cn('flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pb-4 pt-2', collapsed ? 'px-2' : 'px-2.5')}>
            <NavItems collapsed={collapsed} />
          </nav>
          <div className={cn('flex items-center gap-2.5 border-t border-border py-2.5', collapsed ? 'flex-col px-0' : 'pl-4 pr-2')}>
            <span aria-hidden="true" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-surface-muted text-sm font-semibold">{me.display_name.trim().slice(0, 1).toLocaleUpperCase()}</span>
            <div className={collapsed ? 'sr-only' : 'min-w-0 flex-1'}>
              <p className="truncate text-sm font-medium leading-5">{me.display_name}</p>
              <p className="truncate text-xs text-muted-foreground" title={me.email}>{current?.workspace_name ?? me.email}</p>
            </div>
            <TourButton className="h-8 w-8 min-h-0 min-w-0" />
            <DropdownMenu>
              <DropdownMenuTrigger asChild><Button variant="ghost" size="sm" className="h-8 w-8 px-0" aria-label={t('shell.account')}><MoreHorizontal className="h-4 w-4" aria-hidden="true" /></Button></DropdownMenuTrigger>
              <DropdownMenuContent align="end" side="top" className="min-w-[14rem]">
                {current && <div className="flex items-center justify-between px-2 py-1.5"><span className="text-sm">{t('shell.workspace')}</span><WorkspaceStatusBadge status={current.workspace_status} /></div>}
                {me.memberships.length > 1 && <div className="px-1 pb-1"><WorkspaceSwitcher me={me} /></div>}
                <div className="flex items-center justify-between px-1 py-1"><ThemeToggle /><LanguageSwitcher /></div>
                <DropdownMenuItem onSelect={toggleSidebar}>{collapsed ? <PanelLeftOpen className="h-4 w-4" aria-hidden="true" /> : <PanelLeftClose className="h-4 w-4" aria-hidden="true" />}{t(collapsed ? 'nav.expand' : 'nav.collapse')}</DropdownMenuItem>
                <DropdownMenuItem onSelect={() => signOut.mutate()}><LogOut className="h-4 w-4" aria-hidden="true" />{t('shell.logout')}</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
          <ReleaseLine news={news} collapsed={collapsed} />
        </aside>

        <div className="relative flex min-w-0 flex-1 flex-col">
          {/* On a phone the menu button sits in the page's own title bar, so there is one bar, not two. */}
          <div className="absolute left-2 top-2.5 z-20 md:hidden">
            <Sheet open={menuOpen} onOpenChange={setMenuOpen}>
              <SheetTrigger asChild>
                <Button variant="ghost" size="sm" className="h-11 w-11 px-0" aria-label={t('nav.label')}><Menu className="h-5 w-5" aria-hidden="true" /></Button>
              </SheetTrigger>
              <SheetContent side="left" className="max-w-[288px] bg-surface" aria-describedby={undefined}>
                <SheetTitle><Brand /></SheetTitle>
                <nav aria-label={t('nav.label')} className="flex flex-col gap-4"><NavItems onNavigate={() => setMenuOpen(false)} /></nav>
                {me.memberships.length > 1 && <WorkspaceSwitcher me={me} />}
                <div className="flex items-center justify-between border-t border-border pt-3"><ThemeToggle /><LanguageSwitcher /><TourButton onOpen={() => setMenuOpen(false)} /><Button variant="ghost" size="sm" onClick={() => signOut.mutate()}>{t('shell.logout')}</Button></div>
                <div className="-mx-4 mt-auto sm:-mx-6"><ReleaseLine news={news} onOpen={() => setMenuOpen(false)} /></div>
              </SheetContent>
            </Sheet>
          </div>

          <main id="main-content" tabIndex={-1} className="min-w-0 flex-1">
            <div className={cn('flex w-full min-w-0 flex-col', !isFullBleed(pathname) && PAGE_FRAME)}>
              {current ? (
                // Keyed by workspace: a switch mounts every page afresh, so no local state (an open
                // editor, a half-typed form) carries over and is saved into the other workspace.
                <PlaceContext.Provider value={place}><PageFrameContext.Provider value={!isFullBleed(pathname)}>
                  <Outlet key={me.current_workspace ?? 'none'} />
                </PageFrameContext.Provider></PlaceContext.Provider>
              ) : me.memberships.length > 0 ? (
                <EmptyState
                  headingLevel="h1"
                  title={t('shell.chooseWorkspace')}
                  description={t('shell.chooseWorkspaceBody')}
                  action={<div className="w-64 max-w-full"><WorkspaceSwitcher me={me} /></div>}
                />
              ) : (
                <EmptyState headingLevel="h1" title={t('shell.noWorkspace')} description={t('shell.noWorkspaceBody')} />
              )}
            </div>
          </main>
        </div>
      </div>
      <ReleaseNews news={news} />
    </TourProvider>
  );
}
