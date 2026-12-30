import { Navigate, useParams, useSearchParams } from 'react-router-dom';
import { ModuleGate } from '@/layout/ModuleGate';
import { useModules } from '@/lib/modules';
import { INBOX_MODULES } from '@/lib/modules';
import { InboxPage } from './InboxPage';

/**
 * The inbox behind its gate. It opens without an account: a complaint heard on the phone, a crisis
 * and the saved replies need none, and its empty list offers to connect one.
 */
export function InboxScreen() {
  const modules = useModules().data;
  const installed = !!modules?.modules.some((m) => m.blueprint.id === 'inbox' && m.installed);
  return <ModuleGate moduleId={INBOX_MODULES} anyway={installed}><InboxPage /></ModuleGate>;
}

const OLD_TABS: Record<string, string> = { answers: '/inbox/setup', rules: '/inbox/setup', numbers: '/inbox/numbers' };

/** The addresses of the comments' own screen, which the inbox took over on 30 Dec 2026. */
export function CommentsRedirect() {
  const { conversationId } = useParams();
  const [params] = useSearchParams();
  const tab = params.get('tab');
  const to = conversationId ? `/inbox/${encodeURIComponent(conversationId)}` : tab ? OLD_TABS[tab] ?? '/inbox' : '/inbox?platform=comments';
  return <Navigate replace to={to} />;
}
