import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { ArrowLeft, CalendarClock, ChevronRight, MessageSquareReply, Share2, AlertTriangle } from 'lucide-react';
import { answerReview, getReview, getReviews, reportLink, type Notice, type ReviewLine, type ReviewOut } from '@/api/reviews';
import { useSession } from '@/auth/useSession';
import { CopyField } from '@/components/CopyField';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, cn, Popover, PopoverContent, PopoverTrigger, Textarea } from '@/components/ui';
import { formatDate, formatWhen } from '@/lib/format';
import { can } from '@/lib/roles';
import { ReportBody } from './ReportBody';
import { countWords, spanWords, words as wordsIn } from './words';

const TR = {
  title: 'Raporlar ve denetimler', all: 'Hepsini göster', soon: 'yazılıyor', back: 'Geçmiş sonuçlar', notices: 'Bilmen gerekenler', empty: 'İlk rapor ay bitince burada olur.',
  answered: 'Yanıtladın', wrote: 'yazıldı', answer: 'Yanıtın', answerHint: 'Soruların yanıtı, itirazın, eklemek istediğin', send: 'Yanıtı gönder', again: 'Yanıtı değiştir', content: 'Bu dönemki işten ne kadar memnunsun?',
  share: 'Paylaş', open: 'Bağlantı oluştur', close: 'Bağlantıyı kapat', renew: 'Bağlantıyı yenile', link: 'Rapor bağlantısı', shareBody: 'Bağlantıyı alan herkes raporu hesapsız açar ve PDF olarak kaydeder.',
  connect: 'Bağlantılar', work: 'Bekleyen işler', agents: 'Ajanlar', knowledge: 'Bilgi bankası', budget: 'Bütçe', setup: 'Kurulum', ads: 'Reklam yönetimi',
  notice: {
    account_reconnect: (d) => `${d.s('account')} hesabına yeniden giriş yapman gerekiyor`,
    account_unread: (d) => `${d.s('account')} hesabının sayıları ${d.day('since')} gününden beri gelmiyor`,
    reach_missing: (d) => `${d.s('account')} hesabının erişimi iki gündür gelmiyor`,
    measure_late: (d) => `${d.n('posts')} paylaşımın ilk gün sayıları gelmedi`,
    reach_jump: (d) => `${d.s('account')} ${d.day('day')} günü ${d.n('value')} kişiye ulaştı, ortancası ${d.n('usual')}`,
    followers_jump: (d) => `${d.s('account')} takipçisi bir günde ${d.n('usual')} iken ${d.n('value')} oldu`,
    post_jump: (d) => `“${d.s('title')}” ${d.n('value')} kişiye ulaştı, ortancan ${d.n('usual')}`,
    work_old: (d) => `${d.n('jobs')} iş yedi günden uzun süredir bekliyor`,
    agent_absent: (d) => `${d.s('agent')} ${d.day('since')} gününden beri gelmedi`,
    cards_due: (d) => `${d.n('cards')} bilgi kartının hâlâ doğru olduğuna bakılmalı`,
    expense_waiting: (d) => `${d.n('expenses')} harcama onayını bekliyor`,
    setup_late: () => 'Başlangıç planında günü geçen adımlar var',
    one_manager: () => 'Hesabı yönetebilen tek kişi sensin; ikinci bir yönetici ekle',
    access_review: () => 'Kimin nereye erişebildiğine bakma zamanı geldi',
    data_request_due: (d) => `${d.n('requests')} kişisel veri isteği yanıt bekliyor, son gün ${d.day('due')}`,
    keep_past: (d) => `${d.n('people')} kişi, saklama süresini geçti`,
    ad_stopped_by_rule: (d) => `“${d.s('campaign')}” reklamı durdurma kuralıyla durdu`,
    ad_rejected: (d) => `“${d.s('campaign')}” reklamını platform reddetti`,
    ad_page_broken: (d) => `“${d.s('campaign')}” reklamının götürdüğü sayfa açılmıyor`,
  } as Record<string, (d: Read) => string>,
};
const EN: typeof TR = {
  title: 'Reports and checks', all: 'Show all', soon: 'being written', back: 'Past results', notices: 'What you should know', empty: 'The first report is here once the month is over.',
  answered: 'You answered', wrote: 'written', answer: 'Your answer', answerHint: 'Answers to the questions, objections, anything to add', send: 'Send the answer', again: 'Change the answer', content: 'How content are you with the work of this period?',
  share: 'Share', open: 'Create a link', close: 'Close the link', renew: 'Renew the link', link: 'Report link', shareBody: 'Anyone with the link opens the report without an account and can save it as a PDF.',
  connect: 'Connections', work: 'Waiting work', agents: 'Agents', knowledge: 'Knowledge base', budget: 'Budget', setup: 'Setup', ads: 'Advertising',
  notice: {
    account_reconnect: (d) => `${d.s('account')} needs you to sign in again`,
    account_unread: (d) => `No numbers from ${d.s('account')} since ${d.day('since')}`,
    reach_missing: (d) => `${d.s('account')} has given no reach for two days`,
    measure_late: (d) => `First-day numbers are missing for ${d.n('posts')} posts`,
    reach_jump: (d) => `${d.s('account')} reached ${d.n('value')} people on ${d.day('day')}; its middle day reaches ${d.n('usual')}`,
    followers_jump: (d) => `${d.s('account')} went from ${d.n('usual')} to ${d.n('value')} followers in a day`,
    post_jump: (d) => `“${d.s('title')}” reached ${d.n('value')} people; your middle post reaches ${d.n('usual')}`,
    work_old: (d) => `${d.n('jobs')} jobs have waited for more than seven days`,
    agent_absent: (d) => `${d.s('agent')} has not come since ${d.day('since')}`,
    cards_due: (d) => `${d.n('cards')} knowledge cards are due a look`,
    expense_waiting: (d) => `${d.n('expenses')} expenses wait for your approval`,
    setup_late: () => 'Some first steps are past their day',
    one_manager: () => 'You are the only one who can run this account; add a second manager',
    access_review: () => 'It is time to look over who can reach what',
    data_request_due: (d) => `${d.n('requests')} personal data requests wait for an answer, the first by ${d.day('due')}`,
    keep_past: (d) => `${d.n('people')} people are past the time you keep them`,
    ad_stopped_by_rule: (d) => `The ad “${d.s('campaign')}” was stopped by its stop rule`,
    ad_rejected: (d) => `The platform rejected the ad “${d.s('campaign')}”`,
    ad_page_broken: (d) => `The page behind the ad “${d.s('campaign')}” does not open`,
  },
};
interface Read { s: (k: string) => string; n: (k: string) => string; day: (k: string) => string }
const useCopy = () => (useTranslation().i18n.language?.startsWith('en') ? EN : TR);

export function useReviews() {
  const session = useSession().data;
  const workspaceId = session?.current_workspace;
  return useQuery({ queryKey: ['results-reviews', workspaceId], queryFn: getReviews, enabled: !!workspaceId && can(session, 'flow.work'), refetchInterval: 60_000 });
}

/** Where a notice is put right. */
const FIX: Record<string, { to: string; label: 'connect' | 'agents' | 'knowledge' | 'budget' | 'setup' | 'ads' }> = {
  account_reconnect: { to: '/connect', label: 'connect' }, reach_missing: { to: '/connect', label: 'connect' }, account_unread: { to: '/connect', label: 'connect' },
  agent_absent: { to: '/agents', label: 'agents' }, work_old: { to: '/agents', label: 'agents' },
  cards_due: { to: '/knowledge', label: 'knowledge' }, expense_waiting: { to: '/budget', label: 'budget' },
  setup_late: { to: '/setup', label: 'setup' }, one_manager: { to: '/setup?tab=access', label: 'setup' }, access_review: { to: '/setup?tab=access', label: 'setup' },
  ad_stopped_by_rule: { to: '/ads', label: 'ads' }, ad_rejected: { to: '/ads', label: 'ads' }, ad_page_broken: { to: '/ads', label: 'ads' },
  data_request_due: { to: '/setup?tab=data', label: 'setup' }, keep_past: { to: '/setup?tab=data', label: 'setup' },
};

/** A notice in one sentence; `null` for a kind this panel does not know yet. */
export function noticeWords(notice: Notice, language: string): string | null {
  const v = notice.data;
  return (language.startsWith('en') ? EN : TR).notice[notice.kind]?.({
    s: (k) => String(v[k] ?? ''),
    n: (k) => countWords(Number(v[k] ?? 0), language),
    day: (k) => formatDate(String(v[k] ?? ''), language),
  }) ?? null;
}

function NoticeRow({ notice }: { notice: Notice }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const v = notice.data;
  const text = noticeWords(notice, i18n.language);
  if (!text) return null;
  const fix = FIX[notice.kind];
  const items = Array.isArray(v.items) ? v.items as { title?: string; url?: string }[] : [];
  const url = typeof v.url === 'string' ? v.url : null;
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-warning/20 py-2 first:border-t-0">
      <span className="min-w-0 flex-1 text-sm [overflow-wrap:anywhere]">
        {url ? <a href={url} target="_blank" rel="noreferrer" className="hover:underline">{text}</a> : text}
        {items.filter((i) => i.title).length > 0 && <span className="block text-xs text-muted-foreground">{items.filter((i) => i.title).slice(0, 3).map((i) => i.title).join(' · ')}</span>}
      </span>
      {fix && <Link to={fix.to} className="text-sm font-medium text-primary hover:underline">{copy[fix.label]}</Link>}
    </li>
  );
}

export function Notices({ notices }: { notices: Notice[] }) {
  const copy = useCopy();
  if (notices.length === 0) return null;
  return (
    <section aria-label={copy.notices} className="flex gap-3 rounded-lg border border-warning/30 bg-warning-subtle px-4 py-2">
      <AlertTriangle aria-hidden="true" className="mt-2.5 h-4 w-4 shrink-0 text-warning" />
      <ul className="min-w-0 flex-1">{notices.map((n, i) => <NoticeRow key={`${n.kind}:${i}`} notice={n} />)}</ul>
    </section>
  );
}

const SHOWN = 6;

export function Reviews({ onOpen }: { onOpen: (id: string) => void }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const reviews = useReviews();
  const [all, setAll] = useState(false);
  const due = reviews.data?.due ?? [];
  const written = reviews.data?.reviews ?? [];
  const line = (r: ReviewLine) => (
    <li key={r.id} className="border-t border-border first:border-t-0">
      <button type="button" onClick={() => onOpen(r.id)} className="flex w-full items-center gap-3 rounded-md px-2 py-2.5 text-left hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="min-w-0 flex-1">
          <span className={cn('block', r.report && 'font-medium')}>{w.kinds[r.review] ?? r.review}</span>
          <span className="block text-xs text-muted-foreground">{spanWords(r.from, r.to, i18n.language)}</span>
        </span>
        {r.shared && <Share2 aria-label={copy.share} className="h-4 w-4 shrink-0 text-muted-foreground" />}
        {r.answered && <MessageSquareReply aria-label={copy.answered} className="h-4 w-4 shrink-0 text-success" />}
        <ChevronRight aria-hidden="true" className="h-4 w-4 shrink-0 text-muted-foreground" />
      </button>
    </li>
  );
  return (
    <section aria-labelledby="results-reviews" className="min-w-0 rounded-lg border border-border bg-surface p-4 shadow-xs">
      <h2 id="results-reviews" className="mb-2 text-sm font-semibold">{copy.title}</h2>
      <QueryState query={reviews}>
        {due.length + written.length === 0 ? <p className="text-sm text-muted-foreground">{copy.empty}</p> : (
          <>
            {due.length > 0 && (
              <ul className="mb-1 text-sm text-muted-foreground">
                {(all ? due : due.slice(0, 3)).map((d) => (
                  <li key={d.review} className="flex items-center gap-2 px-2 py-1.5"><CalendarClock aria-hidden="true" className="h-4 w-4 shrink-0" /><span className="min-w-0 flex-1">{w.kinds[d.review] ?? d.review}</span><span className="text-xs">{copy.soon}</span></li>
                ))}
              </ul>
            )}
            <ul>{(all ? written : written.slice(0, SHOWN)).map(line)}</ul>
            {!all && (written.length > SHOWN || due.length > 3) && <Button size="sm" variant="ghost" className="mt-1" onClick={() => setAll(true)}>{copy.all}</Button>}
          </>
        )}
      </QueryState>
    </section>
  );
}

function Share({ review, onDone }: { review: ReviewOut; onDone: () => void }) {
  const copy = useCopy();
  const [path, setPath] = useState<string | null>(null);
  const set = useMutation({ mutationFn: (input: { open: boolean; renew?: boolean }) => reportLink(review.id, input), onSuccess: (l) => { setPath(l.path); onDone(); } });
  return (
    <Popover onOpenChange={(open) => { if (open && review.shared && !path) set.mutate({ open: true }); }}>
      <PopoverTrigger asChild><Button variant="outline"><Share2 aria-hidden="true" className="h-4 w-4" />{copy.share}</Button></PopoverTrigger>
      <PopoverContent align="end" className="w-[min(24rem,calc(100vw-2rem))] space-y-3">
        <p className="text-sm">{copy.shareBody}</p>
        <ErrorCallout error={set.error} />
        {path ? (
          <>
            <CopyField label={copy.link} value={`${window.location.origin}${path}`} />
            <div className="flex flex-wrap gap-2">
              <Button size="sm" variant="ghost" disabled={set.isPending} onClick={() => set.mutate({ open: true, renew: true })}>{copy.renew}</Button>
              <Button size="sm" variant="ghost" disabled={set.isPending} onClick={() => set.mutate({ open: false })}>{copy.close}</Button>
            </div>
          </>
        ) : <Button loading={set.isPending} onClick={() => set.mutate({ open: true })}>{copy.open}</Button>}
      </PopoverContent>
    </Popover>
  );
}

function Answer({ review, onDone }: { review: ReviewOut; onDone: (r: ReviewOut) => void }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const [open, setOpen] = useState(!review.answer);
  const [text, setText] = useState(review.answer?.text ?? '');
  const [score, setScore] = useState<number | null>(review.answer?.satisfaction ?? null);
  const send = useMutation({ mutationFn: () => answerReview(review.id, { text: text.trim(), satisfaction: score }), onSuccess: (r) => { setOpen(false); onDone(r); } });
  if (!open && review.answer) {
    return (
      <section className="rounded-lg border border-success/30 bg-success-subtle p-4">
        <h2 className="text-sm font-semibold">{copy.answer} <span className="font-normal text-muted-foreground">{formatWhen(review.answer.at, i18n.language)}{review.answer.satisfaction != null && ` · ${review.answer.satisfaction}/5`}</span></h2>
        {review.answer.text && <p className="mt-1 whitespace-pre-line [overflow-wrap:anywhere]">{review.answer.text}</p>}
        <Button size="sm" variant="ghost" className="mt-2" onClick={() => setOpen(true)}>{copy.again}</Button>
      </section>
    );
  }
  return (
    <form className="space-y-3 rounded-lg border border-border bg-surface p-4" onSubmit={(e) => { e.preventDefault(); send.mutate(); }}>
      {review.asks_satisfaction && (
        <div role="radiogroup" aria-label={copy.content}>
          <p className="mb-1.5 text-sm font-semibold">{copy.content}</p>
          <div className="flex gap-2">
            {[1, 2, 3, 4, 5].map((n) => (
              <button key={n} type="button" role="radio" aria-checked={score === n} onClick={() => setScore(n)}
                className={cn('h-10 w-10 rounded-md border text-sm font-medium tabular-nums focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', score === n ? 'border-primary bg-primary text-primary-foreground' : 'border-border hover:border-border-strong')}>{n}</button>
            ))}
          </div>
        </div>
      )}
      <label className="block text-sm font-semibold" htmlFor="review-answer">{copy.answer}</label>
      <Textarea id="review-answer" rows={4} maxLength={1500} placeholder={copy.answerHint} value={text} onChange={(e) => setText(e.target.value)} />
      <ErrorCallout error={send.error} />
      <Button type="submit" loading={send.isPending} disabled={!text.trim() && score == null}>{copy.send}</Button>
    </form>
  );
}

/** One report or check whole, with its answer and its link for the people who run the workspace. */
export function ReviewDetail({ id, onBack }: { id: string; onBack: () => void }) {
  const copy = useCopy();
  const { i18n } = useTranslation();
  const w = wordsIn(i18n.language);
  const session = useSession().data;
  const workspaceId = session?.current_workspace;
  const client = useQueryClient();
  const key = ['results-review', workspaceId, id];
  const review = useQuery({ queryKey: key, queryFn: () => getReview(id), enabled: !!workspaceId });
  const lists = () => void client.invalidateQueries({ queryKey: ['results-reviews', workspaceId] });
  const r = review.data;
  const runs = can(session, 'team.manage');
  return (
    <div className="mx-auto w-full max-w-3xl">
      <Button variant="ghost" size="sm" onClick={onBack}><ArrowLeft aria-hidden="true" className="h-4 w-4" />{copy.back}</Button>
      <QueryState query={review}>
        {r && (
          <article className="mt-3 flex flex-col gap-7">
            <header className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <h1 className="text-2xl font-semibold tracking-tight">{w.kinds[r.review] ?? r.review}</h1>
                <p className="text-muted-foreground">{spanWords(r.from, r.to, i18n.language)} · {formatWhen(r.written_at, i18n.language)} {copy.wrote}</p>
              </div>
              {runs && r.report && <Share review={r} onDone={lists} />}
            </header>
            <ReportBody body={r} />
            {runs && r.report && <Answer review={r} onDone={(next) => { client.setQueryData(key, next); lists(); }} />}
          </article>
        )}
      </QueryState>
    </div>
  );
}
