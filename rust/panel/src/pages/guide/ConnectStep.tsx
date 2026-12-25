import { useNavigate } from 'react-router-dom';
import { isConnectable } from '@/lib/connectors';
import { requirementKinds } from '@/lib/requirements';
import { NewConnection } from '../connections/NewConnection';

/** The account a module works through, picked and connected where the person stands. */
export function ConnectStep({ account, done }: { account: string; done: () => Promise<unknown> }) {
  const navigate = useNavigate();
  const kinds = requirementKinds([account]).filter(isConnectable);
  return (
    <NewConnection
      kinds={kinds}
      // What a module of the workspace's own asks for may be a source no platform of ours is.
      own={kinds.length === 0}
      onDone={() => void done()}
      onOpen={(id) => navigate(`/capabilities?open=${encodeURIComponent(id)}`)}
    />
  );
}
