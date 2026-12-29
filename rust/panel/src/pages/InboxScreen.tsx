import { Navigate, useParams, useSearchParams } from 'react-router-dom';
import { ModuleGate } from '@/layout/ModuleGate';
import { moduleMissing, useModules } from '@/lib/modules';
import { InboxPage, INBOX_MODULES } from './InboxPage';
import { openRecords } from './inbox/Records';
import { useCommunity } from './replies/shared';

/**
 * The inbox behind its gate. Without an account the first thing is to connect one, unless a
 * complaint, a crisis or a job for the phone waits: those need none.
 */
export function InboxScreen() {
  const modules = useModules().data;
  const [params] = useSearchParams();
  const unconnected = !!modules?.modules.some((m) => m.blueprint.id === 'inbox' && m.installed) && moduleMissing(modules, 'inbox').length > 0;
  const community = useCommunity(unconnected);
  return <ModuleGate moduleId={INBOX_MODULES} anyway={params.has('record') || openRecords(community.data).length > 0}><InboxPage /></ModuleGate>;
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
