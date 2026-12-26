import { useTranslation } from 'react-i18next';
import { Share2 } from 'lucide-react';
import { planLinkClose, planLinkOpen, type PlanLink } from '@/api/planPage';
import { Switch } from '@/components/ui';
import { PageLinkButton } from './PageLink';

const COPY = {
  tr: {
    open: 'Planı paylaş', title: 'Plan bağlantısı', body: 'Açan herkes gelecek paylaşımları görür. Hesap gerekmez.',
    link: 'Bağlantı', whatsapp: 'WhatsApp ile gönder', message: 'Paylaşım planımız burada:', renew: 'Yenile', close: 'Bağlantıyı kapat', closed: 'Bağlantı kapalı', reopen: 'Yeni bağlantı aç',
    answer: 'Onay verebilsin',
  },
  en: {
    open: 'Share the plan', title: 'Plan link', body: 'Anyone who opens it sees the coming posts. No account needed.',
    link: 'Link', whatsapp: 'Send on WhatsApp', message: 'Our posting plan is here:', renew: 'Replace', close: 'Close the link', closed: 'The link is closed', reopen: 'Open a new link',
    answer: 'Let them approve',
  },
};

/** The one link to the plan page (`/plan/…`), and whether its holder may answer a waiting post. */
export function PlanLinkButton() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  return (
    <PageLinkButton<PlanLink>
      copy={copy}
      permission="social.manage"
      icon={<Share2 aria-hidden="true" className="h-4 w-4" />}
      ask={({ what, change }) => (what === 'close' ? planLinkClose() : planLinkOpen({ renew: what === 'renew', ...(change && { may_approve: change.may_approve }) }))}
    >
      {(link, change, pending) => (
        <label className="flex items-center justify-between gap-3 text-sm font-medium">
          {copy.answer}
          <Switch checked={link.may_approve} disabled={pending} onCheckedChange={(on) => change({ may_approve: on })} />
        </label>
      )}
    </PageLinkButton>
  );
}
