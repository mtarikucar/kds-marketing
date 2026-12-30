import { createContext, useContext } from 'react';
import { PlaceMark, PlaceSummary, PlaceTrail, PlaceUp, usePlace } from '@/layout/place';
import { useTabTitle } from '@/lib/tabTitle';
import { cn } from './cn';
import { Breadcrumbs } from './Breadcrumbs';
import type { BreadcrumbItem, BreadcrumbsProps } from './Breadcrumbs';

/**
 * True inside the app shell's page frame (every page but the full-bleed workspaces): the page
 * title is drawn as a full-width bar under the shell header, flush with the frame's edges.
 */
export const PageFrameContext = createContext(false);

export interface PageHeaderProps {
  title: string;
  description?: string;
  /** What the page holds now, in a few words: "8 içerik". */
  summary?: React.ReactNode;
  /** The page this one is inside of, where the address does not say it. */
  up?: { name: string; to: string };
  breadcrumbs?: BreadcrumbItem[];
  /** Optional render-prop forwarded to Breadcrumbs for SPA client-side nav. */
  renderBreadcrumbLink?: BreadcrumbsProps['renderLink'];
  actions?: React.ReactNode;
  /**
   * This page is a TAB inside another one, which already carries the title.
   *
   * Renders the actions alone, right-aligned, and drops the heading. The
   * alternative — the pattern this replaces — was for the embedding page to
   * wrap the whole header in `{!embedded && …}`, which also threw away the
   * primary action: "New segment", "Invite member", "Add endpoint". On a page
   * with an empty state carrying its own create button that is invisible until
   * the first row exists, and then there is no way to add a second.
   *
   * A tab still needs one <h1> on the page and it belongs to the shell, so the
   * heading is genuinely redundant here. The button is not.
   */
  embedded?: boolean;
  /** With `embedded`: the page is one SECTION of a longer one; its title stays, as an h2 with this id. */
  section?: string;
  /** The name a module tour points at this header by (`data-tour`). */
  tour?: string;
  className?: string;
}

export function PageHeader({
  title, summary, description, up, breadcrumbs, renderBreadcrumbLink, actions, embedded, section, tour, className,
}: PageHeaderProps) {
  const framed = useContext(PageFrameContext);
  const place = usePlace();
  useTabTitle(embedded ? null : title);
  const above = up ?? (place?.up && place.up.name !== title ? place.up : null);
  if (embedded) {
    // Only the <h1> is redundant — the shell above already says what page this
    // is. The description is not: it routinely carries the one operational fact
    // the page depends on ("each delivery is signed with the endpoint secret",
    // "inert until an operator enables an ESP"), and dropping it to save a line
    // would be deleting content, not de-duplicating it.
    if (!actions && !description && !section) return null;
    return (
      <div
        className={cn(
          'flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between',
          className,
        )}
      >
        {section || description
          ? <div className="min-w-0 flex-1">
            {section && <h2 id={section} className="text-h3 font-semibold">{title}</h2>}
            {description && <p className="text-sm text-muted-foreground">{description}</p>}
          </div>
          : <span className="flex-1" />}
        {actions && <div className="flex min-w-0 flex-wrap items-center gap-2">{actions}</div>}
      </div>
    );
  }
  return (
    <div data-page-header="" data-tour={tour} className={cn('flex flex-col gap-2', framed && '-mx-6 min-h-16 justify-center border-b border-border bg-surface px-6 py-2.5 max-md:-mx-4 max-md:pl-14 max-md:pr-4', className)}>
      {breadcrumbs && breadcrumbs.length > 0 && (
        <Breadcrumbs items={breadcrumbs} renderLink={renderBreadcrumbLink} />
      )}
      {/* The title can never be squeezed out by its own actions.

          It used to be: the actions were `shrink-0`, so on a page with a long
          action row (the lead detail header) they kept their full width and
          the title column — `flex-1` with `min-w-0` — was left with whatever
          remained, which could be nothing. The <h1> was still in the DOM but
          zero pixels wide, and the page's name was gone.

          Now the row WRAPS: the title holds a floor of 16rem, so when title +
          actions do not fit on one line the actions drop beneath the title
          (the same stacking the phone layout already uses) instead of eating
          it. The action group can itself shrink and wrap, so a row wider than
          the whole page folds onto several lines rather than overflowing. A
          header whose actions fit beside the title renders exactly as before. */}
      <div className="flex flex-row flex-wrap items-center justify-between gap-x-5 gap-y-2">
        {framed && <PlaceMark />}
        <div className="-ms-2 min-w-[8.5rem] flex-1 max-md:ms-0 sm:min-w-52">
          <h1 className="break-words font-display text-h3 font-semibold leading-6 md:text-xl md:leading-7 text-foreground [overflow-wrap:anywhere]">{title}</h1>
          {framed && above ? <PlaceUp up={above} /> : framed && place && (place.waiting !== null || summary || !description) ? <PlaceSummary>{summary && <span>{summary}</span>}</PlaceSummary> : description && (
            <p className={cn(framed ? 'line-clamp-2 max-w-3xl text-caption leading-5 text-muted-foreground' : 'mt-0.5 max-w-3xl text-sm leading-6 text-muted-foreground')}>{description}</p>
          )}
        </div>
        {framed && <PlaceTrail />}
        {actions && (
          <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2">
            {actions}
          </div>
        )}
      </div>
    </div>
  );
}
