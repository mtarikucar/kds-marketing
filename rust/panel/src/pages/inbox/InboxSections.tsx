import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, useLocation, useSearchParams } from 'react-router-dom';
import { Mail, MessagesSquare, Users } from 'lucide-react';
import { useSession } from '@/auth/useSession';
import { cn } from '@/components/ui';
import { moduleVisibleTo, useModules } from '@/lib/modules';

/**
 * The inbox's sections: its conversations, every person (the former Kişiler page) and the email
 * campaigns (the former Kampanyalar menu entry, still at `/outreach`). Campaigns show only where
 * that module is installed and open to the reader.
 */
export function InboxSections({ className }: { className?: string }) {
  const { t } = useTranslation();
  const { pathname } = useLocation();
  const [params] = useSearchParams();
  const me = useSession().data;
  const modules = useModules();
  const outreach = modules.data?.modules.find((m) => m.blueprint.id === 'outreach' && m.installed);
  const people = pathname === '/inbox' && params.get('view') === 'people';
  const campaigns = pathname === '/outreach' || pathname.startsWith('/outreach/');
  const tabs: { to: string; label: string; icon: ReactNode; current: boolean; testId: string }[] = [
    { to: '/inbox', label: t('inbox.sections.conversations'), icon: <MessagesSquare className="h-4 w-4" aria-hidden="true" />, current: !people && !campaigns, testId: 'section-conversations' },
    { to: '/inbox?view=people', label: t('people.title'), icon: <Users className="h-4 w-4" aria-hidden="true" />, current: people, testId: 'section-people' },
  ];
  if (outreach && moduleVisibleTo(outreach, me))
    tabs.push({ to: '/outreach', label: t('inbox.sections.campaigns'), icon: <Mail className="h-4 w-4" aria-hidden="true" />, current: campaigns, testId: 'section-campaigns' });
  return (
    <nav aria-label={t('inbox.sections.label')} className={cn('flex min-w-0 items-center gap-0.5 overflow-x-auto rounded-lg bg-surface-muted p-0.5', className)}>
      {tabs.map((tab) => (
        <Link
          key={tab.to}
          to={tab.to}
          data-testid={tab.testId}
          aria-current={tab.current ? 'page' : undefined}
          className={cn(
            'flex shrink-0 items-center gap-1.5 rounded-md px-2.5 py-1.5 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
            tab.current ? 'bg-surface font-medium text-foreground shadow-xs' : 'text-muted-foreground hover:text-foreground',
          )}
        >
          {tab.icon}
          {tab.label}
        </Link>
      ))}
    </nav>
  );
}

/** A campaign page under the inbox: the inbox's title and sections above the page itself. */
export function InboxSectionFrame({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <>
      <div className="-mx-4 -mb-5 flex min-w-0 flex-wrap items-center gap-3 border-b border-border px-4 py-2.5">
        <p className="font-display text-xl font-medium">{t('inbox.title')}</p>
        <InboxSections />
      </div>
      {children}
    </>
  );
}
