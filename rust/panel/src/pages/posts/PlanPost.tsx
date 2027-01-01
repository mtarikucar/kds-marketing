import { useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { CalendarPlus, Check, Upload } from 'lucide-react';
import * as m from '@/api/materials';
import type { PostFormat } from '@/api/posts';
import * as social from '@/api/social';
import { useSession } from '@/auth/useSession';
import { Button, cn, LoadMore, Sheet, SheetContent, SheetDescription, SheetTitle, Textarea, toast } from '@/components/ui';
import { can } from '@/lib/roles';
import { ACCEPT, fileAccepted, streamFile } from '../content/uploads';
import { MaterialPreview, materialLabel, materialsErrorText, useMaterialsKey } from '../materials/MaterialsShared';
import { useMaterials } from '../materials/useMaterials';
import { inputClass } from '../StudioShared';
import { refusalText } from './PickTime';
import { useInvalidatePosts } from './queries';
import { hashtagCount, refusalWords } from './refusals';
import { localInput, TimeClosed, useTimeCheck } from './TimeCheck';
import { formatName } from './words';
import { useCalendars } from './calendars';

/** The formats an account's kind takes (`jt_studio::posts::formats_of`), in the order offered. */
const FORMATS: Partial<Record<social.AccountKind, readonly PostFormat[]>> = {
  instagram: ['feed_post', 'carousel', 'reel', 'story'],
  facebook_page: ['feed_post', 'carousel'],
  x: ['feed_post'],
  linkedin_member: ['feed_post'],
  linkedin_page: ['feed_post'],
  tiktok: ['tiktok_video'],
};
const VIDEO: readonly PostFormat[] = ['reel', 'tiktok_video'];

/** The formats `kind` takes `files` in: a video, one picture or several each have their own. */
export function formatsFor(kind: social.AccountKind | undefined, files: { mime: string }[]): PostFormat[] {
  const all = (kind && FORMATS[kind]) ?? [];
  if (files.length === 0) return [];
  if (files.length > 1) return all.filter((f) => f === 'carousel');
  const video = files[0].mime.startsWith('video/');
  return all.filter((f) => f !== 'carousel' && (f === 'story' || VIDEO.includes(f) === video));
}

/**
 * "Paylaşım planla" (owner 2026-12-22: every module works without another): the calendar plans a
 * post by itself, from an account, files at hand, a text and a time (`social.post_plan`). A file
 * picked from the computer is kept as the person's own, ready to be posted: picking it says so.
 */
export function PlanPost({ calendar }: { calendar?: string } = {}) {
  const { t } = useTranslation();
  const session = useSession();
  const [open, setOpen] = useState(false);
  if (!can(session.data, 'social.work')) return null;
  return (
    <>
      <Button onClick={() => setOpen(true)}>
        <CalendarPlus aria-hidden="true" className="h-4 w-4" />
        {t('postsPage.plan.open')}
      </Button>
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetContent side="right" className="w-full max-w-[480px] overflow-y-auto" aria-label={t('postsPage.plan.open')}>
          <SheetTitle>{t('postsPage.plan.open')}</SheetTitle>
          <SheetDescription className="sr-only">{t('postsPage.plan.open')}</SheetDescription>
          <PlanForm calendar={calendar} onDone={() => setOpen(false)} />
        </SheetContent>
      </Sheet>
    </>
  );
}

function PlanForm({ calendar, onDone }: { calendar?: string; onDone: () => void }) {
  const { t } = useTranslation();
  const session = useSession();
  const client = useQueryClient();
  const refresh = useInvalidatePosts();
  const key = useMaterialsKey();
  const canUpload = can(session.data, 'materials.work');
  const input = useRef<HTMLInputElement>(null);
  const accounts = useQuery({ queryKey: ['social', 'accounts', 'names'], queryFn: social.accountsList, staleTime: 60_000 });
  const calendars = useCalendars();
  const takes = (accounts.data ?? []).filter((a) => FORMATS[a.kind] && a.status === 'verified' && !a.paused && calendars.has(calendar, a.capability_id));
  const [chosen, setChosen] = useState('');
  const [picked, setPicked] = useState<m.Material[]>([]);
  const [format, setFormat] = useState<PostFormat | null>(null);
  const [text, setText] = useState('');
  const [when, setWhen] = useState<'now' | 'later'>('now');
  const [at, setAt] = useState('');
  const account = takes.find((a) => a.capability_id === chosen) ?? takes[0];
  // Only the files that may go out in the account's own calendar are offered.
  const library = useMaterials({ state: 'postable', module_id: account && calendars.several ? calendars.of(account.capability_id) : undefined });
  const files = library.files;
  const formats = formatsFor(account?.kind, picked);
  const as = format && formats.includes(format) ? format : formats[0];
  // Known before a file is chosen: until then it is asked for the format the account takes most.
  const check = useTimeCheck({ account: account?.capability_id, format: as ?? (account && FORMATS[account.kind]?.[0]), at: when === 'now' ? null : at, files: calendars.several ? picked.map((p) => p.id) : undefined });
  const tags = as !== 'story' && check?.max_hashtags !== undefined && hashtagCount(text) > check.max_hashtags;
  const blocked = check?.open === false || tags;
  const upload = useMutation({
    mutationFn: async (list: File[]) => {
      const out: m.Material[] = [];
      for (const file of list) {
        const file_id = await streamFile(file);
        const { material } = await m.materialAdd({
          request_key: `plan:${file_id}`, file_id, genel: true, origin: { kind: 'real' },
          title: file.name.replace(/\.[^.]+$/, '').slice(0, 120), share: 'shareable', quality: 'publishable',
        });
        out.push(material);
      }
      return out;
    },
    onSuccess: async (added) => {
      setPicked((now) => [...now, ...added].slice(0, 10));
      await client.invalidateQueries({ queryKey: key });
    },
  });
  // One key per attempt: the same choice sent again is the same post.
  const attempt = useRef<{ choice: string; key: string } | null>(null);
  const plan = useMutation({
    mutationFn: () => {
      // "Now" is a minute ahead: the publisher takes it at its next look.
      const publish_at = new Date(when === 'now' ? Date.now() + 60_000 : at).toISOString();
      const material_ids = picked.map((p) => p.id);
      const choice = JSON.stringify([account!.capability_id, as, material_ids, text, when === 'now' ? 'now' : publish_at]);
      if (attempt.current?.choice !== choice) attempt.current = { choice, key: crypto.randomUUID() };
      return social.postPlan({ capability_id: account!.capability_id, publish_at, format: as!, material_ids, text: text.trim(), request_key: attempt.current.key });
    },
    onSuccess: async () => {
      attempt.current = null;
      toast.success(t(when === 'now' ? 'postsPage.plan.sentNow' : 'postsPage.plan.sentLater'));
      await refresh();
      onDone();
    },
  });
  const toggle = (material: m.Material) => {
    plan.reset();
    setPicked((now) => now.some((p) => p.id === material.id) ? now.filter((p) => p.id !== material.id) : [...now, material].slice(0, 10));
  };
  const chip = (on: boolean) => cn('inline-flex min-h-9 items-center rounded-full border px-3 text-sm', on ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:bg-surface-muted');
  if (accounts.data && takes.length === 0) {
    return (
      <div className="mt-6 space-y-3 text-sm">
        <p>{t('postsPage.plan.noAccount')}</p>
        <Button asChild><Link to="/connect">{t('postsPage.actions.connect')}</Link></Button>
      </div>
    );
  }
  const shown = [...picked.filter((p) => !files.some((f) => f.id === p.id)), ...files];
  const refused = (error: unknown) => t('socialAccounts.scheduleRefused', { reason: refusalText(t, error) });
  return (
    <form className="mt-5 flex flex-col gap-5" onSubmit={(e) => { e.preventDefault(); if (account && as && !blocked && !plan.isPending) plan.mutate(); }}>
      {takes.length > 1 && (
        <div role="radiogroup" aria-label={t('socialAccounts.scheduleAccount')} className="flex flex-wrap gap-2">
          {takes.map((a) => (
            <button key={a.capability_id} type="button" role="radio" aria-checked={a.capability_id === account?.capability_id} className={chip(a.capability_id === account?.capability_id)} onClick={() => { setChosen(a.capability_id); plan.reset(); }}>{a.name}</button>
          ))}
        </div>
      )}
      <section aria-label={t('postsPage.plan.files')} className="space-y-2">
        <ul className="grid max-h-72 grid-cols-4 gap-2 overflow-y-auto p-0.5">
          {canUpload && (
            <li>
              <button type="button" disabled={upload.isPending} onClick={() => input.current?.click()} className="flex aspect-square w-full flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-border text-xs text-muted-foreground hover:border-primary/50 hover:text-foreground">
                <Upload aria-hidden="true" className={cn('h-5 w-5', upload.isPending && 'animate-pulse')} />
                {t('postsPage.plan.upload')}
              </button>
              <input
                ref={input} type="file" accept={ACCEPT} multiple className="hidden" aria-label={t('postsPage.plan.upload')}
                onChange={(e) => { const list = Array.from(e.target.files ?? []).filter((f) => fileAccepted(f)); e.target.value = ''; if (list.length) upload.mutate(list); }}
              />
            </li>
          )}
          {shown.map((file) => {
            const n = picked.findIndex((p) => p.id === file.id);
            return (
              <li key={file.id}>
                <button type="button" aria-pressed={n >= 0} aria-label={materialLabel(t, file)} title={materialLabel(t, file)} onClick={() => toggle(file)} className={cn('relative block aspect-square w-full overflow-hidden rounded-lg border-2 [&_img]:h-full [&_img]:w-full [&_img]:object-cover', n >= 0 ? 'border-primary' : 'border-transparent')}>
                  <MaterialPreview material={file} />
                  {n >= 0 && <span className="absolute end-1 top-1 flex h-5 w-5 items-center justify-center rounded-full bg-primary text-xs font-semibold text-primary-foreground">{picked.length > 1 ? n + 1 : <Check aria-hidden="true" className="h-3.5 w-3.5" />}</span>}
                </button>
              </li>
            );
          })}
        </ul>
        <LoadMore query={library} shown={files.length} total={library.total} />
        {upload.error != null && <p role="alert" className="text-sm text-danger">{materialsErrorText(t, upload.error)}</p>}
      </section>
      {formats.length > 1 && (
        <div role="radiogroup" aria-label={t('postsPage.plan.format')} className="flex flex-wrap gap-2">
          {formats.map((f) => <button key={f} type="button" role="radio" aria-checked={f === as} className={chip(f === as)} onClick={() => { setFormat(f); plan.reset(); }}>{formatName(t, f)}</button>)}
        </div>
      )}
      <Textarea aria-label={t('postsPage.plan.text')} placeholder={t('postsPage.plan.text')} rows={5} maxLength={5000} value={text} onChange={(e) => { setText(e.target.value); plan.reset(); }} />
      {tags && <p role="status" className="-mt-3 text-sm text-muted-foreground first-letter:uppercase">{refusalWords(t, 'too_many_hashtags')}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <div role="radiogroup" aria-label={t('socialAccounts.scheduleAt')} className="flex gap-2">
          {(['now', 'later'] as const).map((w) => <button key={w} type="button" role="radio" aria-checked={w === when} className={chip(w === when)} onClick={() => { setWhen(w); plan.reset(); }}>{t(`postsPage.plan.${w}`)}</button>)}
        </div>
        {when === 'later' && <input type="datetime-local" required aria-label={t('socialAccounts.scheduleAt')} className={cn(inputClass, 'w-auto py-1.5')} value={at} onChange={(e) => { setAt(e.target.value); plan.reset(); }} />}
      </div>
      <TimeClosed check={check} onPick={(iso) => { setWhen('later'); setAt(localInput(iso)); plan.reset(); }} />
      {plan.error != null && <p role="alert" className="text-sm text-danger">{refused(plan.error)}</p>}
      <Button type="submit" loading={plan.isPending} disabled={!account || !as || blocked || (when === 'later' && !at)}>{t(when === 'now' ? 'postsPage.plan.submitNow' : 'postsPage.plan.submitLater')}</Button>
    </form>
  );
}
