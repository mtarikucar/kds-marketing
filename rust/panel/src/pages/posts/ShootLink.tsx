import { useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { MessageCircle, Smartphone } from 'lucide-react';
import { shootLinkClose, shootLinkOpen } from '@/api/shootPage';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { Button, Dialog, DialogContent, DialogDescription, DialogTitle, Skeleton } from '@/components/ui';
import { can } from '@/lib/roles';
import { StudioError } from '../StudioShared';

const COPY = {
  tr: {
    open: 'Çekecek kişiye gönder', title: 'Çekim bağlantısı', body: 'Açan herkes çekilecekleri görür ve telefonundan gönderir. Hesap gerekmez.',
    link: 'Bağlantı', whatsapp: 'WhatsApp ile gönder', message: 'Çekilecekler burada, telefondan gönderebilirsin:', renew: 'Yenile', close: 'Bağlantıyı kapat', closed: 'Bağlantı kapalı', reopen: 'Yeni bağlantı aç',
  },
  en: {
    open: 'Send to whoever films', title: 'Shoot link', body: 'Anyone who opens it sees what to shoot and sends it from their phone. No account needed.',
    link: 'Link', whatsapp: 'Send on WhatsApp', message: 'What to shoot is here, you can send it from your phone:', renew: 'Replace', close: 'Close the link', closed: 'The link is closed', reopen: 'Open a new link',
  },
};

/** The one link to the shoot page (`/cek/…`): opened when asked for, copied or sent on. */
export function ShootLinkButton() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const session = useSession();
  const [shown, setShown] = useState(false);
  const link = useMutation({ mutationFn: (what: 'open' | 'renew' | 'close') => (what === 'close' ? shootLinkClose() : shootLinkOpen(what === 'renew')) });
  const role = session.data?.memberships.find((m) => m.workspace_id === session.data?.current_workspace)?.role_key;
  // An owner's or a manager's to give away (`human_approver`).
  if (!can(session.data, 'materials.work') || (role !== 'owner' && role !== 'manager')) return null;
  const url = link.data?.path ? `${window.location.origin}${link.data.path}` : null;
  return (
    <>
      <Button size="sm" variant="outline" className="mt-2 w-full" onClick={() => { setShown(true); link.mutate('open'); }}>
        <Smartphone aria-hidden="true" className="h-4 w-4" />{copy.open}
      </Button>
      <Dialog open={shown} onOpenChange={setShown}>
        <DialogContent className="max-w-md">
          <DialogTitle>{copy.title}</DialogTitle>
          <DialogDescription>{copy.body}</DialogDescription>
          <StudioError error={link.error} />
          {link.isPending && !link.data ? <Skeleton className="h-10 w-full" /> : url ? (
            <>
              <CopyField label={copy.link} value={url} />
              <Button asChild>
                <a href={`https://wa.me/?text=${encodeURIComponent(`${copy.message} ${url}`)}`} target="_blank" rel="noreferrer"><MessageCircle aria-hidden="true" className="h-4 w-4" />{copy.whatsapp}</a>
              </Button>
              <div className="flex justify-between">
                <Button size="sm" variant="ghost" className="text-danger" disabled={link.isPending} onClick={() => link.mutate('close')}>{copy.close}</Button>
                <Button size="sm" variant="ghost" disabled={link.isPending} onClick={() => link.mutate('renew')}>{copy.renew}</Button>
              </div>
            </>
          ) : link.data && (
            <div className="flex items-center justify-between gap-3 text-sm text-muted-foreground">{copy.closed}<Button size="sm" variant="outline" loading={link.isPending} onClick={() => link.mutate('open')}>{copy.reopen}</Button></div>
          )}
        </DialogContent>
      </Dialog>
    </>
  );
}
