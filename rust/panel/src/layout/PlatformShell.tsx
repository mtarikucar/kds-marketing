import { Suspense } from 'react';
import { PageLoading } from '@/lib/lazyPage';
import { useTranslation } from 'react-i18next';
import { useQuery } from '@tanstack/react-query';
import { listWorkspaces, PLATFORM_WORKSPACES_KEY } from '@/api/platform';
import { QueryState } from '@/components/QueryState';
import { NavLink, Outlet, useLocation } from 'react-router-dom';
import { ThemeToggle } from '@/components/ui';
import { Brand } from './Brand';

/** The platform console's frame: no workspace, no user session; the operator cookie only. */
export function PlatformShell() {
  const { t } = useTranslation();
  const location=useLocation();
  const access=useQuery({queryKey:PLATFORM_WORKSPACES_KEY,queryFn:listWorkspaces,retry:false});
  if(!access.isSuccess) return <QueryState query={access}/>;
  return (
    <div className="flex min-h-screen flex-col bg-background">
      <header className="flex items-center gap-3 border-b border-border bg-surface px-4 py-2.5 sm:px-6">
        <Brand suffix={t('platform.console')} />
        <div className="ms-auto flex items-center gap-2">
          <ThemeToggle />
        </div>
      </header>
      <main id="main-content" tabIndex={-1} className="flex-1 px-4 py-6 sm:px-6 lg:px-8">
        <div className="mx-auto flex w-full max-w-[1536px] flex-col gap-6">
          <nav className="flex flex-wrap gap-1 border-b border-border" aria-label={t('platform.console')}>
            <NavLink className={({ isActive }) => `inline-flex items-center border-b-2 px-3 py-2 touch:min-h-11 text-sm font-medium ${isActive ? 'border-primary text-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}`} to="/platform/workspaces">{t('platform.workspaces.title')}</NavLink>
            <NavLink className={({ isActive }) => `inline-flex items-center border-b-2 px-3 py-2 touch:min-h-11 text-sm font-medium ${isActive ? 'border-primary text-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}`} to="/platform/payments">{t('platform.payments.title')}</NavLink>
            <NavLink className={({ isActive }) => `inline-flex items-center border-b-2 px-3 py-2 touch:min-h-11 text-sm font-medium ${isActive ? 'border-primary text-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}`} to="/platform/health">{t('platform.health.title')}</NavLink>
          </nav>
          <Suspense fallback={<PageLoading />}><Outlet key={location.key} /></Suspense>
        </div>
      </main>
    </div>
  );
}
