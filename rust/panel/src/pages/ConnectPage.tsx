import { ProviderSetup } from './ProviderSetup';
import { useTranslation } from 'react-i18next';
import { Link, Navigate, useNavigate, useSearchParams } from 'react-router-dom';
import { useSession } from '@/auth/useSession';
import { Button, Callout, PageHeader } from '@/components/ui';
import { isConnectable } from '@/lib/connectors';
import { can } from '@/lib/roles';
import { ConnectedStrip, NewConnection, useConnected } from './connections/NewConnection';
import { TourHere } from '@/tour/TourProvider';

/** Where a saved connection opens: the connections page, its panel open on it. */
export function connectionPath(capabilityId: string): string {
  return `/capabilities?open=${encodeURIComponent(capabilityId)}`;
}

/**
 * `/connect`: a new connection, with the same picker and forms the canvas uses. `?kind=`
 * preselects a platform; `?capability=` (an older link to one saved connection) opens it where
 * every saved connection opens, the connections page.
 */
export function ConnectPage() {
  const { t } = useTranslation();
  const session = useSession();
  const navigate = useNavigate();
  const canManage = can(session.data, 'capabilities.manage');
  const [params] = useSearchParams();
  const capabilityId = params.get('capability');
  const requested = params.get('kind');
  const chosen = requested && isConnectable(requested) ? requested : null;
  const connected = useConnected(canManage && capabilityId === null);
  if (capabilityId !== null) return <Navigate to={connectionPath(capabilityId)} replace />;
  const open = (id: string) => navigate(connectionPath(id));
  return (
    <>
      <PageHeader
        title={t('connect.title')}
        description={t('connect.description')}
        actions={<Button variant="outline" asChild><Link to="/onboarding">{t('connect.setup')}</Link></Button>}
      />
      {canManage ? (
        <div className="flex max-w-5xl flex-col gap-8">
          <TourHere tour="connect" />
          <ConnectedStrip connected={connected.data ?? []} />
          <NewConnection key={chosen ?? ''} initialKind={chosen} onOpen={open} onDone={(out) => open(out.capability.id)} />
        </div>
      ) : (
        <Callout tone="warning">{t('connect.noPermission')}</Callout>
      )}
      {canManage && <ProviderSetup />}
    </>
  );
}
