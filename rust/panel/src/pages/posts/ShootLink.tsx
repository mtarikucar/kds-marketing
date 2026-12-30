import { Smartphone } from 'lucide-react';
import { shootLinkClose, shootLinkOpen } from '@/api/shootPage';
import { PageLinkButton } from './PageLink';

const COPY = {
  open: 'Send to whoever films', title: 'Shoot link', body: 'Anyone who opens it sees what to shoot and sends it from their phone. No account needed.',
  link: 'Link', whatsapp: 'Send on WhatsApp', message: 'What to shoot is here, you can send it from your phone:', renew: 'Replace', close: 'Close the link', closed: 'The link is closed', reopen: 'Open a new link',
};

/** The one link to the shoot page (`/cek/…`). */
export function ShootLinkButton() {
  return (
    <PageLinkButton
      copy={COPY}
      permission="materials.work"
      icon={<Smartphone aria-hidden="true" className="h-4 w-4" />}
      button={{ className: 'mt-2 w-full' }}
      ask={({ what }) => (what === 'close' ? shootLinkClose() : shootLinkOpen(what === 'renew'))}
    />
  );
}
