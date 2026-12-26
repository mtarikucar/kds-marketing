import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Camera, Check, Clapperboard, Clock } from 'lucide-react';
import { decideIdea, listIdeas, planIdea, proposeIdea, type Idea } from '@/api/ideas';
import { istanbulDay, shootList, type ShootRequest } from '@/api/materials';
import { POST_FORMATS, type PostFormat } from '@/api/posts';
import type { PostRow } from '@/api/postsPage';
import { useSession } from '@/auth/useSession';
import { Button, cn, Dialog, DialogContent, DialogDescription, DialogTitle, Input, Textarea } from '@/components/ui';
import { useInstalled } from '@/lib/modules';
import { can, canAny } from '@/lib/roles';
import { StudioError } from '../StudioShared';
import { usePostsMutation } from './queries';
import { SHOOT_LIMITS } from '../content/uploads';
import { ShootDay } from './ShootDay';
import { ShootLinkButton } from './ShootLink';
import { addFiles, PickFiles, useSendProgress } from './SpecialDays';
import { formatName, statusLine } from './words';

const COPY = {
  tr: {
    state: { shoot: 'Çekim gerek', checking: 'Dosyaya bakılıyor', ready: 'Malzeme var', planned: 'Planlandı', making: 'Hazırlanıyor', late: 'Günü geçti' },
    shoots: 'Çekilecekler', upload: 'Yükle', by: (d: string) => `En geç ${d}`,
    add: 'Bu güne fikir ekle', newIdea: 'Yeni fikir', title: 'Ne paylaşılacak?', angle: 'Nasıl anlatılacak?', shoot: 'Çekilecek bir şey var mı?', day: 'Yayın günü', format: 'Biçim', purpose: { introduce: 'Tanıtım', interest: 'İlgi', sell: 'Satış' },
    save: 'Kaydet', close: 'Vazgeç', drop: 'Plandan çıkar',
  },
  en: {
    state: { shoot: 'To shoot', checking: 'Checking the file', ready: 'Material ready', planned: 'Planned', making: 'Being made', late: 'Day has passed' },
    shoots: 'To shoot', upload: 'Upload', by: (d: string) => `By ${d}`,
    add: 'Add an idea to this day', newIdea: 'New idea', title: 'What will be posted?', angle: 'How will it be told?', shoot: 'Anything to shoot?', day: 'Posting day', format: 'Format', purpose: { introduce: 'Introduce', interest: 'Interest', sell: 'Sell' },
    save: 'Save', close: 'Cancel', drop: 'Take off the plan',
  },
};
function useCopy() {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
}

type PlanState = keyof typeof COPY.tr.state;
const LOOK: Record<PlanState, { icon: typeof Check; card: string; text: string }> = {
  shoot: { icon: Camera, card: 'border-warning/60 bg-warning-subtle/50', text: 'text-warning' },
  checking: { icon: Clock, card: 'border-primary/40 bg-primary/5', text: 'text-primary' },
  ready: { icon: Check, card: 'border-success/60 bg-success-subtle/40', text: 'text-success' },
  planned: { icon: Check, card: 'border-border-strong bg-background', text: 'text-muted-foreground' },
  making: { icon: Clapperboard, card: 'border-primary/40 bg-primary/5', text: 'text-primary' },
  late: { icon: Clock, card: 'border-danger/40 bg-danger-subtle/40', text: 'text-danger' },
};

export interface PlannedIdea { idea: Idea; day: string; state: PlanState }

/**
 * The plan the calendar shows: every idea with a day that has no post on the calendar yet, by
 * what it still needs; and which idea each open shoot request is for.
 */
export function usePlan(needs: PostRow[]) {
  const session = useSession();
  const workspace = session.data?.current_workspace;
  const installed = useInstalled('ideas');
  const reads = canAny(session.data, ['content.work', 'content.manage', 'social.work']);
  const ideas = useQuery({
    queryKey: ['ideas', workspace, 'plan'],
    queryFn: () => listIdeas(['new', 'accepted', 'in_production'], 200),
    enabled: !!workspace && !!installed && reads,
    refetchInterval: 30_000,
  });
  const shoots = useQuery({
    queryKey: ['ideas', workspace, 'shoots', needs.map((n) => n.id).join()],
    queryFn: shootList,
    enabled: !!workspace && needs.length > 0 && can(session.data, 'materials.work'),
  });
  const today = istanbulDay(new Date());
  const byId = new Map((ideas.data?.ideas ?? []).map((i) => [i.id, i]));
  const ideaOf = new Map<string, Idea>();
  for (const q of shoots.data ?? []) {
    const idea = q.reason.kind === 'idea' ? byId.get(q.reason.idea_id) : undefined;
    if (idea) ideaOf.set(`need:${q.id}`, idea);
  }
  const askOf = new Map((shoots.data ?? []).map((q) => [`need:${q.id}`, q]));
  const checking = new Set(needs.filter((n) => !n.waits.some((w) => w.code === 'need_photo')).map((n) => ideaOf.get(n.id)?.id));
  const planned: PlannedIdea[] = [];
  for (const idea of byId.values()) {
    // Once its post has a time the calendar shows the post itself.
    if (!idea.day || idea.trace.posts.some((p) => p.publish_at || p.published_at)) continue;
    const state: PlanState = idea.status === 'in_production' ? 'making'
      : idea.day < today ? 'late'
        : idea.material_ids?.length ? 'ready'
          : !idea.shoot ? 'planned'
            : checking.has(idea.id) ? 'checking' : 'shoot';
    planned.push({ idea, day: idea.day, state });
  }
  return { on: !!installed && reads, planned, ideaOf, askOf, today };
}

/** One planned idea on its day; it opens to be read, moved or taken off. */
export function IdeaChip({ plan, onOpen }: { plan: PlannedIdea; onOpen: (idea: Idea) => void }) {
  const { t } = useTranslation();
  const copy = useCopy();
  const look = LOOK[plan.state];
  return (
    <button type="button" onClick={() => onOpen(plan.idea)} className={cn('flex w-full flex-1 flex-col rounded-md border border-dashed p-1.5 text-left text-xs hover:border-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', look.card)}>
      {plan.idea.format && <span className="font-semibold">{formatName(t, plan.idea.format)}</span>}
      <span className="mt-0.5 line-clamp-4 font-medium leading-4 [overflow-wrap:anywhere]">{plan.idea.title}</span>
      <span className={cn('mt-auto inline-flex items-center gap-1 pt-1', look.text)}><look.icon aria-hidden="true" className="h-3 w-3 shrink-0" />{copy.state[plan.state]}</span>
    </button>
  );
}

function ShootItem({ row, idea, ask, onSelect }: { row: PostRow; idea?: Idea; ask?: ShootRequest; onSelect: (row: PostRow) => void }) {
  const { t, i18n } = useTranslation();
  const copy = useCopy();
  const sending = useSendProgress();
  const target = row.actions.add_files;
  const add = usePostsMutation(async (files: File[]) => {
    try {
      return await addFiles(files, target!, sending.start(files));
    } finally {
      sending.end();
    }
  });
  const waitsFile = row.waits.some((w) => w.code === 'need_photo');
  const by = ask?.by ?? null;
  const when = by ? copy.by(new Date(`${by}T12:00:00`).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long' })) : '';
  return (
    <li className="rounded-lg border border-border bg-background p-2 text-xs">
      <button type="button" onClick={() => onSelect(row)} className="block w-full text-left text-[0.8125rem] font-medium leading-4 [overflow-wrap:anywhere] hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{row.title}</button>
      <div className="mt-1.5 flex flex-wrap items-center justify-between gap-2 text-muted-foreground">
        <span>{waitsFile ? [when, ask?.person?.name, formatName(t, idea?.format)].filter(Boolean).join(' · ') : statusLine(t, row, i18n.language)}</span>
        {target && waitsFile && <PickFiles label={copy.upload} loading={add.isPending} onFiles={(f) => add.mutate(f)} limits={SHOOT_LIMITS} progress={{ percent: sending.percent, cancel: () => { sending.cancel(); add.reset(); } }} />}
      </div>
      <StudioError error={add.error} />
    </li>
  );
}

/** Everything the owner has to shoot, the nearest day first. */
export function ShootList({ needs, ideaOf, askOf, onSelect }: { needs: PostRow[]; ideaOf: Map<string, Idea>; askOf: Map<string, ShootRequest>; onSelect: (row: PostRow) => void }) {
  const copy = useCopy();
  if (needs.length === 0) return null;
  const day = (r: PostRow) => askOf.get(r.id)?.by ?? '9999';
  const sorted = [...needs].sort((a, b) => day(a).localeCompare(day(b)));
  return (
    <section aria-label={copy.shoots} className="rounded-lg border border-border bg-surface p-3">
      <h2 className="flex items-center justify-between text-sm font-semibold">{copy.shoots}<span className="rounded-full bg-warning-subtle px-2 text-xs text-warning">{needs.length}</span></h2>
      <ShootDay asks={[...askOf.values()]} />
      <ShootLinkButton />
      <ul className="mt-2 flex max-h-[32rem] flex-col gap-2 overflow-y-auto">
        {sorted.map((r) => <ShootItem key={r.id} row={r} idea={ideaOf.get(r.id)} ask={askOf.get(r.id)} onSelect={onSelect} />)}
      </ul>
    </section>
  );
}

/** A planned idea to read, move or take off the plan; or, with only a day, a new one for it. */
export function IdeaDialog({ idea, day, onClose }: { idea?: Idea; day: string; onClose: () => void }) {
  const { t } = useTranslation();
  const copy = useCopy();
  const session = useSession();
  const client = useQueryClient();
  const [title, setTitle] = useState('');
  const [angle, setAngle] = useState('');
  const [format, setFormat] = useState<PostFormat | ''>('');
  const [shoot, setShoot] = useState(idea?.shoot ?? '');
  const [on, setOn] = useState(idea?.day ?? day);
  const open = !idea || idea.status !== 'in_production';
  const finish = async () => {
    await Promise.all([client.invalidateQueries({ queryKey: ['ideas'] }), client.invalidateQueries({ queryKey: ['posts'] })]);
    onClose();
  };
  const save = useMutation({
    mutationFn: () => {
      const wanted = shoot.trim();
      if (!idea) return proposeIdea({ title: title.trim(), angle: angle.trim(), format: format || undefined, day: on, shoot: wanted || undefined });
      return planIdea(idea.id, { ...(on !== idea.day ? { day: on } : {}), ...(open && wanted !== (idea.shoot ?? '') ? { shoot: wanted || null } : {}) });
    },
    onSuccess: finish,
  });
  const drop = useMutation({ mutationFn: () => decideIdea(idea!.id, 'parked', copy.drop), onSuccess: finish });
  const busy = save.isPending || drop.isPending;
  const mayDrop = !!idea && open && canAny(session.data, ['content.work', 'content.manage']);
  const label = 'flex flex-col gap-1 text-sm font-medium';
  return (
    <Dialog open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <DialogContent className="max-w-lg">
        <DialogTitle className="[overflow-wrap:anywhere]">{idea?.title ?? copy.newIdea}</DialogTitle>
        <DialogDescription className={idea?.angle ? 'whitespace-pre-line [overflow-wrap:anywhere]' : 'sr-only'}>{idea?.angle || (idea?.title ?? copy.newIdea)}</DialogDescription>
        {(idea?.purpose || idea?.theme) && (
          <ul className="flex flex-wrap gap-2 text-xs font-medium">
            {idea.purpose && <li className="rounded-full bg-primary/10 px-2.5 py-1 text-primary">{copy.purpose[idea.purpose]}</li>}
            {idea.theme && <li className="rounded-full bg-surface-muted px-2.5 py-1 [overflow-wrap:anywhere]">{idea.theme}</li>}
          </ul>
        )}
        <form className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); if (!busy) save.mutate(); }}>
          {!idea && (
            <>
              <label className={label}>{copy.title}<Input required autoFocus maxLength={160} value={title} onChange={(e) => setTitle(e.target.value)} /></label>
              <label className={label}>{copy.angle}<Textarea rows={3} maxLength={1000} value={angle} onChange={(e) => setAngle(e.target.value)} /></label>
              <div role="radiogroup" aria-label={copy.format} className="flex flex-wrap gap-2">
                {POST_FORMATS.map((f) => (
                  <button key={f} type="button" role="radio" aria-checked={f === format} onClick={() => setFormat(f === format ? '' : f)} className={cn('inline-flex min-h-9 items-center rounded-full border px-3 text-sm', f === format ? 'border-primary bg-primary/10 font-medium text-primary' : 'border-border hover:bg-surface-muted')}>{formatName(t, f)}</button>
                ))}
              </div>
            </>
          )}
          {open && <label className={label}>{copy.shoot}<Textarea rows={2} maxLength={500} value={shoot} onChange={(e) => setShoot(e.target.value)} /></label>}
          <label className={label}>{copy.day}<Input type="date" required className="w-auto self-start" min={istanbulDay(new Date())} value={on} onChange={(e) => setOn(e.target.value)} /></label>
          <StudioError error={save.error ?? drop.error} />
          <div className="flex flex-wrap items-center gap-2">
            {mayDrop && <Button type="button" variant="ghost" className="me-auto text-danger" loading={drop.isPending} disabled={busy} onClick={() => drop.mutate()}>{copy.drop}</Button>}
            <Button type="button" variant="ghost" className={mayDrop ? '' : 'ms-auto'} disabled={busy} onClick={onClose}>{copy.close}</Button>
            <Button type="submit" loading={save.isPending} disabled={busy || (!idea && !title.trim())}>{copy.save}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export const usePlanCopy = useCopy;
