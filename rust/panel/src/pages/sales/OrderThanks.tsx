import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { MessageSquareHeart, Paperclip, Star } from 'lucide-react';
import { materialAdd } from '@/api/materials';
import { orderThanks, setStages, type Order, type OrderOut, type Thanks } from '@/api/sales';
import { Badge, Button, Checkbox, Input, Switch, Textarea, cn, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { uploadFile } from '../content/uploads';

const COPY = {
  tr: {
    ask: 'Teslimden sonra müşteriden video ve yorum iste', asked: 'İstendi, cevap bekleniyor', refused: 'İstemedi', unreachable: 'Mesaj ulaşmadı',
    title: 'Müşterinin videosu ve yorumu', review: 'Ne dedi?', file: 'Video ya da fotoğraf ekle', files: (n: number) => `${n} dosya`,
    share: 'Paylaşmamıza izin verdi', said: 'İzin verirken yazdığı', save: 'Kaydet', no: 'İstemedi', markAsked: 'İstedim', reviews: 'Müşteri yorumları',
    shareable: 'Paylaşılabilir', until: (d: string) => `${d} tarihine kadar`, stars: (n: number) => `${n} yıldız`,
  },
  en: {
    ask: 'Ask customers for a video and a review after delivery', asked: 'Asked, waiting for an answer', refused: 'Said no', unreachable: 'The message did not get through',
    title: 'The customer’s video and review', review: 'What did they say?', file: 'Add a video or photo', files: (n: number) => `${n} file(s)`,
    share: 'They allowed us to share it', said: 'What they wrote when allowing it', save: 'Save', no: 'Said no', markAsked: 'I asked', reviews: 'Customer reviews',
    shareable: 'May be shared', until: (d: string) => `until ${d}`, stars: (n: number) => `${n} star${n === 1 ? '' : 's'}`,
  },
};
const useCopy = () => {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
};

/** Whether customers are asked at all: off until a person turns it on, because it writes to them. */
export function AskCustomers({ on }: { on: boolean }) {
  const { t } = useTranslation();
  const copy = useCopy();
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: (ask_customers: boolean) => setStages({ ask_customers }),
    onSuccess: () => client.invalidateQueries({ queryKey: ['sales-orders'] }),
    onError: (e) => toast.error(errorMessage(t, e)),
  });
  return (
    <label className="flex w-fit cursor-pointer items-center gap-3 rounded-lg border border-border bg-surface px-3 py-2 text-sm font-medium">
      <Switch checked={save.isPending ? !!save.variables : on} disabled={save.isPending} onCheckedChange={(v) => save.mutate(v)} />
      {copy.ask}
    </label>
  );
}

function Stars({ n, onPick }: { n: number; onPick?: (n: number) => void }) {
  const copy = useCopy();
  if (!onPick) return <span role="img" aria-label={copy.stars(n)} className="inline-flex text-warning">{[1, 2, 3, 4, 5].map((i) => <Star key={i} aria-hidden="true" className={cn('h-3.5 w-3.5', i <= n && 'fill-current')} />)}</span>;
  return (
    <span className="inline-flex">
      {[1, 2, 3, 4, 5].map((i) => (
        <button key={i} type="button" aria-label={copy.stars(i)} aria-pressed={i <= n} onClick={() => onPick(i === n ? 0 : i)} className="p-1 text-warning focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <Star aria-hidden="true" className={cn('h-5 w-5', i <= n && 'fill-current')} />
        </button>
      ))}
    </span>
  );
}

/** What the customer gave, as it is kept. */
function Given({ thanks }: { thanks: Thanks }) {
  const { i18n } = useTranslation();
  const copy = useCopy();
  return (
    <div className="space-y-1.5 text-sm">
      {thanks.stars ? <Stars n={thanks.stars} /> : null}
      {thanks.review && <blockquote className="[overflow-wrap:anywhere]">“{thanks.review}”</blockquote>}
      <p className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        {!!thanks.material_ids?.length && <span className="inline-flex items-center gap-1"><Paperclip aria-hidden="true" className="h-3.5 w-3.5" />{copy.files(thanks.material_ids.length)}</span>}
        {thanks.may_share && <Badge size="sm" tone="success">{copy.shareable}</Badge>}
        {thanks.may_share && thanks.until && <span>{copy.until(new Date(`${thanks.until}T12:00:00`).toLocaleDateString(i18n.language, { day: 'numeric', month: 'long', year: 'numeric' }))}</span>}
      </p>
    </div>
  );
}

/** A done order's customer: whether they were asked, and what they answered, also written by hand. */
export function OrderThanks({ order }: { order: Order }) {
  const { t } = useTranslation();
  const copy = useCopy();
  const client = useQueryClient();
  const { thanks } = order;
  const [review, setReview] = useState('');
  const [stars, setStars] = useState(0);
  const [file, setFile] = useState<File | null>(null);
  const [share, setShare] = useState(false);
  const [said, setSaid] = useState('');
  const save = useMutation({
    mutationFn: async (state: Thanks['state']) => {
      if (state !== 'given') return orderThanks(order.id, { state });
      const ids: string[] = [];
      if (file) {
        const key = crypto.randomUUID();
        const file_id = await uploadFile(file, key);
        const { material } = await materialAdd({ request_key: key, file_id, genel: true, origin: { kind: 'real' }, title: order.product.slice(0, 120) });
        ids.push(material.id);
      }
      return orderThanks(order.id, {
        state, ...(ids.length ? { material_ids: ids } : {}), ...(review.trim() ? { review: review.trim() } : {}), ...(stars ? { stars } : {}),
        ...(share ? { may_share: true, said: said.trim() } : {}),
      });
    },
    onSuccess: () => client.invalidateQueries({ queryKey: ['sales-orders'] }),
    onError: (e) => toast.error(errorMessage(t, e)),
  });
  // A file is kept only with a yes; a yes is kept with their words.
  const ready = (!!review.trim() || !!stars || !!file) && (!file || share) && (!share || !!said.trim());
  return (
    <section aria-label={copy.title} className="space-y-3 rounded-md border border-border p-3">
      <h3 className="flex items-center gap-1.5 text-sm font-semibold"><MessageSquareHeart aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{copy.title}</h3>
      {thanks?.state === 'given' ? <Given thanks={thanks} /> : (
        <>
          {thanks && <p className="text-sm text-muted-foreground">{copy[thanks.state as 'asked' | 'refused' | 'unreachable']}</p>}
          {thanks?.state !== 'refused' && (
            <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (ready && !save.isPending) save.mutate('given'); }}>
              <Textarea rows={2} maxLength={1000} aria-label={copy.review} placeholder={copy.review} value={review} onChange={(e) => setReview(e.target.value)} />
              <div className="flex flex-wrap items-center gap-3">
                <Stars n={stars} onPick={setStars} />
                <label className="inline-flex min-w-0 cursor-pointer items-center gap-1.5 text-sm font-medium text-primary focus-within:ring-2 focus-within:ring-ring">
                  <Paperclip aria-hidden="true" className="h-4 w-4 shrink-0" /><span className="truncate">{file?.name ?? copy.file}</span>
                  <input type="file" accept="image/*,video/mp4,video/quicktime" className="sr-only" aria-label={copy.file} onChange={(e) => setFile(e.target.files?.[0] ?? null)} />
                </label>
              </div>
              <label className="flex items-center gap-2 text-sm"><Checkbox checked={share} onCheckedChange={(v) => setShare(v === true)} />{copy.share}</label>
              {share && <Input required maxLength={1000} aria-label={copy.said} placeholder={copy.said} value={said} onChange={(e) => setSaid(e.target.value)} />}
              <div className="flex flex-wrap gap-2">
                <Button type="submit" size="sm" loading={save.isPending && save.variables === 'given'} disabled={!ready || save.isPending}>{copy.save}</Button>
                {!thanks && <Button type="button" size="sm" variant="outline" disabled={save.isPending} onClick={() => save.mutate('asked')}>{copy.markAsked}</Button>}
                <Button type="button" size="sm" variant="ghost" disabled={save.isPending} onClick={() => save.mutate('refused')}>{copy.no}</Button>
              </div>
            </form>
          )}
        </>
      )}
    </section>
  );
}

/** Every customer's words in one place, the newest first. */
export function ReviewList({ items, onOpen }: { items: OrderOut[]; onOpen: (id: string) => void }) {
  const copy = useCopy();
  const said = items.filter((i) => i.order.thanks?.review || i.order.thanks?.stars);
  if (!said.length) return null;
  return (
    <section aria-label={copy.reviews} className="space-y-2">
      <h2 className="text-sm font-semibold">{copy.reviews}</h2>
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        {said.map(({ order }) => (
          <li key={order.id}>
            <button type="button" onClick={() => onOpen(order.id)} className="h-full w-full rounded-lg border border-border bg-surface p-3 text-left hover:border-border-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <Given thanks={order.thanks!} />
              <p className="mt-2 text-xs text-muted-foreground">{order.product}</p>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
