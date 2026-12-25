import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ExternalLink, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { getCapability } from '@/api/capabilities';
import { connectorHooks } from '@/api/connectors';
import { OWN_PHONE, type LineOut, type LineView } from '@/api/callLine';
import { stops, type ReadinessCheck } from '@/api/readiness';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { ReadinessLights } from '@/components/setup/ReadinessLights';
import { Button, Dialog, DialogContent, DialogHeader, DialogTitle, IconButton } from '@/components/ui';
import { can } from '@/lib/roles';
import { CAPABILITIES_KEY, HOOKS_KEY } from '@/pages/capabilities/queries';
import { connectionPath } from '@/pages/ConnectPage';
import { ConnectKind, useCredentialsMutation } from '@/pages/connections/forms';
import { LineTest } from './LineTest';
import { LINE_KEY, useLineRecheck } from './useCallLine';

const KEYS = ['account', 'balance', 'number', 'inbound', 'strategy', 'phone'] as const;
const FIXES = ['open_connection', 'top_up', 'inbound_address', 'open_strategy', 'test_call'] as const;
/** What only whoever manages the connections can repair. */
const MANAGED = new Set<string>(['open_connection', 'top_up', 'inbound_address', 'open_strategy']);

/** Where Netsipp takes the address, as its menus name it. */
const NETSIPP_WEBHOOK = 'Ürün Mağazası › Netsipp Webhook › Ayarlar › Webhook Ekle';

/** The line's saved account, corrected in place. */
export function LineForm({ line, onDone }: { line: LineView; onDone: () => void }) {
  const client = useQueryClient();
  const held = useQuery({ queryKey: [...CAPABILITIES_KEY, 'one', line.capability_id], queryFn: () => getCapability(line.capability_id) });
  return (
    <QueryState query={held}>
      {held.data && (
        <ConnectKind
          key={held.data.capability.updated_at}
          kind={line.kind}
          capability={held.data.capability}
          onDone={(out) => {
            void client.invalidateQueries({ queryKey: CAPABILITIES_KEY });
            void client.invalidateQueries({ queryKey: LINE_KEY });
            if (out.effective_status === 'verified') onDone();
          }}
        />
      )}
    </QueryState>
  );
}

/** Where the provider tells Jeeta of the calls that come in: the address to give it. */
function InboundAddress({ url, where }: { url?: string; /** The way to its field on the provider's page. */ where?: string }) {
  const { t } = useTranslation();
  // The address carries the workspace's key: never kept in the cache.
  const hooks = useQuery({ queryKey: HOOKS_KEY, queryFn: ({ signal }) => connectorHooks(signal), staleTime: 0, gcTime: 0 });
  const address = hooks.data?.netgsm.find((h) => h.purpose === 'events')?.url;
  return (
    <QueryState query={hooks}>
      <div className="flex flex-col gap-4">
        {address && <CopyField label={t('capabilities.hooks.purposes.events')} value={address} />}
        {where && <p className="text-sm font-medium">{where}</p>}
        {url && (
          <Button asChild variant="outline" className="self-start">
            <a href={url} target="_blank" rel="noreferrer"><ExternalLink aria-hidden="true" className="h-4 w-4" />{t('calls.line.openAccount')}</a>
          </Button>
        )}
      </div>
    </QueryState>
  );
}

/**
 * A PBX that takes one address, held by another system: Jeeta never takes it over by itself. Once
 * the person has emptied it at the provider, saving the line again writes Jeeta's.
 */
function InboundTaken({ line, url, onDone }: { line: LineView; url?: string; onDone: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const save = useCredentialsMutation(() => {
    void client.invalidateQueries({ queryKey: LINE_KEY });
    onDone();
  });
  return (
    <div className="flex flex-col gap-4">
      <p className="text-body">{t('calls.line.inboundTaken')}</p>
      <ErrorCallout error={save.error} />
      <div className="flex flex-wrap gap-3">
        {url && (
          <Button asChild variant="outline">
            <a href={url} target="_blank" rel="noreferrer"><ExternalLink aria-hidden="true" className="h-4 w-4" />{t('calls.line.openAccount')}</a>
          </Button>
        )}
        <Button loading={save.isPending} onClick={() => save.mutate({ capability_id: line.capability_id, credential: { kind: 'verimor_pbx', key: '' } })}>{t('calls.line.inboundTake')}</Button>
      </div>
    </div>
  );
}

/** The lights of the phone line: whether a call can go out now, and one repair for each thing missing. */
export function LineLights({ out, line, onlyBlocking = false, quiet = false, className }: {
  out: LineOut;
  line: LineView;
  /** Only what stands in the way (inside the call dialog). */
  onlyBlocking?: boolean;
  quiet?: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const session = useSession();
  const manage = can(session.data, 'capabilities.manage');
  const recheck = useLineRecheck(line);
  const [open, setOpen] = useState<'form' | 'inbound' | 'test' | null>(null);
  const [page, setPage] = useState<string | undefined>();
  const every = [...line.checks, ...out.checks];
  const checks = onlyBlocking ? every.filter(stops) : every;
  const ready = !every.some(stops);
  const fix = (check: ReadinessCheck) => {
    setPage(check.fix?.url);
    switch (check.fix?.action) {
      case 'open_connection':
        if (line.kind === OWN_PHONE) navigate(connectionPath(line.capability_id));
        else setOpen('form');
        break;
      case 'top_up':
        recheck.watch();
        if (check.fix.url) window.open(check.fix.url, '_blank', 'noreferrer');
        break;
      case 'inbound_address':
        setOpen('inbound');
        break;
      case 'open_strategy':
        navigate('/knowledge');
        break;
      case 'test_call':
        setOpen('test');
        break;
      default:
    }
  };
  return (
    <>
      <ReadinessLights
        className={className}
        quiet={quiet}
        title={t(ready ? 'calls.line.ready' : 'calls.line.notReady')}
        checks={checks}
        busy={recheck.pending && checks.some((c) => c.key === 'balance') ? 'balance' : null}
        onFix={fix}
        actions={recheck.allowed && (
          <IconButton size="sm" variant="ghost" aria-label={t('calls.line.recheck')} disabled={recheck.pending} onClick={recheck.run}>
            <RefreshCw aria-hidden="true" className={recheck.pending ? 'h-4 w-4 animate-spin' : 'h-4 w-4'} />
          </IconButton>
        )}
        text={(check) => {
          const key = KEYS.find((k) => k === check.key);
          const action = FIXES.find((a) => a === check.fix?.action);
          return {
            label: key ? t(`calls.line.checks.${key}`) : check.key,
            value: check.key === 'account' ? line.name : t(`calls.line.states.${check.state}`),
            short: check.key === 'account' ? line.name : undefined,
            fix: action && (manage || !MANAGED.has(action)) ? t(`calls.line.fixes.${action}`) : undefined,
          };
        }}
      />
      <Dialog open={open !== null} onOpenChange={(value) => { if (!value) setOpen(null); }}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t(open === 'inbound' ? 'calls.line.checks.inbound' : open === 'test' ? 'calls.line.test.title' : 'calls.line.checks.account')}</DialogTitle>
          </DialogHeader>
          {open === 'form' && <LineForm line={line} onDone={() => setOpen(null)} />}
          {open === 'inbound' && (line.kind === 'verimor_pbx' ? <InboundTaken line={line} url={page} onDone={() => setOpen(null)} /> : <InboundAddress url={page} where={line.kind === 'netsipp_pbx' ? NETSIPP_WEBHOOK : undefined} />)}
          {open === 'test' && <LineTest out={out} line={line} onRang={() => setOpen(null)} />}
        </DialogContent>
      </Dialog>
    </>
  );
}
