import { useEffect } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { Link2Off, Printer } from 'lucide-react';
import { isApiError } from '@/api/client';
import { reportPage } from '@/api/reviews';
import { Button, LanguageSwitcher, Skeleton } from '@/components/ui';
import { formatWhen } from '@/lib/format';
import { ReportBody } from './results/ReportBody';
import { spanWords, words as wordsIn } from './results/words';

const COPY = {
  tr: { pdf: 'PDF olarak kaydet', gone: 'Bu bağlantı artık açık değil', goneNext: 'Yenisini sana gönderen kişiden iste.', failed: 'Rapor açılamadı', retry: 'Yeniden dene' },
  en: { pdf: 'Save as PDF', gone: 'This link is no longer open', goneNext: 'Ask whoever sent it for a new one.', failed: 'The report did not open', retry: 'Try again' },
};

/** Paper is white: a dark screen prints with the light colours, and is dark again after. */
function usePaper() {
  useEffect(() => {
    const root = document.documentElement;
    let dark = false;
    const before = () => { dark = root.classList.contains('dark'); root.classList.remove('dark'); };
    const after = () => { if (dark) root.classList.add('dark'); };
    window.addEventListener('beforeprint', before);
    window.addEventListener('afterprint', after);
    return () => { window.removeEventListener('beforeprint', before); window.removeEventListener('afterprint', after); };
  }, []);
}

/** `/rapor/:token`: one report, for whoever was sent its link, with no account; prints to a PDF. */
export function ReportPage() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const w = wordsIn(i18n.language);
  const { token = '' } = useParams();
  const page = useQuery({ queryKey: ['report-page', token], queryFn: () => reportPage(token), retry: false });
  usePaper();
  const r = page.data;
  const title = r && `${w.kinds[r.review] ?? r.review}, ${spanWords(r.from, r.to, i18n.language)}`;
  useEffect(() => { if (r) document.title = `${r.business} · ${title}`; }, [r, title]);
  const gone = isApiError(page.error) && page.error.status < 500 && page.error.status !== 0;
  return (
    <div className="min-h-screen bg-background print:bg-white">
      <main id="main-content" className="mx-auto w-full max-w-3xl px-4 pb-16 pt-5 print:max-w-none print:p-0">
        <div className="flex items-center justify-between gap-3 print:hidden">
          <LanguageSwitcher />
          {r && <Button variant="outline" onClick={() => window.print()}><Printer aria-hidden="true" className="h-4 w-4" />{copy.pdf}</Button>}
        </div>
        {page.isPending ? <Skeleton className="mt-8 h-64 w-full" /> : !r ? (
          <div className="flex flex-col items-center gap-2 py-20 text-center">
            <Link2Off aria-hidden="true" className="h-10 w-10 text-muted-foreground" />
            <h1 className="text-xl font-semibold">{gone ? copy.gone : copy.failed}</h1>
            {gone ? <p className="text-muted-foreground">{copy.goneNext}</p> : <Button variant="outline" onClick={() => void page.refetch()}>{copy.retry}</Button>}
          </div>
        ) : (
          <article>
            <header className="mb-6 mt-6 print:mt-0">
              <p className="font-medium [overflow-wrap:anywhere]">{r.business}</p>
              <h1 className="mt-1 text-3xl font-semibold tracking-tight">{w.kinds[r.review] ?? r.review}</h1>
              <p className="text-muted-foreground">{spanWords(r.from, r.to, i18n.language)} · {formatWhen(r.written_at, i18n.language)}</p>
            </header>
            <ReportBody body={r} />
          </article>
        )}
      </main>
    </div>
  );
}
