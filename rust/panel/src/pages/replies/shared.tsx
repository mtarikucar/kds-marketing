import { useState, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import * as api from '@/api/community';
import type { CommunityOut, CommunitySettings, SavedReply } from '@/api/community';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, Textarea } from '@/components/ui';
import { can } from '@/lib/roles';
import { selectClass, useInboxKey, useInboxMutation } from '../InboxShared';
import { useWords } from './words';

/** The public side in one read, shared by every part of this module's screen. */
export function useCommunity(enabled = true) {
  const key = useInboxKey();
  const session = useSession();
  return useQuery({
    queryKey: [...key, 'community'],
    queryFn: api.getCommunity,
    enabled: enabled && can(session.data, 'inbox.work'),
  });
}
/** Replaces the given parts of the settings. */
export const useSettings = (onSuccess?: () => void, said?: string) =>
  useInboxMutation((input: Partial<CommunitySettings>) => api.setCommunity(input), onSuccess, said);

/** Takes "saved" off the button at the next touch of the form. */
export function fresh(save: { isSuccess: boolean; reset: () => void }) {
  const forget = () => { if (save.isSuccess) save.reset(); };
  return { onChange: forget, onClick: forget };
}

export interface PartProps {
  data: CommunityOut;
  /** Whether the reader may change the settings (`inbox.manage`). */
  manage: boolean;
}

export function Section({ title, action, children, id }: { title: string; action?: ReactNode; children: ReactNode; id?: string }) {
  return (
    <section id={id} aria-label={title} className="min-w-0 rounded-lg border border-border bg-surface">
      <header className="flex min-h-14 flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-2">
        <h2 className="text-sm font-semibold">{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

/** Asks for one text and gives it back; the button waits for the call. */
export function AskText({
  open, onOpenChange, title, label, confirm, pending, error, onSubmit, children, optional,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  label: string;
  confirm: string;
  pending: boolean;
  error: unknown;
  onSubmit: (text: string) => void;
  children?: ReactNode;
  optional?: boolean;
}) {
  const w = useWords();
  const [text, setText] = useState('');
  const ready = (optional || !!text.trim()) && !pending;
  return (
    <Dialog open={open} onOpenChange={(next) => { if (!pending) { setText(''); onOpenChange(next); } }}>
      <DialogContent aria-describedby={undefined} dismissible={!pending}>
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (ready) onSubmit(text.trim()); }}>
          <DialogHeader className="pr-7"><DialogTitle>{title}</DialogTitle></DialogHeader>
          <Field label={label}>{({ id }) => <Textarea id={id} rows={4} maxLength={2000} value={text} onChange={(e) => setText(e.target.value)} />}</Field>
          {children}
          <ErrorCallout error={error} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={pending} onClick={() => { setText(''); onOpenChange(false); }}>{w.cancel}</Button>
            <Button type="submit" loading={pending} disabled={!ready}>{confirm}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** A saved reply put into a reply box: everything but the crisis statements nobody approved. */
export function ReplyPicker({ onPick }: { onPick: (text: string) => void }) {
  const w = useWords();
  const community = useCommunity();
  const usable = (community.data?.settings.replies ?? []).filter((r) => !api.isCrisisSituation(r.situation) || r.approved);
  if (!usable.length) return null;
  const by = new Map<SavedReply['situation'], SavedReply[]>();
  for (const r of usable) by.set(r.situation, [...(by.get(r.situation) ?? []), r]);
  return (
    <select
      className={`${selectClass} max-w-full sm:w-52`}
      aria-label={w.answers.pick}
      value=""
      onChange={(e) => {
        const picked = usable.find((r) => r.key === e.target.value);
        if (picked) onPick(picked.text);
      }}
    >
      <option value="">{w.answers.pick}</option>
      {[...by].map(([situation, rows]) => (
        <optgroup key={situation} label={w.answers.situations[situation]}>
          {rows.map((r) => <option key={r.key} value={r.key}>{r.text}</option>)}
        </optgroup>
      ))}
    </select>
  );
}
