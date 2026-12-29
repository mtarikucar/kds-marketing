// The workspace this tab is in. Every tab of the browser shares one session, so each keeps its own
// workspace (`sessionStorage` lives and dies with the tab) and names it on every request: switching
// in one tab leaves the others where they are, and nothing is saved in another workspace than the
// one on the screen. A new tab has none yet and starts in the workspace last switched to.

export const TAB_WORKSPACE_HEADER = 'X-Jeeta-Workspace';
const KEY = 'jeeta.workspace';

/** This tab's workspace, or `null` before the session is known or where storage is blocked. */
export function tabWorkspace(): string | null {
  try {
    return window.sessionStorage.getItem(KEY);
  } catch {
    return null;
  }
}

/** Keeps `workspace` as this tab's; `null` forgets it. */
export function setTabWorkspace(workspace: string | null): void {
  try {
    if (workspace) window.sessionStorage.setItem(KEY, workspace);
    else window.sessionStorage.removeItem(KEY);
  } catch {
    // Without storage the tab goes with the session, as before.
  }
}

/** The header a request of this tab carries. */
export function tabHeaders(): Record<string, string> {
  const workspace = tabWorkspace();
  return workspace ? { [TAB_WORKSPACE_HEADER]: workspace } : {};
}

/** `path` for an address the browser opens by itself (a picture, a download), which sends no header. */
export function tabAddress(path: string): string {
  const workspace = tabWorkspace();
  return workspace ? `${path}${path.includes('?') ? '&' : '?'}tab_workspace=${encodeURIComponent(workspace)}` : path;
}
