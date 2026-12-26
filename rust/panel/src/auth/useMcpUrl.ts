import { useSession } from './useSession';

/**
 * The open workspace's own MCP address. Every workspace is given its own (`/mcp/w/<slug>`), never
 * the shared `/mcp`: an agent's app takes an address once, so a second workspace could not be
 * added beside the first, and the consent there is of this workspace only. The panel, its API and
 * /mcp share one origin.
 */
export function useMcpUrl(): string {
  const session = useSession().data;
  const slug = session?.memberships.find(m => m.workspace_id === session.current_workspace)?.workspace_slug;
  return `${window.location.origin}/mcp${slug ? `/w/${slug}` : ''}`;
}
