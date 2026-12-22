import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Badge, Sheet, SheetContent, SheetHeader, SheetTitle, cn, toast } from '@/components/ui';
import { formatDate } from '@/lib/format';
import { RELEASE, openedVersion, rememberOpened, takeAnnouncement } from '@/lib/release';

const TOAST_ID = 'release';

/**
 * The state of the version line, held once by the shell: the menu is drawn twice (side menu and
 * phone drawer) but a new version is announced once, and its news open over either. Announced only
 * once the person is known: before that the shell may only be on its way to the sign-in page.
 */
export function useReleaseNews(signedIn: boolean) {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  // What was opened before this visit marks the new entries while the list is open.
  const [opened, setOpened] = useState(openedVersion);
  const show = () => {
    if (RELEASE) rememberOpened(RELEASE.version);
    // The announcement would lie over the list it announces.
    toast.dismiss(TOAST_ID);
    setOpen(true);
  };
  const onOpenChange = (next: boolean) => {
    setOpen(next);
    if (!next) setOpened(openedVersion());
  };
  useEffect(() => {
    if (!signedIn || !RELEASE || !takeAnnouncement(RELEASE)) return;
    const newest = RELEASE.notes[0];
    toast(t('release.arrived', { version: RELEASE.version }), {
      id: TOAST_ID,
      description: newest[i18n.language.startsWith('tr') ? 'tr' : 'en'].title,
      duration: 12_000,
      action: { label: t('release.news'), onClick: show },
    });
    // Only on signing in: a language change must not announce it again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [signedIn]);
  return { open, opened, show, onOpenChange, unseen: !!RELEASE && !open && opened !== RELEASE.version };
}

type News = ReturnType<typeof useReleaseNews>;

/** "Sürüm 1458" at the foot of the menu, with a dot until that version's news were opened. */
export function ReleaseLine({ news, collapsed = false, onOpen }: { news: News; collapsed?: boolean; onOpen?: () => void }) {
  const { t } = useTranslation();
  if (!RELEASE) return null;
  const label = t('release.version', { version: RELEASE.version });
  return (
    <button type="button" onClick={() => { onOpen?.(); news.show(); }} title={t('release.news')}
      aria-label={news.unseen ? t('release.versionNew', { version: RELEASE.version }) : label}
      className={cn(
        'flex min-h-11 w-full shrink-0 items-center gap-2 border-t border-border text-xs tabular-nums text-muted-foreground transition-colors hover:text-foreground md:min-h-9',
        'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring',
        collapsed ? 'justify-center px-0' : 'px-6',
      )}>
      {collapsed ? RELEASE.version : label}
      {news.unseen && <span aria-hidden="true" data-testid="release-dot" className="h-2 w-2 shrink-0 rounded-full bg-brand-accent" />}
    </button>
  );
}

/** What each version brought, newest first; a version with no note of its own says so in a line. */
export function ReleaseNews({ news }: { news: News }) {
  const { t, i18n } = useTranslation();
  if (!RELEASE) return null;
  const language = i18n.language.startsWith('tr') ? 'tr' : 'en';
  const { version, date, notes } = RELEASE;
  const entries = notes.map((note) => ({ version: note.version, date: note.date, ...note[language] }));
  if (notes[0]?.version !== version) entries.unshift({ version, date, title: t('release.small'), body: '' });
  return (
    <Sheet open={news.open} onOpenChange={news.onOpenChange}>
      <SheetContent side="right" aria-describedby={undefined}>
        <SheetHeader><SheetTitle>{t('release.news')}</SheetTitle></SheetHeader>
        <ol className="flex flex-col divide-y divide-border">
          {entries.map((entry) => (
            <li key={`${entry.version} ${entry.title}`} className="space-y-1 py-4 first:pt-0">
              <p className="flex items-center gap-2 text-xs tabular-nums text-muted-foreground">
                {t('release.version', { version: entry.version })} · {formatDate(entry.date, i18n.language)}
                {news.opened !== null && entry.version > news.opened && <Badge tone="info">{t('release.new')}</Badge>}
              </p>
              <h3 className="text-sm font-medium text-foreground">{entry.title}</h3>
              {entry.body && <p className="text-sm text-muted-foreground">{entry.body}</p>}
            </li>
          ))}
        </ol>
      </SheetContent>
    </Sheet>
  );
}
