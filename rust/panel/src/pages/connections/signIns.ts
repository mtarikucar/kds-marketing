import { useQuery } from '@tanstack/react-query';
import { connectorSignIns } from '@/api/connectors';
import type { OAuthFlow } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { can } from '@/lib/roles';
import { SIGN_INS_KEY } from '@/pages/capabilities/queries';

/**
 * Whether the platform has the sign-in of a kind (or of a variant of it) open. Open until the
 * server says otherwise: it checks again when one starts.
 */
export function useSignIns(): (kind: string, flow?: OAuthFlow) => boolean {
  const session = useSession();
  const { data } = useQuery({
    queryKey: SIGN_INS_KEY,
    queryFn: connectorSignIns,
    enabled: can(session.data, 'capabilities.manage'),
    staleTime: 5 * 60_000,
  });
  return (kind, flow) => data?.find((s) => s.kind_key === kind && (s.flow ?? undefined) === flow)?.available !== false;
}
