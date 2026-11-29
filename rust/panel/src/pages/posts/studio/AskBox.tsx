import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { areaRedo } from '@/api/content';
import type { Consequence, NodeRequest, StudioNode } from '@/api/postsStudio';
import { Button } from '@/components/ui';
import { useStudioWrite } from './queries';
import { consequenceLines } from './words';

const MAX = 2000;
const field = 'min-h-11 w-full min-w-0 rounded-md border border-input bg-background px-3 py-2 text-base sm:text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';

/**
 * "Ne değişsin?" (design 2026-11-29 §7.2, §11.4 item 5): one input scoped to the node; sending it
 * is `content.area_redo` with the node, which wakes the agent at once. The node's standing
 * requests show under it with what the page waits for. On a delivered production the consequence
 * line sits above the input.
 */
export function AskBox({
  projectId,
  node,
  requests,
  consequence,
  sayConsequence = true,
  waitLine,
}: {
  projectId: string;
  node: StudioNode;
  requests: NodeRequest[];
  consequence: Consequence | null;
  /** `false` when the panel says it already, above everything that takes posts back. */
  sayConsequence?: boolean;
  /** The node's own sentence (what it waits for, until when), said after a request. */
  waitLine: string | null;
}) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const [note, setNote] = useState('');
  const [sentNote, setSentNote] = useState<string | null>(null);
  const ask = node.actions.ask!;
  const send = useStudioWrite(
    (text: string) => areaRedo(projectId, { package_revision: ask.package_revision, note: text, node: node.id }),
    (_out, text) => { setNote(''); setSentNote(text); },
    { projectId, nodeId: node.id, delivered: !!consequence },
  );
  const text = note.trim();
  const open = requests.filter((r) => !r.answered_at && r.kind === 'note' && r.note);
  const shown = open.length ? open.map((r) => r.note!) : sentNote ? [sentNote] : [];
  const lines = sayConsequence ? consequenceLines(t, consequence, i18n.language) : [];
  return (
    <section aria-labelledby={`${id}-label`} className="space-y-2 border-t border-border pt-4">
      {lines.map((line) => <p key={line} className="text-sm text-muted-foreground">{line}</p>)}
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (text && text.length <= MAX && !send.isPending) send.mutate(text);
        }}
      >
        <label className="min-w-0 flex-[1_1_14rem]">
          <span id={`${id}-label`} className="mb-1 block text-[13px] font-medium text-muted-foreground">{t('postsStudio.ask.label')}</span>
          <input className={field} maxLength={MAX} placeholder={t('postsStudio.ask.placeholder')} value={note} onChange={(e) => setNote(e.target.value)} />
        </label>
        <Button type="submit" disabled={!text} loading={send.isPending}>{t('postsStudio.ask.send')}</Button>
      </form>
      {shown.map((n) => (
        <div key={n} role="status" className="rounded-lg bg-surface-muted px-3 py-2 text-sm">
          <p className="[overflow-wrap:anywhere]">“{n}”</p>
          <p className="text-muted-foreground">{waitLine ? t('postsStudio.ask.sentWait', { wait: waitLine }) : t('postsStudio.ask.sent')}</p>
        </div>
      ))}
    </section>
  );
}
