import { useCallback, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ChevronLeft, ChevronRight, Clapperboard, Image as ImageIcon } from 'lucide-react';
import { isApiError } from '@/api/client';
import type { BrakeState, PostRow } from '@/api/postsPage';
import { ASPECTS, studioSet, type Aspect, type StudioGraph, type StudioKind, type StudioMode, type StudioSetOut } from '@/api/postsStudio';
import {
  Button,
  Callout,
  cn,
  PageHeader,
  Popover,
  PopoverContent,
  PopoverTrigger,
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
  Skeleton,
  toast,
} from '@/components/ui';
import { PanelSkeleton } from '../DetailPanel';
import { placeHref, type PostsPlace } from '../location';
import { useMedia } from '../queries';
import { NodePanel } from './NodePanel';
import { StudioCanvas } from './StudioCanvas';
import { useStudioGraph, useStudioWrite } from './queries';
import { aspectName, consequenceLines, droppedLine, moneyWords, nodeName } from './words';
import { TourHere } from '@/tour/TourProvider';

// The studio (design 2026-11-29 §11): one production of Paylaşımlar drawn as its pipeline, in
// place of the table. The header says the production and how it runs; the canvas is the whole
// width; a node opens beside it on a desk, as a sheet on a tablet and from the bottom on a phone.

export interface StudioViewProps {
  place: PostsPlace;
  go: (next: PostsPlace, options?: { replace?: boolean }) => void;
  /** The table's rows: the agent line's work and the delivered posts' accounts and pills. */
  rows: readonly PostRow[];
  /** The page header's own buttons (Dosyalar, Hesaplar, Ayarlar). */
  actions: ReactNode;
  /** What stands under the page header (the agent line, the brake's line). */
  top: ReactNode;
  brake: BrakeState | null;
  onResume: () => void;
}

const chip = 'inline-flex min-h-11 items-center gap-1.5 rounded-full border px-3.5 text-[13px] font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60';

/** `Otomatik` / `Ben yöneteyim` (§7.5): a person with `content.manage` switches it at once. */
function ModeSwitch({ graph, allowed }: { graph: StudioGraph; allowed: boolean }) {
  const { t } = useTranslation();
  // A setting changed meanwhile (`studio_changed`): the page reads again, shows how it stands, and
  // the person decides again; never sent again on their behalf.
  const set = useStudioWrite(
    (mode: StudioMode) => studioSet(graph.project_id, { expected_revision: graph.revision, mode }),
    undefined,
    { projectId: graph.project_id },
  );
  const shown = set.isPending && set.variables ? set.variables : graph.mode;
  return (
    <div data-tour="studio-mode" role="group" aria-label={t('postsStudio.mode.label')} className="inline-flex rounded-lg border border-border bg-surface-muted p-0.5">
      {(['auto', 'guided'] as const).map((mode) => (
        <button
          key={mode}
          type="button"
          aria-pressed={shown === mode}
          disabled={!allowed || set.isPending}
          onClick={() => { if (mode !== graph.mode) set.mutate(mode); }}
          className={cn(
            'min-h-10 rounded-md px-3.5 text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default',
            shown === mode ? 'bg-surface text-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground',
          )}
        >
          {t(`postsStudio.mode.${mode}`)}
        </button>
      ))}
    </div>
  );
}

type Change = { kind: StudioKind } | { aspects: Aspect[] };

/** The kind word and the aspect chips (§11.2 item 1); with `content.manage` they open a small popover that changes them. */
function KindAndAspects({ graph, allowed }: { graph: StudioGraph; allowed: boolean }) {
  const { t, i18n } = useTranslation();
  // A kind or a format taken away drops what stood at its nodes: one line says what (§7.2).
  const sayDropped = (out: StudioSetOut) => {
    const line = droppedLine(t, out.dropped, graph.kind);
    if (line) toast.message(line);
  };
  const [confirming, setConfirming] = useState<Change | null>(null);
  const scope = { projectId: graph.project_id, delivered: graph.delivered };
  const setKind = useStudioWrite((kind: StudioKind) => studioSet(graph.project_id, { expected_revision: graph.revision, kind }), sayDropped, scope);
  const setAspects = useStudioWrite((aspects: Aspect[]) => studioSet(graph.project_id, { expected_revision: graph.revision, aspects }), sayDropped, scope);
  const Icon = graph.kind === 'photo' ? ImageIcon : Clapperboard;
  const summary = (
    <>
      {graph.kind !== 'undecided' ? (
        <span className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap">
          <Icon aria-hidden="true" className="h-4 w-4" />
          {t(`postsStudio.kind.${graph.kind}`)}
        </span>
      ) : (
        // Not decided yet (D45): the chip still says what it is for.
        <span className="text-muted-foreground">{t('postsStudio.kind.label')}</span>
      )}
      {graph.aspects.length > 0 && (
        <span className="text-muted-foreground">{graph.kind !== 'undecided' && '· '}{graph.aspects.map((a) => aspectName(t, a)).join(' · ')}</span>
      )}
    </>
  );
  if (!allowed) return <span data-testid="studio-kind" className="inline-flex flex-wrap items-center gap-1.5 text-[13px] font-medium">{summary}</span>;
  const lines = consequenceLines(t, graph.consequence, i18n.language);
  const pending = setKind.isPending || setAspects.isPending;
  // The kind is the document's once there is one (`kind_fixed`): no kind to choose then.
  const kindFixed = graph.nodes.some((n) => n.actions.commands);
  // A delivered production's posts are taken back by a change: it waits for a second tap (§7.7).
  const go = (change: Change) => {
    if (lines.length && !confirming) {
      setConfirming(change);
      return;
    }
    setConfirming(null);
    if ('kind' in change) setKind.mutate(change.kind);
    else setAspects.mutate(change.aspects);
  };
  return (
    <Popover onOpenChange={(open) => { if (!open) setConfirming(null); }}>
      <PopoverTrigger asChild>
        <button type="button" data-testid="studio-kind" aria-label={t('postsStudio.aspects.change')} className={cn(chip, 'border-border bg-surface')}>
          {summary}
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[min(22rem,calc(100vw-2rem))] space-y-3">
        {!kindFixed && (
          <div role="group" aria-label={t('postsStudio.kind.label')} className="flex flex-wrap gap-1.5">
            {(['video', 'photo'] as const).map((kind) => (
              <button key={kind} type="button" aria-pressed={graph.kind === kind} disabled={pending || !!confirming}
                onClick={() => { if (kind !== graph.kind) go({ kind }); }}
                className={cn(chip, 'border-border aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground')}>
                {t(`postsStudio.kind.${kind}`)}
              </button>
            ))}
          </div>
        )}
        <div role="group" aria-label={t('postsStudio.aspects.label')} className="flex flex-wrap gap-1.5">
          {ASPECTS.map((aspect) => {
            const on = graph.aspects.includes(aspect);
            const last = on && graph.aspects.length === 1;
            return (
              <button key={aspect} type="button" aria-pressed={on} disabled={pending || last || !!confirming} title={last ? t('postsStudio.aspects.last') : undefined}
                onClick={() => go({ aspects: on ? graph.aspects.filter((a) => a !== aspect) : ASPECTS.filter((a) => a === aspect || graph.aspects.includes(a)) })}
                className={cn(chip, 'border-border aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground')}>
                {aspectName(t, aspect)}
              </button>
            );
          })}
        </div>
        {lines.map((line) => <p key={line} className={cn('text-xs', confirming ? 'font-medium text-foreground' : 'text-muted-foreground')}>{line}</p>)}
        {confirming && (
          <div className="flex gap-2">
            <Button size="sm" onClick={() => go(confirming)}>{t('postsStudio.aspects.confirm')}</Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirming(null)}>{t('postsStudio.upload.cancel')}</Button>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}

/** Loading (§11.7): grey nodes in the line's shape, and the panel's skeleton. */
function StudioSkeleton() {
  const { t } = useTranslation();
  return (
    <div role="status" aria-label={t('postsStudio.loading')} className="space-y-4">
      <Skeleton className="h-10 w-72 max-w-full" />
      <div className="flex gap-3 overflow-hidden rounded-lg border border-border bg-background p-6 max-sm:flex-col">
        {Array.from({ length: 7 }, (_, i) => <Skeleton key={i} className="h-[72px] w-[184px] shrink-0 rounded-lg" />)}
      </div>
    </div>
  );
}

/** The back control and where the page is (§11.1): `‹ İçerikler` to the content's row. */
function Where({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  return (
    <nav aria-label={t('postsStudio.where')} className="flex items-center gap-1.5 text-sm text-muted-foreground">
      <Link to={placeHref({ content: projectId })} className="inline-flex min-h-9 items-center gap-1 rounded hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronLeft aria-hidden="true" className="h-4 w-4" />
        {t('postsStudio.back')}
      </Link>
      <ChevronRight aria-hidden="true" className="h-3.5 w-3.5" />
      <span aria-current="page" className="font-medium text-foreground">{t('postsStudio.title')}</span>
    </nav>
  );
}

export function StudioView({ place, go, rows, actions, top, brake, onResume }: StudioViewProps) {
  const { t, i18n } = useTranslation();
  const projectId = place.studio!;
  const graph = useStudioGraph(projectId);
  const desk = useMedia('(min-width: 1024px)');
  const phone = useMedia('(max-width: 639px)');
  const select = useCallback((id: string) => go({ ...place, node: id }), [go, place]);
  // A phone's sheet closes in place: back does not open it again.
  const close = () => go({ ...place, node: undefined }, phone ? { replace: true } : undefined);

  const gone = isApiError(graph.error) && graph.error.code === 'NOT_FOUND';
  if (gone) {
    return (
      <>
        <Where projectId={projectId} />
        <PageHeader title={t('postsStudio.title')} actions={actions} />
        <div className="space-y-3">
          <p role="status" className="text-sm">{t('postsStudio.gone')}</p>
          <Button size="sm" variant="outline" asChild><Link to={placeHref({})}>{t('postsStudio.close')}</Link></Button>
        </div>
      </>
    );
  }
  // A viewer the server refuses the studio to: said as such, not as a failure to retry.
  if (isApiError(graph.error) && graph.error.status === 403) {
    return (
      <>
        <Where projectId={projectId} />
        <PageHeader title={t('postsStudio.title')} actions={actions} />
        <div className="space-y-3">
          <p role="status" className="text-sm">{t('postsStudio.noAccess')}</p>
          <Button size="sm" variant="outline" asChild><Link to={placeHref({})}>{t('postsStudio.close')}</Link></Button>
        </div>
      </>
    );
  }
  if (graph.isError && !graph.data) {
    return (
      <>
        <Where projectId={projectId} />
        <PageHeader title={t('postsStudio.title')} actions={actions} />
        <Callout tone="danger">
          <p>{t('postsStudio.error')}</p>
          <Button className="mt-2" size="sm" variant="outline" onClick={() => void graph.refetch()}>{t('common.retry')}</Button>
        </Callout>
      </>
    );
  }
  if (!graph.data) {
    return (
      <>
        <Where projectId={projectId} />
        <PageHeader title={t('postsStudio.title')} actions={actions} />
        <StudioSkeleton />
      </>
    );
  }

  const data = graph.data;
  const allowed = data.actions.set;
  const node = place.node ? data.nodes.find((n) => n.id === place.node) : undefined;
  const total = moneyWords(t, data.total, i18n.language);
  const panelProps = { projectId, graph: data, rows, brake, place, go, onClose: close, onResume };
  const panel = node ? <NodePanel key={node.id} node={node} {...panelProps} /> : null;
  const name = node ? nodeName(t, node, data.kind, rows.find((r) => r.id === node.row_id)) : '';

  return (
    <>
      <TourHere tour="studio" />
      <Where projectId={projectId} />
      <PageHeader up={{ name: t('postsStudio.title'), to: placeHref({}) }} title={data.title} actions={actions} />
      <div className="flex min-w-0 flex-col gap-4 [overflow-wrap:anywhere]">
        {top}
        {/* An archived production (§11.7): said, with the way back; its line stays to read. */}
        {data.archived && (
          <div role="status" className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-surface-muted px-4 py-2.5 text-sm">
            <span className="min-w-0 flex-1">{t('postsStudio.gone')}</span>
            <Button size="sm" variant="outline" asChild><Link to={placeHref({})}>{t('postsStudio.close')}</Link></Button>
          </div>
        )}
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <ModeSwitch graph={data} allowed={allowed} />
          <KindAndAspects graph={data} allowed={allowed} />
          {total && <span data-testid="studio-header-total" className="ms-auto text-sm font-semibold tabular-nums">{t('postsStudio.total', { amount: total })}</span>}
        </div>
        <div className="flex min-w-0 items-start gap-5">
          <section data-tour="studio-line" aria-label={t('postsStudio.canvas.label')} className="min-w-0 flex-1">
            <StudioCanvas nodes={data.nodes} kind={data.kind} selected={node?.id} onSelect={select} orientation={phone ? 'phone' : 'desk'} rows={rows} />
          </section>
          {desk && panel && (
            <aside aria-label={t('postsStudio.panel.label')} className="w-[min(420px,34vw)] min-w-[360px] shrink-0 rounded-lg border border-border bg-surface p-5">
              {panel}
            </aside>
          )}
        </div>
      </div>
      {!desk && (
        <Sheet open={!!panel} onOpenChange={(open) => { if (!open) close(); }}>
          <SheetContent
            side={phone ? 'bottom' : 'right'}
            hideClose={phone}
            aria-label={t('postsStudio.panel.label')}
            className={cn('overflow-y-auto', phone ? 'h-[90dvh] rounded-t-2xl' : 'w-full max-w-[420px]')}
          >
            <SheetTitle className="sr-only">{t('postsStudio.panel.label')}</SheetTitle>
            <SheetDescription className="sr-only">{name}</SheetDescription>
            {phone && (
              <button type="button" className="inline-flex min-h-11 items-center gap-1 self-start text-sm text-muted-foreground" onClick={close}>
                <ChevronLeft aria-hidden="true" className="h-4 w-4" />
                {t('postsStudio.panel.back')}
              </button>
            )}
            {panel ?? <PanelSkeleton />}
          </SheetContent>
        </Sheet>
      )}
    </>
  );
}

export default StudioView;
