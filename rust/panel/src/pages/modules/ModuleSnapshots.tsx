import { useId, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Download, History, Undo2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { checkSnapshot, listSnapshots, putBack, readRecords, recordTables, takeSnapshot, type PutBackOut } from '@/api/snapshots';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, toast } from '@/components/ui';
import { formatDateTime, formatWhen } from '@/lib/format';
import { can } from '@/lib/roles';
import { saveFile } from '@/lib/save';

const SHOWN = 5;
const sum = (out: PutBackOut, of: 'added' | 'changed' | 'left') => out.tables.reduce((n, t) => n + t[of], 0);

/** What putting a state back does, or did: three numbers, and by name what stays as it is. */
function Outcome({ out }: { out: PutBackOut }) {
  const { t } = useTranslation();
  const left = sum(out, 'left');
  return <div role="status" className="space-y-4 text-sm">
    <dl className="grid grid-cols-3 gap-3 text-center">
      {(['added', 'changed', 'left'] as const).map(of => <div key={of} className="flex flex-col-reverse rounded-md border border-border p-3">
        <dt className="text-caption text-muted-foreground">{t(`snapshots.${of}`)}</dt>
        <dd className="text-xl font-semibold tabular-nums">{sum(out, of)}</dd>
      </div>)}
    </dl>
    {out.left.length > 0 && <ul className="max-h-48 divide-y divide-border overflow-y-auto">
      {out.left.map((l, i) => <li key={i} className="flex min-w-0 justify-between gap-3 py-1.5">
        <span className="min-w-0 truncate">{l.name || t(`snapshots.nameless.${l.table}`, l.table.split('_').join(' '))}</span>
        <span className="shrink-0 text-muted-foreground">{t(`snapshots.why.${l.why}`)}</span>
      </li>)}
      {left > out.left.length && <li className="py-1.5 text-muted-foreground">{t('snapshots.more', { n: left - out.left.length })}</li>}
    </ul>}
    {out.gone.length > 0 && <p className="text-muted-foreground">{t('snapshots.gone', { fields: out.gone.map(g => g.field.split('_').join(' ')).join(', ') })}</p>}
  </div>;
}

/** The states a module of Jeeta's is kept in: one is put back alone, after seeing what it would do. */
function Kept({ module }: { module: string }) {
  const { t } = useTranslation();
  const workspaceId = useSession().data?.current_workspace;
  const client = useQueryClient();
  const key = ['module-snapshots', workspaceId, module];
  const kept = useQuery({ queryKey: key, queryFn: () => listSnapshots(module), enabled: !!workspaceId });
  const [all, setAll] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const check = useQuery({ queryKey: ['module-snapshot', workspaceId, chosen], queryFn: () => checkSnapshot(chosen!), enabled: !!chosen, gcTime: 0, staleTime: 0 });
  const take = useMutation({ mutationFn: () => takeSnapshot(module), onSuccess: async () => { await client.invalidateQueries({ queryKey: key }); toast.success(t('snapshots.taken')); } });
  // Every screen that shows one of the module's records reads it again.
  const put = useMutation({ mutationFn: putBack, onSuccess: () => client.invalidateQueries({ predicate: q => q.queryKey[0] !== 'module-snapshot' }) });
  const open = (id: string) => { put.reset(); setChosen(id); };
  const done = put.data;
  const rows = kept.data?.snapshots ?? [];
  const nothing = kept.data && !kept.data.tables.some(x => x.how !== 'out');
  const moves = check.data ? sum(check.data, 'added') + sum(check.data, 'changed') : 0;
  return <QueryState query={kept}>
    {nothing ? <p className="text-sm text-muted-foreground">{t('snapshots.nothing')}</p> : <>
      {rows.length > 0 && <ul className="divide-y divide-border rounded-md border border-border">
        {(all ? rows : rows.slice(0, SHOWN)).map(s => <li key={s.id} className="flex min-w-0 items-center gap-3 px-3 py-2 text-sm">
          <History className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          <span className="min-w-0 flex-1"><span title={formatDateTime(s.taken_at)}>{formatWhen(s.taken_at)}</span><span className="text-muted-foreground"> · {t(`snapshots.cause.${s.cause}`)} · {t('snapshots.rows', { n: s.rows })}</span></span>
          <Button type="button" variant="ghost" size="sm" aria-label={t('snapshots.putBackOf', { when: formatWhen(s.taken_at) })} onClick={() => open(s.id)}>{t('snapshots.putBack')}</Button>
        </li>)}
      </ul>}
      <div className="mt-3 flex flex-wrap gap-2">
        <Button type="button" variant="outline" size="sm" loading={take.isPending} onClick={() => take.mutate()}>{t('snapshots.take')}</Button>
        {!all && rows.length > SHOWN && <Button type="button" variant="ghost" size="sm" onClick={() => setAll(true)}>{t('snapshots.all', { n: rows.length })}</Button>}
      </div>
      <ErrorCallout error={take.error} />
    </>}
    <Dialog open={!!chosen} onOpenChange={o => { if (!o && !put.isPending) setChosen(null); }}>
      <DialogContent className="max-w-lg" dismissible={!put.isPending}>
        <DialogHeader>
          <DialogTitle>{done ? t('snapshots.done') : t('snapshots.ask')}</DialogTitle>
          <DialogDescription>{formatDateTime((done ?? check.data)?.snapshot.taken_at)}</DialogDescription>
        </DialogHeader>
        {done ? <Outcome out={done} /> : <QueryState query={check}>{check.data && <Outcome out={check.data} />}</QueryState>}
        <ErrorCallout error={put.error} />
        <DialogFooter>
          {done?.undo && sum(done, 'added') > 0 && <span className="mr-auto self-center text-caption text-muted-foreground">{t('snapshots.stay', { n: sum(done, 'added') })}</span>}
          {done?.undo && <Button type="button" variant="outline" onClick={() => open(done.undo!)}><Undo2 className="h-4 w-4" aria-hidden="true" />{t('snapshots.undo')}</Button>}
          <Button type="button" variant={done ? 'primary' : 'ghost'} disabled={put.isPending} onClick={() => setChosen(null)}>{t(done ? 'snapshots.close' : 'snapshots.cancel')}</Button>
          {!done && <Button type="button" loading={put.isPending} disabled={!moves} onClick={() => put.mutate(chosen!)}>{t('snapshots.putBack')}</Button>}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </QueryState>;
}

/** One module's records on their own: earlier states, and all of them as a file. */
export function ModuleSnapshots({ module, builtin }: { module: string; builtin: boolean }) {
  const { t } = useTranslation();
  const heading = useId();
  const session = useSession().data;
  const download = useMutation({
    mutationFn: () => readRecords(module),
    onSuccess: records => saveFile(`${module}-records.json`, 'application/json', JSON.stringify({ module_id: module, taken_at: new Date().toISOString(), records }, null, 2)),
  });
  // A module of steps alone keeps no records of its own: nothing is offered there.
  const own = useQuery({ queryKey: ['module-records', session?.current_workspace, module], queryFn: () => recordTables(module), enabled: !builtin && can(session, 'team.manage'), retry: false });
  if (!can(session, 'team.manage') || !(builtin || own.data?.length)) return null;
  return <section aria-labelledby={heading} className="min-w-0">
    <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
      <h2 id={heading} className="text-base font-medium">{t('snapshots.title')}</h2>
      <Button type="button" variant="ghost" size="sm" loading={download.isPending} onClick={() => download.mutate()}><Download className="h-4 w-4" aria-hidden="true" />{t('snapshots.download')}</Button>
    </div>
    <ErrorCallout error={download.error} />
    {builtin && can(session, 'capabilities.manage') && <Kept module={module} />}
  </section>;
}
