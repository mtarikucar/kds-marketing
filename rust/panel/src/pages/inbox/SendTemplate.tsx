import { useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import { LayoutTemplate } from 'lucide-react';
import * as api from '@/api/inbox';
import type { MessageTemplate, ReplyWay, TemplateWay } from '@/api/types';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Button, Callout, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, Input } from '@/components/ui';
import { selectClass, useInboxMutation } from '../InboxShared';
import { TemplatePreview, useTemplates } from '../replies/Templates';
import { accountOf, isName, partLabel } from '../replies/templateText';
import { fill, useWords } from '../replies/words';

type Way = Extract<ReplyWay, { way: 'template' }>;

const keyOf = (t: MessageTemplate) => `${t.name}/${t.language}`;
/** How `template` may go now: a category Meta made up since goes by the stricter rule, as on the server. */
const wayOf = (way: Way, template: MessageTemplate): TemplateWay | undefined =>
  way.categories.find((c) => c.category === (template.category === 'utility' ? 'utility' : 'marketing'));

/** Writes first on WhatsApp after its window closed, with a template Meta approved. */
export function SendTemplate({ conversation, account, way, person, primary }: { conversation: string; account: string; way: Way; person: string; primary: boolean }) {
  const w = useWords();
  const [open, setOpen] = useState(false);
  // Kept while the dialog is closed: the same message pressed again is the same request.
  const keys = useRef(new Map<string, string>());
  return (
    <>
      <Button type="button" size="sm" variant={primary ? 'primary' : 'outline'} onClick={() => setOpen(true)}>
        <LayoutTemplate className="h-4 w-4" aria-hidden="true" />
        {w.templates.send}
      </Button>
      {open && <Picker conversation={conversation} account={account} way={way} person={person} keys={keys.current} onClose={() => setOpen(false)} />}
    </>
  );
}

function Picker({ conversation, account, way, person, keys, onClose }: { conversation: string; account: string; way: Way; person: string; keys: Map<string, string>; onClose: () => void }) {
  const w = useWords();
  const query = useTemplates();
  const held = accountOf(query.data?.accounts, account);
  const usable = (held?.templates ?? []).filter((t) => t.usable);
  const waiting = (held?.templates ?? []).filter((t) => t.status === 'pending').length;
  const [picked, setPicked] = useState('');
  const [typed, setTyped] = useState<Record<string, string>>({});
  // What goes now stands first, so the first look is at one that can be sent.
  const chosen = usable.find((t) => keyOf(t) === picked) ?? usable.find((t) => wayOf(way, t)?.open) ?? usable[0];
  const how = chosen && wayOf(way, chosen);
  const values = Object.fromEntries((chosen?.variables ?? []).map((name) => [name, typed[name] ?? (isName(name) && /\p{L}/u.test(person) ? person : '')]));
  const send = useInboxMutation(() => {
    const of = JSON.stringify([keyOf(chosen!), values]);
    const key = keys.get(of) ?? crypto.randomUUID();
    keys.set(of, key);
    return api.replyTemplate(conversation, { name: chosen!.name, language: chosen!.language, values }, how!.intent, key);
  }, () => { keys.clear(); onClose(); });
  const ready = !!chosen && !!how?.open && Object.values(values).every((v) => v.trim()) && !send.isPending;
  return (
    <Dialog open onOpenChange={(next) => { if (!next && !send.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!send.isPending}>
        {/* A dialog inside the composer's form: its submit must not reach the composer. */}
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); if (ready) send.mutate(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{w.templates.send}</DialogTitle></DialogHeader>
          <QueryState query={query}>
            {held?.error ? (
              <Callout tone="warning">{w.templates.unread} {fill(w.templates.metaSaid, { reason: held.error })}</Callout>
            ) : !chosen ? (
              <p className="text-sm text-muted-foreground">{w.templates.noneUsable}{waiting > 0 && ` ${fill(w.templates.waiting, { n: waiting })}`}</p>
            ) : (
              <>
                <Field label={w.templates.pick}>{({ id }) => (
                  <select id={id} className={selectClass} value={keyOf(chosen)} onChange={(e) => { send.reset(); setPicked(e.target.value); }}>
                    {usable.map((t) => <option key={keyOf(t)} value={keyOf(t)}>{t.name} · {w.templates.languages[t.language] ?? t.language}</option>)}
                  </select>
                )}</Field>
                {how && !how.open && <Callout tone="warning">{w.templates.closed[how.reason ?? ''] ?? w.templates.closed.other}</Callout>}
                {chosen.variables.map((name) => (
                  <Field key={name} label={partLabel(name)}>{({ id }) => <Input id={id} maxLength={500} value={values[name]} onChange={(e) => setTyped({ ...typed, [name]: e.target.value })} />}</Field>
                ))}
                <TemplatePreview template={chosen} values={values} />
                <p className="text-caption text-muted-foreground">{w.templates.fee}</p>
              </>
            )}
          </QueryState>
          <ErrorCallout error={send.error} />
          <DialogFooter>
            {!chosen && query.data ? (
              <Button asChild variant="outline"><Link to="/inbox/setup#templates">{w.templates.manage}</Link></Button>
            ) : (
              <>
                <Button type="button" variant="outline" disabled={send.isPending} onClick={onClose}>{w.cancel}</Button>
                <Button type="submit" loading={send.isPending} disabled={!ready}>{w.templates.sendNow}</Button>
              </>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
