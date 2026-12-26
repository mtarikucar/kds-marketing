import { useEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { Camera, Check, Link2Off, PartyPopper } from 'lucide-react';
import { isApiError } from '@/api/client';
import { abandonUpload } from '@/api/fileStream';
import { shootFilesRoute, shootPage, shootSend, type ShootPageItem } from '@/api/shootPage';
import { Button, Callout, LanguageSwitcher, Progress, Skeleton } from '@/components/ui';
import { fileAccepted, SHOOT_LIMITS, streamFile } from './content/uploads';
import { uploadErrorText } from './posts/studio/words';
import { formatName } from './posts/words';

const COPY = {
  tr: {
    title: 'Çekilecekler', opening: 'İlk 3 saniye:', pick: 'Çek ya da seç', more: 'Bir tane daha ekle', cancel: 'Vazgeç', sending: 'Gönderiliyor', sent: (n: number) => `${n} dosya ulaştı`,
    none: 'Şu an çekilecek bir şey yok', gone: 'Bu bağlantı artık açık değil', goneNext: 'Yenisini sana gönderen kişiden iste.', retry: 'Yeniden dene',
    failed: 'Gönderilemedi. İnternetini kontrol edip yeniden dene.', type: 'Yalnızca fotoğraf ve video gönderilebilir (en çok 200 MB).', many: 'Bunun için yeterince dosya geldi.', answered: 'Bu çekim tamamlandı.',
    by: (d: string) => `En geç ${d}`,
    use: (b: string) => `Gönderdiklerin ${b} hesaplarında paylaşılabilir.`,
  },
  en: {
    title: 'To shoot', opening: 'First 3 seconds:', pick: 'Film or choose', more: 'Add another', cancel: 'Cancel', sending: 'Sending', sent: (n: number) => (n === 1 ? '1 file arrived' : `${n} files arrived`),
    none: 'Nothing to shoot right now', gone: 'This link is no longer open', goneNext: 'Ask whoever sent it for a new one.', retry: 'Try again',
    failed: 'It could not be sent. Check your connection and try again.', type: 'Only photos and videos can be sent (200 MB at most).', many: 'Enough files have arrived for this one.', answered: 'This shoot is done.',
    by: (d: string) => `By ${d}`,
    use: (b: string) => `What you send may be posted on ${b}'s accounts.`,
  },
};
type Copy = typeof COPY.tr;

/** The last day to film; today once that has gone by. */
const filmBy = (by: string) => new Date(Math.max(new Date(`${by}T12:00:00`).getTime(), Date.now()));

/** Why files could not go, in the words of whoever films. */
function refusal(copy: Copy, err: unknown, t: ReturnType<typeof useTranslation>['t']): string {
  if (err instanceof Error && err.message === 'no_accepted_file') return copy.type;
  const reason = isApiError(err) ? String(err.details.reason ?? '') : '';
  if (reason === 'too_many_files') return copy.many;
  if (reason === 'already_resolved' || (isApiError(err) && (err.status === 404 || err.status === 409))) return copy.answered;
  return uploadErrorText(t, err) ?? copy.failed;
}

function Item({ token, item, copy }: { token: string; item: ShootPageItem; copy: Copy }) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const input = useRef<HTMLInputElement>(null);
  const stop = useRef<AbortController | null>(null);
  const [percent, setPercent] = useState(0);
  const send = useMutation({
    mutationFn: async (files: File[]) => {
      const fit = files.filter((f) => fileAccepted(f, SHOOT_LIMITS)).slice(0, 10);
      if (!fit.length) throw new Error('no_accepted_file');
      const total = fit.reduce((sum, f) => sum + f.size, 0);
      const aborter = new AbortController();
      stop.current = aborter;
      setPercent(0);
      const ids: string[] = [];
      let done = 0;
      try {
        for (const file of fit) {
          const before = done;
          ids.push(await streamFile(file, { route: shootFilesRoute(token), signal: aborter.signal, onProgress: (held) => setPercent(Math.floor(((before + held) / total) * 100)) }));
          done += file.size;
        }
      } catch (err) {
        if (aborter.signal.aborted) {
          for (const f of fit) abandonUpload(f, shootFilesRoute(token));
          return null;
        }
        throw err;
      }
      return shootSend(token, item.id, ids);
    },
    onSuccess: (page) => { if (page) client.setQueryData(['shoot-page', token], page); },
  });
  const when = item.by ? copy.by(filmBy(item.by).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long', weekday: 'long' })) : '';
  const line = [when, formatName(t, item.format), item.person].filter(Boolean).join(' · ');
  return (
    <li className="rounded-2xl border border-border bg-surface p-5">
      {line && <p className="text-sm font-medium text-muted-foreground">{line}</p>}
      <h2 className="mt-1 whitespace-pre-line text-lg font-semibold leading-snug [overflow-wrap:anywhere]">{item.text}</h2>
      {item.title && item.title !== item.text && <p className="mt-1 text-sm text-muted-foreground [overflow-wrap:anywhere]">{item.title}</p>}
      {item.hook && <p className="mt-3 rounded-lg bg-surface-muted px-3 py-2 text-sm [overflow-wrap:anywhere]"><span className="font-semibold">{copy.opening}</span> {item.hook}</p>}
      {item.files > 0 && <p role="status" className="mt-3 inline-flex items-center gap-1.5 rounded-full bg-success-subtle px-3 py-1 text-sm font-medium text-success"><Check aria-hidden="true" className="h-4 w-4" />{copy.sent(item.files)}</p>}
      {send.error && <Callout tone="danger" className="mt-3">{refusal(copy, send.error, t)}</Callout>}
      {send.isPending ? (
        <div className="mt-4 flex items-center gap-3">
          <Progress value={percent} aria-label={copy.sending} className="h-3" />
          <span className="w-10 text-right text-sm tabular-nums">%{percent}</span>
          <Button size="sm" variant="ghost" onClick={() => stop.current?.abort()}>{copy.cancel}</Button>
        </div>
      ) : (
        <Button size="lg" variant={item.files ? 'outline' : 'primary'} className="mt-4 w-full" onClick={() => input.current?.click()}><Camera aria-hidden="true" className="h-5 w-5" />{item.files ? copy.more : copy.pick}</Button>
      )}
      <input
        ref={input} type="file" multiple accept={Object.keys(SHOOT_LIMITS).join(',')} className="sr-only" tabIndex={-1} aria-label={`${copy.pick}: ${item.text}`}
        onChange={(e) => {
          const files = Array.from(e.target.files ?? []);
          e.target.value = '';
          if (files.length) send.mutate(files);
        }}
      />
    </li>
  );
}

function Notice({ icon: Icon, title, body, children }: { icon: typeof Check; title: string; body?: string; children?: React.ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-2 py-20 text-center">
      <Icon aria-hidden="true" className="h-10 w-10 text-muted-foreground" />
      <h1 className="text-xl font-semibold">{title}</h1>
      {body && <p className="text-muted-foreground">{body}</p>}
      {children}
    </div>
  );
}

/**
 * `/cek/:token`: what has to be shot, for whoever the owner sent the link to, on their phone and
 * with no account. Each item takes videos and photos straight from the camera or the gallery.
 */
export function ShootPage() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const { token = '' } = useParams();
  const page = useQuery({ queryKey: ['shoot-page', token], queryFn: () => shootPage(token), retry: false, refetchOnWindowFocus: true });
  const business = page.data?.business;
  useEffect(() => {
    if (business) document.title = `${copy.title} · ${business}`;
  }, [business, copy.title]);
  const gone = isApiError(page.error) && page.error.status < 500 && page.error.status !== 0;
  return (
    <div className="min-h-screen bg-background">
      <main id="main-content" className="mx-auto w-full max-w-lg px-4 pb-16 pt-5">
        <div className="flex items-center justify-between gap-3"><p className="font-semibold [overflow-wrap:anywhere]">{business}</p><LanguageSwitcher /></div>
        {page.isPending ? <Skeleton className="mt-8 h-40 w-full" />
          : gone ? <Notice icon={Link2Off} title={copy.gone} body={copy.goneNext} />
            : !page.data ? <Notice icon={Link2Off} title={copy.failed}><Button variant="outline" onClick={() => void page.refetch()}>{copy.retry}</Button></Notice>
              : page.data.items.length === 0 ? <Notice icon={PartyPopper} title={copy.none} />
                : (
                  <>
                    <h1 className="mt-6 text-3xl font-semibold tracking-tight">{copy.title}</h1>
                    <ul className="mt-4 flex flex-col gap-4">{page.data.items.map((i) => <Item key={i.id} token={token} item={i} copy={copy} />)}</ul>
                    <p className="mt-6 text-center text-xs text-muted-foreground">{copy.use(page.data.business)}</p>
                  </>
                )}
      </main>
    </div>
  );
}
