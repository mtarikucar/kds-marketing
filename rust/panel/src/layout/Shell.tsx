import { Fragment, Suspense, useEffect, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  BellRing,
  MoreHorizontal,
  BookOpen,
  Building2,
  Bot,
  ClipboardCheck,
  Layers,
  LayoutGrid,
  Lock,
  LogOut,
  Pin,
  PinOff,
  Settings,
  Menu,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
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
import type { MeOut, Permission } from '@/api/types';
import { LeaveGuard } from '@/lib/keepForm';
import { useSession } from '@/auth/useSession';
import { useSwitchWorkspace } from '@/auth/useSwitchWorkspace';
import { WorkspaceStatusBadge } from '@/components/StatusBadges';
import { errorMessage } from '@/lib/errors';
import { QueryState } from '@/components/QueryState';
import {
  Button,
  EmptyState,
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
  toast,
  PageFrameContext,
} from '@/components/ui';
import { businesses, can, currentMembership, homeMembership } from '@/lib/roles';
import { ownAt, useOwnCode, useOwnCodeState } from '@/lib/ownCode';
import { useOwnWords } from '@/pages/own/words';
import { TourButton, TourProvider } from '@/tour/TourProvider';
import { Brand } from './Brand';
import { Copies } from './Copies';
import { Jump, JumpButton, type JumpTo } from './Jump';
import { MODULE_ICONS, PlaceContext, elsewhereWords, pageIcon, waitingWords, type Place } from './place';
import { ReleaseLine, ReleaseNews, useReleaseNews } from './ReleaseLine';
import { useModules, modulePath, modulesKey, moduleReady, moduleVisibleTo, usePinned } from '@/lib/modules';
import type { WorkspaceModule } from '@/api/modules';
import { PageLoading } from '@/lib/lazyPage';
import { useFlowGraph } from '@/lib/flow';
import { pinModules } from '@/api/modules';
import { guideOf, onTheWay, useGuide } from '@/lib/guide';
import { fill, useGuideWords } from '@/pages/guide/words';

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
  ['/own-modules', '/showcase'],
];

/**
 * Whether the menu entry `to` (holding modules `ids`) is where `pathname` belongs although it is
 * not under it: lead distribution is the team's, the connecting and email pages the connections',
 * the modules the business had made the showcase's,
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

/** The pages where the workspace itself is set up, under one entry at the bottom of the menu. */
const SETTINGS = [
  ['/capabilities', 'nav.capabilities', Plug],
  ['/agents', 'nav.agents', Bot],
  ['/users', 'nav.users', Users],
  ['/budget', 'nav.budget', Wallet],
  ['/setup', 'nav.setup', ClipboardCheck],
] as const;

/** Those of them a copy of a module has of its own. */
const IN_A_COPY: string[] = ['/capabilities', '/budget'];

/** The menu's entries; `collapsed` draws icons only (the label stays for screen readers and as a tooltip). */
function NavItems({ onNavigate, collapsed = false }: { onNavigate?: () => void; collapsed?: boolean }) {
  const { t } = useTranslation();
  const session = useSession();
  const me = session.data;
  const modules = useModules();
  const graph = useFlowGraph();
  const client = useQueryClient();
  const guide = useGuide();
  const copy = useGuideWords();
  const { pathname } = useLocation();
  const own = useOwnCode().data;
  const ownState = useOwnCodeState().data;
  const ownWords = useOwnWords();
  const pinned = usePinned();
  const canPin = !!currentMembership(me)?.permissions.includes('capabilities.manage');
  // Opened or shut by hand on this page; the next page opens it only when it is listed in there.
  const [byHand, setByHand] = useState<boolean | null>(null);
  useEffect(() => setByHand(null), [pathname]);
  const pin = useMutation({
    mutationFn: pinModules,
    onSuccess: (out) => client.setQueryData(modulesKey(me?.current_workspace), out),
    onError: (e) => toast.error(errorMessage(t, e)),
  });
  /** How far the person is on the module's first steps; nothing once they are over. */
  const wayOf = (id: string): NavItem['way'] => {
    const g = guideOf(guide.data, id);
    return onTheWay(g) ? { done: g.steps.filter((s) => s.done).length, of: g.steps.length } : undefined;
  };
  const alertsAt = (path: string) => ownAt(own, modules.data, path).alerts.length;
  const waitsIn = (ids: string[]) => waitingWords(t, (graph.data?.nodes ?? []).filter((n) => ids.includes(n.id)));
  const linkClass = (isActive: boolean) => cn(
    'relative flex min-h-11 w-full min-w-0 items-center gap-2.5 rounded-md px-2.5 py-1.5 text-start text-sm font-medium transition-colors md:min-h-8 touch:min-h-11',
    collapsed && 'justify-center px-0',
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
    isActive
      ? 'bg-primary text-primary-foreground [&_span]:text-primary-foreground'
      : 'text-foreground hover:bg-surface-muted [&_svg]:text-muted-foreground',
  );
  const rowBody = ({ label, Icon, locked, waiting, way, alerts }: Omit<NavItem, 'to'>) => <>
    <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
    <span className={collapsed ? 'sr-only' : 'min-w-0 break-words [overflow-wrap:anywhere]'}>{label}{collapsed && waiting ? ` ${waiting}` : ''}</span>
    {collapsed && (!!alerts || (!!waiting && !way && !locked)) && <span aria-hidden="true" className="absolute end-2 top-1.5 h-2 w-2 rounded-full bg-warning" />}
    {!!waiting && !way && !locked && !collapsed && <span className="ms-auto shrink-0 whitespace-nowrap text-xs tabular-nums text-muted-foreground">{waiting}</span>}
    {locked && !way && !collapsed && <Lock className="ms-auto h-3.5 w-3.5 shrink-0 text-muted-foreground" aria-label={t('place.locked')} />}
    {way && !collapsed && <span role="img" aria-label={fill(copy.left, { n: way.of - way.done })} title={fill(copy.left, { n: way.of - way.done })} className="ms-auto shrink-0 text-xs font-medium tabular-nums text-muted-foreground">{way.done}/{way.of}</span>}
    {!!alerts && !collapsed && <span role="img" aria-label={fill(ownWords.alertCount, { n: alerts })} title={fill(ownWords.alertCount, { n: alerts })} className={cn('inline-flex shrink-0 items-center gap-0.5 text-xs font-medium tabular-nums text-warning', !(waiting && !locked) && !locked && !way && 'ms-auto')}><BellRing className="h-3.5 w-3.5 !text-current" aria-hidden="true" />{alerts}</span>}
  </>;
  const link = (item: NavItem) => {
    const { to, label, ids } = item;
    // A page with no entry of its own lights the entry it belongs to.
    if (ownsPage(to, ids, pathname)) {
      return <Link key={to} to={to} onClick={onNavigate} title={collapsed ? [label, item.waiting].filter(Boolean).join(' · ') : undefined} aria-current="page" className={linkClass(true)}>{rowBody(item)}</Link>;
    }
    return (
      <NavLink key={to} to={to} end={to === '/'} onClick={onNavigate} title={collapsed ? [label, item.waiting].filter(Boolean).join(' · ') : undefined}
        className={({ isActive }) => linkClass(isActive)}>
        {rowBody(item)}
      </NavLink>
    );
  };
  const items = openTo(modules.data?.modules ?? [], me).map(m => ({
    to: modulePath(m),
    label: m.blueprint.name,
    Icon: iconOf(m),
    // Aramalar leads to its own line, and the inbox opens without an account: nothing is shut.
    locked: !['calls', 'inbox'].includes(m.blueprint.id) && !moduleReady(modules.data, m.blueprint.id),
    way: wayOf(m.blueprint.id),
    ids: [m.blueprint.id],
    alerts: alertsAt(modulePath(m)),
    waiting: waitsIn([m.blueprint.id]),
  // Two modules on one screen are one entry: listed once, locked only when none opens.
  })).reduce<(NavItem & { ids: string[] })[]>((acc, item) => {
    const same = acc.find(i => i.to === item.to);
    if (same) { same.locked = same.locked && item.locked; same.ids = [...same.ids, ...item.ids]; same.waiting = waitsIn(same.ids); }
    else acc.push(item);
    return acc;
  }, []);
  const knowledge: NavItem & { ids: string[] } = { to: '/knowledge', label: t('nav.knowledge'), Icon: BookOpen, ids: ['strategy'], way: wayOf('strategy'), alerts: alertsAt('/knowledge'), waiting: waitsIn(['strategy']) };
  const all = [knowledge, ...items];
  const shown = [...new Set(pinned.flatMap((id) => all.find((i) => i.ids.includes(id)) ?? []))];
  const rest = all.filter((i) => !shown.includes(i));
  const isHere = (to: string, ids?: string[]) => pathname === to || pathname.startsWith(`${to}/`) || ownsPage(to, ids, pathname);
  const open = byHand ?? rest.some((i) => isHere(i.to, i.ids));
  /** Moves an entry between the pinned ones and the rest, leaving in place the pins this person cannot see. */
  const move = (item: { ids: string[] }, on: boolean) => {
    // Pinning the page's own module does not shut the list under the hand.
    setByHand(true);
    pin.mutate([...pinned.filter((id) => !item.ids.includes(id)), ...(on ? item.ids.slice(0, 1) : [])]);
  };
  // In a copy of a module: the way back stays in sight, and what runs the business is not offered.
  const copyOf = currentMembership(me)?.copy_of;
  const moduleRow = (item: NavItem & { ids: string[] }) => <Fragment key={item.to}>
    {entry(item)}
    {!collapsed && (copyOf ? item.ids.includes(copyOf) : isHere(item.to, item.ids)) && <Copies moduleId={copyOf ?? item.ids[0]} name={item.label} path={item.to} onNavigate={onNavigate} />}
  </Fragment>;
  const entry = (item: NavItem & { ids: string[] }) => {
    if (!open || collapsed || !canPin) return link(item);
    const on = shown.includes(item);
    const words = t(on ? 'place.unpin' : 'place.pin', { name: item.label });
    return (
      <div className="flex min-w-0 items-center gap-0.5">
        <div className="min-w-0 flex-1">{link(item)}</div>
        <button type="button" aria-label={words} title={words} disabled={pin.isPending} onClick={() => move(item, !on)}
          className="flex h-11 w-9 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-surface-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 md:h-8 md:w-8 touch:min-h-11">
          {on ? <PinOff className="h-3.5 w-3.5" aria-hidden="true" /> : <Pin className="h-3.5 w-3.5" aria-hidden="true" />}
        </button>
      </div>
    );
  };
  // What waits in the modules out of sight stays in sight; a module not ready yet says so itself.
  const restWaits = open ? '' : waitsIn(rest.filter((i) => !i.locked && !i.way).flatMap((i) => i.ids));
  const proposals = ownState?.waiting.length ?? 0;
  const settings = SETTINGS.filter(([to]) => !copyOf || IN_A_COPY.includes(to));
  const inSettings = settings.some(([to]) => isHere(to));
  return <>
    <div className="space-y-0.5">
      {link({ to: '/', label: t('nav.flow'), Icon: Workflow })}
      {!copyOf && link({ to: '/showcase', label: t('nav.showcase'), Icon: Store, waiting: proposals ? fill(ownWords.proposals, { n: proposals }) : '' })}
    </div>
    <div className="space-y-0.5">
      {collapsed ? <div className="mx-2 border-t border-border pt-3" /> : <p className="px-2.5 pb-1 text-xs font-medium text-muted-foreground">{t('place.modules')}</p>}
      {modules.isPending && <p className="px-3 py-2 text-xs text-muted-foreground" role="status">{t('common.loading')}</p>}
      {modules.isError && <button className="tap px-3 py-2 text-left text-xs text-destructive underline" onClick={() => void modules.refetch()}>{t('place.modulesFailed')}</button>}
      {shown.map(moduleRow)}
      {items.length > 0 && (
        <button type="button" aria-expanded={open} title={collapsed ? [open ? t('place.fewer') : t('place.all', { n: all.length }), restWaits].filter(Boolean).join(' · ') : undefined} className={linkClass(false)} onClick={() => setByHand(!open)}>
          {rowBody({
            label: open ? t('place.fewer') : t('place.all', { n: all.length }), Icon: LayoutGrid,
            waiting: restWaits, alerts: open ? 0 : rest.reduce((n, i) => n + (i.alerts ?? 0), 0),
          })}
        </button>
      )}
      {(open || items.length === 0) && rest.map(moduleRow)}
    </div>
    <div className="mt-auto border-t border-border pt-2">
      <DropdownMenu>
        <DropdownMenuTrigger asChild><button type="button" title={collapsed ? t('nav.settings') : undefined} className={linkClass(inSettings)}>{rowBody({ label: t('nav.settings'), Icon: Settings })}</button></DropdownMenuTrigger>
        <DropdownMenuContent side="top" align="start" className="min-w-[13rem]">
          {settings.map(([to, label, Icon]) => (
            <DropdownMenuItem key={to} asChild>
              <Link to={to} onClick={onNavigate} aria-current={pathname === to ? 'page' : undefined}><Icon className="h-4 w-4 text-muted-foreground" aria-hidden="true" />{t(label)}</Link>
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  </>;
}

/** Whoever runs several businesses changes between them here, and nothing else (owner request 2026-12-29). */
function Businesses({ me, collapsed = false }: { me: MeOut; collapsed?: boolean }) {
  const { t } = useTranslation();
  const switching = useSwitchWorkspace();
  const mine = businesses(me);
  if (mine.length < 2) return null;
  if (!collapsed) return <WorkspaceSwitcher me={me} />;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild><Button variant="ghost" size="sm" disabled={switching.isPending} className="mx-auto flex h-9 w-9 px-0" aria-label={t('shell.switchWorkspace')} title={homeMembership(me)?.workspace_name ?? t('shell.switchWorkspace')}><Building2 className="h-4 w-4" aria-hidden="true" /></Button></DropdownMenuTrigger>
      <DropdownMenuContent side="right" align="start" className="min-w-[13rem]">
        {mine.map((m) => <DropdownMenuItem key={m.workspace_id} aria-current={m === homeMembership(me) || undefined} className={cn(m === homeMembership(me) && 'font-semibold')} onSelect={() => m.workspace_id !== me.current_workspace && switching.mutate(m.workspace_id)}>{m.workspace_name}</DropdownMenuItem>)}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function WorkspaceSwitcher({ me }: { me: MeOut }) {
  const { t } = useTranslation();
  const switching = useSwitchWorkspace();
  const mine = businesses(me);
  const current = homeMembership(me);
  // A choice is offered whenever there is one to make: several workspaces, or memberships but no
  // current workspace (e.g. after accepting an invitation while signed in elsewhere), which would
  // otherwise leave the user with nothing to open.
  const canChoose = mine.length > 1 || (current == null && mine.length > 0);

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
        {mine.map((m) => (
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

/** The inbox's ordinary pages; everything else under it is a conversation, edge to edge. */
const INBOX_PAGES = ['/inbox/merges', '/inbox/setup', '/inbox/numbers'];

/** Workspace screens that fill the whole content area edge to edge, under the 61px header. */
function isFullBleed(pathname: string): boolean {
  if (pathname === '/' || pathname === '/inbox' || (pathname.startsWith('/inbox/') && !INBOX_PAGES.includes(pathname))) return true;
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
    Icon: (id && MODULE_ICONS[id]) || pageIcon(pathname), waiting: g && (id || pathname === '/') ? waitingWords(t, nodes) : null, elsewhere: elsewhereWords(t, nodes),
    from: near(id ? edges.filter(e => e.to === id).map(e => e.from) : []), next: near(id ? edges.filter(e => e.from === id).map(e => e.to) : []),
    module: id, unfed: loose('input'), untaken: loose('output'),
  };
}

const iconOf = (m: WorkspaceModule) => (m.blueprint.builtin && MODULE_ICONS[m.blueprint.id]) || Layers;
/** The installed modules the person may open. */
const openTo = (modules: WorkspaceModule[], me: MeOut | undefined) => modules.filter((m) => m.installed && !m.required && moduleVisibleTo(m, me));

/** Every page the person can go to: the menu's, and those a page or a module leads to. */
function usePages(): JumpTo[] {
  const { t } = useTranslation();
  const me = useSession().data;
  const modules = useModules().data?.modules ?? [];
  const ownWords = useOwnWords();
  const mine = openTo(modules, me);
  /** A page inside a module, beside the module's name. */
  const within = (id: string, pages: [to: string, label: string, needs?: Permission][]): JumpTo[] => mine.filter((m) => m.blueprint.id === id).flatMap((m) =>
    pages.filter(([, , needs]) => !needs || can(me, needs)).map(([to, label]) => ({ to, label, note: m.blueprint.name, Icon: iconOf(m) })));
  const pages: JumpTo[] = [
    { to: '/', label: t('nav.flow'), Icon: Workflow },
    { to: '/showcase', label: t('nav.showcase'), Icon: Store },
    { to: '/knowledge', label: t('nav.knowledge'), Icon: BookOpen },
    ...mine.map((m) => ({ to: modulePath(m), label: m.blueprint.name, Icon: iconOf(m) })),
    ...SETTINGS.map(([to, label, Icon]) => ({ to, label: t(label), Icon })),
    ...within('inbox', [['/inbox/setup', t('postsPage.header.settings'), 'inbox.work'], ['/inbox/merges', t('inbox.merges.title'), 'inbox.manage']]),
    ...within('prospects', [['/prospects/tasks', t('leads.prospects.tasksLink')]]),
    // Campaigns' own pages are entered through Campaigns only (pages/email/noCampaignLinks.test.ts).
    { to: '/settings/email', label: t('email.title'), Icon: Plug },
    { to: '/team/distribution', label: t('leads.distribution.title'), note: t('nav.users'), Icon: Users },
    { to: '/own-modules', label: ownWords.title, Icon: Layers },
    { to: '/billing', label: t('billing.title'), Icon: Wallet },
  ];
  return pages.filter((page, i) => pages.findIndex((p) => p.to === page.to) === i);
}

export function Shell() {
  const { t } = useTranslation();
  const graph = useFlowGraph();
  const modules = useModules();
  const session = useSession();
  const news = useReleaseNews(!!session.data);
  const { pathname } = useLocation();
  const [menuOpen, setMenuOpen] = useState(false);
  const [jumping, setJumping] = useState(false);
  const pages = usePages();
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
      <LeaveGuard />
      {current && <Jump pages={pages} people={can(me, 'inbox.work')} prospects={pages.some((p) => p.to === '/prospects')} open={jumping} onOpenChange={setJumping} />}
      <div className="flex min-h-screen bg-background">
        <aside data-testid="sidebar" aria-label={t('nav.side')} data-collapsed={collapsed ? 'true' : 'false'} className={cn('sticky top-0 hidden h-screen shrink-0 flex-col border-e border-border bg-surface transition-[width] duration-base md:flex', collapsed ? 'w-16' : 'w-60')}>
          <Brand className={collapsed ? 'h-14 justify-center px-0 [&>span]:sr-only' : 'h-14 px-5'} />
          <div className={collapsed ? 'px-2' : 'px-2.5'}><Businesses me={me} collapsed={collapsed} />{current && <JumpButton collapsed={collapsed} onOpen={() => setJumping(true)} />}</div>
          <nav aria-label={t('nav.label')} className={cn('flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pb-4 pt-2', collapsed ? 'px-2' : 'px-2.5')}>
            <NavItems collapsed={collapsed} />
          </nav>
          <div className={cn('flex items-center gap-2.5 border-t border-border py-2.5', collapsed ? 'flex-col px-0' : 'pl-4 pr-2')}>
            <span aria-hidden="true" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-surface-muted text-sm font-semibold">{me.display_name.trim().slice(0, 1).toLocaleUpperCase()}</span>
            <div className={collapsed ? 'sr-only' : 'min-w-0 flex-1'}>
              <p className="truncate text-sm font-medium leading-5">{me.display_name}</p>
              <p className="truncate text-xs text-muted-foreground" title={me.email}>{businesses(me).length > 1 ? me.email : homeMembership(me)?.workspace_name ?? me.email}</p>
            </div>
            <TourButton className="h-8 w-8 min-h-0 min-w-0" />
            <DropdownMenu>
              <DropdownMenuTrigger asChild><Button variant="ghost" size="sm" className="h-8 w-8 px-0 touch:min-w-11" aria-label={t('shell.account')}><MoreHorizontal className="h-4 w-4" aria-hidden="true" /></Button></DropdownMenuTrigger>
              <DropdownMenuContent align="end" side="top" className="min-w-[14rem]">
                {current && <div className="flex items-center justify-between px-2 py-1.5"><span className="text-sm">{t('shell.workspace')}</span><WorkspaceStatusBadge status={current.workspace_status} /></div>}
                {collapsed && businesses(me).length > 1 && <div className="px-1 pb-1"><WorkspaceSwitcher me={me} /></div>}
                <div className="flex items-center justify-between px-1 py-1"><ThemeToggle /></div>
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
                <Businesses me={me} />
                {current && <JumpButton onOpen={() => { setMenuOpen(false); window.setTimeout(() => setJumping(true), 0); }} />}
                <nav aria-label={t('nav.label')} className="flex flex-col gap-4"><NavItems onNavigate={() => setMenuOpen(false)} /></nav>
                <div className="flex items-center justify-between border-t border-border pt-3"><ThemeToggle /><TourButton onOpen={() => setMenuOpen(false)} /><Button variant="ghost" size="sm" onClick={() => signOut.mutate()}>{t('shell.logout')}</Button></div>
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
                  <Suspense fallback={<PageLoading />}><Outlet key={me.current_workspace ?? 'none'} /></Suspense>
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
