import { useState, type FormEvent } from 'react';
import { keepPreviousData, useMutation, useQuery } from '@tanstack/react-query';
import { ListChecks } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link, useNavigate, useParams } from 'react-router-dom';
import { listCapabilities } from '@/api/capabilities';
import {
  approveCampaign,
  controlCampaign,
  getCampaign,
  launchCampaign,
  listEnrollments,
  listTemplates,
  previewAudience,
  saveCampaign,
  stopEnrollment,
} from '@/api/outreach';
import type {
  Audience,
  CampaignDefinition,
  CampaignOut,
  CampaignStep,
  ControlAction,
  EnrollmentRow,
  JourneyStatus,
  PeopleFilter,
  ProspectFilter,
  RecipientKind,
} from '@/api/types';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Lead, More,
  Badge,
  Button,
  ConfirmDialog,
  EmptyState,
  Input,
  PageHeader,
  toast,
} from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { useDraftKey, useInFlight } from '@/lib/leads';
import { can } from '@/lib/roles';
import { selectClass } from './InboxShared';
import { HoursFields, ListInput, useLeadsKey, useLeadsNames, useLeadsRefresh } from './LeadsShared';
import { PeoplePicker } from './people/PeoplePicker';
import { useSettled } from '@/lib/useSettled';
import { CampaignStatusBadge, IysMissing, LockNotice, launchBlockers, skipText, stopText, useOutreachSettings } from './OutreachShared';

/** The open journey stages a people filter offers. */
const OPEN_STAGES = ['new', 'contacted', 'unreachable', 'appointment', 'met', 'quoted', 'pending'] as const satisfies readonly JourneyStatus[];
const MAX_STEPS = 6;


function localZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch {
    return 'UTC';
  }
}

function newDefinition(senderName: string, clickTracking: boolean): CampaignDefinition {
  return {
    sender_name: senderName,
    steps: [],
    audience: { people: null, prospects: { segment_keys: [], research_task_ids: [], cities: [], sectors: [], min_score: null }, explicit: [] },
    schedule: { start_at: null, window: { tz: localZone(), from: 9, to: 18, days: [1, 2, 3, 4, 5] } },
    throttle: { per_hour: 10, per_day: 50 },
    click_tracking: clickTracking,
    evergreen: false,
    segment_key: null,
  };
}

/** The audience's counts as enrollment would compute them, with the skip reasons; nothing written. */
function AudiencePreview({ audience, mailboxId }: { audience: Audience; mailboxId: string }) {
  const { t } = useTranslation();
  const key = useLeadsKey();
  const settled = useSettled({ audience, mailboxId });
  const preview = useQuery({
    queryKey: [...key, 'outreach', 'preview', settled],
    queryFn: () => previewAudience({ audience: settled.audience, mailbox_id: settled.mailboxId }),
    enabled: settled.mailboxId !== '',
    placeholderData: keepPreviousData,
  });
  if (!mailboxId) return <p className="text-sm text-muted-foreground">{t('leads.campaign.preview.chooseMailbox')}</p>;
  const p = preview.data;
  return (
    <section className="flex flex-col gap-2 rounded-lg border-s-4 border-primary bg-surface-muted p-4 text-sm" aria-label={t('leads.campaign.preview.title')}>
      <h3 className="font-medium">{t('leads.campaign.preview.title')}</h3>
      <QueryState query={preview}>
        {p && (
          <>
            <p className="text-base font-semibold">{t('leads.campaign.preview.eligible', { n: p.eligible })}</p>
            <p>
              {t('leads.campaign.preview.basis', { consent: p.basis.consent, business: p.basis.business_recipient })}
            </p>
            {p.iys_missing && (
              <p className="font-medium text-warning">
                <IysMissing text={t('leads.campaign.preview.iysMissing', { n: p.basis.business_recipient })} />
              </p>
            )}
            {p.promotions_needed > 0 && <p>{t('leads.campaign.preview.promotions', { n: p.promotions_needed })}</p>}
            {!p.business_basis_in_force && <p className="text-muted-foreground">{t('leads.campaign.preview.noB2b')}</p>}
            {Object.keys(p.by_skip_reason).length > 0 && (
              <ul className="flex flex-col gap-0.5" aria-label={t('leads.campaign.preview.skipped')}>
                {Object.entries(p.by_skip_reason).map(([reason, n]) => (
                  <li key={reason}>{t('leads.campaign.preview.skip', { reason: skipText(t, reason), n: n })}</li>
                ))}
              </ul>
            )}
            {p.truncated && <p className="text-muted-foreground">{t('leads.campaign.preview.truncated')}</p>}
          </>
        )}
      </QueryState>
    </section>
  );
}

/** The steps: a template each, the delay after the previous, and whether it answers in the same thread. */
function StepsEditor({ steps, onChange }: { steps: CampaignStep[]; onChange: (steps: CampaignStep[]) => void }) {
  const { t } = useTranslation();
  const key = useLeadsKey();
  const templates = useQuery({ queryKey: [...key, 'outreach', 'templates', false], queryFn: () => listTemplates() });
  const options = (templates.data?.items ?? []).filter((x) => !x.template.archived);
  const set = (i: number, patch: Partial<CampaignStep>) => onChange(steps.map((s, j) => (j === i ? { ...s, ...patch } : s)));
  return (
    <fieldset className="flex min-w-0 flex-col gap-2 border-t border-border pt-4">
      <legend className="px-1 text-sm font-semibold">{t('leads.campaign.steps')}</legend>
      <ol className="flex flex-col gap-2" aria-label={t('leads.campaign.steps')}>
        {steps.map((s, i) => (
          <li key={i} className="grid gap-3 rounded-lg border border-border bg-surface-muted/40 p-3 sm:grid-cols-[1fr_8rem_auto_auto]">
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.stepTemplate', { n: i + 1 })}
              <select className={selectClass} value={s.template_id} onChange={(e) => set(i, { template_id: e.target.value })}>
                <option value="">{t('leads.campaign.chooseTemplate')}</option>
                {options.map(({ template }) => (
                  <option key={template.id} value={template.id}>
                    {template.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.delay')}
              <Input
                type="number"
                min={i === 0 ? 0 : 1}
                max={30}
                disabled={i === 0}
                value={s.delay_days}
                onChange={(e) => set(i, { delay_days: Number(e.target.value) })}
              />
            </label>
            <label className="flex items-center gap-1 self-end pb-2 text-sm">
              <input
                type="checkbox"
                disabled={i === 0}
                checked={s.same_thread}
                onChange={(e) => set(i, { same_thread: e.target.checked })}
              />
              {t('leads.campaign.sameThread')}
            </label>
            <Button type="button" size="sm" variant="ghost" className="self-end" onClick={() => onChange(steps.filter((_, j) => j !== i))}>
              {t('leads.campaign.removeStep')}
            </Button>
          </li>
        ))}
      </ol>
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={steps.length >= MAX_STEPS}
          onClick={() =>
            onChange([...steps, { template_id: '', delay_days: steps.length === 0 ? 0 : 3, same_thread: steps.length > 0 }])
          }
        >
          {t('leads.campaign.addStep')}
        </Button>
      </div>
    </fieldset>
  );
}

/** The audience builder: qualified prospects of the pool, inbox people, or both. */
function AudienceEditor({ audience, onChange }: { audience: Audience; onChange: (a: Audience) => void }) {
  const { t } = useTranslation();
  const pros: ProspectFilter | null = audience.prospects ?? null;
  const people: PeopleFilter | null = audience.people ?? null;
  const setPros = (patch: Partial<ProspectFilter>) => onChange({ ...audience, prospects: { ...(pros ?? {}), ...patch } });
  const setPeople = (patch: Partial<PeopleFilter>) => onChange({ ...audience, people: { ...(people ?? {}), ...patch } });
  return (
    <fieldset className="flex min-w-0 flex-col gap-3 border-t border-border pt-4">
      <legend className="px-1 text-sm font-semibold">{t('leads.campaign.audience')}</legend>
      <PeoplePicker ids={audience.explicit ?? []} onChange={(explicit) => onChange({ ...audience, explicit })} asksConsent />
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={pros !== null}
          onChange={(e) =>
            onChange({ ...audience, prospects: e.target.checked ? { segment_keys: [], cities: [], sectors: [], min_score: null } : null })
          }
        />
        {t('leads.campaign.fromPool')}
      </label>
      {pros && (
        <div className="grid gap-2 sm:grid-cols-4">
          <label className="flex flex-col gap-1 text-sm">
            {t('leads.campaign.segments')}
            <ListInput value={pros.segment_keys} onChange={(items) => setPros({ segment_keys: items })} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t('leads.campaign.cities')}
            <ListInput value={pros.cities} onChange={(items) => setPros({ cities: items })} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t('leads.campaign.sectors')}
            <ListInput value={pros.sectors} onChange={(items) => setPros({ sectors: items })} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t('leads.campaign.minScore')}
            <Input
              type="number"
              min={0}
              max={100}
              value={pros.min_score ?? ''}
              onChange={(e) => setPros({ min_score: e.target.value === '' ? null : Number(e.target.value) })}
            />
          </label>
        </div>
      )}
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={people !== null}
          onChange={(e) => onChange({ ...audience, people: e.target.checked ? { journey_statuses: [] } : null })}
        />
        {t('leads.campaign.fromInbox')}
      </label>
      {people && (
        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap gap-2 text-sm" role="group" aria-label={t('leads.campaign.stages')}>
            {OPEN_STAGES.map((s) => (
              <label key={s} className="flex items-center gap-1 rounded-full border border-border px-2 py-0.5">
                <input
                  type="checkbox"
                  checked={(people.journey_statuses ?? []).includes(s)}
                  onChange={(e) =>
                    setPeople({
                      journey_statuses: e.target.checked
                        ? [...(people.journey_statuses ?? []), s]
                        : (people.journey_statuses ?? []).filter((x) => x !== s),
                    })
                  }
                />
                {t(`leads.journeyStages.${s}`)}
              </label>
            ))}
          </div>
          <div className="grid gap-2 sm:grid-cols-4">
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.recipientKind')}
              <select
                className={selectClass}
                value={people.recipient_kind ?? ''}
                onChange={(e) => setPeople({ recipient_kind: (e.target.value || null) as RecipientKind | null })}
              >
                <option value="">{t('leads.prospects.filters.all')}</option>
                <option value="business">{t('leads.recipientKinds.business')}</option>
                <option value="individual">{t('leads.recipientKinds.individual')}</option>
                <option value="unknown">{t('leads.recipientKinds.unknown')}</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.segments')}
              <ListInput value={people.segments} onChange={(items) => setPeople({ segments: items })} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.cities')}
              <ListInput value={people.cities} onChange={(items) => setPeople({ cities: items })} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              {t('leads.campaign.sectors')}
              <ListInput value={people.sectors} onChange={(items) => setPeople({ sectors: items })} />
            </label>
          </div>
        </div>
      )}
    </fieldset>
  );
}

/**
 * The campaign's editor (a draft, or a paused campaign): one save makes the next revision and
 * voids any approval. Keyed by campaign and revision, so nothing typed carries over to another.
 */
function CampaignEditor({ out }: { out: CampaignOut | null }) {
  const { t } = useTranslation();
  const session = useSession();
  const navigate = useNavigate();
  const key = useLeadsKey();
  const refresh = useLeadsRefresh();
  const settings = useOutreachSettings();
  const draftKey = useDraftKey();
  const guard = useInFlight();
  const mailboxes = useQuery({ queryKey: [...key, 'capabilities', 'mailbox'], queryFn: () => listCapabilities({ kind: 'mailbox' }) });
  const c = out?.campaign ?? null;
  const [name, setName] = useState(c?.name ?? '');
  const [mailboxId, setMailboxId] = useState(c?.mailbox_id ?? '');
  const [def, setDef] = useState<CampaignDefinition>(
    () => c?.definition ?? newDefinition(session.data?.display_name ?? '', settings.data?.click_tracking_default ?? false),
  );
  const set = (patch: Partial<CampaignDefinition>) => setDef((d) => ({ ...d, ...patch }));
  const save = useMutation({
    mutationFn: () => {
      const definition: CampaignDefinition = { ...def, steps: def.steps.map(({ snapshot: _s, ...step }) => step) };
      const input = c
        ? { campaign_id: c.id, expected_revision: c.revision, name: name.trim(), mailbox_id: mailboxId, definition }
        : { name: name.trim(), mailbox_id: mailboxId, definition };
      return saveCampaign(c ? input : { ...input, request_key: draftKey.keyFor(input) });
    },
    onSuccess: async (saved) => {
      toast.success(t('leads.campaign.saved'));
      draftKey.reset();
      await refresh();
      if (!c) navigate(`/outreach/${encodeURIComponent(saved.campaign.id)}`, { replace: true });
    },
  });
  const valid =
    name.trim() !== '' &&
    mailboxId !== '' &&
    def.sender_name.trim() !== '' &&
    def.steps.length > 0 &&
    def.steps.every((s) => s.template_id) &&
    def.throttle.per_hour >= 1 &&
    def.throttle.per_hour <= 60 &&
    def.throttle.per_day >= 1 &&
    def.throttle.per_day <= 500;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!valid) return;
    guard((release) => save.mutate(undefined, { onSettled: release }));
  };
  const startLocal = def.schedule.start_at ? def.schedule.start_at.slice(0, 16) : '';
  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t('leads.campaign.editor')}>
      <div className="grid gap-3 sm:grid-cols-3">
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.name')}
          <Input value={name} maxLength={120} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.mailbox')}
          <select className={selectClass} value={mailboxId} onChange={(e) => setMailboxId(e.target.value)}>
            <option value="">{t('leads.campaign.chooseMailbox')}</option>
            {(mailboxes.data ?? []).filter(({ capability }) => capability.status !== 'retired' || capability.id === mailboxId).map(({ capability }) => (
              <option key={capability.id} value={capability.id}>
                {capability.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.senderName')}
          <Input value={def.sender_name} maxLength={80} onChange={(e) => set({ sender_name: e.target.value })} />
        </label>
      </div>
      <StepsEditor steps={def.steps} onChange={(steps) => set({ steps })} />
      <AudienceEditor audience={def.audience} onChange={(audience) => set({ audience })} />
      <AudiencePreview audience={def.audience} mailboxId={mailboxId} />
      <div className="border-t border-border pt-4">
      <HoursFields
        label={t('leads.campaign.window')}
        value={def.schedule.window}
        onChange={(window) => window && set({ schedule: { ...def.schedule, window } })}
      />
      </div>
      <div className="grid gap-3 sm:grid-cols-3">
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.startAt')}
          <Input
            type="datetime-local"
            value={startLocal}
            onChange={(e) =>
              set({ schedule: { ...def.schedule, start_at: e.target.value ? new Date(e.target.value).toISOString() : null } })
            }
          />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.perHour')}
          <Input
            type="number"
            min={1}
            max={60}
            value={def.throttle.per_hour}
            onChange={(e) => set({ throttle: { ...def.throttle, per_hour: Number(e.target.value) } })}
          />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t('leads.campaign.perDay')}
          <Input
            type="number"
            min={1}
            max={500}
            value={def.throttle.per_day}
            onChange={(e) => set({ throttle: { ...def.throttle, per_day: Number(e.target.value) } })}
          />
        </label>
      </div>
      <div className="flex flex-col gap-2 text-sm">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={def.click_tracking} onChange={(e) => set({ click_tracking: e.target.checked })} />
          {t('leads.campaign.clickTracking')}
        </label>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={def.evergreen} onChange={(e) => set({ evergreen: e.target.checked })} />
          {t('leads.campaign.evergreen')}
        </label>
      </div>
      {c?.approval && <p className="text-sm text-muted-foreground">{t('leads.campaign.saveVoidsApproval')}</p>}
      <ErrorCallout error={save.error} />
      <div>
        <Button type="submit" variant={c ? 'outline' : 'primary'} disabled={!valid} loading={save.isPending}>
          {c ? t('leads.campaign.saveRevision') : t('leads.campaign.create')}
        </Button>
      </div>
    </form>
  );
}

/** A launched revision waiting for a person with `outreach.manage`; others only see that it waits. */
function ApprovalCard({ out }: { out: CampaignOut }) {
  const { t } = useTranslation();
  const session = useSession();
  const names = useLeadsNames();
  const refresh = useLeadsRefresh();
  const c = out.campaign;
  const manager = can(session.data, 'outreach.manage');
  const approve = useMutation({
    mutationFn: () => approveCampaign(c.id, c.revision),
    onSuccess: async () => {
      toast.success(t('leads.campaign.approved'));
      await refresh();
    },
  });
  const drafter =
    c.created_by.kind === 'human'
      ? names.member(c.created_by.user_id)
      : c.created_by.kind === 'agent'
        ? t('leads.recorder.agentNamed', { name: names.agent(c.created_by.connection_id), member: names.member(c.created_by.user_id) })
        : t('leads.recorder.system', { job: c.created_by.component });
  return (
    <section className="flex flex-wrap items-center justify-between gap-4 border-t border-border pt-5">
      <header className="min-w-0 flex-1 basis-72">
        <h3 className="font-medium text-warning">{t('leads.campaign.approval.title')}</h3>
        <p className="mt-1 text-sm text-muted-foreground">
          {t('leads.campaign.approval.body', { revision: c.revision, drafter })}
        </p>
      </header>
      <div className="flex flex-col gap-2">
        {manager ? (
          <>
            <ErrorCallout error={approve.error} />
            <div>
              <Button loading={approve.isPending} onClick={() => !approve.isPending && approve.mutate()}>
                {t('leads.campaign.approval.approve', { revision: c.revision })}
              </Button>
            </div>
          </>
        ) : (
          <p className="text-sm text-muted-foreground">{t('leads.campaign.approval.waiting')}</p>
        )}
      </div>
    </section>
  );
}

/** One run control (launch, pause, resume, cancel), pending on its own. */
function ControlButton({
  label,
  run,
  variant = 'outline',
  disabled,
}: {
  label: string;
  run: () => Promise<unknown>;
  variant?: 'outline' | 'primary' | 'ghost';
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const refresh = useLeadsRefresh();
  const act = useMutation({
    mutationFn: run,
    onSuccess: async () => {
      toast.success(t('leads.campaign.done'));
      await refresh();
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  return (
    <Button variant={variant} className={variant === 'ghost' ? 'text-danger hover:text-danger' : undefined} disabled={disabled} loading={act.isPending} onClick={() => !act.isPending && act.mutate()}>
      {label}
    </Button>
  );
}

/** Launch, pause, resume and cancel as the status allows; why a launch is blocked, when it is. */
function RunControls({ out }: { out: CampaignOut }) {
  const { t } = useTranslation();
  const session = useSession();
  const settings = useOutreachSettings();
  const c = out.campaign;
  const manager = can(session.data, 'outreach.manage');
  const blockers = launchBlockers(t, settings.data);
  const key = useLeadsKey();
  const audience = useQuery({
    queryKey: [...key, 'outreach', 'preview', { audience: c.definition.audience, mailboxId: c.mailbox_id }],
    queryFn: () => previewAudience({ audience: c.definition.audience, mailbox_id: c.mailbox_id }),
    enabled: c.status === 'draft',
  });
  // Nobody in the audience can be reached without İYS: the server refuses the launch.
  const needsIys = c.status === 'draft' && audience.data?.iys_missing === true && audience.data.basis.consent === 0;
  const blocked = blockers.length > 0 || needsIys;
  const control = (action: ControlAction) => () => controlCampaign(c.id, action);
  const final = c.status === 'completed' || c.status === 'canceled';
  const blockedList = (c.status === 'draft' || c.status === 'paused') && blocked;
  const says = blockedList || out.waiting_for || c.pause_reason || (out.approval_required && c.status === 'draft');
  // Before anybody is in it, what it waits for is the news: a launch, or an approval.
  const before = c.status === 'draft' || c.status === 'awaiting_approval';
  return (
    <Lead
      title={before ? t(`leads.campaignStatus.${c.status}`) : t('leads.campaign.active', { n: out.active_enrollments })}
      state={before ? undefined : <CampaignStatusBadge status={c.status} reach={out} />}
      line={t('leads.campaign.revision', { revision: c.revision })}
      action={!final && (
        <div className="flex flex-wrap gap-2" role="group" aria-label={t('leads.campaign.run')}>
          {c.status !== 'draft' && manager && (
            <ControlButton label={t('leads.campaign.cancel')} variant="ghost" run={control('cancel')} />
          )}
          {c.status === 'draft' && (
            <ControlButton
              label={t('leads.campaign.launch')}
              variant="primary"
              disabled={blocked || c.definition.steps.length === 0}
              run={() => launchCampaign(c.id, c.revision)}
            />
          )}
          {(c.status === 'running' || c.status === 'scheduled') && (
            <ControlButton label={t('leads.campaign.pause')} run={control('pause')} />
          )}
          {c.status === 'paused' && (
            <ControlButton label={t('leads.campaign.resume')} variant="primary" disabled={blockers.length > 0} run={control('resume')} />
          )}
        </div>
      )}
    >
      {says && <div className="flex flex-col gap-3 border-t border-border pt-5">
        {blockedList && (
          <section aria-label={t('leads.campaign.blockedTitle')}>
            <p className="text-sm font-medium">{t('leads.campaign.blockedTitle')}</p>
            <ul className="list-disc ps-5 text-sm" aria-label={t('leads.campaign.blockedTitle')}>
              {blockers.map((b) => (
                <li key={b}>{b}</li>
              ))}
              {needsIys && (
                <li>
                  <IysMissing text={t('leads.outreach.blocked.iys')} />
                </li>
              )}
            </ul>
          </section>
        )}
        {out.waiting_for && (
          <p className="text-sm">
            <IysMissing text={t('leads.campaign.waitingIys')} />
          </p>
        )}
        {c.pause_reason && <p className="text-sm">{t('leads.campaign.pausedFor', { reason: t(`leads.pauseReasons.${c.pause_reason}`) })}</p>}
        {out.approval_required && c.status === 'draft' && (
          <p className="text-sm text-muted-foreground">
            {manager ? t('leads.campaign.launchApproves') : t('leads.campaign.launchNeedsApproval')}
          </p>
        )}
      </div>}
      {c.status === 'awaiting_approval' && <ApprovalCard out={out} />}
    </Lead>
  );
}

/** One enrollment: its own stop, pending on its own (bug class "per-row mutation loading"). */
function EnrollmentItem({ row, chosen, onChoose }: { row: EnrollmentRow; chosen: boolean; onChoose?: () => void }) {
  const { t } = useTranslation();
  const refresh = useLeadsRefresh();
  const stop = useMutation({
    mutationFn: () => stopEnrollment(row.id),
    onSuccess: async () => {
      toast.success(t('leads.enrollments.stopped'));
      await refresh();
    },
    onError: (err) => toast.error(errorMessage(t, err)),
  });
  return (
    <tr className="border-t border-border align-top" data-testid="enrollment">
      <td data-label={t('leads.enrollments.person')} className="py-2 pe-3">
        {onChoose && (
          <input type="checkbox" className="tap me-3 align-middle" checked={chosen} disabled={row.status !== 'active'} onChange={onChoose}
            aria-label={t('leads.enrollments.choose', { name: row.person_name || t('leads.enrollments.openPerson') })} />
        )}
        <Link className="tap font-medium text-foreground hover:underline" to={`/inbox?person=${encodeURIComponent(row.person_id)}`}>
          {row.person_name || t('leads.enrollments.openPerson')}
        </Link>
        {row.prospect_id && (
          <Link className="ms-2 text-caption text-muted-foreground hover:underline" to={`/prospects/${encodeURIComponent(row.prospect_id)}`}>
            {t('leads.enrollments.prospect')}
          </Link>
        )}
      </td>
      <td data-label={t('leads.enrollments.status')} className="py-2 pe-3">
        <Badge tone={row.status === 'active' ? 'success' : 'neutral'}>{t(`leads.enrollmentStatus.${row.status}`)}</Badge>
        {row.stop && <span className="block text-caption">{stopText(t, row.stop)}</span>}
        {row.skip && <span className="block text-caption">{skipText(t, row.skip)}</span>}
      </td>
      <td data-label={t('leads.enrollments.step')} className="py-2 pe-3 tabular-nums">{Math.min(row.next_step, MAX_STEPS)}</td>
      <td data-label={t('leads.enrollments.next')} className="py-2 pe-3">{row.next_send_at ? formatDateTime(row.next_send_at) : '—'}</td>
      <td data-label={t('leads.enrollments.basis')} className="py-2 pe-3">{row.basis ? t(`leads.basis.${row.basis}`) : '—'}</td>
      <td className="py-2 text-end">
        {row.status === 'active' && (
          <Button size="sm" variant="ghost" loading={stop.isPending} onClick={() => !stop.isPending && stop.mutate()}>
            {t('leads.enrollments.stop')}
          </Button>
        )}
      </td>
    </tr>
  );
}

function Enrollments({ campaignId }: { campaignId: string }) {
  const { t } = useTranslation();
  const key = useLeadsKey();
  const list = useQuery({ queryKey: [...key, 'outreach', 'enrollments', campaignId], queryFn: () => listEnrollments(campaignId) });
  const items = list.data?.items ?? [];
  const refresh = useLeadsRefresh();
  // null: not choosing. The chosen are read against the rows, so one that stopped meanwhile drops out.
  const [marked, setMarked] = useState<ReadonlySet<string> | null>(null);
  const [asking, setAsking] = useState(false);
  const [asked, setAsked] = useState(0);
  const active = items.filter((r) => r.status === 'active');
  const chosen = active.filter((r) => marked?.has(r.id));
  const all = active.length > 0 && chosen.length === active.length;
  const toggle = (id: string) => setMarked((m) => {
    const next = new Set(m);
    if (!next.delete(id)) next.add(id);
    return next;
  });
  const stop = useMutation({
    mutationFn: async (rows: EnrollmentRow[]) => {
      const failed: { id: string; err: unknown }[] = [];
      for (const r of rows) await stopEnrollment(r.id).catch((err: unknown) => failed.push({ id: r.id, err }));
      return { failed, stopped: rows.length - failed.length };
    },
    onSuccess: async ({ failed, stopped }) => {
      setAsking(false);
      // Those that did not stop stay chosen, to be tried again.
      setMarked(failed.length ? new Set(failed.map((f) => f.id)) : null);
      if (stopped) toast.success(t('leads.enrollments.stoppedMany', { count: stopped }));
      if (failed.length) toast.error(`${t('leads.enrollments.notStopped', { count: failed.length })} ${errorMessage(t, failed[0].err)}`);
      await refresh();
    },
  });
  return (
    <section className="min-w-0 rounded-xl border border-border bg-surface p-5 md:p-6">
      <header {...(marked ? { role: 'toolbar', 'aria-label': t('leads.bulk.label') } : {})} className="mb-3 flex min-h-9 flex-wrap items-center gap-2">
        {marked ? (
          <>
            <label className="me-auto flex min-h-9 items-center gap-3 text-sm font-medium">
              <input type="checkbox" checked={all} onChange={() => setMarked(all ? new Set() : new Set(active.map((r) => r.id)))} />
              {chosen.length ? t('leads.bulk.selected', { n: chosen.length }) : t('leads.enrollments.chooseAll')}
            </label>
            <Button size="sm" variant="outline" className="text-danger" disabled={chosen.length === 0} onClick={() => { setAsked(chosen.length); setAsking(true); }}>{t('leads.enrollments.stopChosen')}</Button>
            <Button size="sm" variant="ghost" onClick={() => setMarked(null)}>{t('common.cancel')}</Button>
          </>
        ) : (
          <>
            <h2 className="me-auto text-base font-semibold">{t('leads.enrollments.title')}</h2>
            {active.length > 1 && (
              <Button size="sm" variant="ghost" onClick={() => setMarked(new Set())}><ListChecks className="h-4 w-4" aria-hidden="true" />{t('leads.enrollments.select')}</Button>
            )}
          </>
        )}
      </header>
      <ConfirmDialog open={asking} onOpenChange={setAsking} tone="danger" loading={stop.isPending}
        title={t('leads.enrollments.stopAsk', { count: asked })}
        description={t('leads.enrollments.stopBody')}
        confirmLabel={t('leads.enrollments.stop')} onConfirm={() => !stop.isPending && stop.mutate(chosen)} />
      <div className="min-w-0">
        <QueryState query={list}>
          {items.length === 0 ? (
            <EmptyState title={t('leads.enrollments.empty')} description={t('leads.enrollments.emptyBody')} />
          ) : (
            <div className="table-scroll w-full overflow-x-auto">
              <table className="dt-responsive w-full text-left text-sm" aria-label={t('leads.enrollments.title')}>
                <thead className="text-caption text-muted-foreground">
                  <tr>
                    <th scope="col" className="py-2 pe-3 font-normal">{t('leads.enrollments.person')}</th>
                    <th scope="col" className="py-2 pe-3 font-normal">{t('leads.enrollments.status')}</th>
                    <th scope="col" className="py-2 pe-3 font-normal">{t('leads.enrollments.step')}</th>
                    <th scope="col" className="py-2 pe-3 font-normal">{t('leads.enrollments.next')}</th>
                    <th scope="col" className="py-2 pe-3 font-normal">{t('leads.enrollments.basis')}</th>
                    <th scope="col" className="py-2 font-normal">
                      <span className="sr-only">{t('common.actions')}</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((row) => (
                    <EnrollmentItem key={row.id} row={row} chosen={!!marked?.has(row.id) && row.status === 'active'} onChoose={marked ? () => toggle(row.id) : undefined} />
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </QueryState>
      </div>
    </section>
  );
}

/** What the sending domain needs, for whoever is about to launch: a running campaign no longer asks for it. */
function Deliverability() {
  const { t } = useTranslation();
  return (
    <More title={t('leads.campaign.deliverability.title')} className="mt-4 border-t border-border pt-2">
      <p className="text-sm text-muted-foreground">{t('leads.campaign.deliverability.body')}</p>
    </More>
  );
}

/** `/outreach/new` and `/outreach/:campaignId`: one campaign's editor, approval, run and enrollments (spec §9). */
export function OutreachCampaign() {
  const { t } = useTranslation();
  const { campaignId = '' } = useParams();
  const key = useLeadsKey();
  const settings = useOutreachSettings();
  const isNew = campaignId === '' || campaignId === 'new';
  const campaign = useQuery({
    queryKey: [...key, 'outreach', 'campaigns', 'one', campaignId],
    queryFn: () => getCampaign(campaignId),
    enabled: !isNew,
  });
  const out = campaign.data ?? null;
  const c = out?.campaign;
  const editable = isNew || c?.status === 'draft' || c?.status === 'paused';
  return (
    <>
      <PageHeader
        title={isNew ? t('leads.campaign.newTitle') : (c?.name ?? t('leads.campaign.title'))}
      />
      <LockNotice settings={settings.data} />
      {isNew ? (
        settings.data !== undefined || settings.isError ? (
          <section className="rounded-lg border border-border bg-surface p-4 sm:p-6">
            <CampaignEditor out={null} />
            <Deliverability />
          </section>
        ) : null
      ) : (
        <QueryState query={campaign}>
          {out && c && (
            <div className="flex min-w-0 flex-col gap-6">
              <RunControls out={out} />
              {editable && (
                <section className="min-w-0 rounded-xl border border-border bg-surface p-5 md:p-6">
                  <h2 className="mb-4 text-base font-semibold">{t('leads.campaign.editor')}</h2>
                  <CampaignEditor key={`${c.id}:${c.revision}`} out={out} />
                  <Deliverability />
                </section>
              )}
              {c.status !== 'draft' && <Enrollments campaignId={c.id} />}
            </div>
          )}
        </QueryState>
      )}
    </>
  );
}
