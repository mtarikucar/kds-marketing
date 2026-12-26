import { useEffect, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useParams } from 'react-router-dom';
import { Link2Off, PartyPopper } from 'lucide-react';
import { isApiError } from '@/api/client';
import { intakePage, intakeSend } from '@/api/setup';
import { Button, Callout, Field, Input, LanguageSwitcher, Skeleton, Textarea } from '@/components/ui';
import { setupWords } from './setup/words';

const COPY = {
  tr: { title: 'Seni tanıyalım', lead: 'Bildiklerini yaz, gerisini boş bırak.', name: 'Adın', send: 'Gönder', thanks: 'Teşekkürler, ulaştı', more: 'Bir şey daha ekle', gone: 'Bu bağlantı artık açık değil', goneNext: 'Yenisini sana gönderen kişiden iste.', failed: 'Açılamadı', retry: 'Yeniden dene', notSent: 'Gönderilemedi. İnternetini kontrol edip yeniden dene.', empty: 'En az bir soruyu yanıtla.' },
  en: { title: 'Let us get to know you', lead: 'Write what you know and leave the rest empty.', name: 'Your name', send: 'Send', thanks: 'Thank you, it arrived', more: 'Add something', gone: 'This link is no longer open', goneNext: 'Ask whoever sent it for a new one.', failed: 'It did not open', retry: 'Try again', notSent: 'It could not be sent. Check your connection and try again.', empty: 'Answer at least one question.' },
};

/** What was typed and not sent yet, kept on this phone: a call in the middle loses nothing. */
function useDraft(token: string) {
  const key = `jeeta.intake.${token.slice(-12)}`;
  const [draft, setDraft] = useState<Record<string, string>>(() => {
    try {
      return JSON.parse(window.localStorage.getItem(key) ?? '{}') as Record<string, string>;
    } catch {
      return {};
    }
  });
  useEffect(() => {
    try {
      if (Object.keys(draft).length) window.localStorage.setItem(key, JSON.stringify(draft));
      else window.localStorage.removeItem(key);
    } catch {
      // Private browsing: it is kept while the page is open.
    }
  }, [key, draft]);
  return [draft, setDraft] as const;
}

/** `/tanisma/:token`: what a new business tells about itself, on a phone, with no account. */
export function IntakePage() {
  const { i18n } = useTranslation();
  const copy = i18n.language?.startsWith('en') ? COPY.en : COPY.tr;
  const w = setupWords(i18n.language);
  const { token = '' } = useParams();
  const client = useQueryClient();
  const page = useQuery({ queryKey: ['intake', token], queryFn: () => intakePage(token), retry: false, refetchOnWindowFocus: false });
  const [draft, setDraft] = useDraft(token);
  const [name, setName] = useState('');
  const [sent, setSent] = useState(false);
  const [empty, setEmpty] = useState(false);
  const send = useMutation({
    mutationFn: () => {
      const answers = Object.fromEntries(Object.entries(draft).filter(([, v]) => v.trim()));
      return intakeSend(token, { name: name.trim(), answers });
    },
    onSuccess: (out) => {
      client.setQueryData(['intake', token], out);
      setDraft({});
      setSent(true);
      window.scrollTo?.(0, 0);
    },
  });
  const p = page.data;
  useEffect(() => { if (p) document.title = `${p.business} · ${copy.title}`; }, [p, copy.title]);
  const gone = (e: unknown) => isApiError(e) && e.status === 404;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const none = !Object.values(draft).some((v) => v.trim());
    setEmpty(none);
    if (!none) send.mutate();
  };
  return (
    <div className="min-h-screen bg-background">
      <main id="main-content" className="mx-auto w-full max-w-xl px-4 pb-16 pt-5">
        <LanguageSwitcher />
        {page.isPending ? <Skeleton className="mt-8 h-64 w-full" /> : !p || gone(send.error) ? (
          <div className="flex flex-col items-center gap-2 py-20 text-center">
            <Link2Off aria-hidden="true" className="h-10 w-10 text-muted-foreground" />
            <h1 className="text-xl font-semibold">{gone(page.error) || gone(send.error) ? copy.gone : copy.failed}</h1>
            {gone(page.error) || gone(send.error) ? <p className="text-muted-foreground">{copy.goneNext}</p> : <Button variant="outline" onClick={() => void page.refetch()}>{copy.retry}</Button>}
          </div>
        ) : sent ? (
          <div className="flex flex-col items-center gap-3 py-20 text-center">
            <PartyPopper aria-hidden="true" className="h-10 w-10 text-success" />
            <h1 className="text-xl font-semibold">{copy.thanks}</h1>
            <Button variant="outline" onClick={() => setSent(false)}>{copy.more}</Button>
          </div>
        ) : (
          <form className="flex flex-col gap-6" onSubmit={submit}>
            <header className="mt-6">
              <p className="font-medium [overflow-wrap:anywhere]">{p.business}</p>
              <h1 className="mt-1 text-3xl font-semibold tracking-tight">{copy.title}</h1>
              <p className="mt-2 text-muted-foreground">{copy.lead}</p>
            </header>
            {p.questions.map((key) => {
              const [ask, hint] = w.questions[key] ?? [key, ''];
              return (
                <Field key={key} label={ask} hint={hint || undefined}>
                  {(ids) => <Textarea id={ids.id} aria-describedby={ids.describedBy} rows={3} maxLength={1500} value={draft[key] ?? ''} onChange={(e) => setDraft((d) => ({ ...d, [key]: e.target.value }))} />}
                </Field>
              );
            })}
            <Field label={copy.name} required>
              {(ids) => <Input id={ids.id} required maxLength={120} autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} />}
            </Field>
            {(send.error || empty) && <Callout tone="danger">{empty ? copy.empty : copy.notSent}</Callout>}
            <Button type="submit" size="lg" loading={send.isPending}>{copy.send}</Button>
          </form>
        )}
      </main>
    </div>
  );
}
