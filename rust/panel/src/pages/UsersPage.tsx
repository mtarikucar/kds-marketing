import { useTranslation } from 'react-i18next';
import { WorkspaceHeader } from '@/components/WorkspaceHeader';
import { TeamPage } from './TeamPage';
import { RolesPage } from './RolesPage';

export function UsersPage() {
  const { t } = useTranslation();
  return <div className="space-y-6">
    <WorkspaceHeader title={t('nav.users')} />
    <section data-tour="users-team" aria-labelledby="users-team" className="space-y-4">
      <TeamPage embedded />
    </section>
    <section data-tour="users-roles" aria-labelledby="users-roles" className="space-y-4">
      <RolesPage embedded />
    </section>
  </div>;
}
