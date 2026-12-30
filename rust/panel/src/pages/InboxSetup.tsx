import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import { Callout, Disclosure, PageHeader } from '@/components/ui';
import type { CommunityOut, Gap } from '@/api/community';
import { can } from '@/lib/roles';
import { Answers } from './replies/Answers';
import { CaseCard, OutsideCard } from './replies/Cases';
import { CrisisCard, CrisisSetup, Voices } from './replies/Crisis';
import { Numbers } from './replies/Numbers';
import { Rules } from './replies/Rules';
import { Section, useCommunity } from './replies/shared';
import { WhatsappTemplates } from './replies/Templates';
import { useWords } from './replies/words';

/** Where on the page each thing that is not prepared yet is prepared. */
const GAP_PLACE: Record<Gap, string> = {
  replies: 'answers', crisis_statements: 'answers', approve_statements: 'answers', guard_rule: 'rules', deciders: 'crisis', recovery: 'crisis',
};

function Gaps({ data }: { data: CommunityOut }) {
  const w = useWords();
  if (!data.gaps.length) return null;
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm">
      <span className="text-muted-foreground">{w.missing}</span>
      {data.gaps.map((gap) => (
        <button key={gap} type="button" onClick={() => document.getElementById(GAP_PLACE[gap])?.scrollIntoView?.({ behavior: 'smooth' })} className="rounded-full bg-warning-subtle px-3 py-1 font-medium text-warning hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          {w.gaps[gap]}
        </button>
      ))}
    </div>
  );
}

/** The page for whoever works the inbox; anyone else reads which permission it takes. */
function ForInbox({ title, children }: { title: string; children: ReactNode }) {
  const { t } = useTranslation();
  const session = useSession();
  return (
    <>
      <PageHeader title={title} />
      {session.data && !can(session.data, 'inbox.work')
        ? <Callout tone="warning">{t('errors.missingPermission', { permission: t('permissions.inbox.work') })}</Callout>
        : children}
    </>
  );
}

/** What the inbox answers with and by which rules: saved replies, hidden comments, the crisis plan. */
export function InboxSetup() {
  const w = useWords();
  const session = useSession();
  const manage = can(session.data, 'inbox.manage');
  const community = useCommunity();
  const data = community.data;
  return (
    <ForInbox title={w.inbox.setup}>
      <QueryState query={community}>
        {data && (
          <div className="space-y-4">
            {manage && <Gaps data={data} />}
            <div id="answers" className="scroll-mt-4"><Answers data={data} manage={manage} /></div>
            <div id="templates" className="scroll-mt-4 empty:hidden"><WhatsappTemplates manage={manage} /></div>
            <div id="rules" className="scroll-mt-4"><Rules data={data} manage={manage} /></div>
            <div id="crisis" className="scroll-mt-4 space-y-4"><CrisisSetup data={data} manage={manage} /></div>
          </div>
        )}
      </QueryState>
    </ForInbox>
  );
}

/** How fast customers were answered and what they said, with the complaints, crises and comments elsewhere that ended. */
export function InboxNumbers() {
  const w = useWords();
  const community = useCommunity();
  const data = community.data;
  const ended = data?.cases.filter((c) => c.closed_at) ?? [];
  const answered = data?.outside.filter((c) => c.closed_at) ?? [];
  const past = data?.crises.filter((c) => c.closed_at) ?? [];
  return (
    <ForInbox title={w.inbox.numbers}>
      <div className="space-y-4">
        <Numbers />
        <QueryState query={community} />
        {data && <Section title={w.tabs.crisis}>
          <Voices signals={data.signals} />
          {past.length > 0 && <div className="border-t border-border p-4"><Disclosure title={`${w.crisis.past} (${past.length})`}><div className="divide-y divide-border">{past.map((row) => <CrisisCard key={row.id} row={row} data={data} />)}</div></Disclosure></div>}
        </Section>}
        {ended.length > 0 && <Section title={w.cases.ended}><div className="divide-y divide-border">{ended.map((row) => <CaseCard key={row.id} row={row} />)}</div></Section>}
        {answered.length > 0 && <Section title={w.cases.elsewhere}><div className="divide-y divide-border">{answered.map((row) => <OutsideCard key={row.id} row={row} />)}</div></Section>}
      </div>
    </ForInbox>
  );
}
