import { lazy, Suspense, useEffect, useMemo, useState } from 'react';
import { ChunkBoundary } from '@/components/ChunkBoundary';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link, Navigate, useLocation } from 'react-router-dom';
import { AtSign, ChevronLeft, Image as ImageIcon, PauseCircle, Settings } from 'lucide-react';
import { stageOf, type ComposerState, type PostRow, type PostsFilter } from '@/api/postsPage';
import type { StageKey } from '@/api/content';
import { brake as brakeWrite } from '@/api/studio';
import { useSession } from '@/auth/useSession';
import { Button, Callout, cn, IconButton, PageHeader, Sheet, SheetContent, SheetDescription, SheetTitle } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { useModules } from '@/lib/modules';
import { can, canAny } from '@/lib/roles';
import { TiktokDialog } from './social/TiktokDialog';
import { AccountsSheet } from './posts/AccountsSheet';
import { AgentLine } from './posts/AgentLine';
import { Composer } from './posts/Composer';
import { DetailLoadError, DetailPanel, GonePanel, isNotFound, PanelSkeleton, type VersionView } from './posts/DetailPanel';
import { FilesDrawer } from './posts/FilesDrawer';
import { groupKey, versionIds } from './posts/groups';
import { closedPlace, isLegacyQuery, legacyTarget, selectedRowId, usePostsPlace, withRow, type PostsPlace } from './posts/location';
import { Chips, PostsTable, TableSkeleton } from './posts/PostsTable';
import { useInvalidatePosts, useMedia, usePostDetail, usePosts, useRowDetails } from './posts/queries';
import { SettingsSheet } from './posts/SettingsSheet';
import { SpecialDays } from './posts/SpecialDays';
import { ProductionBoard } from './posts/ProductionBoard';
import { PublishCalendar } from './posts/PublishCalendar';
import { TourHere, pageShown } from '@/tour/TourProvider';

/**
 * The studio of one production (design 2026-11-29 §11), drawn in place of the table: its own
 * chunk, with the canvas library in `canvas` (`vite.config.ts`), so the table never loads it.
 */
const StudioView = lazy(() => import('./posts/studio/StudioView'));

/** Who may open the page (§2.1): any of the five permissions. */
export const POSTS_PERMISSIONS = ['content.work', 'content.manage', 'social.work', 'social.manage', 'materials.work'] as const;

/**
 * The row the address's `content=` names (§2.11): its `content` row, else its first waiting post,
 * else its next post, else its last published one, among the rows read.
 */
function contentRow(rows: PostRow[], area: string): PostRow | undefined {
  const of = rows.filter((r) => r.area_id === area);
  return of.find((r) => r.kind === 'content')
    ?? of.find((r) => r.waits.length > 0)
    ?? of.filter((r) => !r.published_at && r.publish_at).sort((a, b) => a.publish_at!.localeCompare(b.publish_at!))[0]
    ?? of.filter((r) => r.published_at).sort((a, b) => b.published_at!.localeCompare(a.published_at!))[0]
    ?? of[0];
}

/**
 * Paylaşımlar (`/posts`, design 2026-11-19 §2): one composer, chips, one table whose row is one
 * post, and a panel without tabs or step list beside it; everything else the content and social
 * pages offered is behind Dosyalar, Hesaplar and Ayarlar. The whole place is in the address.
 */
/** One module's screen on the posts page's data: the studio's production, the calendar's posting. */
export type PostsScope = 'content' | 'social' | 'materials';
const SCOPE_STAGES: Record<'content' | 'social', readonly StageKey[]> = {
  content: ['hazirlik', 'fikir', 'metin', 'gorsel', 'paket', 'onay'],
  social: ['onay', 'yayin', 'sonuc'],
};

export function PostsPage({ scope, title: scopeTitle, subtitle: scopeSubtitle }: { scope?: PostsScope; title?: string; subtitle?: string } = {}) {
  const { t } = useTranslation();
  const session = useSession();
  const modules = useModules();
  const [place, go] = usePostsPlace();
  const allowed = canAny(session.data, POSTS_PERMISSIONS);
  const desk = useMedia('(min-width: 1024px)');
  const phone = useMedia('(max-width: 639px)');
  const filter = place.f;
  const posts = usePosts(filter, allowed);
  const refresh = useInvalidatePosts();
  // The row the composer just made, and when: it shows first until a read made after it is in.
  const [created, setCreated] = useState<{ row: PostRow; at: number } | null>(null);
  // Rows cancelled from the panel a moment ago: the panel says they are gone (§2.10).
  const [gone, setGone] = useState<ReadonlySet<string>>(() => new Set());
  const pages = posts.data?.pages ?? [];
  const first = pages[0];
  const listed = useMemo(() => pages.flatMap((p) => p.rows), [pages]);
  const rows = useMemo(() => {
    const all = created && !listed.some((r) => r.id === created.row.id) && !filter ? [created.row, ...listed] : listed;
    const stages = scope === 'content' || scope === 'social' ? SCOPE_STAGES[scope] : null;
    return stages && !filter ? all.filter((r) => stages.includes(stageOf(r))) : all;
  }, [created, listed, filter, scope]);
  useEffect(() => {
    if (created && !posts.isFetching && posts.dataUpdatedAt > created.at) setCreated(null);
  }, [created, posts.isFetching, posts.dataUpdatedAt]);
  const markGone = (rowId: string, isGone: boolean) => setGone((current) => {
    const next = new Set(current);
    if (isGone) next.add(rowId);
    else next.delete(rowId);
    return next;
  });

  // Selection: the address's row, resolved among the rows read; else, on a desk, the first row.
  const named = selectedRowId(place);
  const resolved = place.content ? contentRow(rows, place.content) : named ? rows.find((r) => r.id === named) : undefined;
  const detailId = place.studio ? undefined : resolved?.id ?? named;
  const detail = usePostDetail(detailId);
  const selected: PostRow | undefined = resolved ?? (named ? detail.data?.row : undefined);

  // The versions of the selected row's content (its siblings, the same relation the table groups
  // by): the list's rows where it holds them, each other one read on its own.
  const byId = useMemo(() => new Map(rows.map((r) => [r.id, r])), [rows]);
  const ids = useMemo(() => (selected ? versionIds(selected, rows) : []), [selected, rows]);
  const unlisted = useMemo(() => ids.filter((id) => id !== selected?.id && !byId.has(id)), [ids, selected, byId]);
  const read = useRowDetails(unlisted);
  const versions: VersionView[] = ids
    .filter((id) => id === selected?.id || !gone.has(id))
    .map((id) => {
      const other = read.get(id);
      return {
        id,
        row: id === selected?.id ? selected : byId.get(id) ?? (other && other.listed && !other.cancelled ? other.row : null),
        sibling: selected?.siblings.find((s) => s.row_id === id) ?? null,
      };
    })
    .filter((v) => v.id === selected?.id || v.row || !read.has(v.id));

  // A stage chip whose count dropped to 0 while chosen goes; the filter falls back to Tümü.
  useEffect(() => {
    if (!first || !filter || filter === 'you') return;
    if ((first.counts.stages[filter] ?? 0) === 0) go({ ...place, f: undefined }, { replace: true });
  }, [first, filter, place, go]);

  const resume = useMutation({
    mutationFn: () => brakeWrite(false, 'organic', first!.brake!.revision),
    onSuccess: refresh,
  });

  if (!allowed) {
    return (
      <>
        <PageHeader title={t('postsPage.title')} />
        <p role="alert">{t('postsPage.forbidden')}</p>
      </>
    );
  }

  const materialsWork = can(session.data, 'materials.work');
  const socialAny = canAny(session.data, ['social.work', 'social.manage']);
  const contentModule = modules.data?.modules.find((m) => m.blueprint.id === 'content');
  const contentInstalled = !!contentModule?.installed;
  const brake = first?.brake ?? null;
  // Until the first read answers, the composer works from who the viewer is (§2.10 Loading).
  const composer: ComposerState | null = first?.composer
    ?? (posts.isPending && modules.data
      ? { allowed: can(session.data, 'content.manage') && contentInstalled, files_allowed: materialsWork, stops: [], advice: [], connected: [] }
      : null);
  const select = (row: { id: string }) => {
    go(withRow(closedPlace(place), row.id));
  };
  // A table line opens the version of it the panel shows already, else its first one.
  // A card of the studio opens that content's production; one with no content yet, its panel.
  const openProduction = (lead: PostRow) => (lead.area_id ? go({ studio: lead.area_id }) : select(lead));
  // Another version of the same content, from the panel: in place, so Back still closes the panel.
  const showVersion = (id: string) => go(withRow(closedPlace(place), id), { replace: true });
  const setFilter = (f: PostsFilter | undefined) => go({ f }, { replace: true });
  const openAccounts = () => go({ ...closedPlace(place), accounts: true });
  const header = (
    <div data-tour="posts-tools" className="flex items-center gap-2">
      {materialsWork && scope !== 'social' && (
        <Button variant="outline" onClick={() => go({ ...closedPlace(place), files: true })}>
          <ImageIcon aria-hidden="true" className="h-4 w-4" />
          <span className="max-sm:sr-only">{t('postsPage.header.files')}</span>
        </Button>
      )}
      {socialAny && scope !== 'content' && (
        <Button variant="outline" onClick={openAccounts}>
          <AtSign aria-hidden="true" className="h-4 w-4" />
          <span className="max-sm:sr-only">{t('postsPage.header.accounts')}</span>
        </Button>
      )}
      <IconButton variant="outline" aria-label={t('postsPage.header.settings')} title={t('postsPage.header.settings')} onClick={() => go({ ...closedPlace(place), settings: true })}>
        <Settings className="h-4 w-4" />
      </IconButton>
    </div>
  );

  const loading = posts.isLoading;
  const noRows = !!first && rows.length === 0;
  let empty: React.ReactNode = null;
  if (noRows) {
    if (filter === 'you') {
      empty = (
        <div className="space-y-2 px-4 py-5 text-sm">
          <p>{t('postsPage.empty.you')}</p>
          <Button size="sm" variant="outline" onClick={() => setFilter(undefined)}>{t('postsPage.empty.showAll')}</Button>
        </div>
      );
    } else if (filter) empty = <p className="px-4 py-5 text-sm text-muted-foreground">{t('postsPage.empty.stage')}</p>;
    else if (first.knowledge_empty) {
      empty = (
        <div className="space-y-2 px-4 py-5 text-sm">
          <p>{t('postsPage.empty.knowledge')}</p>
          <Button size="sm" asChild><Link to="/knowledge">{t('postsPage.actions.toKnowledge')}</Link></Button>
        </div>
      );
    } else empty = <p className="px-4 py-5 text-sm text-muted-foreground">{t('postsPage.empty.plain')}</p>;
  }
  const more = posts.hasNextPage ? (
    <Button variant="outline" className="w-full" loading={posts.isFetchingNextPage} onClick={() => void posts.fetchNextPage()}>
      {t('postsPage.table.more')}
    </Button>
  ) : null;

  const closePanel = () => go(withRow(closedPlace(place), undefined));
  const panel = selected ? (
    <DetailPanel
      row={selected}
      detail={detail.data}
      detailError={detail.error}
      versions={versions}
      markedGone={gone.has(selected.id) || (!!named && gone.has(named))}
      brake={brake}
      onResumeAll={() => resume.mutate()}
      onAccounts={openAccounts}
      onTiktok={(slot) => go({ ...withRow(closedPlace(place), `slot:${slot}`), tiktok: slot })}
      onSelect={showVersion}
      onClose={closePanel}
      onRetry={() => void detail.refetch()}
      onGone={markGone}
    />
  ) : named && gone.has(named) ? <GonePanel onClose={closePanel} />
    : named && detail.isLoading ? <PanelSkeleton />
      : named && detail.isError ? (isNotFound(detail.error) ? <GonePanel onClose={closePanel} /> : <DetailLoadError onRetry={() => void detail.refetch()} />)
        : null;
  // On a desk the panel sits beside the table; below 1024 px it is a sheet over the page (§2.10).
  const sheetOpen = !desk && !!named && !!panel && !place.tiktok;

  const brakeLine = brake && (
    <p role="alert" className="flex flex-wrap items-center gap-3 rounded-lg border border-danger/40 bg-danger-subtle px-4 py-2.5 text-sm text-danger">
      <PauseCircle aria-hidden="true" className="h-4 w-4 shrink-0" />
      <span className="min-w-0 flex-1 font-medium">{t('postsPage.brake.line')}</span>
      {brake.can_resume
        ? <Button size="sm" variant="outline" loading={resume.isPending} onClick={() => resume.mutate()}>{t('postsPage.actions.resume')}</Button>
        : <span className="text-foreground">{t('postsPage.brake.other')}</span>}
      {resume.error != null && <span className="basis-full">{errorMessage(t, resume.error)}</span>}
    </p>
  );
  // The drawers stand over the table and the studio alike.
  const drawers = (
    <>
      {(place.files || (place.file && !place.settings && !place.accounts)) && materialsWork && <FilesDrawer place={place.files ? place : { ...place, files: true }} go={go} />}
      {place.accounts && socialAny && <AccountsSheet place={place} go={go} />}
      {place.settings && <SettingsSheet place={place} go={go} brake={brake} />}
      {place.tiktok && (
        <TiktokDialog
          id={place.tiktok}
          manage={can(session.data, 'social.manage')}
          onClose={() => { go({ ...place, tiktok: undefined } satisfies PostsPlace, { replace: true }); void refresh(); }}
        />
      )}
    </>
  );

  // The studio of one production, in place of the table (design 2026-11-29 §11.1): the header,
  // the agent line and the drawers stay.
  if (place.studio) {
    return (
      <>
        {/* An old tab after a deploy: a reload offered, never a blank page. */}
        <ChunkBoundary>
        <Suspense fallback={<><PageHeader title={t('postsPage.title')} actions={header} /><PanelSkeleton /></>}>
          <StudioView
            place={place}
            go={go}
            rows={listed}
            actions={header}
            top={<><AgentLine rows={listed} />{brakeLine}</>}
            brake={brake}
            onResume={() => resume.mutate()}
          />
        </Suspense>
        </ChunkBoundary>
        {drawers}
      </>
    );
  }

  // The library's own screen: its files, the page itself.
  if (scope === 'materials') {
    return materialsWork ? <><TourHere tour="posts" {...pageShown(posts)} /><FilesDrawer place={place} go={go} inline title={scopeTitle} /></> : (
      <>
        <PageHeader title={scopeTitle ?? t('postsPage.files.title')} />
        <p role="alert">{t('postsPage.forbidden')}</p>
      </>
    );
  }

  return (
    <>
      <TourHere tour="posts" {...pageShown(posts)} />
      <PageHeader title={scopeTitle ?? t('postsPage.title')} description={scopeSubtitle ?? t('postsPage.subtitle')} actions={header} />
      <div className="flex min-h-[calc(100dvh-12rem)] min-w-0 flex-col gap-[18px] [overflow-wrap:anywhere]">
        <AgentLine rows={listed} />
        {brakeLine}
        {first && !first.composer.allowed && !contentInstalled && can(session.data, 'content.manage') && modules.data && (
          <p className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
            {t('postsPage.composer.noModule')}
            <Button size="sm" variant="outline" asChild><Link to="/modules/content">{t('postsPage.composer.addModule')}</Link></Button>
          </p>
        )}
        {first && scope !== 'social' && <SpecialDays days={first.days} more={first.days_more} onMore={() => go({ ...closedPlace(place), settings: true, section: 'days' })} />}
        {posts.isError && !first ? (
          <Callout tone="danger">
            <p>{t('postsPage.loadError')}</p>
            <Button className="mt-2" size="sm" variant="outline" onClick={() => void posts.refetch()}>{t('common.retry')}</Button>
          </Callout>
        ) : (
          <div className="flex min-w-0 flex-wrap items-start gap-5">
            <div className="min-w-0 flex-[999_1_32rem]">
              {empty && <div className="mb-4 rounded-2xl border border-border bg-surface">{empty}</div>}
              {scope === 'social'
                ? <PublishCalendar rows={rows} loading={loading} onSelect={select} selectedId={selected?.id} more={more} />
                : <ProductionBoard rows={rows} loading={loading} onOpen={openProduction} selectedKey={selected ? groupKey(selected) : undefined} more={more} />}
            </div>
            {desk && (
              <aside aria-label={t('postsPage.panel.label')} className={cn('min-w-0 max-w-[400px] flex-[1_1_340px] rounded-2xl border border-border bg-surface p-5', !panel && !loading && 'hidden', !named && 'hidden')}>
                {loading ? <PanelSkeleton /> : panel}
              </aside>
            )}
          </div>
        )}
        {/* "Ne paylaşalım?" at the foot of the page, held there while the list scrolls under it,
            as a chat's message box is (owner request 2026-12-10). */}
        {composer?.allowed && scope !== 'social' && (
          <div className="sticky bottom-0 z-20 -mx-1 mt-auto bg-gradient-to-t from-background from-70% to-transparent px-1 pb-4 pt-6 max-sm:pb-3">
            <Composer
              state={composer}
              known={!!first}
              canResume={!!brake?.can_resume}
              onResume={() => resume.mutate()}
              onAccounts={openAccounts}
              onCreated={(row) => { setCreated({ row, at: Date.now() }); go(withRow({}, row.id)); }}
            />
          </div>
        )}
      </div>
      {!desk && (
        <Sheet open={sheetOpen} onOpenChange={(open) => { if (!open) closePanel(); }}>
          <SheetContent side="right" className={cn('overflow-y-auto', phone ? 'w-full max-w-none' : 'w-full max-w-[420px]')} hideClose={phone} aria-label={t('postsPage.panel.label')}>
            <SheetTitle className="sr-only">{t('postsPage.panel.label')}</SheetTitle>
            <SheetDescription className="sr-only">{selected?.title ?? ''}</SheetDescription>
            {phone && (
              <button type="button" className="mb-3 inline-flex min-h-11 items-center gap-1 text-sm text-muted-foreground" onClick={closePanel}>
                <ChevronLeft aria-hidden="true" className="h-4 w-4" />
                {t('postsPage.panel.back')}
              </button>
            )}
            {panel}
          </SheetContent>
        </Sheet>
      )}
      {drawers}
    </>
  );
}

/** A module's own screen on the posts page's data, titled as the module is on the map. */
export function ModulePosts({ id, scope }: { id: string; scope: PostsScope }) {
  const { t } = useTranslation();
  const { search, hash } = useLocation();
  if (isLegacyQuery(scope, search, hash)) return <Navigate replace to={legacyTarget(scope, search, hash)} />;
  return <ModuleScreen id={id} scope={scope} />;
}

function ModuleScreen({ id, scope }: { id: string; scope: PostsScope }) {
  const { t } = useTranslation();
  const modules = useModules();
  const blueprint = modules.data?.modules.find((m) => m.blueprint.id === id)?.blueprint;
  return <PostsPage scope={scope} title={blueprint?.name ?? t('postsPage.title')} subtitle={blueprint?.description} />;
}
