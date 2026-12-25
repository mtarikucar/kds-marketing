import { useEffect, useState, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Check, Pencil, RefreshCw, Unplug, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { listBudgetItems } from '@/api/budget';
import { getCapability, listGroups, retireCapability, unlinkBudget, updateCapability } from '@/api/capabilities';
import { connectorHealth, probeConnector } from '@/api/connectors';
import type { CapabilityOut, ConnectorHealth } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { Chip } from '@/components/Chip';
import { ConnectorHealthReason } from '@/components/ConnectorHealthBadge';
import { policySummary } from '@/lib/policySummary';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, ConfirmDialog, Disclosure, Input, Textarea, cn, toast } from '@/components/ui';
import { kindLabel } from '@/lib/capabilities';
import { hasConnectionForm, isPbx } from '@/lib/connectors';
import { errorMessage } from '@/lib/errors';
import { flowKey } from '@/lib/flow';
import { formatDateTime } from '@/lib/format';
import { can } from '@/lib/roles';
import { LinkBudgetDialog, PolicyDialog, UnreachableDialog, VerifyDialog } from '@/pages/capabilities/dialogs';
import { PbxPolicyPanel } from '@/pages/capabilities/PbxPolicyPanel';
import { PhoneCard } from '@/pages/capabilities/PhoneCard';
import { ShopOrderPanel } from '@/pages/capabilities/ShopOrderPanel';
import { BUDGET_ITEMS_KEY, CAPABILITIES_KEY, CONNECTOR_HEALTH_KEY, GROUPS_KEY, PHONE_REFRESH_MS, invalidateCapabilities } from '@/pages/capabilities/queries';

/** The kinds verified only by their bridge's registrations (`jt_capability`'s heartbeat kinds). */
const HEARTBEAT_KINDS = new Set(['voice_bridge', 'phone']);
import { VoiceBridgePanel } from '@/pages/capabilities/VoiceBridgePanel';
import { KindMark } from '@/pages/connect/brands';
import { ConnectKind, ConnectorAccess, ProbeOutcome } from './forms';

/** Where a connection stands, as one word and one colour. */
export type Standing = 'ok' | 'attention' | 'pending' | 'retired';

export function standingOf(out: CapabilityOut, health?: ConnectorHealth | null): Standing {
  if (out.effective_status === 'retired') return 'retired';
  // Its account answers, but its grant lacks the messages it is there for.
  if (health?.messages === 'reconnect') return 'attention';
  if (out.capability.connector_public.reconnect_required === true || out.effective_status === 'unreachable' || out.effective_status === 'stale') return 'attention';
  return out.effective_status === 'verified' ? 'ok' : 'pending';
}

const DOT: Record<Standing, string> = {
  ok: 'bg-success',
  attention: 'bg-warning',
  pending: 'bg-muted-foreground/50',
  retired: 'bg-border-strong',
};

/** A dot and a word: where the connection stands. */
export function StandingMark({ standing, className }: { standing: Standing; className?: string }) {
  const { t } = useTranslation();
  return <span className={cn('inline-flex items-center gap-1.5 text-caption font-medium text-muted-foreground', className)}>
    <span aria-hidden="true" className={cn('h-2 w-2 rounded-full', DOT[standing])} />{t(`connections.standing.${standing}`)}
  </span>;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return <section className="flex flex-col gap-2"><h3 className="text-caption font-semibold uppercase tracking-wide text-muted-foreground">{title}</h3>{children}</section>;
}

/** The name and description, edited in place. */
function Identity({ out, manage }: { out: CapabilityOut; manage: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const c = out.capability;
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(c.name);
  const [description, setDescription] = useState(c.description);
  useEffect(() => { setName(c.name); setDescription(c.description); }, [c.name, c.description]);
  const save = useMutation({
    mutationFn: () => updateCapability(c.id, {
      ...(name.trim() !== c.name.trim() ? { name: name.trim() } : {}),
      ...(description.trim() !== c.description.trim() ? { description: description.trim() } : {}),
    }),
    onSuccess: async () => { setEditing(false); await invalidateCapabilities(client); await client.invalidateQueries({ queryKey: ['flow'] }); },
  });
  const changed = name.trim() !== c.name.trim() || description.trim() !== c.description.trim();
  if (editing) return <div className="flex min-w-0 flex-1 flex-col gap-2">
    <Input aria-label={t('fields.name')} value={name} onChange={(e) => setName(e.target.value)} autoFocus />
    <Textarea aria-label={t('fields.description')} rows={3} value={description} placeholder={t('connections.descriptionHint')} onChange={(e) => setDescription(e.target.value)} />
    <ErrorCallout error={save.error} />
    <div className="flex gap-2">
      <Button size="sm" loading={save.isPending} disabled={!changed || !name.trim()} onClick={() => save.mutate()}><Check className="h-4 w-4" aria-hidden="true" />{t('common.save')}</Button>
      <Button size="sm" variant="ghost" onClick={() => { setEditing(false); setName(c.name); setDescription(c.description); }}><X className="h-4 w-4" aria-hidden="true" />{t('common.cancel')}</Button>
    </div>
  </div>;
  return <div className="min-w-0 flex-1">
    <div className="flex items-center gap-1">
      <h2 className="truncate text-lg font-semibold" title={c.name}>{c.name}</h2>
      {manage && c.status !== 'retired' && <button type="button" aria-label={t('connections.rename')} title={t('connections.rename')} onClick={() => setEditing(true)}
        className="rounded-md p-1 text-muted-foreground hover:bg-surface-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"><Pencil className="h-3.5 w-3.5" aria-hidden="true" /></button>}
    </div>
    <p className="text-sm text-muted-foreground">{kindLabel(t, c.kind_key)}</p>
    {c.description && <p className="mt-1 whitespace-pre-wrap break-words text-sm text-foreground">{c.description}</p>}
  </div>;
}

/**
 * One saved connection (any capability), the same wherever it opens: the connections page's
 * panel, the canvas's side panel, the connect page (owner 2026-12-15: one to one everywhere).
 * Where it stands, its credentials or sign-in edited in place and probed, its name and
 * description, and (on demand) its limits, budget, groups and the rest; probing and removing it.
 */
export function ConnectionDetail({ capabilityId, onRetired, extra }: {
  capabilityId: string;
  /** After it was removed (the caller closes its panel). */
  onRetired?: () => void;
  /** What the caller adds under the header (the canvas: the modules it feeds). */
  extra?: ReactNode;
}) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const session = useSession();
  const workspaceId = session.data?.current_workspace;
  const manage = can(session.data, 'capabilities.manage');
  const canProbe = can(session.data, 'workspace.read');
  // A phone's or voice bridge's heartbeat is its standing: while it is open, it follows them.
  const query = useQuery({
    queryKey: [...CAPABILITIES_KEY, 'one', capabilityId],
    queryFn: () => getCapability(capabilityId),
    refetchInterval: (q) => HEARTBEAT_KINDS.has(q.state.data?.capability.kind_key ?? '') ? PHONE_REFRESH_MS : false,
  });
  const budgetItems = useQuery({ queryKey: BUDGET_ITEMS_KEY, queryFn: listBudgetItems, enabled: manage });
  const groups = useQuery({ queryKey: GROUPS_KEY, queryFn: listGroups });
  const healths = useQuery({ queryKey: CONNECTOR_HEALTH_KEY, queryFn: connectorHealth, enabled: canProbe });
  const [dialog, setDialog] = useState<'policy' | 'link' | 'verify' | 'unreachable' | 'retire' | null>(null);
  const refresh = async () => {
    await invalidateCapabilities(client);
    await client.invalidateQueries({ queryKey: flowKey(workspaceId) });
  };
  const probe = useMutation({
    mutationFn: () => probeConnector(capabilityId),
    onSuccess: (out) => out.result.ok ? toast.success(t('connections.probeOk')) : toast.error(t('connections.probeFailed')),
    onError: (err) => toast.error(errorMessage(t, err)),
    onSettled: refresh,
  });
  const retire = useMutation({
    mutationFn: () => retireCapability(capabilityId),
    onSuccess: async () => { setDialog(null); toast.success(t('capabilities.retireDialog.retired')); await refresh(); onRetired?.(); },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  const unlink = useMutation({
    mutationFn: (itemId: string) => unlinkBudget(capabilityId, itemId),
    onSuccess: refresh,
  });

  return <QueryState query={query} keepOnError>{query.data && (() => {
    const out = query.data;
    const c = out.capability;
    const retired = c.status === 'retired';
    const mutable = manage && !retired;
    const health = healths.data?.find((h) => h.capability_id === c.id) ?? null;
    const standing = standingOf(out, health);
    const connector = c.reach === 'connector';
    const memberOf = (groups.data ?? []).filter((g) => g.members.some((m) => m.capability.id === c.id));
    const budgetName = (id: string) => budgetItems.data?.find((b) => b.item.id === id)?.item.name ?? id;
    const byHeartbeat = HEARTBEAT_KINDS.has(c.kind_key);
    return <div className="flex flex-col gap-5" data-connection={c.id}>
      <div className="flex items-start gap-3">
        <KindMark kind={c.kind_key} size="md" />
        <Identity out={out} manage={manage} />
      </div>
      <div className="flex items-center gap-2">
        <span className="min-w-0 flex-1" title={c.last_verified_at ? t('connections.verifiedAt', { at: formatDateTime(c.last_verified_at, i18n.language) }) : undefined}>
          <StandingMark standing={standing} />
        </span>
        <span className="flex shrink-0 gap-1">
          {canProbe && connector && c.has_sealed_config && !retired && <Button size="sm" variant="ghost" loading={probe.isPending} onClick={() => probe.mutate()}>
            <RefreshCw className="h-4 w-4" aria-hidden="true" />{t('connections.probe')}</Button>}
          {mutable && <Button size="sm" variant="ghost" onClick={() => setDialog('retire')}><Unplug className="h-4 w-4" aria-hidden="true" />{t('connections.remove')}</Button>}
        </span>
      </div>
      {connector && (c.connector_public.health as { ok?: unknown } | undefined)?.ok === false
        ? <ProbeOutcome capability={c} />
        : health && <ConnectorHealthReason health={health} />}
      {health?.comments && <p data-testid="comment-status" className={`text-caption ${health.comments === 'reconnect' ? 'text-warning' : 'text-muted-foreground'}`}>
        {t('capabilities.connector.commentsLine', { status: t(`capabilities.connector.comments.${health.comments}`) })}</p>}
      {health?.messages === 'reconnect' && <p data-testid="message-status" className="text-caption text-warning">{t('capabilities.connector.messagesReconnect')}</p>}
      {health?.measure === 'off' && <p data-testid="measure-status" className="text-caption text-muted-foreground">{t('capabilities.connector.measureOff')}</p>}
      {health?.measure === 'reconnect' && <p data-testid="measure-status" className="text-caption text-warning">{t('capabilities.connector.measureReconnect')}</p>}
      {connector && <ConnectorAccess capability={c} />}
      {extra}
      {mutable && connector && hasConnectionForm(c.kind_key) && <Section title={t('connections.credentials')}>
        <ConnectKind key={`${c.id}-${c.updated_at}`} kind={c.kind_key} capability={c} lacking={health?.messages === 'reconnect'} onDone={(next) => {
          void refresh();
          if (next.effective_status === 'verified') toast.success(t('connections.saved'));
        }} />
      </Section>}
      {mutable && isPbx(c.kind_key) && c.has_sealed_config && <PbxPolicyPanel capability={c} />}
      {mutable && c.kind_key === 'shop_mcp' && c.has_sealed_config && <Section title={t('capabilities.shopOrder.title')}>
        <ShopOrderPanel key={`${c.id}-${JSON.stringify(c.connector_public.order ?? null)}`} capability={c} />
      </Section>}
      {c.kind_key === 'voice_bridge' && !retired && <VoiceBridgePanel capability={c} />}
      {c.kind_key === 'phone' && !retired && <PhoneCard item={out} canWork={can(session.data, 'devices.work')} live readAt={query.dataUpdatedAt} />}
      {can(session.data, 'calls.work') && isPbx(c.kind_key) && c.status === 'verified' && <div><Button asChild size="sm" variant="outline"><Link to="/calls">{t('calls.place.open')}</Link></Button></div>}
      <Disclosure title={t('connections.more')}>
        <div className="flex flex-col gap-4 text-sm">
          <Section title={t('capabilities.policy.label')}>
            <ul className="flex flex-col gap-0.5">{policySummary(t, i18n.language, c.policy, byHeartbeat).map((line) => <li key={line}>{line}</li>)}</ul>
            {mutable && <Button size="sm" variant="outline" className="self-start" onClick={() => setDialog('policy')}>{t('capabilities.actions.policy')}</Button>}
          </Section>
          <Section title={t('capabilities.budgetLinks')}>
            <div className="flex flex-wrap gap-1">
              {c.budget_item_ids.length === 0 ? <span className="text-muted-foreground">{t('capabilities.noBudgetLinks')}</span>
                : c.budget_item_ids.map((id) => <Chip key={id} label={budgetName(id)} disabled={unlink.isPending}
                  onRemove={mutable ? () => unlink.mutate(id) : undefined} removeLabel={t('capabilities.actions.unlinkBudget', { name: budgetName(id) })} />)}
            </div>
            {mutable && <Button size="sm" variant="outline" className="self-start" onClick={() => setDialog('link')}>{t('capabilities.actions.linkBudget')}</Button>}
          </Section>
          {memberOf.length > 0 && <Section title={t('capabilities.groupsLabel')}>
            <div className="flex flex-wrap gap-1">{memberOf.map((g) => <Chip key={g.group.id} label={g.group.name} />)}</div>
          </Section>}
          {mutable && !connector && !byHeartbeat && <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="outline" onClick={() => setDialog('verify')}>{t('capabilities.actions.verify')}</Button>
            <Button size="sm" variant="ghost" onClick={() => setDialog('unreachable')}>{t('capabilities.actions.unreachable')}</Button>
          </div>}
        </div>
      </Disclosure>
      <PolicyDialog target={dialog === 'policy' ? out : null} onClose={() => setDialog(null)} />
      <LinkBudgetDialog target={dialog === 'link' ? out : null} budgetItems={budgetItems.data ?? []} onClose={() => setDialog(null)} />
      <VerifyDialog target={dialog === 'verify' ? out : null} onClose={() => setDialog(null)} />
      <UnreachableDialog target={dialog === 'unreachable' ? out : null} onClose={() => setDialog(null)} />
      <ConfirmDialog open={dialog === 'retire'} onOpenChange={(open) => !open && setDialog(null)} tone="danger"
        title={t('capabilities.retireDialog.title')} description={t('capabilities.retireDialog.body', { name: c.name })}
        confirmLabel={t('connections.remove')} cancelLabel={t('common.cancel')} loading={retire.isPending} onConfirm={() => retire.mutate()} />
    </div>;
  })()}</QueryState>;
}
