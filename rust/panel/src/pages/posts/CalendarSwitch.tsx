import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Pencil, Plus } from 'lucide-react';
import { listAgents } from '@/api/agents';
import { isApiError } from '@/api/client';
import { removeCopy, saveCopy, type ModuleConfig, type ModuleCopy, type ModulesOut } from '@/api/modules';
import { useMcpUrl } from '@/auth/useMcpUrl';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { QueryState } from '@/components/QueryState';
import { Button, Checkbox, cn, controlClass, ConfirmDialog, Dialog, DialogContent, DialogDescription, DialogTitle, Disclosure, filterChip, IconButton, Input, Textarea } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { modulesKey } from '@/lib/modules';
import { can } from '@/lib/roles';
import { useModuleCopy } from '../modules/copy';
import { useTeam } from '../modules/ModuleIdentity';
import { useStudioKey } from '../StudioShared';
import { useAccounts } from './AccountsSheet';
import { CALENDAR, useCalendars } from './calendars';
import { invalidatePosts } from './queries';
import { platformName } from './words';

/** Which of the calendars is shown: one, or all of them together. A new one is added here too. */
export function CalendarSwitch({ value, onChange }: { value: string | undefined; onChange: (id: string | undefined) => void }) {
  const { t } = useTranslation();
  const manage = can(useSession().data, 'capabilities.manage');
  const calendars = useCalendars();
  const [open, setOpen] = useState<'new' | 'edit' | null>(null);
  const shown = calendars.all.find((c) => c.id === value)?.copy;
  if (calendars.loading || (!calendars.several && !manage)) return null;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {calendars.several && (
        <div role="group" aria-label={t('postsPage.calendars.label')} className="flex flex-wrap gap-2">
          <button type="button" aria-pressed={!value} className={filterChip(!value)} onClick={() => onChange(undefined)}>{t('postsPage.calendars.all')}</button>
          {calendars.all.map((c) => (
            <button key={c.id} type="button" aria-pressed={c.id === value} className={filterChip(c.id === value)} onClick={() => onChange(c.id)}>{c.name}</button>
          ))}
        </div>
      )}
      {manage && shown && (
        <IconButton size="sm" aria-label={t('postsPage.calendars.edit', { name: shown.name })} onClick={() => setOpen('edit')}>
          <Pencil aria-hidden="true" className="h-4 w-4" />
        </IconButton>
      )}
      {manage && (
        <Button size="sm" variant="ghost" onClick={() => setOpen('new')}>
          <Plus aria-hidden="true" className="h-4 w-4" />{t('postsPage.calendars.add')}
        </Button>
      )}
      {open && (
        <CalendarDialog
          copy={open === 'edit' ? shown : undefined}
          onClose={() => setOpen(null)}
          onSaved={(id) => { onChange(id); setOpen(null); }}
        />
      )}
    </div>
  );
}

/** One calendar's name and accounts; an account that stands in another copy says in which. */
function CalendarDialog({ copy, onClose, onSaved }: { copy?: ModuleCopy; onClose: () => void; onSaved: (id: string | undefined) => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const studioKey = useStudioKey();
  const workspace = useSession().data?.current_workspace;
  const mcp = useMcpUrl();
  const calendars = useCalendars();
  const accounts = useAccounts();
  const [name, setName] = useState(copy?.name ?? '');
  const [config, setConfig] = useState<ModuleConfig>(copy?.config ?? { brief: '', agent_ids: [], capability_ids: [] });
  const chosen = config.capability_ids;
  const setChosen = (to: (now: string[]) => string[]) => setConfig((old) => ({ ...old, capability_ids: to(old.capability_ids) }));
  const [removing, setRemoving] = useState(false);
  const own = calendars.all[0].name;
  const keep = async (out: ModulesOut) => {
    client.setQueryData(modulesKey(workspace), out);
    await invalidatePosts(client, studioKey);
  };
  const save = useMutation({
    mutationFn: () => saveCopy(CALENDAR, {
      ...(copy && { copy_id: copy.id, revision: copy.revision }),
      name: name.trim(),
      config,
    }),
    onSuccess: async (out) => {
      const id = copy?.id ?? out.copies?.find((c) => !calendars.all.some((had) => had.id === c.id))?.id;
      await keep(out);
      onSaved(id);
    },
  });
  const remove = useMutation({
    mutationFn: () => removeCopy(copy!.id),
    onSuccess: async (out) => { await keep(out); onSaved(undefined); },
  });
  const text = name.trim();
  const taken = calendars.all.some((c) => c.id !== copy?.id && c.name.toLowerCase() === text.toLowerCase());
  const title = copy ? t('postsPage.calendars.edit', { name: copy.name }) : t('postsPage.calendars.add');
  const said = (error: unknown) => {
    if (isApiError(error) && error.details.reason === 'name_taken') return t('postsPage.calendars.taken');
    if (isApiError(error) && error.details.reason === 'account_in_another_copy') return t('postsPage.calendars.moved', { name: String(error.details.name) });
    // Somebody else changed it meanwhile.
    if (isApiError(error) && error.code === 'CONFLICT') return t('postsPage.calendars.changed');
    return errorMessage(t, error);
  };
  return (
    <>
      <Dialog open={!removing} onOpenChange={(open) => { if (!open && !removing) onClose(); }}>
        <DialogContent className="max-h-[90dvh] max-w-md overflow-y-auto">
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription className="sr-only">{title}</DialogDescription>
          <form className="flex flex-col gap-5" onSubmit={(e) => { e.preventDefault(); if (text && !taken && !save.isPending) save.mutate(); }}>
            <label className="flex flex-col gap-1 text-sm font-medium">
              {t('postsPage.calendars.name')}
              <Input autoFocus maxLength={60} value={name} onChange={(e) => { setName(e.target.value); save.reset(); }} />
              {taken && <span role="status" className="font-normal text-muted-foreground">{t('postsPage.calendars.taken')}</span>}
            </label>
            <fieldset className="space-y-1">
              <legend className="mb-1 text-sm font-medium">{t('postsPage.calendars.accounts')}</legend>
              <QueryState query={accounts}>
                {accounts.data?.length === 0 && <p className="text-sm text-muted-foreground">{t('postsPage.accounts.empty')}</p>}
                {accounts.data?.map((a) => {
                  const at = calendars.of(a.capability_id);
                  const elsewhere = at !== CALENDAR && at !== copy?.id ? calendars.all.find((c) => c.id === at)?.name : undefined;
                  return (
                    <label key={a.capability_id} className={cn('flex min-h-10 items-center gap-3 text-sm', elsewhere && 'text-muted-foreground')}>
                      <Checkbox
                        checked={chosen.includes(a.capability_id)}
                        disabled={!!elsewhere}
                        onCheckedChange={(on) => setChosen((now) => (on === true ? [...now, a.capability_id] : now.filter((id) => id !== a.capability_id)))}
                      />
                      <span className="min-w-0 flex-1 break-words">{a.name}</span>
                      <span className="text-xs text-muted-foreground">{elsewhere ? t('postsPage.calendars.in', { name: elsewhere }) : platformName(a.kind)}</span>
                    </label>
                  );
                })}
              </QueryState>
            </fieldset>
            <CalendarWork config={config} onChange={setConfig} />
            {copy && <CopyField label={t('postsPage.calendars.address')} value={`${mcp}/m/${copy.id}`} />}
            {save.error != null && <p role="alert" className="text-sm text-danger">{said(save.error)}</p>}
            <div className="flex items-center gap-2">
              <Button type="submit" loading={save.isPending} disabled={!text || taken}>{t(copy ? 'postsPage.calendars.save' : 'postsPage.calendars.create')}</Button>
              {copy && <Button type="button" variant="ghost" className="ms-auto text-danger" onClick={() => setRemoving(true)}>{t('postsPage.calendars.remove')}</Button>}
            </div>
          </form>
        </DialogContent>
      </Dialog>
      {copy && (
        <ConfirmDialog
          open={removing}
          onOpenChange={setRemoving}
          title={t('postsPage.calendars.removeTitle', { name: copy.name })}
          description={remove.error != null ? errorMessage(t, remove.error) : t('postsPage.calendars.removeText', { name: own })}
          confirmLabel={t('postsPage.calendars.remove')}
          tone="danger"
          loading={remove.isPending}
          onConfirm={() => remove.mutate()}
        />
      )}
    </>
  );
}

/** What the calendar is for, who answers for it, which agents work it and how. */
function CalendarWork({ config, onChange }: { config: ModuleConfig; onChange: (next: ModuleConfig) => void }) {
  const copy = useModuleCopy();
  const workspace = useSession().data?.current_workspace;
  const agents = useQuery({ queryKey: ['agents', workspace], queryFn: listAgents, enabled: !!workspace });
  const members = (useTeam().data ?? []).filter((m) => m.user_id && m.status === 'active');
  const goal = config.goal ?? { text: '', measure: '', target: '' };
  const setGoal = (part: Partial<typeof goal>) => {
    const next = { ...goal, ...part };
    onChange({ ...config, goal: Object.values(next).some((v) => v.trim()) ? next : undefined });
  };
  return (
    <Disclosure title={copy('settings')}>
      <div className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <Input aria-label={copy('goalText')} placeholder={copy('goalText')} maxLength={300} value={goal.text} onChange={(e) => setGoal({ text: e.target.value })} />
          <div className="grid grid-cols-2 gap-2">
            <Input aria-label={copy('goalMeasure')} placeholder={copy('goalMeasure')} maxLength={120} value={goal.measure} onChange={(e) => setGoal({ measure: e.target.value })} />
            <Input aria-label={copy('goalTarget')} placeholder={copy('goalTarget')} maxLength={60} value={goal.target} onChange={(e) => setGoal({ target: e.target.value })} />
          </div>
        </div>
        <label className="flex flex-col gap-1 text-sm font-medium">
          {copy('owner')}
          <select className={controlClass} value={config.owner ?? ''} onChange={(e) => onChange({ ...config, owner: e.target.value || undefined })}>
            <option value="">{copy('ownerNone')}</option>
            {members.map((m) => <option key={m.user_id!} value={m.user_id!}>{m.display_name ?? m.email}</option>)}
            {config.owner && !members.some((m) => m.user_id === config.owner) && <option value={config.owner}>{copy('ownerGone')}</option>}
          </select>
        </label>
        {!!agents.data?.length && (
          <fieldset className="space-y-1">
            <legend className="mb-1 text-sm font-medium">{copy('assignedAgents')}</legend>
            {agents.data.map((a) => (
              <label key={a.id} className="flex min-h-10 items-center gap-3 text-sm">
                <Checkbox
                  checked={config.agent_ids.includes(a.id)}
                  onCheckedChange={(on) => onChange({ ...config, agent_ids: on === true ? [...config.agent_ids, a.id] : config.agent_ids.filter((id) => id !== a.id) })}
                />
                <span className="min-w-0 flex-1 break-words">{a.client_name}</span>
                <span className="text-xs text-muted-foreground">{a.api_key_name}</span>
              </label>
            ))}
          </fieldset>
        )}
        <Textarea aria-label={copy('brief')} placeholder={copy('brief')} rows={3} maxLength={8000} value={config.brief} onChange={(e) => onChange({ ...config, brief: e.target.value })} />
      </div>
    </Disclosure>
  );
}
