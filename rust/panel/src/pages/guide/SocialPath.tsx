import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { CalendarClock, ExternalLink, Send } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { materialGet, type Material } from '@/api/materials';
import type { PostFormat } from '@/api/posts';
import * as social from '@/api/social';
import { QueryState } from '@/components/QueryState';
import { Button, Textarea, cn } from '@/components/ui';
import { kindLabel } from '@/lib/capabilities';
import { useDraftKey } from '@/lib/leads';
import { KindMark } from '../connect/brands';
import { MaterialPreview, useMaterialsKey } from '../materials/MaterialsShared';
import { refusalText } from '../posts/PickTime';
import { localInput, TimeClosed, useTimeCheck } from '../posts/TimeCheck';
import { formatsFor } from '../posts/PlanPost';
import { PostMedia } from '../posts/PostMedia';
import { StatusPill } from '../posts/PostsTable';
import { usePostDetail, usePosts } from '../posts/queries';
import { formatName, waitSentence, whenWords } from '../posts/words';
import { FilePicker } from './MaterialsPath';
import { Choice, formClass, Line, type StepProps } from './parts';
import { useGuideWords } from './words';

/** The verified accounts a post can be planned on from here. */
function useAccounts() {
  return useQuery({
    queryKey: ['social', 'accounts', 'names'], queryFn: social.accountsList, staleTime: 60_000,
    select: (list) => list.filter((a) => a.status === 'verified' && !a.paused && formatsFor(a.kind, [{ mime: 'image/jpeg' }]).concat(formatsFor(a.kind, [{ mime: 'video/mp4' }])).length > 0),
  });
}

/** The files chosen on the way, kept by their ids so a page left halfway opens with them. */
function useChosen(draft: StepProps['draft']) {
  const ids = draft.value('files').split(',').filter(Boolean);
  const [fresh, setFresh] = useState<Material[]>([]);
  const missing = ids.filter((id) => !fresh.some((f) => f.id === id));
  const kept = useQuery({
    queryKey: [...useMaterialsKey(), 'guide-chosen', missing],
    queryFn: async () => (await Promise.all(missing.map(materialGet))).map((d) => d.material),
    enabled: missing.length > 0,
  });
  const files = ids.flatMap((id) => fresh.find((f) => f.id === id) ?? kept.data?.find((f) => f.id === id && !f.erased_at) ?? []);
  const choose = (next: Material[]) => { setFresh(next); draft.set('files', next.map((f) => f.id).join(',')); };
  return { files, choose };
}

export function SocialStep({ step, draft, done }: StepProps) {
  const { t } = useTranslation();
  const words = useGuideWords();
  const copy = words.social;
  const accounts = useAccounts();
  const { files, choose } = useChosen(draft);
  const text = draft.value('text');
  const account = accounts.data?.find((a) => a.capability_id === draft.value('account')) ?? accounts.data?.[0];
  const formats = formatsFor(account?.kind, files);
  const picked = draft.value('format') as PostFormat;
  const format = formats.includes(picked) ? picked : formats[0];
  const chip = (on: boolean) => cn('inline-flex min-h-10 items-center gap-2 rounded-full border px-4 text-sm', on ? 'border-primary bg-primary-50 dark:bg-primary-950 font-medium text-primary' : 'border-border hover:bg-surface-muted');
  // Whether the words and the files are settled and only the time is left to pick.
  const [composed, setComposed] = useState(step === 'day' && draft.at === 'day');
  const [again, setAgain] = useState(false);
  const rows = usePosts(undefined, step === 'day');
  const waiting = rows.data?.pages[0]?.rows.find((r) => r.kind === 'post' && r.status !== 'published');
  if (step === 'day' && rows.isPending) return <QueryState query={rows} />;
  if (step === 'day' && waiting && !again) return <Waiting id={waiting.id} onAgain={() => { setComposed(false); setAgain(true); }} />;
  if (step === 'day' && composed && account && format) return <Day account={account} format={format} files={files} text={text} done={async () => { await rows.refetch(); setAgain(false); await done(); }} />;
  return (
    <QueryState query={accounts}>
      <form className={formClass} onSubmit={(e) => { e.preventDefault(); if (account && format) { setComposed(true); draft.goTo('day'); } }}>
        {(accounts.data?.length ?? 0) > 1 && (
          <div role="radiogroup" aria-label={copy.account} className="flex flex-wrap gap-2">
            {accounts.data!.map((a) => (
              <button key={a.capability_id} type="button" role="radio" aria-checked={a.capability_id === account?.capability_id} className={cn(chip(a.capability_id === account?.capability_id), 'ps-1.5')} onClick={() => draft.set('account', a.capability_id)}>
                <KindMark kind={a.kind} size="sm" />{a.name || kindLabel(t, a.kind)}
              </button>
            ))}
          </div>
        )}
        <FilePicker picked={files} onPick={choose} />
        {files.length > 0 && !format && <p role="alert" className="text-sm text-danger">{copy.noFormat}</p>}
        {formats.length > 1 && (
          <div role="radiogroup" aria-label={t('postsPage.plan.format')} className="flex flex-wrap gap-2">
            {formats.map((f) => <button key={f} type="button" role="radio" aria-checked={f === format} className={chip(f === format)} onClick={() => draft.set('format', f)}>{formatName(t, f)}</button>)}
          </div>
        )}
        <Textarea aria-label={t('postsPage.plan.text')} placeholder={words.content.hint} rows={4} maxLength={5000} value={text} onChange={(e) => draft.set('text', e.target.value)} />
        <Button type="submit" size="lg" className="self-end" disabled={!account || !format}>{words.next}</Button>
      </form>
    </QueryState>
  );
}

function Day({ account, format, files, text, done }: { account: social.SocialAccount; format: PostFormat; files: Material[]; text: string; done: () => Promise<unknown> }) {
  const { t } = useTranslation();
  const copy = useGuideWords().social;
  const keys = useDraftKey();
  const [later, setLater] = useState(false);
  const [at, setAt] = useState('');
  const now = useTimeCheck({ account: account.capability_id, format, at: null });
  const check = useTimeCheck({ account: at ? account.capability_id : undefined, format, at });
  const plan = useMutation({
    mutationFn: (when: string | null) => {
      const material_ids = files.map((f) => f.id);
      return social.postPlan({
        // "Now" is a minute ahead: the publisher takes it at its next look.
        capability_id: account.capability_id, publish_at: new Date(when ?? Date.now() + 60_000).toISOString(),
        format, material_ids, text: text.trim(), request_key: keys.keyFor([account.capability_id, format, material_ids, text, when]),
      });
    },
    onSuccess: done,
  });
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-4 rounded-2xl border border-border bg-surface p-4 shadow-sm">
        <div className="h-20 w-20 shrink-0 overflow-hidden rounded-xl [&_img]:h-full [&_img]:w-full [&_img]:object-cover"><MaterialPreview material={files[0]} /></div>
        <div className="min-w-0"><p className="flex items-center gap-2 text-sm font-medium"><KindMark kind={account.kind} size="sm" />{account.name}</p>
          <p className="mt-1 line-clamp-2 text-sm text-muted-foreground [overflow-wrap:anywhere]">{text}</p></div>
      </div>
      <div className="grid gap-4 md:grid-cols-2">
        <Choice icon={Send} title={copy.now} sub={copy.nowSub} disabled={plan.isPending || now?.open === false} onClick={() => plan.mutate(null)} />
        <Choice icon={CalendarClock} title={copy.later} sub={copy.laterSub} disabled={plan.isPending} onClick={() => setLater(true)} />
      </div>
      {!later && <TimeClosed check={now} onPick={(iso) => { setLater(true); setAt(localInput(iso)); }} />}
      {later && (
        <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (at && check?.open !== false && !plan.isPending) plan.mutate(at); }}>
          <Line label={copy.when} type="datetime-local" required value={at} onChange={(e) => setAt(e.target.value)} />
          <Button type="submit" size="lg" className="h-11" disabled={!at || check?.open === false} loading={plan.isPending}>{copy.plan}</Button>
        </form>
      )}
      {later && <TimeClosed check={check} onPick={(iso) => setAt(localInput(iso))} />}
      {plan.error != null && <p role="alert" className="text-sm text-danger">{t('socialAccounts.scheduleRefused', { reason: refusalText(t, plan.error) })}</p>}
    </div>
  );
}

/** The post on its way out: where it stands and what it waits for, in the calendar's own words. */
function Waiting({ id, onAgain }: { id: string; onAgain: () => void }) {
  const { t } = useTranslation();
  const copy = useGuideWords().social;
  const detail = usePostDetail(id);
  const row = detail.data?.row;
  return (
    <QueryState query={detail}>
      {row && (
        <div role="status" className="flex flex-col gap-3 rounded-2xl border border-border bg-surface p-6 shadow-sm">
          <div className="flex flex-wrap items-center gap-3"><StatusPill row={row} />{row.publish_at && <span className="text-sm">{whenWords(t, row.publish_at)}</span>}</div>
          <div className="max-w-56"><PostMedia row={row} materials={detail.data?.materials} loading={false} /></div>
          <p className="line-clamp-3 text-sm [overflow-wrap:anywhere]">{row.title}</p>
          {row.waits.map((w) => <p key={w.code} className="text-sm text-muted-foreground">{waitSentence(t, w, row.channel, row.publish_at)}</p>)}
          {row.status === 'failed' && <Button className="self-start" variant="outline" onClick={onAgain}>{copy.again}</Button>}
        </div>
      )}
    </QueryState>
  );
}

export function SocialResult() {
  const copy = useGuideWords().social;
  const rows = usePosts(undefined);
  const out = rows.data?.pages[0]?.rows.find((r) => r.status === 'published');
  const detail = usePostDetail(out?.id);
  return (
    <QueryState query={rows}>
      {out && (
        <article className="max-w-md space-y-3 rounded-2xl border border-border bg-surface p-4 shadow-sm">
          <PostMedia row={out} materials={detail.data?.materials} loading={detail.isPending} />
          <p className="text-sm [overflow-wrap:anywhere]">{out.title}</p>
          {out.url && <Button asChild variant="outline"><a href={out.url} target="_blank" rel="noreferrer">{copy.see}<ExternalLink aria-hidden="true" className="h-4 w-4" /></a></Button>}
        </article>
      )}
    </QueryState>
  );
}
