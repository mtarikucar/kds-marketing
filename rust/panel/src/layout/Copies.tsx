import { useState } from 'react';
import { useInfiniteQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { Plus } from 'lucide-react';
import { listCopies, removeCopy, restoreCopy, saveCopy, type ModuleCopy } from '@/api/copies';
import { useSession } from '@/auth/useSession';
import { useStandIn } from '@/auth/useSwitchWorkspace';
import { Button, cn, ConfirmDialog, Dialog, DialogContent, DialogDescription, DialogTitle, Input } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDate } from '@/lib/format';
import { currentMembership, homeMembership } from '@/lib/roles';

/** How many installations the menu names; the rest are in the dialog. */
const SHOWN = 5;

/**
 * The installations of the module on the page, under its entry in the menu: the module itself, each
 * copy, and one more. Every one holds its own records, so choosing one moves this tab into it.
 */
export function Copies({ moduleId, name, path, onNavigate }: { moduleId: string; name: string; path: string; onNavigate?: () => void }) {
  const { t } = useTranslation();
  const me = useSession().data;
  const navigate = useNavigate();
  const home = homeMembership(me);
  const here = currentMembership(me);
  const manage = !!home?.permissions.includes('capabilities.manage');
  const query = useCopies(home?.workspace_id, moduleId);
  const [open, setOpen] = useState(false);
  // The page on the screen may not exist in the next one: each opens on the module's own page.
  const enter = useStandIn(() => { navigate(path); onNavigate?.(); });
  const read = (query.data?.pages ?? []).flatMap((p) => p.copies).filter((c) => !c.closed_at);
  if (!home || !here) return null;
  // The one this tab stands in is named, and the way back with it, also when the list is not read.
  const unread = here.copy_of && !read.some((c) => c.workspace_id === here.workspace_id);
  const live = unread ? [...read, { workspace_id: here.workspace_id, name: here.workspace_name }] : read;
  if (live.length === 0 && !(manage && query.data)) return null;
  const at = live.findIndex((c) => c.workspace_id === here.workspace_id);
  const shown = live.filter((_, i) => i < SHOWN || i === at);
  const row = (id: string, label: string) => (
    <li key={id}>
      <button type="button" aria-current={id === here.workspace_id ? 'true' : undefined} disabled={enter.isPending}
        onClick={() => { if (id !== here.workspace_id) enter.mutate(id); }}
        className={cn(ROW, id === here.workspace_id ? 'font-semibold text-foreground' : 'text-muted-foreground')}>{label}</button>
    </li>
  );
  const more = live.length > shown.length || query.hasNextPage;
  return <>
    <ul aria-label={t('copies.label', { name })} className="ms-4 border-s border-border ps-2">
      {live.length > 0 && row(home.workspace_id, t('copies.main'))}
      {shown.map((c) => row(c.workspace_id, c.name))}
      {(more || manage) && (
        <li><button type="button" onClick={() => setOpen(true)} className={cn(ROW, 'flex items-center gap-1.5 text-muted-foreground')}>
          {live.length === 0 && <Plus aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />}
          {t(live.length === 0 ? 'copies.add' : manage ? 'copies.manage' : 'copies.all')}
        </button></li>
      )}
    </ul>
    {open && <CopiesDialog home={home.workspace_id} moduleId={moduleId} name={name} manage={manage} enter={(id) => enter.mutate(id)} onClose={() => setOpen(false)} />}
  </>;
}

const ROW = 'min-h-11 w-full rounded-md px-2 py-1 text-start text-sm [overflow-wrap:anywhere] hover:bg-surface-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 md:min-h-7 touch:min-h-11';

const copiesKey = (home: string | undefined, moduleId: string) => ['module-copies', home, moduleId] as const;

function useCopies(home: string | undefined, moduleId: string) {
  return useInfiniteQuery({
    queryKey: copiesKey(home, moduleId),
    queryFn: ({ pageParam }) => listCopies(home!, moduleId, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next,
    enabled: !!home,
  });
}

/** Every installation: one more by its name, another name, taken away and put back. */
function CopiesDialog({ home, moduleId, name, manage, enter, onClose }: { home: string; moduleId: string; name: string; manage: boolean; enter: (id: string) => void; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const here = useSession().data?.current_workspace;
  const query = useCopies(home, moduleId);
  const copies = (query.data?.pages ?? []).flatMap((p) => p.copies);
  const [text, setText] = useState('');
  const [renaming, setRenaming] = useState<ModuleCopy | null>(null);
  const [removing, setRemoving] = useState<ModuleCopy | null>(null);
  const changed = () => client.invalidateQueries({ queryKey: copiesKey(home, moduleId) });
  const add = useMutation({
    mutationFn: () => saveCopy(home, moduleId, { name: text.trim() }),
    onSuccess: async (copy) => { await changed(); onClose(); enter(copy.workspace_id); },
  });
  const rename = useMutation({
    mutationFn: () => saveCopy(home, moduleId, { copy_id: renaming!.copy_id, name: renaming!.name.trim() }),
    onSuccess: async () => { await changed(); setRenaming(null); },
  });
  const remove = useMutation({
    mutationFn: (copy: ModuleCopy) => removeCopy(home, copy.copy_id),
    onSuccess: async (copy) => { await changed(); setRemoving(null); if (copy.workspace_id === here) enter(home); },
  });
  const restore = useMutation({ mutationFn: (copy: ModuleCopy) => restoreCopy(home, copy.copy_id), onSuccess: changed });
  const title = t('copies.label', { name });
  const failed = [add, rename, restore].find((m) => m.error != null)?.error;
  return <>
    <Dialog open={!removing} onOpenChange={(on) => { if (!on && !removing) onClose(); }}>
      <DialogContent className="max-h-[90dvh] max-w-md overflow-y-auto">
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{t('copies.apart')}</DialogDescription>
        {copies.length > 0 && (
          <ul className="divide-y divide-border">
            {copies.map((c) => (
              <li key={c.copy_id} className="flex min-h-11 items-center gap-2 py-1 text-sm">
                {renaming?.copy_id === c.copy_id ? (
                  <form className="flex flex-1 items-center gap-2" onSubmit={(e) => { e.preventDefault(); if (renaming.name.trim()) rename.mutate(); }}>
                    <Input autoFocus aria-label={t('copies.name')} maxLength={60} value={renaming.name} onChange={(e) => setRenaming({ ...renaming, name: e.target.value })} />
                    <Button type="submit" size="sm" loading={rename.isPending}>{t('copies.save')}</Button>
                  </form>
                ) : <>
                  <span className={cn('min-w-0 flex-1 [overflow-wrap:anywhere]', c.closed_at && 'text-muted-foreground')}>
                    {c.name}{c.kept_until && <span className="block text-xs">{t('copies.keptUntil', { date: formatDate(c.kept_until.slice(0, 10)) })}</span>}
                  </span>
                  {c.closed_at ? manage && <Button size="sm" variant="ghost" loading={restore.isPending && restore.variables?.copy_id === c.copy_id} onClick={() => restore.mutate(c)}>{t('copies.restore')}</Button> : <>
                    {c.workspace_id !== here && <Button size="sm" variant="ghost" aria-label={t('copies.openOne', { name: c.name })} onClick={() => { onClose(); enter(c.workspace_id); }}>{t('copies.open')}</Button>}
                    {manage && <Button size="sm" variant="ghost" aria-label={t('copies.renameOne', { name: c.name })} onClick={() => { rename.reset(); setRenaming(c); }}>{t('copies.rename')}</Button>}
                    {manage && <Button size="sm" variant="ghost" className="text-danger" aria-label={t('copies.removeOne', { name: c.name })} onClick={() => setRemoving(c)}>{t('copies.remove')}</Button>}
                  </>}
                </>}
              </li>
            ))}
          </ul>
        )}
        {query.hasNextPage && <Button size="sm" variant="ghost" loading={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>{t('copies.more')}</Button>}
        {manage && (
          <form className="flex items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (text.trim() && !add.isPending) add.mutate(); }}>
            <label className="flex flex-1 flex-col gap-1 text-sm font-medium">{t('copies.newName')}
              <Input maxLength={60} value={text} onChange={(e) => { setText(e.target.value); add.reset(); }} />
            </label>
            <Button type="submit" loading={add.isPending} disabled={!text.trim()}>{t('copies.create')}</Button>
          </form>
        )}
        {failed != null && <p role="alert" className="text-sm text-danger">{errorMessage(t, failed)}</p>}
      </DialogContent>
    </Dialog>
    {removing && (
      <ConfirmDialog open onOpenChange={(on) => { if (!on) setRemoving(null); }} tone="danger" loading={remove.isPending}
        title={t('copies.removeOne', { name: removing.name })}
        description={remove.error != null ? errorMessage(t, remove.error) : t('copies.removeText')}
        confirmLabel={t('copies.remove')} onConfirm={() => remove.mutate(removing)} />
    )}
  </>;
}
