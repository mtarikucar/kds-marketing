import { useQueries, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { getFlowRecords } from '@/api/flow';
import { getPerson } from '@/api/inbox';
import { useSession } from '@/auth/useSession';
import { formatDateTime } from '@/lib/format';
import { useInstalled } from '@/lib/modules';
import { personName } from '@/lib/people';
import { can } from '@/lib/roles';

const SHOWN = 20;

/**
 * Who filled in an ad's form, with how to reach them: the ads' own yield, read here whether or not
 * a module that takes leads is installed. The lead's record names the person only; their details
 * are read from the person, where an erasure reaches them.
 */
export function FormLeads() {
  const { t, i18n } = useTranslation();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const allowed = can(session.data, 'inbox.work');
  const inbox = useInstalled('inbox');
  const records = useQuery({ queryKey: ['flow-records', workspaceId, 'ads', 'leads'], queryFn: () => getFlowRecords('ads', 'produced', 100), enabled: allowed, refetchInterval: 60_000 });
  const leads = (records.data?.records ?? [])
    .flatMap((r) => (r.kind === 'lead' && typeof r.data?.person_id === 'string' ? [{ id: r.id, at: r.created_at, person: r.data.person_id }] : []))
    .slice(0, SHOWN);
  const people = useQueries({ queries: leads.map((lead) => ({ queryKey: ['inbox', workspaceId, 'person', lead.person], queryFn: () => getPerson(lead.person), staleTime: 60_000 })) });
  if (!leads.length) return null;
  return (
    <section aria-labelledby="ad-form-leads" className="space-y-2">
      <h2 id="ad-form-leads" className="text-sm font-semibold">{t('adCampaigns.formLeads')}</h2>
      <ul className="divide-y divide-border rounded-lg border border-border bg-surface">
        {leads.map((lead, i) => {
          const out = people[i].data;
          const reach = (channel: string) => out?.identities.find((x) => x.active && x.channel === channel)?.value_display;
          const phone = reach('phone');
          const email = reach('email');
          const name = personName(t, out?.person, out?.identities);
          return (
            <li key={lead.id} className="flex flex-wrap items-baseline gap-x-4 gap-y-1 px-4 py-2.5 text-sm">
              {inbox ? <Link className="font-medium underline underline-offset-4" to={`/inbox?person=${encodeURIComponent(lead.person)}`}>{name}</Link> : <span className="font-medium">{name}</span>}
              {phone && <a className="text-primary underline underline-offset-4" href={`tel:${phone}`}>{phone}</a>}
              {email && <a className="text-primary underline underline-offset-4 [overflow-wrap:anywhere]" href={`mailto:${email}`}>{email}</a>}
              <time className="ms-auto text-xs text-muted-foreground" dateTime={lead.at}>{formatDateTime(lead.at, i18n.language)}</time>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
