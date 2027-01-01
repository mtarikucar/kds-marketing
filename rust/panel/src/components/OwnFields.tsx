import { useId, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ArrowDown, ArrowUp, ExternalLink, ListPlus, Plus, RotateCcw, Settings2, X } from 'lucide-react';
import { FIELD_TYPES, readOwnFields, saveOwnFields, saveOwnValues, type OwnField, type OwnFieldsOut, type OwnFieldType, type OwnValue } from '@/api/ownFields';
import { isApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { ErrorCallout } from '@/components/ErrorCallout';
import { Button, cn, Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, Field, IconButton, Input, Textarea } from '@/components/ui';
import { controlClass } from '@/components/ui/control';
import { errorMessage } from '@/lib/errors';
import { can } from '@/lib/roles';

/** A server has at most this many on one kind of record (`own_fields::MOST_FIELDS`). */
const MOST = 20;

/** One field of a record: what is written in it is saved when the person leaves it. */
function Value({ field, value, save }: { field: OwnField; value: OwnValue | undefined; save: (v: OwnValue) => Promise<unknown> }) {
  const { t } = useTranslation();
  const stored = value === undefined || value === null ? '' : String(value);
  const [typed, setTyped] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  const write = useMutation({ mutationFn: save, onSuccess: () => setTyped(null) });
  const shown = typed ?? stored;
  const put = (raw: string) => {
    const said = raw.trim();
    write.reset();
    setWrong(false);
    if (said === stored) { setTyped(null); return; }
    setTyped(raw);
    const number = field.type === 'number' && said !== '' ? Number(said.replace(/^([^.,]*),([^.,]*)$/, '$1.$2')) : null;
    // What is no number is never sent: as JSON it would read as empty and take away what is there.
    if (number !== null && !Number.isFinite(number)) { setWrong(true); return; }
    write.mutate(said === '' ? null : number ?? (field.type === 'yes_no' ? said === 'true' : said));
  };
  const options = field.type === 'yes_no'
    ? [['true', t('ownFields.yes')], ['false', t('ownFields.no')]]
    // A choice that was taken out of the list is still what this record says.
    : field.type === 'choice' ? [...new Set([...(field.choices ?? []), ...(stored ? [stored] : [])])].map((c) => [c, c]) : null;
  return (
    <Field label={field.name} error={wrong || (isApiError(write.error) && write.error.code === 'VALIDATION') ? t(`ownFields.wrong.${field.type}`) : write.isError ? errorMessage(t, write.error) : undefined}>
      {(ids) => options ? (
        <select id={ids.id} className={controlClass} aria-invalid={ids.invalid} aria-describedby={ids.describedBy} value={shown} onChange={(e) => put(e.target.value)}>
          <option value="">—</option>
          {options.map(([key, label]) => <option key={key} value={key}>{label}</option>)}
        </select>
      ) : (
        <span className="flex min-w-0 items-center gap-1">
          <Input id={ids.id} className="min-w-0 flex-1" aria-invalid={ids.invalid} aria-describedby={ids.describedBy}
            type={field.type === 'date' ? 'date' : field.type === 'link' ? 'url' : 'text'}
            inputMode={field.type === 'number' ? 'decimal' : undefined} maxLength={2000} value={shown}
            onChange={(e) => setTyped(e.target.value)} onBlur={(e) => put(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); } }} />
          {field.type === 'link' && /^https?:\/\//.test(stored) && (
            <a href={stored} target="_blank" rel="noreferrer" aria-label={t('ownFields.open', { name: field.name })} className="tap shrink-0 rounded p-2 text-muted-foreground hover:text-foreground"><ExternalLink className="h-4 w-4" aria-hidden="true" /></a>
          )}
        </span>
      )}
    </Field>
  );
}

interface Row { id: number; key?: string; name: string; type: OwnFieldType; choices: string }
const words = (choices: string) => choices.split('\n').map((c) => c.trim()).filter(Boolean);

/** Which fields the record has: name, type and order; one taken off waits below to be put back. */
function Editor({ module, out, onClose, onSaved }: { module: string; out: OwnFieldsOut; onClose: () => void; onSaved: () => Promise<unknown> }) {
  const { t } = useTranslation();
  const form = useId();
  const row = (f: OwnField, id: number): Row => ({ id, key: f.key, name: f.name, type: f.type, choices: (f.choices ?? []).join('\n') });
  const blank = (id: number): Row => ({ id, name: '', type: 'text', choices: '' });
  const [rows, setRows] = useState<Row[]>(() => out.fields.length ? out.fields.map(row) : [blank(0)]);
  const [off, setOff] = useState<Row[]>(() => (out.taken_off ?? []).map((f, i) => row(f, 1000 + i)));
  const [next, setNext] = useState(2000);
  const save = useMutation({
    mutationFn: () => saveOwnFields(module, rows.map((r) => ({
      ...(r.key ? { key: r.key } : { type: r.type }), name: r.name, ...(r.type === 'choice' && { choices: words(r.choices) }),
    }))),
    onSuccess: async () => { await onSaved(); onClose(); },
  });
  const change = (id: number, to: Partial<Row>) => setRows(rows.map((r) => (r.id === id ? { ...r, ...to } : r)));
  const move = (i: number, by: number) => {
    const moved = [...rows];
    [moved[i], moved[i + by]] = [moved[i + by], moved[i]];
    setRows(moved);
  };
  const take = (r: Row) => { setRows(rows.filter((x) => x.id !== r.id)); if (r.key) setOff([...off, r]); };
  const ready = rows.every((r) => r.name.trim() && (r.type !== 'choice' || words(r.choices).length > 0));
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="max-h-[92dvh] max-w-xl overflow-y-auto" aria-describedby={undefined}>
        <DialogHeader><DialogTitle>{t('ownFields.edit', { record: out.record })}</DialogTitle></DialogHeader>
        <form id={form} className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); if (ready && !save.isPending) save.mutate(); }}>
          <ol className="flex flex-col gap-2">
            {rows.map((r, i) => (
              <li key={r.id} className="flex flex-col gap-2 rounded-md border border-border p-2">
                <div className="flex min-w-0 flex-wrap items-center gap-1 sm:flex-nowrap">
                  <Input className="min-w-0 flex-1 basis-40" aria-label={t('ownFields.name')} placeholder={t('ownFields.name')} maxLength={60} autoFocus={!r.key && i === rows.length - 1} value={r.name} onChange={(e) => change(r.id, { name: e.target.value })} />
                  <select className={cn(controlClass, 'w-32 shrink-0')} aria-label={t('ownFields.type')} disabled={!!r.key} value={r.type} onChange={(e) => change(r.id, { type: e.target.value as OwnFieldType })}>
                    {FIELD_TYPES.map((type) => <option key={type} value={type}>{t(`ownFields.types.${type}`)}</option>)}
                  </select>
                  <IconButton type="button" aria-label={t('ownFields.up', { name: r.name })} disabled={i === 0} onClick={() => move(i, -1)}><ArrowUp className="h-4 w-4" aria-hidden="true" /></IconButton>
                  <IconButton type="button" aria-label={t('ownFields.down', { name: r.name })} disabled={i === rows.length - 1} onClick={() => move(i, 1)}><ArrowDown className="h-4 w-4" aria-hidden="true" /></IconButton>
                  <IconButton type="button" aria-label={t('ownFields.takeOff', { name: r.name })} onClick={() => take(r)}><X className="h-4 w-4" aria-hidden="true" /></IconButton>
                </div>
                {r.type === 'choice' && <Textarea rows={Math.min(6, words(r.choices).length + 1)} aria-label={t('ownFields.choices')} placeholder={t('ownFields.choices')} value={r.choices} onChange={(e) => change(r.id, { choices: e.target.value })} />}
              </li>
            ))}
          </ol>
          {rows.length < MOST && (
            <Button type="button" variant="ghost" size="sm" className="self-start" onClick={() => { setRows([...rows, blank(next)]); setNext(next + 1); }}>
              <Plus className="me-1 h-4 w-4" aria-hidden="true" />{t('ownFields.add')}
            </Button>
          )}
          {off.length > 0 && rows.length < MOST && (
            <ul aria-label={t('ownFields.takenOff')} className="flex flex-wrap gap-2 border-t border-border pt-3">
              {off.map((r) => (
                <li key={r.id}>
                  <Button type="button" variant="outline" size="sm" aria-label={t('ownFields.putBack', { name: r.name })} onClick={() => { setOff(off.filter((x) => x.id !== r.id)); setRows([...rows, r]); }}>
                    <RotateCcw className="me-1 h-3.5 w-3.5" aria-hidden="true" />{r.name}
                  </Button>
                </li>
              ))}
            </ul>
          )}
          <ErrorCallout error={save.error} />
        </form>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>{t('common.cancel')}</Button>
          <Button type="submit" form={form} loading={save.isPending} disabled={!ready}>{t('common.save')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function useOwnFields(module: string, record?: string) {
  const me = useSession().data;
  const key = ['own-fields', me?.current_workspace, module];
  const query = useQuery({ queryKey: [...key, record ?? null], queryFn: () => readOwnFields(module, record), enabled: !!me?.current_workspace, retry: false });
  return { key, query, manage: can(me, 'capabilities.manage') };
}

/**
 * The fields the business added to a module's record, filled in on the record itself. Nothing shows
 * to one who can neither fill nor add any. Without a `record` it is where the fields are chosen.
 */
export function OwnFields({ module, record, className }: { module: string; record?: string; className?: string }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const title = useId();
  const [editing, setEditing] = useState(false);
  const { key, query, manage } = useOwnFields(module, record);
  const out = query.data;
  const fields = out?.fields;
  if (query.isError && !(isApiError(query.error) && ['FORBIDDEN', 'NOT_FOUND'].includes(query.error.code))) return <div className={className}><ErrorCallout error={query.error} /></div>;
  if (!out || !fields || (fields.length === 0 && !manage)) return null;
  const values = out.records?.find((r) => r.record_id === record)?.values ?? {};
  const save = async (field: string, value: OwnValue) => {
    if (!record) return;
    client.setQueryData([...key, record], await saveOwnValues(module, record, { [field]: value }));
  };
  const editor = editing && <Editor module={module} out={out} onClose={() => setEditing(false)} onSaved={() => client.invalidateQueries({ queryKey: key })} />;
  if (fields.length === 0) return (
    <div className={className}>
      <Button type="button" variant="ghost" size="sm" className="text-muted-foreground" onClick={() => setEditing(true)}><Plus className="me-1 h-4 w-4" aria-hidden="true" />{t('ownFields.add')}</Button>
      {editor}
    </div>
  );
  return (
    <section aria-labelledby={title} className={cn('min-w-0', className)}>
      <div className="mb-2 flex items-center justify-between gap-2">
        <h3 id={title} className="text-sm font-semibold">{t('ownFields.title')}</h3>
        {manage && <IconButton type="button" aria-label={t('ownFields.choose')} onClick={() => setEditing(true)}><Settings2 className="h-4 w-4" aria-hidden="true" /></IconButton>}
      </div>
      {record ? (
        <div className="grid min-w-0 gap-3 sm:grid-cols-2">
          {fields.map((f) => <Value key={`${record}:${f.key}`} field={f} value={values[f.key]} save={(v) => save(f.key, v)} />)}
        </div>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border text-sm">
          {fields.map((f) => <li key={f.key} className="flex min-w-0 justify-between gap-3 px-3 py-2"><span className="min-w-0 truncate">{f.name}</span><span className="shrink-0 text-muted-foreground">{t(`ownFields.types.${f.type}`)}</span></li>)}
        </ul>
      )}
      {editor}
    </section>
  );
}

/** The same where the record is one card of many: the fields open from it, and cards share one read. */
export function OwnFieldsButton({ module, record, title }: { module: string; record: string; title: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { query } = useOwnFields(module);
  if (!query.data?.fields?.length) return null;
  return (
    <>
      <IconButton type="button" aria-label={t('ownFields.of', { name: title })} onClick={() => setOpen(true)}><ListPlus className="h-4 w-4" aria-hidden="true" /></IconButton>
      {open && (
        <Dialog open onOpenChange={setOpen}>
          <DialogContent className="max-h-[92dvh] max-w-lg overflow-y-auto" aria-describedby={undefined}>
            <DialogHeader><DialogTitle className="[overflow-wrap:anywhere]">{title}</DialogTitle></DialogHeader>
            <OwnFields module={module} record={record} />
          </DialogContent>
        </Dialog>
      )}
    </>
  );
}
