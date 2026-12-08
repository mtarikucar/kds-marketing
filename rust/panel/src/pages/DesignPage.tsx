import { lazy, Suspense, useState, type FormEvent } from 'react';
import { Link, useParams } from 'react-router-dom';
import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { Download, DraftingCompass, Send } from 'lucide-react';
import {
  designFilePath, getDesign, listDesigns, sendDesign,
  type CheckResult, type Design, type DesignFile, type DesignProcess, type DesignVersion,
  type Measurements, type OpenItem,
} from '@/api/designs';
import { isApiError } from '@/api/client';
import { useSession } from '@/auth/useSession';
import { QueryState } from '@/components/QueryState';
import { Badge, Button, Callout, EmptyState, Field, Input, PageHeader, Textarea, cn, toast } from '@/components/ui';
import { errorMessage } from '@/lib/errors';
import { formatDateTime } from '@/lib/format';
import { useDesignCopy, type DesignCopy, type DesignCopyKey } from './design/copy';

const Viewer = lazy(() => import('./design/Viewer'));

/** How often the page reads again: a part an agent saves shows up without a reload. */
const REFRESH_MS = 4000;

const PROCESS: Record<DesignProcess, DesignCopyKey> = {
  sheet: 'processSheet', cnc: 'processCnc', printing: 'processPrinting', none: 'processNone',
};
const RESULT_TONE: Record<CheckResult, 'success' | 'danger' | 'warning'> = {
  passed: 'success', failed: 'danger', unchecked: 'warning', warning: 'warning',
};
const WORKSHOP_WORD: Record<CheckResult, DesignCopyKey> = {
  passed: 'workshopPassed', failed: 'workshopFailed', unchecked: 'workshopUnchecked', warning: 'workshopWarning',
};

/** Text an agent wrote with decimal points, read with the language's decimal mark. */
function localised(text: string, language: string): string {
  return language.startsWith('tr') ? text.replace(/(\d)\.(\d)/g, '$1,$2') : text;
}
function number(value: number, language: string, digits = 2): string {
  return new Intl.NumberFormat(language.startsWith('tr') ? 'tr-TR' : 'en-GB', { maximumFractionDigits: digits }).format(value);
}
function day(iso: string, language: string): string {
  const date = new Date(`${iso}T00:00:00`);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat(language.startsWith('tr') ? 'tr-TR' : 'en-GB', { dateStyle: 'medium' }).format(date);
}

function StatusBadge({ design, copy }: { design: Design; copy: DesignCopy }) {
  if (design.status === 'sent') return <Badge tone="info" size="sm">{copy('statusSent')}</Badge>;
  if (design.status === 'open_items') return <Badge tone="warning" size="sm">{copy('statusOpen', { n: design.open_items })}</Badge>;
  return <Badge tone="success" size="sm">{copy('statusReady')}</Badge>;
}

/** What was measured, as short chips: the box, the mass, the holes, the bends and the flat pattern. */
export function measurementChips(m: Measurements, copy: DesignCopy): string[] {
  const chips: string[] = [];
  const numbers = (v: unknown): number[] | null =>
    Array.isArray(v) && v.length > 0 && v.every((x) => typeof x === 'number' && Number.isFinite(x)) ? (v as number[]) : null;
  const box = numbers(m.box_mm);
  if (box) chips.push(`${box.map((v) => number(v, copy.language)).join(' × ')} mm`);
  if (typeof m.mass_kg === 'number') chips.push(`${number(m.mass_kg, copy.language, 3)} kg`);
  if (m.holes && typeof m.holes === 'object') {
    for (const [diameter, count] of Object.entries(m.holes)) {
      if (typeof count === 'number') chips.push(copy('holes', { count, diameter: localised(diameter, copy.language) }));
    }
  }
  const sheet = m.sheet && typeof m.sheet === 'object' ? m.sheet : null;
  const flat = numbers(sheet?.flat_mm);
  if (sheet && typeof sheet.bends === 'number') chips.push(copy('bends', { n: sheet.bends }));
  if (flat) chips.push(copy('flat', { size: flat.map((v) => number(v, copy.language, 1)).join(' × ') }));
  return chips;
}

/** An open item as one line, with what was measured against what limit under it. */
export function openItemText(item: OpenItem, copy: DesignCopy): { text: string; detail: string } {
  const show = (s: string) => localised(s, copy.language);
  const against = (value: string, limit: string) =>
    value && limit ? copy('measuredAndLimit', { value: show(value), limit: show(limit) })
      : value ? copy('measuredOnly', { value: show(value) })
        : limit ? copy('limitOnly', { limit: show(limit) }) : '';
  switch (item.kind) {
    case 'dimension_failed':
      return { text: copy('openDimensionFailed', { code: item.code, what: show(item.what), wanted: show(item.wanted), measured: show(item.measured || '—') }), detail: '' };
    case 'dimension_unchecked':
      return { text: copy(item.manual ? 'openDimensionManual' : 'openDimensionUnchecked', { code: item.code, what: show(item.what) }), detail: show(item.reason) };
    case 'no_dimension_table':
      return { text: copy('openNoTable'), detail: '' };
    case 'workshop_failed':
      return { text: copy('openWorkshopFailed', { rule: show(item.rule) }), detail: against(item.value, item.limit) };
    case 'workshop_unchecked':
      return { text: copy('openWorkshopUnchecked', { rule: show(item.rule) }), detail: against(item.value, item.limit) };
    case 'workshop_not_checked':
      return { text: copy('openWorkshopNotChecked'), detail: '' };
  }
}

function Section({ title, aside, children }: { title: string; aside?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="rounded-lg border border-border bg-surface">
      <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-2.5">
        <h3 className="text-sm font-semibold">{title}</h3>
        {aside}
      </header>
      <div className="px-4 py-3 text-sm">{children}</div>
    </section>
  );
}

function Model({ design, version, copy }: { design: Design; version: DesignVersion; copy: DesignCopy }) {
  const glb = version.files.find((f) => f.role === 'glb');
  const image = version.files.find((f) => f.role === 'image');
  const picture = image
    ? <img src={designFilePath(image.id)} alt={copy('imageAlt', { name: design.name })} className="h-full w-full object-contain" />
    : <p className="flex h-full items-center justify-center px-4 text-center text-sm text-muted-foreground">{copy(glb ? 'viewerFailed' : 'noModel')}</p>;
  const loading = <p role="status" className="flex h-full items-center justify-center text-sm text-muted-foreground">{copy('viewerLoading')}</p>;
  return (
    <div className="h-[26rem] overflow-hidden rounded-lg border border-border bg-surface-muted/40" data-testid="design-model">
      {glb
        ? (
          <Suspense fallback={loading}>
            <Viewer
              fileId={glb.id} viewKey={design.id} fallback={picture}
              label={copy('viewerLabel', { name: design.name })} hint={copy('viewerHint')} loadingText={copy('viewerLoading')}
            />
          </Suspense>
        )
        : picture}
    </div>
  );
}

const FILE_WORDS: Record<DesignFile['role'], [DesignCopyKey, DesignCopyKey | null]> = {
  step: ['fileStep', 'fileStepHint'], glb: ['fileGlb', 'fileGlbHint'], image: ['fileImage', 'fileImageHint'],
  drawing: ['fileDrawing', 'fileDrawingHint'], flat_pattern: ['fileFlat', 'fileFlatHint'], source: ['fileSource', null],
};

function Files({ files, copy }: { files: DesignFile[]; copy: DesignCopy }) {
  // The engineer takes the STEP, the drawing, the flat pattern and the sources; the model and its
  // picture are what the page itself shows.
  const offered = files.filter((f) => f.role !== 'glb' && f.role !== 'image');
  if (offered.length === 0) return <p className="text-sm text-muted-foreground">{copy('noFiles')}</p>;
  return (
    <ul className="flex flex-wrap gap-2" aria-label={copy('files')}>
      {offered.map((f) => {
        const [name, hint] = FILE_WORDS[f.role];
        return (
          <li key={f.id}>
            <a
              href={designFilePath(f.id)} download={f.filename}
              className="inline-flex items-center gap-2 rounded-md border border-border-strong bg-surface px-3 py-1.5 text-sm font-medium hover:bg-surface-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Download aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
              {copy(name)}
              <span className="font-normal text-muted-foreground">{hint ? copy(hint) : f.filename}</span>
            </a>
          </li>
        );
      })}
    </ul>
  );
}

function OpenItems({ items, copy }: { items: OpenItem[]; copy: DesignCopy }) {
  return (
    <Callout tone="warning" title={`${copy('openItems')} (${items.length})`}>
      <ul className="mt-1 list-disc space-y-1 ps-5">
        {items.map((item, i) => {
          const { text, detail } = openItemText(item, copy);
          return <li key={i}>{text}{detail && <span className="block text-muted-foreground">{detail}</span>}</li>;
        })}
      </ul>
      <p className="mt-2 text-muted-foreground">{copy('openItemsHelp')}</p>
    </Callout>
  );
}

function Dimensions({ version, copy }: { version: DesignVersion; copy: DesignCopy }) {
  const rows = version.record.dimension_checks;
  const show = (s: string) => localised(s, copy.language);
  const overall: CheckResult = rows.length === 0 ? 'unchecked'
    : rows.some((r) => r.result === 'failed') ? 'failed'
      : rows.some((r) => r.result === 'unchecked') ? 'unchecked' : 'passed';
  const summary = rows.length
    ? copy('dimensionsPassed', { passed: rows.filter((r) => r.result === 'passed').length, total: rows.length })
    : copy('noTable');
  return (
    <Section title={copy('dimensions')} aside={<Badge tone={RESULT_TONE[overall]} size="sm">{summary}</Badge>}>
      {rows.length === 0
        ? <p className="text-muted-foreground">{copy('openNoTable')}</p>
        : (
          <div className="-mx-4 overflow-x-auto">
            <table className="w-full min-w-[26rem] text-left text-sm">
              <thead className="text-xs text-muted-foreground">
                <tr>
                  <th scope="col" className="px-4 py-1 font-medium">{copy('colCode')}</th>
                  <th scope="col" className="px-2 py-1 font-medium">{copy('colWhat')}</th>
                  <th scope="col" className="px-2 py-1 text-end font-medium">{copy('colWanted')}</th>
                  <th scope="col" className="px-2 py-1 text-end font-medium">{copy('colMeasured')}</th>
                  <th scope="col" className="px-4 py-1 font-medium">{copy('colResult')}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={r.code} className="border-t border-border align-top">
                    <td className="px-4 py-1.5 font-medium text-muted-foreground">{r.code}</td>
                    <td className="px-2 py-1.5">
                      {show(r.what)}
                      {r.manual && <span className="ms-2 text-xs text-muted-foreground">{copy('manual')}</span>}
                      {r.reason && <span className="block text-xs text-muted-foreground">{show(r.reason)}</span>}
                    </td>
                    <td className="px-2 py-1.5 text-end tabular-nums">{show(r.wanted)}</td>
                    <td className="whitespace-nowrap px-2 py-1.5 text-end tabular-nums">{show(r.measured || '—')}</td>
                    <td className="px-4 py-1.5"><Badge tone={RESULT_TONE[r.result]} size="sm">{copy(r.result)}</Badge></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
    </Section>
  );
}

function Workshop({ version, copy }: { version: DesignVersion; copy: DesignCopy }) {
  const check = version.record.workshop_check;
  const show = (s: string) => localised(s, copy.language);
  const previous = check.previous.at(-1);
  return (
    <Section title={copy('workshop')} aside={<Badge tone={RESULT_TONE[check.result]} size="sm">{copy(WORKSHOP_WORD[check.result])}</Badge>}>
      {check.items.length === 0
        ? <p className="text-muted-foreground">{show(check.summary) || copy('openWorkshopNotChecked')}</p>
        : (
          <ul className="space-y-2">
            {check.items.map((item, i) => {
              const facts = [item.value && copy('measuredOnly', { value: show(item.value) }), item.limit && copy('limitOnly', { limit: show(item.limit) }), show(item.source)].filter(Boolean);
              return (
                <li key={i} className="flex flex-col gap-0.5">
                  <span className="flex items-start justify-between gap-3">
                    <span>{show(item.rule)}</span>
                    <Badge tone={RESULT_TONE[item.result]} size="sm" className="shrink-0">{copy(item.result)}</Badge>
                  </span>
                  {facts.length > 0 && <span className="text-xs text-muted-foreground">{facts.join(' · ')}</span>}
                  {item.advice && <span className="text-xs">{show(item.advice)}</span>}
                </li>
              );
            })}
          </ul>
        )}
      {(check.source || previous) && (
        <p className="mt-3 border-t border-border pt-2 text-xs text-muted-foreground">
          {[check.source && copy('workshopSource', { source: check.source }), previous && copy('workshopPrevious', { result: copy(previous.result) })].filter(Boolean).join(' · ')}
        </p>
      )}
    </Section>
  );
}

function WorkOrderCard({ version, copy }: { version: DesignVersion; copy: DesignCopy }) {
  const order = version.work_order;
  if (!order) return null;
  const rows: [string, string][] = [
    [copy('orderNumber'), order.number],
    [copy('orderQuantity'), number(order.quantity, copy.language, 0)],
  ];
  if (order.due_date) rows.push([copy('orderDue'), day(order.due_date, copy.language)]);
  rows.push([copy('orderSent'), formatDateTime(order.sent_at, copy.language)]);
  if (order.manual_approval) rows.push([copy('orderManual'), `${order.manual_approval.by} (${order.manual_approval.codes.join(', ')})`]);
  if (order.note) rows.push([copy('orderNote'), order.note]);
  return (
    <Callout tone="success" title={copy('statusSent')}>
      <dl className="mt-1 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
        {rows.map(([name, value]) => (
          <div key={name} className="contents">
            <dt className="text-muted-foreground">{name}</dt>
            <dd className="break-words">{value}</dd>
          </div>
        ))}
      </dl>
    </Callout>
  );
}

function SendForm({ design, version, copy, onDone }: { design: Design; version: DesignVersion; copy: DesignCopy; onDone: () => void }) {
  const { t } = useTranslation();
  const [quantity, setQuantity] = useState('1');
  const [due, setDue] = useState('');
  const [note, setNote] = useState('');
  const [by, setBy] = useState('');
  const [problem, setProblem] = useState<{ quantity?: boolean; by?: boolean }>({});
  const manual = version.open_items.flatMap((i) => (i.kind === 'dimension_unchecked' && i.manual ? [i.code] : []));
  // Only a person's own checks are closed here; anything else open keeps the version back.
  const blocked = version.open_items.length > manual.length;
  const send = useMutation({
    mutationFn: (n: number) => sendDesign(design.key, {
      quantity: n, due_date: due || null, note: note.trim(), manual_checks_confirmed_by: manual.length ? by.trim() : null,
    }),
    onSuccess: (out) => {
      toast.success(copy('sent', { number: out.version.work_order?.number ?? '' }));
      onDone();
    },
    onError: (err) => {
      const reason = isApiError(err) ? err.details.reason : undefined;
      const open = isApiError(err) && Array.isArray(err.details.open_items) ? err.details.open_items.length : 0;
      toast.error(reason === 'open_items' ? copy('refusedOpen', { n: open }) : reason === 'already_sent' ? copy('refusedSent') : errorMessage(t, err));
      // What refused it (an item opened, another send) is on the server: read it.
      onDone();
    },
  });
  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    const n = Number(quantity);
    const found = { quantity: !/^\d+$/.test(quantity.trim()) || n < 1 || n > 1_000_000, by: manual.length > 0 && !by.trim() };
    setProblem(found);
    if (!found.quantity && !found.by) send.mutate(n);
  };
  return (
    <Section title={copy('sendTitle')}>
      {blocked
        ? <p className="text-muted-foreground">{copy('sendBlocked')}</p>
        : (
          <form className="flex flex-col gap-3" onSubmit={onSubmit} noValidate>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={copy('quantity')} error={problem.quantity ? copy('quantityInvalid') : undefined} required>
                {({ id, describedBy, invalid }) => (
                  <Input id={id} aria-describedby={describedBy} aria-invalid={invalid || undefined} inputMode="numeric" value={quantity} onChange={(e) => setQuantity(e.target.value)} />
                )}
              </Field>
              <Field label={copy('dueDate')}>
                {({ id }) => <Input id={id} type="date" value={due} onChange={(e) => setDue(e.target.value)} />}
              </Field>
            </div>
            {manual.length > 0 && (
              <Field label={copy('confirmedBy')} hint={copy('confirmedByHint', { codes: manual.join(', ') })} error={problem.by ? copy('confirmedByMissing') : undefined} required>
                {({ id, describedBy, invalid }) => (
                  <Input id={id} aria-describedby={describedBy} aria-invalid={invalid || undefined} maxLength={120} value={by} onChange={(e) => setBy(e.target.value)} />
                )}
              </Field>
            )}
            <Field label={copy('note')}>
              {({ id }) => <Textarea id={id} rows={2} maxLength={1000} value={note} onChange={(e) => setNote(e.target.value)} />}
            </Field>
            <div>
              <Button type="submit" loading={send.isPending}><Send aria-hidden="true" className="h-4 w-4" />{copy('send')}</Button>
            </div>
          </form>
        )}
    </Section>
  );
}

function Detail({ partKey, workspaceId, copy }: { partKey: string; workspaceId: string | null | undefined; copy: DesignCopy }) {
  const client = useQueryClient();
  // The version looked at; `null` follows the latest, so a version an agent adds shows by itself.
  const [picked, setPicked] = useState<number | null>(null);
  const query = useQuery({
    queryKey: ['designs', workspaceId, 'get', partKey, picked],
    queryFn: () => getDesign(partKey, picked),
    refetchInterval: REFRESH_MS,
    placeholderData: keepPreviousData,
  });
  const refresh = () => void client.invalidateQueries({ queryKey: ['designs', workspaceId] });
  return (
    <QueryState query={query} keepOnError>
      {query.data && (() => {
        const { design, versions, version } = query.data;
        const latest = version.version === design.latest_version;
        const show = (s: string) => localised(s, copy.language);
        const chips = measurementChips(version.record.measurements, copy);
        return (
          <section aria-label={design.name} className="flex min-w-0 flex-col gap-4">
            <header className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0">
                <h2 className="flex flex-wrap items-center gap-2 text-lg font-semibold">
                  <span className="break-words">{design.name}</span>
                  <StatusBadge design={design} copy={copy} />
                </h2>
                <p className="text-sm text-muted-foreground">
                  {[copy(PROCESS[design.process]), design.material, copy('updated', { when: formatDateTime(design.updated_at, copy.language) })].filter(Boolean).join(' · ')}
                </p>
              </div>
              <div role="group" aria-label={copy('versionsLabel')} className="flex flex-wrap gap-1">
                {[...versions].reverse().map((v) => (
                  <button
                    key={v.version} type="button" title={v.note || undefined}
                    aria-pressed={v.version === version.version}
                    aria-label={copy(v.sent ? 'versionSent' : 'version', { n: v.version })}
                    onClick={() => setPicked(v.version === design.latest_version ? null : v.version)}
                    className={cn(
                      'min-h-8 rounded-md border px-2.5 text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                      v.version === version.version ? 'border-primary bg-primary/10 text-primary' : 'border-border text-muted-foreground hover:bg-surface-muted',
                    )}
                  >
                    {copy('version', { n: v.version })}{v.sent && <Send aria-hidden="true" className="ms-1 inline h-3 w-3" />}
                  </button>
                ))}
              </div>
            </header>
            <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_26rem]">
              <div className="flex min-w-0 flex-col gap-3">
                <Model design={design} version={version} copy={copy} />
                {chips.length > 0 && (
                  <ul className="flex flex-wrap gap-2" data-testid="design-measurements">
                    {chips.map((c) => <li key={c} className="rounded-sm bg-surface-muted px-2 py-0.5 text-sm tabular-nums">{c}</li>)}
                  </ul>
                )}
                {(version.record.changes.length > 0 || version.note) && (
                  <p className="text-sm text-muted-foreground">
                    {version.record.changes.length > 0
                      ? `${copy('changes', { from: version.version - 1, to: version.version })}: ${version.record.changes.map(show).join(' · ')}`
                      : version.note}
                  </p>
                )}
                <Files files={version.files} copy={copy} />
              </div>
              <div className="flex min-w-0 flex-col gap-4">
                <WorkOrderCard version={version} copy={copy} />
                {version.open_items.length > 0 && <OpenItems items={version.open_items} copy={copy} />}
                <Section title={copy('request')} aside={<span className="text-xs text-muted-foreground">{copy('version', { n: version.version })} · {formatDateTime(version.created_at, copy.language)}</span>}>
                  <p className="whitespace-pre-wrap break-words">{design.request || <span className="text-muted-foreground">{copy('noRequest')}</span>}</p>
                </Section>
                <Dimensions version={version} copy={copy} />
                <Workshop version={version} copy={copy} />
                {version.record.assumptions.length > 0 && (
                  <Section title={copy('assumptions')}>
                    <ul className="list-disc space-y-1 ps-5">{version.record.assumptions.map((a, i) => <li key={i}>{show(a)}</li>)}</ul>
                  </Section>
                )}
                {!version.work_order && (latest
                  ? <SendForm key={version.version} design={design} version={version} copy={copy} onDone={refresh} />
                  : <p className="text-sm text-muted-foreground">{copy('sendOldVersion')}</p>)}
              </div>
            </div>
          </section>
        );
      })()}
    </QueryState>
  );
}

/**
 * `/designs` and `/designs/:key`: the design module's page. The parts an agent recorded, the one
 * changed last first; the part looked at with its 3D model, what was measured, the checks against
 * the request and the workshop, its files, and the form that sends it to the workshop. Jeeta
 * refuses a version with an open item, so the form is offered only when nothing but a person's
 * own checks is open. The page reads again every few seconds: a part saved by an agent shows
 * without a reload, and without a key in the address the newest part is the one shown.
 */
export function DesignPage() {
  const copy = useDesignCopy();
  const workspaceId = useSession().data?.current_workspace;
  const { key: routeKey } = useParams();
  const list = useQuery({ queryKey: ['designs', workspaceId, 'list'], queryFn: listDesigns, refetchInterval: REFRESH_MS });
  const items = list.data?.items ?? [];
  const selected = routeKey ?? items[0]?.key;
  return (
    <>
      <PageHeader title={copy('title')} description={copy('description')} />
      <QueryState query={list} keepOnError>
        {list.data && items.length === 0 && !routeKey
          ? (
            <EmptyState
              headingLevel="h2" icon={<DraftingCompass className="h-8 w-8" />}
              title={copy('emptyTitle')} description={copy('emptyBody')}
              action={<Button asChild variant="outline"><Link to="/agents">{copy('emptyAction')}</Link></Button>}
            />
          )
          : (
            <div className="grid gap-5 lg:grid-cols-[17rem_minmax(0,1fr)]">
              <nav aria-label={copy('listLabel')}>
                <ul className="flex flex-col gap-1">
                  {items.map((d) => (
                    <li key={d.id}>
                      <Link
                        to={`/designs/${encodeURIComponent(d.key)}`} aria-current={d.key === selected ? 'page' : undefined}
                        className={cn(
                          'flex items-center gap-3 rounded-md border px-2.5 py-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                          d.key === selected ? 'border-primary bg-primary/5' : 'border-transparent hover:bg-surface-muted',
                        )}
                      >
                        <span className="flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-sm bg-surface-muted text-muted-foreground">
                          {d.image_file_id
                            ? <img src={designFilePath(d.image_file_id)} alt="" loading="lazy" className="h-full w-full object-contain" />
                            : <DraftingCompass aria-hidden="true" className="h-5 w-5" />}
                        </span>
                        <span className="flex min-w-0 flex-col gap-0.5">
                          <span className="truncate text-sm font-medium">{d.name}</span>
                          <span className="truncate text-xs text-muted-foreground">
                            {[copy(PROCESS[d.process]), copy('version', { n: d.latest_version })].join(' · ')}
                          </span>
                          <span><StatusBadge design={d} copy={copy} /></span>
                        </span>
                      </Link>
                    </li>
                  ))}
                </ul>
              </nav>
              {selected && <Detail key={selected} partKey={selected} workspaceId={workspaceId} copy={copy} />}
            </div>
          )}
      </QueryState>
    </>
  );
}
