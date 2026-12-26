import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Textarea } from '@/components/ui';
import { boardWords } from './words';

/** Why something is turned down: asked before it is, so whoever proposed it learns. */
export function ReasonDialog({ title, action, onClose, onSend }: { title: string; action: string; onClose: () => void; onSend: (reason: string) => void }) {
  const { i18n } = useTranslation();
  const w = boardWords(i18n.language);
  const [reason, setReason] = useState('');
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent aria-describedby={undefined}>
        <DialogHeader><DialogTitle>{title}</DialogTitle></DialogHeader>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (reason.trim()) { onSend(reason.trim()); onClose(); } }}>
          <label className="flex flex-col gap-1 text-sm font-medium">{w.why}
            <Textarea autoFocus rows={3} maxLength={300} value={reason} onChange={(e) => setReason(e.target.value)} className="font-normal" />
          </label>
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" disabled={!reason.trim()}>{action}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
