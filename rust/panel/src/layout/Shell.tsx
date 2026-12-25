import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  BookOpen,
  Bot,
  Plus,
  DraftingCompass,
  Layers,
  Lock,
  ChevronDown,
  LogOut,
  Megaphone,
  Inbox,
  Target,
  UserSearch,
  Send,
  Phone,
  Menu,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Users,
  ShoppingBag,
  Wallet,
  Workflow,
  type LucideIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, NavLink, Outlet, useNavigate, useLocation } from 'react-router-dom';
import { logout, switchWorkspace } from '@/api/auth';
import type { MeOut } from '@/api/types';
import { SESSION_KEY, useSession } from '@/auth/useSession';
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
  cn,
  PageFrameContext,
  toast,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { currentMembership } from '@/lib/roles';
import { TourButton, TourProvider } from '@/tour/TourProvider';
import { Brand } from './Brand';
import { ReleaseLine, ReleaseNews, useReleaseNews } from './ReleaseLine';
import { POSTS_PAGE_MODULES, useModules, modulePath, modulesKey, moduleReady, moduleVisibleTo } from '@/lib/modules';
import { useFlowGraph } from '@/lib/flow';
import { installModule, type WorkspaceModule } from '@/api/modules';
import { guideOf, onTheWay, useGuide } from '@/lib/guide';
import { fill, useGuideWords } from '@/pages/guide/words';
import { moduleGroups, islandTone } from '@/pages/flow/flowLayout';

const SIDEBAR_KEY = 'jeeta.sidebar';
function readSidebarCollapsed(): boolean {
  try { return window.localStorage.getItem(SIDEBAR_KEY) === 'collapsed'; } catch { return false; }
}

/** The marks of the built-in modules, so the narrowed menu tells them apart; others get Layers. */
const MODULE_ICONS: Record<string, LucideIcon> = { inbox: Inbox, ads: Target, prospects: UserSearch, outreach: Send, calls: Phone, design: DraftingCompass, sales: ShoppingBag };

type NavItem = { to: string; label: string; Icon: LucideIcon; locked?: boolean; ids?: string[]; way?: { done: number; of: number } };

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
  const location = useLocation();
  /** How far the person is on the module's first steps; nothing once they are over. */
  const wayOf = (id: string): NavItem['way'] => {
    const g = guideOf(guide.data, id);
    return onTheWay(g) ? { done: g.steps.filter((s) => s.done).length, of: g.steps.length } : undefined;
  };
  const core: NavItem[] = [
    { to: '/', label: t('nav.flow'), Icon: Workflow },
    { to: '/knowledge', label: t('nav.knowledge'), Icon: BookOpen, way: wayOf('strategy') },
  ];
  const management: NavItem[] = [
    { to: '/budget', label: t('nav.budget'), Icon: Wallet },
    { to: '/users', label: t('nav.users'), Icon: Users },
    { to: '/capabilities', label: t('nav.capabilities'), Icon: Plug },
    { to: '/agents', label: t('nav.agents'), Icon: Bot },
  ];
  const lockedLabel = tr ? 'Kilitli: gerekli yetenek bağlı değil' : 'Locked: its capability is not connected';
  const linkClass = (isActive: boolean) => cn(
    'relative flex min-h-11 items-center gap-3 rounded-md px-3 py-2 text-sm transition-colors md:min-h-9',
    collapsed && 'justify-center px-0',
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
    isActive
      ? 'bg-surface font-medium text-foreground shadow-xs before:absolute before:inset-y-3 before:start-0 before:w-0.5 before:bg-brand-accent'
      : 'text-muted-foreground hover:bg-surface/70 hover:text-foreground',
  );
  const link = ({ to, label, Icon, locked, ids, way }: NavItem) => {
    const body = <>
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
      <span className={collapsed ? 'sr-only' : 'min-w-0 break-words [overflow-wrap:anywhere]'}>{label}</span>
      {locked && !collapsed && <Lock className="ms-auto h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-label={lockedLabel} />}
      {way && !collapsed && <span role="img" aria-label={fill(copy.left, { n: way.of - way.done })} title={fill(copy.left, { n: way.of - way.done })} className="ms-auto shrink-0 rounded-full bg-primary/10 px-2 py-0.5 text-xs font-medium tabular-nums text-primary">{way.done}/{way.of}</span>}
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
    Icon: POSTS_PAGE_MODULES.includes(m.blueprint.id) ? Megaphone : (m.blueprint.builtin && MODULE_ICONS[m.blueprint.id]) || Layers,
    // Aramalar leads to its own line: nothing about it is shut.
    locked: m.blueprint.id !== 'calls' && !moduleReady(modules.data, m.blueprint.id),
    way: wayOf(m.blueprint.id),
    ids: [m.blueprint.id],
  // Two modules on one screen are one entry: listed once, locked only when none opens.
  })).reduce<NavItem[]>((acc, item) => {
    const same = acc.find(i => i.to === item.to);
    if (same) { same.locked = same.locked && item.locked; same.ids = [...(same.ids ?? []), ...(item.ids ?? [])]; }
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
  const addable = (modules.data?.modules ?? []).filter(m => !m.installed && !m.required);
  return <>
    <div className="space-y-1 pt-4">{core.map(link)}</div>
    <div className="space-y-1">
      {collapsed ? <div className="mx-2 border-t border-border pt-3" /> : <p className="px-3 pb-2 pt-4 text-xs text-muted-foreground">{tr ? 'Eklenen modüller' : 'Installed modules'}</p>}
      {modules.isPending && <p className="px-3 py-2 text-xs text-muted-foreground" role="status">{t('common.loading')}</p>}
      {modules.isError && <button className="px-3 py-2 text-left text-xs text-destructive underline" onClick={() => void modules.refetch()}>{tr ? 'Modüller yüklenemedi. Yeniden dene' : 'Modules unavailable. Retry'}</button>}
      {groups.map((g, gi) => <div key={gi} className={cn('space-y-1', g.island !== null && 'border-s-2 ps-1', g.island !== null && islandTone(g.island).bar, gi > 0 && 'mt-2')}>{g.items.map(link)}</div>)}
      {link({ to: '/?add=module', label: tr ? 'Modül ekle' : 'Add module', Icon: Plus })}
    </div>
    {!collapsed && addable.length > 0 && <div className="space-y-1">
      <p className="px-3 pb-1 text-xs text-muted-foreground">{tr ? 'Ekleyebileceğin modüller' : 'Modules you can add'}</p>
      {addable.map(m => <button key={m.blueprint.id} type="button" disabled={add.isPending} onClick={() => add.mutate(m)}
        title={m.blueprint.description}
        className="flex min-h-11 w-full items-center gap-3 rounded-md px-3 py-2 text-start text-sm text-muted-foreground hover:bg-surface/70 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 md:min-h-9">
        <Plus className="h-4 w-4 shrink-0" aria-hidden="true" />
        <span className="min-w-0 break-words">{m.blueprint.name}</span>
      </button>)}
    </div>}
    {collapsed ? <div className="space-y-1 border-t border-border pt-3">{management.map(link)}</div> : <details className="group border-t border-border pt-3" open={management.some(item => location.pathname.startsWith(item.to) || ownsPage(item.to, item.ids, location.pathname))}>
      <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between rounded-md px-3 text-xs text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        {tr ? 'Yönetim' : 'Manage'}<ChevronDown aria-hidden="true" className="h-4 w-4 transition-transform group-open:rotate-180" />
      </summary>
      <div className="space-y-1">{management.map(link)}</div>
    </details>}
  </>;
}

function WorkspaceSwitcher({ me }: { me: MeOut }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const switching = useMutation({
    mutationFn: switchWorkspace,
    onSuccess: async (next) => {
      queryClient.setQueryData(SESSION_KEY, next);
      // Everything else belonged to the previous workspace.
      await queryClient.invalidateQueries({ predicate: (q) => q.queryKey[0] !== SESSION_KEY[0] });
      toast.success(t('shell.switched'));
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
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
      <SelectTrigger aria-label={t('shell.switchWorkspace')} className="h-8 w-48 sm:w-56">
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
const PAGE_FRAME = 'gap-5 px-4 pb-5 [&:not(:has([data-page-header]))]:pt-4';

/** Workspace screens that fill the whole content area edge to edge, under the 61px header. */
function isFullBleed(pathname: string): boolean {
  if (pathname === '/' || pathname === '/inbox' || pathname.startsWith('/inbox/')) return true;
  // The prospect pool and a prospect in it; its research tasks are an ordinary page.
  return pathname === '/prospects' || (pathname.startsWith('/prospects/') && pathname !== '/prospects/tasks');
}

export function Shell() {
  const { t } = useTranslation();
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

  return (
    <TourProvider person={me.user_id}>
      <div className="flex min-h-screen bg-background">
        <aside data-testid="sidebar" data-collapsed={collapsed ? 'true' : 'false'} className={cn('sticky top-0 hidden h-screen shrink-0 flex-col border-e border-border bg-surface-muted/60 transition-[width] duration-base md:flex', collapsed ? 'w-16' : 'w-60')}>
          <Brand className={collapsed ? 'justify-center px-0 pb-3 pt-6 [&>span]:sr-only' : 'px-6 pb-3 pt-6'} />
          <nav aria-label={t('nav.label')} className={cn('flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pb-6 pt-0', collapsed ? 'px-2' : 'px-3')}>
            <NavItems collapsed={collapsed} />
          </nav>
          <div className={cn('flex items-center gap-3 border-t border-border py-4', collapsed ? 'justify-center px-0' : 'px-6')} title={collapsed ? `${me.display_name} · ${me.email}` : undefined}>
            <span aria-hidden="true" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-border bg-surface text-sm font-medium">{me.display_name.trim().slice(0, 1).toLocaleUpperCase()}</span>
            <div className={collapsed ? 'sr-only' : 'min-w-0'}>
              <p className="truncate text-sm">{me.display_name}</p>
              <p className="truncate text-xs text-muted-foreground" title={me.email}>{me.email}</p>
            </div>
          </div>
          <ReleaseLine news={news} collapsed={collapsed} />
        </aside>

        <div className="flex min-w-0 flex-1 flex-col">
          <header className="flex flex-wrap items-center gap-3 border-b border-border bg-background px-4 py-3">
            <Sheet open={menuOpen} onOpenChange={setMenuOpen}>
              <SheetTrigger asChild>
                <Button variant="ghost" size="sm" className="h-10 w-10 px-0 md:hidden" aria-label={t('nav.label')}><Menu className="h-5 w-5" aria-hidden="true" /></Button>
              </SheetTrigger>
              <SheetContent side="left" className="max-w-[288px] bg-background" aria-describedby={undefined}>
                <SheetTitle><Brand /></SheetTitle>
                <nav aria-label={t('nav.label')} className="flex flex-col gap-4"><NavItems onNavigate={() => setMenuOpen(false)} /></nav>
                <div className="-mx-4 mt-auto sm:-mx-6"><ReleaseLine news={news} onOpen={() => setMenuOpen(false)} /></div>
              </SheetContent>
            </Sheet>
            <Button variant="ghost" size="sm" className="hidden h-9 w-9 px-0 md:inline-flex" aria-pressed={collapsed} aria-label={t(collapsed ? 'nav.expand' : 'nav.collapse')} title={t(collapsed ? 'nav.expand' : 'nav.collapse')} onClick={toggleSidebar}>
              {collapsed ? <PanelLeftOpen className="h-5 w-5" aria-hidden="true" /> : <PanelLeftClose className="h-5 w-5" aria-hidden="true" />}
            </Button>
            <div className="flex min-w-0 items-center gap-2">
              <span className="hidden text-caption text-muted-foreground sm:inline">{t('shell.workspace')}</span>
              <WorkspaceSwitcher me={me} />
              {current && <WorkspaceStatusBadge status={current.workspace_status} />}
            </div>
            <div className="ms-auto flex items-center gap-2">
              <TourButton />
              <LanguageSwitcher />
              <ThemeToggle />
              <Button
                variant="ghost"
                size="sm"
                onClick={() => signOut.mutate()}
                loading={signOut.isPending}
              >
                <LogOut className="h-4 w-4" aria-hidden="true" />
                <span className="hidden sm:inline">{t('shell.logout')}</span>
                <span className="sr-only sm:hidden">{t('shell.logout')}</span>
              </Button>
            </div>
          </header>

          <main id="main-content" tabIndex={-1} className="min-w-0 flex-1">
            <div className={cn('flex w-full min-w-0 flex-col', !isFullBleed(pathname) && PAGE_FRAME)}>
              {current ? (
                // Keyed by workspace: a switch mounts every page afresh, so no local state (an open
                // editor, a half-typed form) carries over and is saved into the other workspace.
                <PageFrameContext.Provider value={!isFullBleed(pathname)}>
                  <Outlet key={me.current_workspace ?? 'none'} />
                </PageFrameContext.Provider>
              ) : me.memberships.length > 0 ? (
                <EmptyState
                  headingLevel="h1"
                  title={t('shell.chooseWorkspace')}
                  description={t('shell.chooseWorkspaceBody')}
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
