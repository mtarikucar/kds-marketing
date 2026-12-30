import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { isPlain, readMail, tidyMail } from './readMail';

/** `*word*` is how plain text email writes bold. */
const BOLD = /(?<=^|\s)\*([^\s*](?:[^*\n]*[^\s*])?)\*(?=$|[\s.,:;!?])/gm;

function Words({ text, plain }: { text: string; plain: boolean }) {
  const shown = tidyMail(text, plain);
  if (!shown) return null;
  return (
    <p className="my-1.5 whitespace-pre-wrap text-sm leading-6 [overflow-wrap:anywhere]">
      {shown.split(BOLD).map((piece, n) => (n % 2 ? <strong key={n}>{piece}</strong> : piece))}
    </p>
  );
}

/** An earlier email: whose it is, its words, then the ones it quotes in turn. */
function Earlier({ head, body }: { head: string; body: string }) {
  const plain = isPlain(body);
  return (
    <div className="my-1.5 min-w-0 border-s-2 border-border-strong ps-3 text-muted-foreground">
      {head && <p className="whitespace-pre-line text-xs [overflow-wrap:anywhere]">{head}</p>}
      {readMail(body).map((part, n) => (part.kind === 'text' ? <Words key={n} text={part.text} plain={plain} /> : <Earlier key={n} {...part} />))}
    </div>
  );
}

function Folded({ head, body }: { head: string; body: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const id = useId();
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen((v) => !v)}
        className="tap my-1 inline-flex items-center gap-1 rounded-md text-xs text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Chevron className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        {t(open ? 'inbox.quoted.hide' : 'inbox.quoted.show')}
      </button>
      {open && <div id={id}><Earlier head={head} body={body} /></div>}
    </>
  );
}

/** An email in the thread: what its writer wrote now; the emails it answers open on demand. */
export function MailText({ body, subject }: { body: string; subject?: string | null }) {
  const plain = isPlain(body);
  return (
    <>
      {readMail(body, subject).map((part, n) => (part.kind === 'text' ? <Words key={n} text={part.text} plain={plain} /> : part.folded ? <Folded key={n} {...part} /> : <Earlier key={n} {...part} />))}
    </>
  );
}
