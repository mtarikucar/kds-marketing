import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { GENEL } from '@/api/content';
import * as m from '@/api/materials';
import { Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, toast, writeEach, type Choosing } from '@/components/ui';
import { controlClass } from '@/components/ui/control';
import { errorMessage } from '@/lib/errors';
import { FormField } from '../modules/FormField';
import { asksWho, useMaterialsMutation } from './MaterialsShared';

/** One category or one permission for every chosen file (`studio.material_bind`, `studio.material_permission`). */
export function ChangeFiles({ choosing, olays, onClose }: { choosing: Choosing<m.Material>; olays: m.Olay[]; onClose: () => void }) {
  const { t } = useTranslation();
  const [files] = useState(choosing.chosen);
  const [category, setCategory] = useState('');
  const [permission, setPermission] = useState<m.SharePermission | ''>('');
  const change = useMaterialsMutation(
    async () => {
      const filed = new Set<string>();
      const { failed } = await writeEach(files, async (file) => {
        let revision = file.revision;
        if (category) {
          revision = (await m.materialBind(file.id, revision, category === GENEL ? { kind: 'genel' } : { kind: 'olay', olay_id: category })).revision;
          filed.add(file.id);
        }
        if (permission && !asksWho(file, permission)) await m.materialPermission(file.id, revision, permission);
      });
      return { filed, failed };
    },
    ({ filed, failed }) => {
      const failedIds = new Set(failed.map((f) => f.row.id));
      const asked = files.filter((f) => asksWho(f, permission) && !failedIds.has(f.id));
      const left = [...failedIds, ...asked.map((f) => f.id)];
      const done = files.length - left.length;
      const halfway = left.filter((id) => filed.has(id)).length;
      const untouched = [...failedIds].filter((id) => !filed.has(id)).length;
      if (done) toast.success(t('postsPage.files.changed', { count: done }));
      if (halfway) toast.warning(t('postsPage.files.onlyFiled', { count: halfway }));
      if (asked.length) toast.warning(t('postsPage.files.askWho', { count: asked.length }));
      if (failed.length) toast.error([untouched > 0 && t('postsPage.files.notChanged', { count: untouched }), errorMessage(t, failed[0].error)].filter(Boolean).join(' '));
      // What is left to do stays chosen.
      choosing.keep(left);
      onClose();
    },
  );
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !change.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined}>
        <DialogHeader><DialogTitle>{t('postsPage.files.changeTitle', { count: files.length })}</DialogTitle></DialogHeader>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (!change.isPending && (category || permission)) change.mutate(undefined); }}>
          <FormField label={t('postsPage.files.category')} htmlFor="change-category">
            <select id="change-category" className={controlClass} value={category} onChange={(e) => setCategory(e.target.value)}>
              <option value="">{t('postsPage.files.keepAsIs')}</option>
              <option value={GENEL}>{t('postsPage.panel.genel')}</option>
              {olays.map((o) => <option key={o.id} value={o.id}>{o.title}</option>)}
            </select>
          </FormField>
          <FormField label={t('materials.editor.permission')} htmlFor="change-permission">
            <select id="change-permission" className={controlClass} value={permission} onChange={(e) => setPermission(e.target.value as m.SharePermission | '')}>
              <option value="">{t('postsPage.files.keepAsIs')}</option>
              {m.SHARE_PERMISSIONS.map((p) => <option key={p} value={p}>{t(`materials.share.${p}`)}</option>)}
            </select>
          </FormField>
          <DialogFooter>
            <Button type="button" variant="ghost" disabled={change.isPending} onClick={onClose}>{t('common.cancel')}</Button>
            <Button type="submit" loading={change.isPending} disabled={!category && !permission}>{t('common.save')}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
