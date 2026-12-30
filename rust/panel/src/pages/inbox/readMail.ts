/*
 * An email's stored text carries the whole mail: what its writer wrote now and, below it, the
 * emails it answers, as each mail program quotes them. The thread shows those emails as messages
 * of their own, so a mail is read here into the new words and the quoted ones. No word is dropped:
 * what is not recognised stays in the text. Answers written inside an earlier email that carries no
 * marks cannot be told from it, and open with it. Agents read the stored text itself, whole.
 */

export type MailPart =
  | { kind: 'text'; text: string }
  /** `head` says whose words these are, as the mail program wrote it; empty when it did not. */
  | { kind: 'quote'; head: string; body: string; folded: boolean };

/** "On … wrote:" in the languages mail programs use, each accented letter as any letter. */
const WROTE = /\b(?:wrote|writes|yazd.(?:\s*\([^)]*\))?|schrieb\b.*|a .crit|escribi.|ha scritto|schreef\b.*|escreveu)\s*:$/i;
const OPENS = /^(?:on|am|le|el|il|op|em)\s/i;
/** An address, or a day and its year: what a line naming an earlier email has. */
const ADDRESS_OR_DATE = /@|\b\d{4}\b/;
/** The header block Outlook puts above the email it answers. */
const FROM = /^\*?(?:from|kimden|g.nderen|von|de|da|van)\s*:/i;
const SENT = /^\*?(?:sent|date|g.nder(?:il|im|me)\S*(?: tarihi)?|tarih|gesendet|datum|envoy.|enviad[oa]( el)?|inviato|data|fecha|verzonden)\s*:/i;
const HEADER = /^\*?(?:to|kime|an|.|para|a|aan|cc|bilgi)\s*:/i;
const SUBJECT = /^\*?(?:subject|konu|betreff|objet|asunto|assunto|oggetto|onderwerp)\s*:/i;
const RULE = /^(?:_{5,}|-{2,}\s*(?:original message|.zg.n .leti|orijinal mesaj|urspr.ngliche nachricht)\s*-{2,})$/i;
/** What is forwarded was never in this conversation: it is the message, not its history. */
const FORWARDED_SUBJECT = /^\s*(?:\[[^\]]*\]\s*)*(?:fwd?|.lt|wg|tr|rv|enc)\s*:/i;
const FORWARDED = /^[>\s]*(?:-{2,}\s*forwarded message|begin forwarded message:|.letilen ileti ba.lang.c.\s*:)/i;

/** The most of a quote shown in place: one with an answer under it, or one that names no email. */
const SHORT_QUOTE = 400;

const isQuoted = (line: string | undefined) => !!line && line.startsWith('>');

/** Where the line that names an earlier email starts, when it ends on line `end`. */
function attribution(lines: string[], end: number, quoteFollows: boolean): number | null {
  if (!lines[end]!.trimEnd().endsWith(':')) return null;
  const joined = (from: number) => lines.slice(from, end + 1).map((l) => l.trim()).join(' ');
  // Mail programs wrap this line too: look for its start on the three lines above.
  let start = end;
  let opened = OPENS.test(lines[end]!.trim());
  for (let i = end - 1; !opened && i >= Math.max(0, end - 3) && lines[i]!.trim(); i--) {
    if (OPENS.test(lines[i]!.trim())) {
      start = i;
      opened = true;
    }
  }
  while (
    !opened && start > 0 && end - start < 3 && lines[start - 1]!.trim() &&
    (!ADDRESS_OR_DATE.test(joined(start)) || lines[start - 1]!.trimEnd().endsWith('<') || (!joined(start).includes('@') && lines[start - 1]!.includes('@')))
  ) start--;
  const line = joined(start);
  if (quoteFollows) return ADDRESS_OR_DATE.test(line) ? start : null;
  // With no marked quote below it, the line itself has to say that somebody wrote.
  return WROTE.test(line) && (line.includes('@') || (opened && ADDRESS_OR_DATE.test(line))) ? start : null;
}

/** The line after an Outlook header block that starts on `at`, if one does. */
function headerBlock(lines: string[], at: number): number | null {
  if (!FROM.test(lines[at]!.trim())) return null;
  let sent = false;
  let named = false;
  let end = at + 1;
  for (; end < lines.length && end < at + 10; end++) {
    const line = lines[end]!.trim();
    if (SENT.test(line)) sent = true;
    else if (HEADER.test(line) || SUBJECT.test(line)) named = true;
    // A long list of addresses goes on to the next line; the block ends at the first empty one after it.
    else if (!line && sent && named) break;
    else if (line && sent && named && !line.includes('@')) break;
  }
  // A trip or a form may read "From, Date, To" too: an email's block has an address or a subject.
  return sent && named && lines.slice(at, end).some((l) => l.includes('@') || SUBJECT.test(l.trim())) ? end : null;
}

/** An email's text in order: its own words, and the earlier emails it quotes. */
export function readMail(body: string, subject?: string | null): MailPart[] {
  // An address whose ">" went to the next line would read as a quote's mark.
  const text = body.replace(/\r\n?/g, '\n').replace(/(<[^\s<>]+@[^\s<>]+)\n>/g, '$1>');
  const whole: MailPart[] = [{ kind: 'text', text }];
  if (subject && FORWARDED_SUBJECT.test(subject)) return whole;
  const lines = text.split('\n');
  const parts: MailPart[] = [];
  let own: string[] = [];
  const quote = (head: string[], quoted: string[]) => {
    parts.push({ kind: 'text', text: own.join('\n') });
    own = [];
    parts.push({ kind: 'quote', head: head.map((l) => l.trim()).filter(Boolean).join(' ').replace(/< /g, '<'), body: quoted.join('\n'), folded: true });
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!;
    if (FORWARDED.test(line.trim())) {
      own.push(...lines.slice(i));
      break;
    }
    let next = i + 1;
    while (next < lines.length && !lines[next]!.trim()) next++;
    const start = isQuoted(line) ? null : attribution(lines, i, isQuoted(lines[next]));
    if (isQuoted(line) || (start !== null && isQuoted(lines[next]))) {
      // Marked with ">": the quote goes on over empty lines, as long as the mark comes back.
      const from = isQuoted(line) ? i : next;
      let end = from;
      for (let j = from; j < lines.length && (isQuoted(lines[j]) || !lines[j]!.trim()); j++) if (isQuoted(lines[j])) end = j + 1;
      const head = start === null ? [] : lines.slice(start, i + 1);
      if (start !== null) own.length -= i - start;
      quote(head, lines.slice(from, end).map((l) => l.replace(/^> ?/, '')));
      i = end - 1;
    } else if (start !== null) {
      // An email kept from its HTML has no marks: everything below the line is the earlier email.
      own.length -= i - start;
      quote(lines.slice(start, i + 1), lines.slice(i + 1));
      break;
    } else {
      const rule = RULE.test(line.trim());
      const at = rule ? next : i;
      const end = at < lines.length ? headerBlock(lines, at) : null;
      if (end === null) {
        own.push(line);
        continue;
      }
      quote(lines.slice(i, end).map((l) => `${l.trim()}\n`), lines.slice(end));
      break;
    }
  }
  parts.push({ kind: 'text', text: own.join('\n') });
  const kept = parts.filter((p) => p.kind === 'quote' || p.text.trim());
  // No words of its own: what it quotes is all it says.
  if (!kept.some((p) => p.kind === 'text')) return whole;
  // An answer below a short quote reads only with the quote in sight; one naming no email may be the writer's own list.
  return kept.map((p, n) => (p.kind === 'quote' && (n < kept.length - 1 || !p.head) && p.body.length <= SHORT_QUOTE ? { ...p, folded: false } : p));
}

/** Whether an email was written as plain text: what is kept of an HTML one has no empty line. */
export const isPlain = (body: string) => /\n[ \t]*\r?\n/.test(body);

const NEW_LINE_STARTS = /^\s*(?:[-*•–]\s|\d+[.)]\s|>|https?:)/;
const SENTENCE_ENDS = /[.!?:;]$/;

/**
 * Plain text email breaks its lines at about 76 characters; a bubble has a width of its own, so
 * those breaks go and the writer's own stay. A break is the program's when the next word would not
 * have fitted on the line and no sentence ended there. Only a mail with empty lines (`plain`) is
 * read so: one kept from its HTML has none, and every break in it is the writer's. Marks of
 * pictures (shown as files) and an address repeated as its own link go too.
 */
export function tidyMail(text: string, plain: boolean): string {
  const lines = text
    .replace(/\[cid:[^\]\s]+\]/gi, '')
    .replace(/([^\s<>()]+@[^\s<>()]+)<mailto:([^>\s]+)>/gi, (all, shown: string, link: string) => (shown.toLowerCase() === link.toLowerCase() ? shown : all))
    .split('\n')
    .map((l) => l.trimEnd());
  const wrapped = plain && lines.every((l) => l.length <= 80 || !l.trim().includes(' '));
  const out: string[] = [];
  let last = '';
  for (const line of lines) {
    const word = line.trim().split(' ')[0]!;
    if (wrapped && out.length && word && last.length >= 40 && !SENTENCE_ENDS.test(last) && last.length + 1 + word.length > 70 && !NEW_LINE_STARTS.test(line))
      out[out.length - 1] += ` ${line.trim()}`;
    else out.push(line);
    last = line;
  }
  return out.join('\n').replace(/\n{3,}/g, '\n\n').trim();
}
