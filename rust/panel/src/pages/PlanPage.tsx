import { useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { CalendarDays, Check, Clock, Link2Off, PencilLine } from 'lucide-react';
import { isApiError } from '@/api/client';
import { planApprove, planChange, planPage, planPost, type PlanPage as Page, type PlanPageItem } from '@/api/planPage';
import { Button, Callout, cn, Dialog, DialogContent, DialogDescription, DialogTitle, LanguageSwitcher, Skeleton, Textarea } from '@/components/ui';
import { aboutSlides, SlidePicker } from './posts/SlidePicker';
import { formatName } from './posts/words';

const COPY = {
  tr: {
    title: 'Paylaşım planı', none: 'Şu an planda paylaşım yok', gone: 'Bu bağlantı artık açık değil', goneNext: 'Yenisini sana gönderen kişiden iste.', failed: 'Açılamadı', retry: 'Yeniden dene',
    waitingList: 'Onayını bekliyor', state: { planned: 'Planlandı', ready: 'Hazır', waiting: 'Onay bekliyor' }, until: (d: string) => `En geç ${d}`,
    approve: 'Onayla', change: 'Değişiklik iste', what: 'Ne değişsin?', slide: 'Görsel', send: 'Gönder', back: 'Vazgeç', changed: 'Bu paylaşım az önce değişti. Yeniden aç.', refused: 'Gönderilemedi. Yeniden dene.',
  },
  en: {
    title: 'Posting plan', none: 'No posts are planned right now', gone: 'This link is no longer open', goneNext: 'Ask whoever sent it for a new one.', failed: 'It could not be opened', retry: 'Try again',
    waitingList: 'Waiting for your approval', state: { planned: 'Planned', ready: 'Ready', waiting: 'Waiting for approval' }, until: (d: string) => `By ${d}`,
    approve: 'Approve', change: 'Ask for a change', what: 'What should change?', slide: 'Image', send: 'Send', back: 'Cancel', changed: 'This post has just changed. Open it again.', refused: 'It could not be sent. Try again.',
  },
};
type Copy = typeof COPY.tr;

const LOOK = { planned: { icon: CalendarDays, tone: 'text-muted-foreground' }, ready: { icon: Check, tone: 'text-success' }, waiting: { icon: Clock, tone: 'text-warning' } };

function useWhen() {
  const { i18n } = useTranslation();
  return {
    day: (day: string) => new Date(`${day}T12:00:00`).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long', weekday: 'long' }),
    time: (at: string) => new Date(at).toLocaleTimeString(i18n.language, { hour: '2-digit', minute: '2-digit' }),
  };
}

function ItemCard({ item, copy, onOpen }: { item: PlanPageItem; copy: Copy; onOpen: () => void }) {
  const { t } = useTranslation();
  const when = useWhen();
  const look = LOOK[item.state];
  const line = [item.at && when.time(item.at), item.channel, formatName(t, item.format)].filter(Boolean).join(' · ');
  const body = (
    <>
      {item.cover_url && <img src={item.cover_url} alt="" loading="lazy" className="h-20 w-20 shrink-0 rounded-lg object-cover" onError={(e) => { e.currentTarget.hidden = true; }} />}
      <span className="min-w-0 flex-1">
        <span className="line-clamp-3 font-medium leading-snug [overflow-wrap:anywhere]">{item.title}</span>
        {line && <span className="mt-1 block text-sm text-muted-foreground">{line}</span>}
        <span className={cn('mt-1 inline-flex items-center gap-1 text-sm font-medium', look.tone)}><look.icon aria-hidden="true" className="h-4 w-4" />{copy.state[item.state]}</span>
      </span>
    </>
  );
  const box = 'flex w-full gap-3 rounded-2xl border p-3 text-left';
  return item.row_id
    ? <button type="button" onClick={onOpen} className={cn(box, 'bg-surface hover:border-border-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', item.state === 'waiting' ? 'border-warning/60' : 'border-border')}>{body}</button>
    : <div className={cn(box, 'border-dashed border-border')}>{body}</div>;
}

function PostView({ token, row, copy, onClose }: { token: string; row: string; copy: Copy; onClose: () => void }) {
  const { t } = useTranslation();
  const when = useWhen();
  const client = useQueryClient();
  const post = useQuery({ queryKey: ['plan-post', token, row], queryFn: () => planPost(token, row), retry: false, gcTime: 0 });
  const [asking, setAsking] = useState(false);
  const [note, setNote] = useState('');
  const [slides, setSlides] = useState<number[]>([]);
  const done = (page: Page) => { client.setQueryData(['plan-page', token], page); onClose(); };
  const answer = useMutation({
    mutationFn: (words: string | null) => (words === null ? planApprove(token, row, post.data!.revision!) : planChange(token, row, post.data!.revision!, words)),
    onSuccess: done,
  });
  const p = post.data;
  const stale = isApiError(answer.error) && (answer.error.status === 409 || answer.error.status === 404);
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-h-[92dvh] max-w-lg overflow-y-auto">
        <DialogTitle>{p ? when.day(p.item.day) : copy.title}</DialogTitle>
        <DialogDescription>{p ? [p.item.at && (p.item.state === 'waiting' ? copy.until(when.time(p.item.at)) : when.time(p.item.at)), p.item.channel, formatName(t, p.item.format)].filter(Boolean).join(' · ') : ''}</DialogDescription>
        {post.isPending ? <Skeleton className="aspect-square w-full" /> : !p ? <Callout tone="danger">{copy.changed}</Callout> : (
          <>
            {p.media.length > 0 && (
              <ul className="-mx-1 flex snap-x snap-mandatory gap-2 overflow-x-auto px-1">
                {p.media.map((m, i) => (
                  <li key={m.url} className={cn('shrink-0 snap-center', p.media.length > 1 ? 'w-[85%]' : 'w-full')}>
                    {m.mime.startsWith('video/') ? <video src={m.url} controls playsInline className="max-h-[60dvh] w-full rounded-lg bg-black" /> : <img src={m.url} alt={`${i + 1}/${p.media.length}`} className="max-h-[60dvh] w-full rounded-lg object-contain" />}
                  </li>
                ))}
              </ul>
            )}
            <p className="whitespace-pre-line text-[0.9375rem] leading-relaxed [overflow-wrap:anywhere]">{p.text}</p>
            {answer.error && <Callout tone="danger">{stale ? copy.changed : copy.refused}</Callout>}
            {p.revision !== null && (asking ? (
              <div className="flex flex-col gap-2">
                <SlidePicker slides={p.media.map((m) => ({ url: m.url, video: m.mime.startsWith('video/') }))} picked={slides} onPick={setSlides} />
                <Textarea aria-label={copy.what} placeholder={copy.what} value={note} maxLength={950} rows={3} autoFocus onChange={(e) => setNote(e.target.value)} />
                <div className="flex gap-2">
                  <Button className="flex-1" disabled={!note.trim()} loading={answer.isPending} onClick={() => answer.mutate(aboutSlides(note.trim(), slides, copy.slide))}>{copy.send}</Button>
                  <Button variant="ghost" onClick={() => setAsking(false)}>{copy.back}</Button>
                </div>
              </div>
            ) : (
              <div className="flex gap-2">
                {p.item.state === 'waiting' && <Button size="lg" className="flex-1" loading={answer.isPending} onClick={() => answer.mutate(null)}><Check aria-hidden="true" className="h-5 w-5" />{copy.approve}</Button>}
                {p.can_ask_change && <Button size="lg" variant="outline" className="flex-1" disabled={answer.isPending} onClick={() => setAsking(true)}><PencilLine aria-hidden="true" className="h-5 w-5" />{copy.change}</Button>}
              </div>
            ))}
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

/**
 * `/plan/:token`: the coming posts for whoever the owner sent the link to, with no account; what
 * waits for their answer comes first.
 */
export function PlanPage() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const when = useWhen();
  const { token = '' } = useParams();
  const page = useQuery({ queryKey: ['plan-page', token], queryFn: () => planPage(token), retry: false, refetchOnWindowFocus: true });
  const [open, setOpen] = useState<string | null>(null);
  const business = page.data?.business;
  useEffect(() => {
    if (business) document.title = `${copy.title} · ${business}`;
  }, [business, copy.title]);
  const gone = isApiError(page.error) && page.error.status < 500 && page.error.status !== 0;
  const items = page.data?.items ?? [];
  const waiting = page.data?.may_approve ? items.filter((i) => i.state === 'waiting') : [];
  const groups: { title: string; items: PlanPageItem[] }[] = waiting.length ? [{ title: copy.waitingList, items: waiting }] : [];
  for (const i of items) {
    if (waiting.includes(i)) continue;
    const title = when.day(i.day);
    const last = groups[groups.length - 1];
    if (last?.title === title) last.items.push(i);
    else groups.push({ title, items: [i] });
  }
  const notice = (title: string, body?: string, again?: boolean) => (
    <div className="flex flex-col items-center gap-2 py-20 text-center">
      {gone || again ? <Link2Off aria-hidden="true" className="h-10 w-10 text-muted-foreground" /> : <CalendarDays aria-hidden="true" className="h-10 w-10 text-muted-foreground" />}
      <h1 className="text-xl font-semibold">{title}</h1>
      {body && <p className="text-muted-foreground">{body}</p>}
      {again && <Button variant="outline" onClick={() => void page.refetch()}>{copy.retry}</Button>}
    </div>
  );
  return (
    <div className="min-h-screen bg-background">
      <main id="main-content" className="mx-auto w-full max-w-lg px-4 pb-16 pt-5">
        <div className="flex items-center justify-between gap-3"><p className="font-semibold [overflow-wrap:anywhere]">{business}</p><LanguageSwitcher /></div>
        {page.isPending ? <Skeleton className="mt-8 h-40 w-full" />
          : gone ? notice(copy.gone, copy.goneNext)
            : !page.data ? notice(copy.failed, undefined, true)
              : items.length === 0 ? notice(copy.none)
                : (
                  <>
                    <h1 className="mt-6 text-3xl font-semibold tracking-tight">{copy.title}</h1>
                    {groups.map((g) => (
                      <section key={g.title} className="mt-6">
                        <h2 className="mb-2 text-sm font-semibold text-muted-foreground">{g.title}</h2>
                        <div className="flex flex-col gap-2">{g.items.map((i, n) => <ItemCard key={i.row_id ?? `${i.day}-${n}`} item={i} copy={copy} onOpen={() => setOpen(i.row_id)} />)}</div>
                      </section>
                    ))}
                  </>
                )}
      </main>
      {open && <PostView key={open} token={token} row={open} copy={copy} onClose={() => setOpen(null)} />}
    </div>
  );
}
