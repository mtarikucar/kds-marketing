/**
 * Mail hosts whose server settings are known, so a mailbox connects with its address and
 * password alone. Each was checked against the host's own help pages (2026-12-15). Hosts that
 * mix implicit TLS and STARTTLS between IMAP and SMTP (iCloud) are not here: they go through
 * "Diğer". A host with `signIn` connects by signing in with its provider (Gmail, Outlook), and
 * Outlook only so: Microsoft no longer accepts a password over IMAP/SMTP.
 */
export interface MailHost {
  key: string;
  label: string;
  smtp_host: string;
  imap_host: string;
  /** The host takes an app password, not the account's own (2-step sign-in accounts). */
  appPassword?: boolean;
  /** Address domains that mean this host. */
  domains?: string[];
  /** The sign-in flow that connects this host's mailboxes (`/oauth/callback/<flow>`). */
  signIn?: MailSignIn;
  /** Signing in is the only way in: no password form. */
  signInOnly?: boolean;
}

/** The mailbox sign-in flows the server offers. */
export type MailSignIn = 'google_mail' | 'microsoft_mail';

export const MAIL_HOSTS: MailHost[] = [
  // support.titan.email "Configure Titan on other apps using IMAP/POP".
  { key: 'titan', label: 'Titan', smtp_host: 'smtp.titan.email', imap_host: 'imap.titan.email' },
  { key: 'gmail', label: 'Gmail', smtp_host: 'smtp.gmail.com', imap_host: 'imap.gmail.com', appPassword: true, domains: ['gmail.com', 'googlemail.com'], signIn: 'google_mail' },
  // learn.microsoft.com "POP, IMAP, and SMTP settings for Outlook.com" / Office 365: OAuth only.
  { key: 'outlook', label: 'Outlook', smtp_host: 'smtp.office365.com', imap_host: 'outlook.office365.com', domains: ['outlook.com', 'hotmail.com', 'live.com', 'msn.com', 'outlook.com.tr', 'hotmail.com.tr'], signIn: 'microsoft_mail', signInOnly: true },
  { key: 'yandex', label: 'Yandex', smtp_host: 'smtp.yandex.com', imap_host: 'imap.yandex.com', appPassword: true, domains: ['yandex.com', 'yandex.com.tr', 'yandex.ru', 'ya.ru'] },
  { key: 'zoho', label: 'Zoho', smtp_host: 'smtp.zoho.com', imap_host: 'imap.zoho.com', domains: ['zoho.com', 'zohomail.com'] },
  { key: 'godaddy', label: 'GoDaddy', smtp_host: 'smtpout.secureserver.net', imap_host: 'imap.secureserver.net' },
  { key: 'hostinger', label: 'Hostinger', smtp_host: 'smtp.hostinger.com', imap_host: 'imap.hostinger.com' },
];

/** The host an address's domain names, if a known one does. */
export function hostOfAddress(address: string): MailHost | null {
  const domain = address.trim().toLowerCase().split('@')[1] ?? '';
  return MAIL_HOSTS.find((h) => h.domains?.includes(domain)) ?? null;
}

/** The known host a saved mailbox's servers are, if any (Titan's EU servers count as Titan). */
export function hostOfServers(smtp: string | undefined, imap: string | undefined): MailHost | null {
  if (!smtp || !imap) return null;
  const exact = MAIL_HOSTS.find((h) => h.smtp_host === smtp && h.imap_host === imap);
  if (exact) return exact;
  return smtp.endsWith('.titan.email') && imap.endsWith('.titan.email') ? MAIL_HOSTS[0] : null;
}
