import { useEffect, useRef, useState } from 'react';
import { useLocation } from 'react-router-dom';
import { useQuery } from '@tanstack/react-query';
import { Plus, Trash2 } from 'lucide-react';
import { isApiError } from '@/api/client';
import * as api from '@/api/inbox';
import type { MessageTemplate, TemplateAccount, TemplateCategory } from '@/api/types';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, ConfirmDialog, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, IconButton, Input, Textarea } from '@/components/ui';
import { KeepForm } from '@/lib/keepForm';
import { can } from '@/lib/roles';
import { selectClass, useInboxKey, useInboxMutation } from '../InboxShared';
import { Section } from './shared';
import { bodyFault, filled, partLabel, partsOf, templateName } from './templateText';
import { fill, useWords } from './words';

/** The WhatsApp templates as Meta holds them. While one waits for Meta, they are read again each minute. */
export function useTemplates() {
  const key = useInboxKey();
  const session = useSession();
  return useQuery({
    queryKey: [...key, 'whatsapp-templates'],
    queryFn: api.listTemplates,
    enabled: can(session.data, 'inbox.work'),
    refetchInterval: (query) => (query.state.data?.accounts.some((a) => a.templates.some((t) => t.status === 'pending')) ? 60_000 : false),
  });
}

/** Meta's refusal in its own words, else the plain error. */
function MetaError({ error }: { error: unknown }) {
  const w = useWords();
  if (isApiError(error) && typeof error.details.provider_error === 'string' && typeof error.details.reason === 'string')
    return <Callout tone="warning">{fill(w.templates.metaSaid, { reason: error.details.reason })}</Callout>;
  // A lost answer: Meta may have taken it, so it is looked for before it is sent again.
  if (isApiError(error) && (error.code === 'UPSTREAM_UNAVAILABLE' || error.code === 'NETWORK')) return <Callout tone="warning">{w.templates.unsure}</Callout>;
  return <ErrorCallout error={error} />;
}

/** The message as the customer reads it. */
export function TemplatePreview({ template, values }: { template: Pick<MessageTemplate, 'header' | 'body' | 'footer'>; values: Record<string, string> }) {
  const w = useWords();
  return (
    <figure className="min-w-0">
      <figcaption className="mb-1.5 text-sm font-medium">{w.templates.preview}</figcaption>
      <div data-testid="template-preview" className="max-w-md space-y-1.5 whitespace-pre-wrap rounded-lg bg-surface-muted px-3.5 py-2.5 text-sm [overflow-wrap:anywhere]">
        {template.header && <p className="font-semibold">{template.header}</p>}
        <p>{filled(template.body, values)}</p>
        {template.footer && <p className="text-caption text-muted-foreground">{template.footer}</p>}
      </div>
    </figure>
  );
}

function NewTemplate({ accounts, onClose }: { accounts: TemplateAccount[]; onClose: () => void }) {
  const w = useWords();
  // The language their templates are in already, else the browser's.
  const guess = [accounts.flatMap((a) => a.templates)[0]?.language, navigator.language.split('-')[0]].find((l) => l && l in w.templates.languages);
  const [account, setAccount] = useState(accounts[0].capability_id);
  const [name, setName] = useState('');
  const [category, setCategory] = useState<TemplateCategory>('utility');
  const [language, setLanguage] = useState(guess ?? 'en');
  const [body, setBody] = useState('');
  const [footer, setFooter] = useState('');
  const [examples, setExamples] = useState<Record<string, string>>({});
  const box = useRef<HTMLTextAreaElement>(null);
  const create = useInboxMutation((draft: api.TemplateDraft) => api.createTemplate(draft), onClose, w.templates.submitted);
  const parts = partsOf(body);
  const fault = bodyFault(body);
  const finalName = name.replace(/_$/, '');
  const ready = !!finalName && !!body.trim() && !fault && parts.every((p) => examples[p]?.trim()) && !create.isPending;
  const submit = () => {
    if (!ready) return;
    create.mutate({
      capability_id: account, name: finalName, language, category, body: body.trim(), footer: footer.trim() || undefined,
      examples: Object.fromEntries(parts.map((p) => [p, examples[p].trim()])),
    });
  };
  const addName = () => {
    const at = box.current?.selectionStart ?? body.length;
    setBody(`${body.slice(0, at)}{{customer_name}}${body.slice(at)}`);
    box.current?.focus();
  };
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !create.isPending) onClose(); }}>
      <DialogContent aria-describedby={undefined} dismissible={!create.isPending}>
        <KeepForm className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); submit(); }}>
          <DialogHeader className="pr-7"><DialogTitle>{w.templates.add}</DialogTitle></DialogHeader>
          {accounts.length > 1 && (
            <Field label={w.templates.number}>{({ id }) => <select id={id} className={selectClass} value={account} onChange={(e) => setAccount(e.target.value)}>{accounts.map((a) => <option key={a.capability_id} value={a.capability_id}>{a.name}</option>)}</select>}</Field>
          )}
          <Field label={w.templates.use}>{({ id }) => (
            <select id={id} className={selectClass} value={category} onChange={(e) => setCategory(e.target.value as TemplateCategory)}>
              {Object.entries(w.templates.uses).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </select>
          )}</Field>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label={w.templates.name}>{({ id }) => <Input id={id} maxLength={100} placeholder="order_ready" value={name} onChange={(e) => setName(templateName(e.target.value))} />}</Field>
            <Field label={w.templates.language}>{({ id }) => <select id={id} className={selectClass} value={language} onChange={(e) => setLanguage(e.target.value)}>{Object.entries(w.templates.languages).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select>}</Field>
          </div>
          <Field label={w.templates.body} error={fault ? w.templates.faults[fault] : undefined}>{({ id, describedBy, invalid }) => <Textarea id={id} ref={box} rows={4} maxLength={1024} aria-describedby={describedBy} aria-invalid={invalid || undefined} value={body} onChange={(e) => setBody(e.target.value)} />}</Field>
          <Button type="button" size="sm" variant="outline" className="-mt-2 self-start" onClick={addName}><Plus className="h-4 w-4" aria-hidden="true" />{w.templates.customer}</Button>
          {!fault && parts.map((part) => (
            <Field key={part} label={fill(w.templates.example, { name: partLabel(part) })}>{({ id }) => <Input id={id} maxLength={200} value={examples[part] ?? ''} onChange={(e) => setExamples({ ...examples, [part]: e.target.value })} />}</Field>
          ))}
          <Field label={w.templates.footer}>{({ id }) => <Input id={id} maxLength={60} value={footer} onChange={(e) => setFooter(e.target.value)} />}</Field>
          {body.trim() && !fault && <TemplatePreview template={{ body: body.trim(), footer: footer.trim() || undefined }} values={examples} />}
          <MetaError error={create.error} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={create.isPending} onClick={onClose}>{w.cancel}</Button>
            <Button type="submit" loading={create.isPending} disabled={!ready}>{w.templates.submit}</Button>
          </DialogFooter>
        </KeepForm>
      </DialogContent>
    </Dialog>
  );
}

const tone = (status: string) => (status === 'approved' ? 'success' : status === 'pending' || status === 'in_appeal' ? 'warning' : status === 'rejected' || status === 'disabled' ? 'danger' : 'neutral');

function Row({ template, onDelete }: { template: MessageTemplate; onDelete?: () => void }) {
  const w = useWords();
  const why = template.status === 'rejected' && template.rejected_reason
    ? fill(w.templates.rejectedFor, { reason: w.templates.rejected[template.rejected_reason] ?? template.rejected_reason.replace(/_/g, ' ') })
    : template.reason === 'template_not_plain' ? w.templates.notPlain : null;
  return (
    <li className="flex items-start gap-3 px-4 py-3 text-sm">
      <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1"><span className="font-medium">{template.name}</span><Badge tone={tone(template.status)}>{w.templates.status[template.status] ?? w.templates.another}</Badge></p>
        <p className="line-clamp-2 text-muted-foreground">{template.body}</p>
        <p className="text-caption text-muted-foreground">{w.templates.kinds[template.category] ?? w.templates.another} · {w.templates.languages[template.language] ?? template.language}</p>
        {why && <p className="text-caption">{why}</p>}
      </div>
      {onDelete && <IconButton type="button" size="sm" aria-label={`${w.remove}: ${template.name}`} onClick={onDelete}><Trash2 className="h-4 w-4" aria-hidden="true" /></IconButton>}
    </li>
  );
}

/** The texts Meta approved to be sent on WhatsApp at any time. Not there while no WhatsApp number is connected. */
export function WhatsappTemplates({ manage }: { manage: boolean }) {
  const w = useWords();
  const query = useTemplates();
  const [adding, setAdding] = useState(false);
  const [leaving, setLeaving] = useState<{ capability_id: string; name: string; language: string } | null>(null);
  const remove = useInboxMutation(() => api.deleteTemplate(leaving!), () => setLeaving(null), w.templates.deleted);
  const accounts = query.data?.accounts ?? [];
  // A conversation leads here by address; the section comes late, so it brings itself into view.
  const { hash } = useLocation();
  const there = hash === '#templates' && (query.isPending || accounts.length > 0);
  useEffect(() => { if (there) document.getElementById('templates')?.scrollIntoView?.(); }, [there]);
  // Without a number there is nothing to show; who was led here sees that it is being read.
  if ((query.isPending && hash !== '#templates') || (query.data && !accounts.length)) return null;
  return (
    <Section title={w.templates.title} action={manage && accounts.length > 0 && <Button size="sm" variant="outline" onClick={() => setAdding(true)}><Plus className="h-4 w-4" aria-hidden="true" />{w.templates.add}</Button>}>
      <QueryState query={query}>
        {accounts.map((account) => (
          <div key={account.capability_id} className="border-b border-border last:border-0">
            {accounts.length > 1 && <h3 className="px-4 pt-3 text-sm font-medium">{account.name}</h3>}
            {account.error ? (
              <div className="p-4"><Callout tone="warning">{w.templates.unread} {fill(w.templates.metaSaid, { reason: account.error })}</Callout></div>
            ) : account.templates.length === 0 ? (
              <p className="p-4 text-sm text-muted-foreground">{w.templates.none} {w.templates.noneHint}</p>
            ) : (
              <ul className="divide-y divide-border">
                {account.templates.map((template) => (
                  <Row key={template.id} template={template} onDelete={manage ? () => { remove.reset(); setLeaving({ capability_id: account.capability_id, name: template.name, language: template.language }); } : undefined} />
                ))}
              </ul>
            )}
          </div>
        ))}
      </QueryState>
      {remove.error && <div className="p-4"><MetaError error={remove.error} /></div>}
      {adding && <NewTemplate accounts={accounts} onClose={() => setAdding(false)} />}
      <ConfirmDialog
        open={!!leaving && !remove.error}
        onOpenChange={(open) => { if (!open) setLeaving(null); }}
        title={fill(w.templates.deleteTitle, { name: leaving?.name ?? '' })}
        description={w.templates.deleteText}
        confirmLabel={w.remove}
        tone="danger"
        loading={remove.isPending}
        onConfirm={() => remove.mutate()}
      />
    </Section>
  );
}
