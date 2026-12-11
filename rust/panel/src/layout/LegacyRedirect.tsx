import { Navigate, useLocation } from 'react-router-dom';
import { legacyTarget, placeHref, readPlace } from '@/pages/posts/location';

/**
 * Old bookmarks retain their detail/filter query and replace the obsolete history entry. `page`:
 * one of the pages Paylaşımlar replaced (design 2026-11-19 §2.11), whose query is mapped to the
 * new page's address; else `to` with the query as it is.
 */
/** Paylaşımlar (`/posts…`) is gone: its address lands on the module screen that holds the place. */
export function PostsRedirect() {
  const { search } = useLocation();
  return <Navigate replace to={placeHref(readPlace(new URLSearchParams(search)))} />;
}

export function LegacyRedirect({ to = '/', page }: { to?: string; page?: 'content' | 'social' | 'studio' | 'materials' }) {
  const { search, hash } = useLocation();
  if (page) return <Navigate replace to={legacyTarget(page, search, hash)} />;
  return <Navigate replace to={`${to}${search}`} />;
}
