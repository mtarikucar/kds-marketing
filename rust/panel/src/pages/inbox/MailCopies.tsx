import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ReplyAll } from 'lucide-react';
import type { InboxMessage } from '@/api/types';
import { Button, Input } from '@/components/ui';

/** The copy fields of an email reply as typed. */
export type CopyText = { cc: string; bcc: string };
export const NO_COPIES: CopyText = { cc: '', bcc: '' };

/** The addresses in what was typed or in an address header, names and separators left out. */
export const addressesIn = (value: string): string[] => value.match(/[^\s<>,;:"]+@[^\s<>,;:"]+/g) ?? [];

/**
 * Who else an email received was addressed to, to answer everyone: its CC, and its To when it
 * names several. The mailbox's own address may be among them; the server leaves it out.
 */
export function othersOn(mail: InboxMessage['mail']): string[] {
  const to = addressesIn(mail?.to ?? '');
  return [...new Set([...(to.length > 1 ? to : []), ...addressesIn(mail?.cc ?? '')])];
}

/** The people an email was copied to, under who wrote it. */
export function MailCopyLine({ mail }: { mail: InboxMessage['mail'] }) {
  const { t } = useTranslation();
  const lines = (['cc', 'bcc'] as const).filter((field) => mail?.[field]);
  if (!lines.length) return null;
  return (
    <div className="text-xs text-muted-foreground [overflow-wrap:anywhere]">
      {lines.map((field) => (
        <p key={field}>
          {t(`inbox.copies.${field}`)}: {mail?.[field]}
        </p>
      ))}
    </div>
  );
}

/** The CC and BCC of an email reply, each shown once asked for; `everyone` fills CC in one tap. */
export function MailCopyFields({
  value,
  onChange,
  everyone,
}: {
  value: CopyText;
  onChange: (next: CopyText) => void;
  everyone: string[];
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState({ cc: false, bcc: false });
  const shown = { cc: open.cc || !!value.cc, bcc: open.bcc || !!value.bcc };
  return (
    <>
      {(!shown.cc || !shown.bcc) && (
        <div className="flex flex-wrap gap-1">
          {(['cc', 'bcc'] as const)
            .filter((field) => !shown[field])
            .map((field) => (
              <Button key={field} type="button" size="sm" variant="ghost" onClick={() => setOpen((o) => ({ ...o, [field]: true }))}>
                {t(`inbox.copies.${field}`)}
              </Button>
            ))}
          {everyone.length > 0 && !value.cc && (
            <Button type="button" size="sm" variant="ghost" onClick={() => onChange({ ...value, cc: everyone.join(', ') })}>
              <ReplyAll className="h-4 w-4" aria-hidden="true" />
              {t('inbox.copies.everyone')}
            </Button>
          )}
        </div>
      )}
      {(['cc', 'bcc'] as const)
        .filter((field) => shown[field])
        .map((field) => (
          <Input
            key={field}
            aria-label={t(`inbox.copies.${field}`)}
            placeholder={t(`inbox.copies.${field}`)}
            value={value[field]}
            onChange={(e) => onChange({ ...value, [field]: e.target.value })}
            inputMode="email"
            autoComplete="off"
          />
        ))}
    </>
  );
}
