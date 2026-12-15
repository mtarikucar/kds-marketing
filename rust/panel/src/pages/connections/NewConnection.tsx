import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { AlertTriangle, CheckCircle2, ChevronLeft, ChevronRight, Clock, Server } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { listCapabilities } from '@/api/capabilities';
import { PROVIDERS, type CapabilityOut, type Provider } from '@/api/types';
import { Button, cn } from '@/components/ui';
import { kindLabel } from '@/lib/capabilities';
import { PROVIDER_NAMES, connectableKinds, connectsByOAuth, isConnectable, providerOf } from '@/lib/connectors';
import { CAPABILITIES_KEY } from '@/pages/capabilities/queries';
import { KindMark } from '@/pages/connect/brands';
import { ConnectKind } from './forms';
import { OwnSourceForm } from './OwnSourceForm';

// Starting a new connection, the same wherever it starts (the connect page, the canvas): the
// platforms as tiles, then the chosen one's sign-in or form.

/** The sections of the connect page, by what a connection is for; a kind none names goes under Diğer. */
const GROUPS: { key: 'messages' | 'ads' | 'phone'; kinds: readonly string[] }[] = [
  { key: 'messages', kinds: ['instagram', 'instagram_dm', 'facebook_page', 'messenger', 'whatsapp_cloud', 'tiktok', 'tiktok_dm', 'x', 'linkedin_page', 'linkedin_member'] },
  { key: 'ads', kinds: ['meta_ads', 'google_ads', 'tiktok_ads', 'linkedin_ads', 'x_ads'] },
  { key: 'phone', kinds: ['sms_line', 'netgsm_pbx', 'mailbox'] },
];

/** Every kind the page offers, in its sections. */
type GroupKey = 'messages' | 'ads' | 'phone' | 'other';
function sections(): { key: GroupKey; kinds: string[] }[] {
  const offered = PROVIDERS.flatMap((provider) => [...connectableKinds(provider)] as string[]);
  const placed = new Set(GROUPS.flatMap((g) => g.kinds));
  const out: { key: GroupKey; kinds: string[] }[] = GROUPS.map((g) => ({ key: g.key, kinds: g.kinds.filter((k) => offered.includes(k)) }));
  const rest = offered.filter((k) => !placed.has(k));
  if (rest.length) out.push({ key: 'other', kinds: rest });
  return out.filter((g) => g.kinds.length > 0);
}

/** Where a connected account stands, as the page shows it. */
type Standing = 'connected' | 'attention' | 'pending';

function standingOf(out: CapabilityOut): Standing | null {
  if (out.effective_status === 'retired') return null;
  if (out.capability.connector_public.reconnect_required === true || out.effective_status === 'unreachable' || out.effective_status === 'stale') return 'attention';
  if (out.effective_status === 'verified') return 'connected';
  return 'pending';
}

/** The workspace's accounts of the kinds this page connects, each with where it stands. */
export function useConnected(enabled: boolean) {
  return useQuery({
    queryKey: [...CAPABILITIES_KEY, 'connect-page'],
    queryFn: () => listCapabilities(),
    enabled,
    select: (list) => list
      .filter((out) => isConnectable(out.capability.kind_key))
      .map((out) => ({ out, standing: standingOf(out) }))
      .filter((x): x is { out: CapabilityOut; standing: Standing } => x.standing !== null),
  });
}
export type Connected = NonNullable<ReturnType<typeof useConnected>['data']>;

const STANDING_TONE: Record<Standing, string> = {
  connected: 'bg-success-subtle text-success',
  attention: 'bg-warning-subtle text-warning',
  pending: 'bg-surface-muted text-muted-foreground',
};

function StandingPill({ standing, count = 1 }: { standing: Standing; count?: number }) {
  const { t } = useTranslation();
  return (
    <span className={cn('inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-caption font-medium', STANDING_TONE[standing])}>
      {standing === 'connected' ? <CheckCircle2 aria-hidden="true" className="h-3.5 w-3.5" /> : standing === 'attention' ? <AlertTriangle aria-hidden="true" className="h-3.5 w-3.5" /> : <Clock aria-hidden="true" className="h-3.5 w-3.5" />}
      {standing === 'connected' && count > 1 ? t('connect.state.connectedMany', { count }) : t(`connect.state.${standing}`)}
    </span>
  );
}

/** The accounts already connected, each a way to renew it. */
export function ConnectedStrip({ connected }: { connected: Connected }) {
  const { t } = useTranslation();
  if (connected.length === 0) return null;
  return (
    <section aria-labelledby="connect-yours" className="space-y-3">
      <div>
        <h2 id="connect-yours" className="text-base font-semibold">{t('connect.yours')}</h2>
        <p className="text-sm text-muted-foreground">{t('connect.yoursHelp')}</p>
      </div>
      <ul className="flex flex-wrap gap-2">
        {connected.map(({ out, standing }) => (
          <li key={out.capability.id}>
            <Link
              to={`/capabilities?open=${encodeURIComponent(out.capability.id)}`}
              className={cn(
                'flex min-h-11 items-center gap-2.5 rounded-xl border bg-surface py-1.5 pe-3 ps-1.5 text-sm transition-colors hover:bg-surface-muted',
                'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                standing === 'attention' ? 'border-warning/50' : 'border-border',
              )}
            >
              <KindMark kind={out.capability.kind_key} size="sm" />
              <span className="flex min-w-0 flex-col leading-tight">
                <span className="max-w-[14rem] truncate font-medium">{out.capability.name}</span>
                <span className="text-caption text-muted-foreground">{kindLabel(t, out.capability.kind_key)}</span>
              </span>
              <StandingPill standing={standing} />
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/**
 * Every platform the page connects, as tiles in sections by what they are for (owner request
 * 2026-12-10: the page read flat and the same everywhere). A tile shows the platform's mark, what
 * it brings, whether an account of it is connected already, and the one next step.
 */
export function KindPicker({ connected, onChoose, onOpen, kinds, compact = false, own }: {
  connected: Connected;
  onChoose: (kind: string) => void;
  /** A connection that needs attention opens instead of a new one. */
  onOpen: (capabilityId: string) => void;
  /** Only these kinds (a module's), in their sections; every connectable kind when left out. */
  kinds?: readonly string[];
  /** One column, for a side panel. */
  compact?: boolean;
  /** The tile of a source of the workspace's own (any tool, API or database). */
  own?: () => void;
}) {
  const { t } = useTranslation();
  const shown = sections().map((g) => ({ ...g, kinds: kinds ? g.kinds.filter((k) => kinds.includes(k)) : g.kinds })).filter((g) => g.kinds.length > 0);
  return (
    <section data-tour="connect-kind" aria-label={t('connect.picker')} className={compact ? 'space-y-5' : 'space-y-7'}>
      {own && <OwnSourceTile onClick={own} />}
      {shown.map((group) => (
        <section key={group.key} aria-labelledby={`connect-group-${group.key}`} className="space-y-3">
          <h2 id={`connect-group-${group.key}`} className="text-caption font-semibold uppercase tracking-wide text-muted-foreground">
            {t(`connect.groups.${group.key}`)}
          </h2>
          <div className={compact ? 'grid grid-cols-1 gap-2' : 'grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(15.5rem,1fr))]'}>
            {group.kinds.map((kind) => {
              const mine = connected.filter((c) => c.out.capability.kind_key === kind);
              const attention = mine.find((c) => c.standing === 'attention');
              const live = mine.filter((c) => c.standing === 'connected').length;
              const standing: Standing | null = attention ? 'attention' : live > 0 ? 'connected' : mine.length > 0 ? 'pending' : null;
              const provider = providerOf(kind) as Provider;
              const status = `connect-tile-${kind}`;
              return (
                <button
                  key={kind}
                  type="button"
                  aria-label={kindLabel(t, kind)}
                  aria-describedby={status}
                  onClick={() => attention ? onOpen(attention.out.capability.id) : onChoose(kind)}
                  className={cn(
                    'group flex min-h-[5.25rem] items-center gap-3 rounded-2xl border bg-surface p-3.5 text-start transition',
                    'hover:-translate-y-px hover:border-foreground/20 hover:shadow-md motion-reduce:transform-none',
                    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                    standing === 'connected' ? 'border-success/40' : standing === 'attention' ? 'border-warning/60' : 'border-border',
                  )}
                >
                  <KindMark kind={kind} />
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="truncate text-sm font-semibold text-foreground">{kindLabel(t, kind)}</span>
                    <span className="truncate text-caption text-muted-foreground">
                      {t(`connect.hints.${kind}`, { defaultValue: t('connect.via', { provider: PROVIDER_NAMES[provider] }) })}
                    </span>
                    <span id={status} className="mt-1 flex items-center gap-2">
                      {standing && <StandingPill standing={standing} count={live} />}
                      {standing !== 'attention' && (
                        <span className={cn('inline-flex items-center gap-0.5 text-caption font-medium', standing === 'connected' ? 'text-muted-foreground group-hover:text-primary' : 'text-primary')}>
                          {standing === 'connected' ? t('connect.action.another') : t('connect.action.connect')}
                          <ChevronRight aria-hidden="true" className="h-3.5 w-3.5 transition-transform group-hover:translate-x-0.5 motion-reduce:transform-none" />
                        </span>
                      )}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>
        </section>
      ))}
    </section>
  );
}

/** The chosen platform, large, with how it connects, over its form. */
export function KindHeading({ kind, size = 'lg' }: { kind: string; size?: 'md' | 'lg' }) {
  const { t } = useTranslation();
  const provider = providerOf(kind) as Provider;
  return (
    <div className="flex items-center gap-4">
      <KindMark kind={kind} size={size} />
      <div className="min-w-0">
        <h2 className="text-lg font-semibold">{kindLabel(t, kind)}</h2>
        <p className="text-sm text-muted-foreground">
          {connectsByOAuth(kind) ? t('connect.signsIn', { provider: PROVIDER_NAMES[provider] }) : t('connect.entersCredentials')}
        </p>
      </div>
    </div>
  );
}

/** The tile of a source of the workspace's own: any tool, API, database or MCP server. */
function OwnSourceTile({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <button type="button" onClick={onClick}
      className="flex w-full min-h-14 items-center gap-3 rounded-2xl border border-dashed border-border-strong bg-surface p-3 text-start transition hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
      <span className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-foreground text-background"><Server className="h-4 w-4" aria-hidden="true" /></span>
      <span className="flex min-w-0 flex-col"><span className="text-sm font-semibold">{t('connect.own.title')}</span>
        <span className="truncate text-caption text-muted-foreground">{t('connect.own.hint')}</span></span>
    </button>
  );
}

/**
 * A new connection, from choosing the platform (or a source of the workspace's own) to its saved
 * capability (`onDone`). `kinds` narrows the platforms (a module's); `modules` lets a source of
 * the workspace's own be attached to a module as it is saved (`module` preselects one).
 */
export function NewConnection({ kinds, compact = false, onDone, onOpen, initialKind = null, modules, module }: {
  kinds?: readonly string[];
  compact?: boolean;
  onDone: (out: CapabilityOut) => void;
  onOpen: (capabilityId: string) => void;
  initialKind?: string | null;
  modules?: readonly { id: string; name: string }[];
  module?: string | null;
}) {
  const { t } = useTranslation();
  const offered = (kinds ?? sections().flatMap((g) => g.kinds)).filter(isConnectable);
  const [kind, setKind] = useState<string | null>(initialKind ?? (kinds && offered.length === 1 && !modules ? offered[0] : null));
  const connected = useConnected(kind === null);
  const back = (offered.length > 1 || modules) && (
    <Button variant="ghost" size="sm" className="-ms-2 self-start text-muted-foreground" onClick={() => setKind(null)}>
      <ChevronLeft aria-hidden="true" className="h-4 w-4" />{t('connect.back')}
    </Button>
  );
  if (kind === 'own') return <div className="flex flex-col gap-4">{back}
    <h2 className="text-lg font-semibold">{t('connect.own.title')}</h2>
    <OwnSourceForm modules={modules ?? []} initial={module ?? null} onDone={onDone} />
  </div>;
  if (kind) return <section data-tour="connect-step" className="flex flex-col gap-5">
    {back}
    <KindHeading kind={kind} size={compact ? 'md' : 'lg'} />
    <ConnectKind key={kind} kind={kind} capability={null} onDone={onDone} />
  </section>;
  return <KindPicker connected={connected.data ?? []} kinds={kinds} compact={compact} onChoose={setKind} onOpen={onOpen}
    own={() => setKind('own')} />;
}
