import { Check, Play } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { cn } from '@/components/ui';

/** One slide of a post: an address to show it by, if there is one, and one to use when that fails. */
export interface Slide {
  url: string | null;
  fallback?: string | null;
  video: boolean;
}

/** `note` as it is sent: the slides it is about first, when the reader marked any. */
export function aboutSlides(note: string, picked: readonly number[], word: string): string {
  if (!picked.length) return note;
  return `${word} ${[...picked].sort((a, b) => a - b).map((i) => i + 1).join(', ')}: ${note}`;
}

/** The slides of a post, to mark the ones a change is about. Nothing for a post of one picture. */
export function SlidePicker({ slides, picked, onPick }: { slides: Slide[]; picked: readonly number[]; onPick: (picked: number[]) => void }) {
  const { t } = useTranslation();
  if (slides.length < 2) return null;
  return (
    <div role="group" aria-label={t('postsPage.media.label')} className="flex flex-wrap gap-2">
      {slides.map((s, i) => {
        const on = picked.includes(i);
        return (
          <button
            key={i}
            type="button"
            aria-pressed={on}
            aria-label={t('postsPage.media.slide', { n: i + 1, count: slides.length })}
            onClick={() => onPick(on ? picked.filter((p) => p !== i) : [...picked, i])}
            className={cn('relative h-14 w-14 overflow-hidden rounded-lg border-2 bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', on ? 'border-primary' : 'border-transparent')}
          >
            {s.url && !s.video && <img src={s.url} alt="" className="h-full w-full object-cover" loading="lazy" decoding="async" onError={(e) => {
              const img = e.currentTarget;
              if (s.fallback && img.getAttribute('src') !== s.fallback) img.src = s.fallback;
              else img.hidden = true;
            }} />}
            {s.video && <Play aria-hidden="true" className="mx-auto h-5 w-5 text-muted-foreground" />}
            <span aria-hidden="true" className={cn('absolute bottom-0.5 end-0.5 flex h-5 min-w-5 items-center justify-center rounded px-1 text-xs font-semibold', on ? 'bg-primary text-primary-foreground' : 'bg-black/55 text-white')}>
              {on ? <Check className="h-3.5 w-3.5" /> : i + 1}
            </span>
          </button>
        );
      })}
    </div>
  );
}
