import { Navigate, useSearchParams } from 'react-router-dom';

/** Where a saved connection opens: the connections page, its panel open on it. */
export function connectionPath(capabilityId: string): string {
  return `/capabilities?open=${encodeURIComponent(capabilityId)}`;
}

/** Where a new connection starts: the connections page's one picker, `kind` preselected. */
export function newConnectionPath(kind?: string | null): string {
  return `/capabilities?new=${encodeURIComponent(kind || '1')}`;
}

/**
 * `/connect`, the old page of its own: every connection now starts and opens on the connections
 * page (owner 2026-12-15: one way to connect, everywhere). `?capability=` opens that connection,
 * `?kind=` starts one of that kind.
 */
export function ConnectPage() {
  const [params] = useSearchParams();
  const capabilityId = params.get('capability');
  return <Navigate replace to={capabilityId !== null ? connectionPath(capabilityId) : newConnectionPath(params.get('kind'))} />;
}
