import { describe, expect, it, vi } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Design, DesignOut, DesignVersion } from '@/api/designs';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus, type FetchCall } from '@/test/render';
import { DESIGN_COPY } from './design/copy';

// The design page as an engineer reads it: the parts an agent recorded, the one looked at with
// what was measured, its checks, its files and the way to the workshop, which stays closed while
// anything but a person's own check is open.

// The 3D view draws with WebGL, which jsdom has not: the page's own chunk is replaced by a mark.
vi.mock('./design/Viewer', () => ({
  default: ({ fileId, label }: { fileId: string; label: string }) => <div data-testid="viewer" data-file={fileId} aria-label={label} />,
}));

const designer: MeOut = {
  ...me,
  memberships: [{ ...me.memberships[0], workspace_status: 'active', permissions: [...me.memberships[0].permissions, 'design.work'] }],
};
const modules = {
  ...legacyModules,
  modules: [
    ...legacyModules.modules,
    { blueprint: { id: 'design', name: 'Design', description: '', version: '1', requirements: [], workflow: [], builtin: true }, required: false, installed: true, config: { brief: '', agent_ids: [], capability_ids: [] }, revision: 1 },
  ],
};
const id = (n: number) => `0190a000-0000-7000-8000-0000000d00${String(n).padStart(2, '0')}`;

const bracket: Design = {
  id: id(1), key: 'motor-braketi', name: 'Motor braketi', request: '3 mm S235 sac, taban 80, kanat 60, iki Ø9 delik',
  process: 'sheet', material: 'S235 çelik', status: 'open_items', latest_version: 2, open_items: 1,
  image_file_id: id(13), created_at: '2026-12-08T09:00:00Z', updated_at: '2026-12-08T10:30:00Z',
};
const plate: Design = {
  ...bracket, id: id(2), key: 'konveyor-yan-sac', name: 'Konveyör yan sacı', request: '3200 mm boyunda yan sac',
  status: 'open_items', latest_version: 1, open_items: 2, image_file_id: null, updated_at: '2026-12-08T09:30:00Z',
};
const flange: Design = {
  ...bracket, id: id(3), key: 'pompa-flansi', name: 'Pompa flanşı', request: 'DN50 flanş', process: 'cnc', material: '5754 alüminyum',
  status: 'sent', latest_version: 1, open_items: 0, image_file_id: null, updated_at: '2026-12-08T08:00:00Z',
};

const bracketV2: DesignVersion = {
  version: 2, note: 'Kanat 80', created_at: '2026-12-08T10:30:00Z', checked_at: '2026-12-08T10:30:00Z',
  record: {
    model_ref: '443c3dcf',
    measurements: { box_mm: [80, 50, 80.5], mass_kg: 0.1836, volume_mm3: 23389.2, holes: { '9': 2 }, sheet: { thickness_mm: 3, bends: 1, flat_mm: [154.25, 50] } },
    dimension_checks: [
      { code: 'Ö1', what: 'Taban boyu', note: '', manual: false, wanted: '80 mm ±0.2', measured: '80 mm', result: 'passed', reason: '' },
      { code: 'Ö2', what: 'Ø9 delik adedi', note: '', manual: false, wanted: '2', measured: '2', result: 'passed', reason: '' },
      { code: 'Ö4', what: 'Çapak alma', note: '', manual: true, wanted: 'var', measured: '', result: 'unchecked', reason: 'Araç ölçemez' },
    ],
    workshop_check: {
      result: 'passed', summary: 'Atölyede üretilebilir.', source: 'Atölye kabiliyetleri, revizyon 4',
      items: [{ rule: 'Açınım lazer tablasına sığıyor mu', value: '154.25 × 50 mm', limit: '3000 × 1500 mm', result: 'passed', source: 'atölye kartı', advice: '' }],
      previous: [{ source: 'Atölye kabiliyetleri, revizyon 3', result: 'failed', summary: '' }],
    },
    changes: ['kanat 60 → 80 mm', 'ağırlık 0.154 → 0.184 kg'],
    assumptions: ['M8 için Ø9 geçiş deliği'],
    input: {},
  },
  open_items: [{ kind: 'dimension_unchecked', code: 'Ö4', what: 'Çapak alma', reason: 'Araç ölçemez', manual: true }],
  files: [
    { id: id(11), version: 2, role: 'step', filename: 'motor-braketi.step', mime: 'model/step', size_bytes: 40960, created_at: '2026-12-08T10:30:01Z' },
    { id: id(12), version: 2, role: 'glb', filename: 'motor-braketi.glb', mime: 'model/gltf-binary', size_bytes: 20480, created_at: '2026-12-08T10:30:02Z' },
    { id: id(13), version: 2, role: 'image', filename: 'motor-braketi.png', mime: 'image/png', size_bytes: 10240, created_at: '2026-12-08T10:30:03Z' },
    { id: id(14), version: 2, role: 'drawing', filename: 'motor-braketi.pdf', mime: 'application/pdf', size_bytes: 30720, created_at: '2026-12-08T10:30:04Z' },
    { id: id(15), version: 2, role: 'source', filename: 'motor_braketi.py', mime: 'text/plain', size_bytes: 900, created_at: '2026-12-08T10:30:05Z' },
  ],
  work_order: null,
};
const bracketOut: DesignOut = {
  design: bracket,
  versions: [{ version: 2, note: 'Kanat 80', created_at: bracketV2.created_at, sent: false }, { version: 1, note: 'İlk tasarım', created_at: '2026-12-08T09:00:00Z', sent: true }],
  version: bracketV2,
};
const bracketV1: DesignOut = {
  ...bracketOut,
  version: {
    ...bracketV2, version: 1, note: 'İlk tasarım', created_at: '2026-12-08T09:00:00Z', open_items: [], files: [],
    record: { ...bracketV2.record, changes: [], measurements: { box_mm: [80, 50, 60.5], mass_kg: 0.1543 } },
    work_order: {
      design_id: bracket.id, version: 1, number: 'IE-motor-braketi-v1', quantity: 25, due_date: '2026-12-20', note: 'Acil',
      manual_approval: { by: 'Ayşe Usta', codes: ['Ö4'] }, sent_at: '2026-12-08T09:20:00Z',
    },
  },
};
const plateOut: DesignOut = {
  design: plate,
  versions: [{ version: 1, note: '', created_at: plate.created_at, sent: false }],
  version: {
    ...bracketV2, version: 1, note: '', files: [],
    record: {
      ...bracketV2.record, changes: [], assumptions: [], measurements: { box_mm: [3200, 200, 3] },
      dimension_checks: [{ code: 'Ö1', what: 'Boy', note: '', manual: false, wanted: '3200 mm', measured: '3190 mm', result: 'failed', reason: '' }],
      workshop_check: {
        result: 'failed', summary: '', source: 'Atölye kabiliyetleri, revizyon 3', previous: [],
        items: [{ rule: 'Açınım lazer tablasına sığıyor mu', value: '3200 × 200 mm', limit: '3000 × 1500 mm', result: 'failed', source: 'atölye kartı', advice: 'Parçayı ikiye böl ya da dış tedarik.' }],
      },
    },
    open_items: [
      { kind: 'dimension_failed', code: 'Ö1', what: 'Boy', wanted: '3200 mm', measured: '3190 mm' },
      { kind: 'workshop_failed', rule: 'Açınım lazer tablasına sığıyor mu', value: '3200 × 200 mm', limit: '3000 × 1500 mm' },
    ],
  },
};

function answers(extra: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    'GET /api/auth/me': designer,
    'GET /api/workspace/modules': modules,
    'GET /api/designs': { items: [bracket, plate, flange] },
    'GET /api/designs/motor-braketi': bracketOut,
    'GET /api/designs/motor-braketi?version=1': bracketV1,
    'GET /api/designs/konveyor-yan-sac': plateOut,
    ...extra,
  };
}
const posts = (calls: FetchCall[], path: string) => calls.filter((c) => c.method === 'POST' && c.path === path);
const part = (name: string) => screen.findByRole('region', { name }, LOADED);

describe('DesignPage', () => {
  it('shows_the_newest_part_with_what_was_measured_checked_and_written', async () => {
    mockFetch(answers());
    renderAt('/designs');
    const detail = await part('Motor braketi');
    // The list: every part, the one changed last first and the one shown.
    const list = screen.getByRole('navigation', { name: 'Parts' });
    const links = within(list).getAllByRole('link');
    expect(links.map((l) => l.getAttribute('href'))).toEqual(['/designs/motor-braketi', '/designs/konveyor-yan-sac', '/designs/pompa-flansi']);
    expect(links[0]).toHaveAttribute('aria-current', 'page');
    expect(links[1]).toHaveTextContent('2 open items');
    expect(links[2]).toHaveTextContent('Sent to the workshop');
    expect(links[2]).toHaveTextContent('CNC · v1');
    // The part: its process and material, the model, the measurements with the language's decimal mark.
    expect(detail).toHaveTextContent('Sheet metal · S235 çelik');
    expect(await within(detail).findByTestId('viewer', undefined, LOADED)).toHaveAttribute('data-file', id(12));
    const chips = within(within(detail).getByTestId('design-measurements')).getAllByRole('listitem').map((c) => c.textContent);
    expect(chips).toEqual(['80 × 50 × 80.5 mm', '0.184 kg', '2 × Ø9', '1 bend', 'flat pattern 154.3 × 50 mm']);
    expect(detail).toHaveTextContent('v1 → v2: kanat 60 → 80 mm · ağırlık 0.154 → 0.184 kg');
    expect(detail).toHaveTextContent('3 mm S235 sac, taban 80, kanat 60, iki Ø9 delik');
    // The checks: three results, a person's check said for what it is, the workshop with its source.
    expect(within(detail).getByText('2 / 3 passed')).toBeInTheDocument();
    const manual = within(detail).getByRole('row', { name: /Ö4/ });
    expect(manual).toHaveTextContent('manual check');
    expect(manual).toHaveTextContent('Not checked');
    expect(within(detail).getByText('Can be made')).toBeInTheDocument();
    expect(detail).toHaveTextContent('measured 154.25 × 50 mm · limit 3000 × 1500 mm · atölye kartı');
    expect(detail).toHaveTextContent('Source: Atölye kabiliyetleri, revizyon 4 · Previous check: Failed');
    expect(detail).toHaveTextContent('M8 için Ø9 geçiş deliği');
    // The files an engineer takes away; the model and its picture are the page's own.
    const files = within(within(detail).getByRole('list', { name: 'Files' })).getAllByRole('link');
    expect(files.map((f) => [f.textContent, f.getAttribute('href')?.replace(/\?tab_workspace=.*$/, ''), f.getAttribute('download')])).toEqual([
      ['STEPopens in CAD programs', `/api/design-files/${id(11)}`, 'motor-braketi.step'],
      ['DrawingPDF', `/api/design-files/${id(14)}`, 'motor-braketi.pdf'],
      ['Sourcemotor_braketi.py', `/api/design-files/${id(15)}`, 'motor_braketi.py'],
    ]);
    // The open item, in words.
    expect(detail).toHaveTextContent('Open items (1)');
    expect(detail).toHaveTextContent('Ö4 Çapak alma: a person will check');
  });

  it('the_list_shows_small_pictures_and_brings_the_next_parts_on_demand', async () => {
    mockFetch(answers({
      'GET /api/designs?limit=50': { items: [bracket], next_cursor: '5/x' },
      'GET /api/designs?limit=50&cursor=5%2Fx': { items: [flange], next_cursor: null },
    }));
    renderAt('/designs');
    await part('Motor braketi');
    const list = screen.getByRole('navigation', { name: 'Parts' });
    expect(list.querySelector('img')?.getAttribute('src')).toContain(`/api/design-files/${id(13)}?small=true`);
    await userEvent.click(within(list).getByRole('button', { name: 'Load more' }));
    expect(await within(list).findByText('Pompa flanşı')).toBeInTheDocument();
    expect(within(list).getAllByRole('link')).toHaveLength(2);
    expect(within(list).queryByRole('button', { name: 'Load more' })).toBeNull();
  });

  it('an_older_version_is_read_with_its_work_order_and_cannot_be_sent', async () => {
    const user = userEvent.setup();
    mockFetch(answers());
    renderAt('/designs/motor-braketi');
    const detail = await part('Motor braketi');
    const versions = within(detail).getByRole('group', { name: 'Versions' });
    expect(within(versions).getAllByRole('button').map((b) => [b.textContent, b.getAttribute('aria-pressed')])).toEqual([['v1', 'false'], ['v2', 'true']]);
    await user.click(within(versions).getByRole('button', { name: 'v1, sent to the workshop' }));
    await waitFor(() => expect(detail).toHaveTextContent('IE-motor-braketi-v1'), LOADED);
    expect(detail).toHaveTextContent('Quantity25');
    expect(detail).toHaveTextContent('Due20 Dec 2026');
    expect(detail).toHaveTextContent('Manual checkAyşe Usta (Ö4)');
    expect(detail).toHaveTextContent('80 × 50 × 60.5 mm');
    expect(detail).toHaveTextContent('No 3D model was uploaded for this version');
    expect(within(detail).queryByRole('button', { name: 'Send to the workshop' })).not.toBeInTheDocument();
    // Back to the latest: the form is there again.
    await user.click(within(versions).getByRole('button', { name: 'v2' }));
    expect(await within(detail).findByRole('button', { name: 'Send to the workshop' }, LOADED)).toBeInTheDocument();
  });

  it('a_failed_item_keeps_the_version_from_the_workshop', async () => {
    mockFetch(answers());
    renderAt('/designs/konveyor-yan-sac');
    const detail = await part('Konveyör yan sacı');
    expect(detail).toHaveTextContent('Open items (2)');
    expect(detail).toHaveTextContent('Ö1 Boy: wanted 3200 mm, measured 3190 mm');
    expect(detail).toHaveTextContent('Workshop: Açınım lazer tablasına sığıyor mu');
    expect(detail).toHaveTextContent('measured 3200 × 200 mm · limit 3000 × 1500 mm');
    expect(within(detail).getByText('Cannot be made')).toBeInTheDocument();
    expect(detail).toHaveTextContent('Parçayı ikiye böl ya da dış tedarik.');
    expect(detail).toHaveTextContent('It cannot be sent until the failed and unchecked items are closed.');
    expect(within(detail).queryByRole('button', { name: 'Send to the workshop' })).not.toBeInTheDocument();
    expect(within(detail).queryByLabelText(/Quantity/)).not.toBeInTheDocument();
  });

  it('a_persons_own_check_is_closed_by_a_name_when_the_version_is_sent', async () => {
    const user = userEvent.setup();
    const sent: DesignOut = {
      ...bracketOut,
      design: { ...bracket, status: 'sent', open_items: 0 },
      version: { ...bracketV2, open_items: [], work_order: { ...bracketV1.version.work_order!, version: 2, number: 'IE-motor-braketi-v2', quantity: 40, due_date: null, note: '' } },
    };
    const calls = mockFetch(answers({ 'POST /api/designs/motor-braketi/send': sent }));
    renderAt('/designs/motor-braketi');
    const detail = await part('Motor braketi');
    const quantity = await within(detail).findByLabelText(/Quantity/, undefined, LOADED);
    expect(detail).toHaveTextContent('Closes only the checks a person makes: Ö4.');
    // Without a name, and with no quantity, nothing is sent.
    await user.clear(quantity);
    await user.click(within(detail).getByRole('button', { name: 'Send to the workshop' }));
    expect(detail).toHaveTextContent('The quantity is a whole number from 1 to 1,000,000.');
    expect(detail).toHaveTextContent('Write the name of the person who made the check.');
    expect(posts(calls, '/api/designs/motor-braketi/send')).toHaveLength(0);
    await user.type(quantity, '40');
    await user.type(within(detail).getByLabelText(/Who made the manual checks/), ' Ayşe Usta ');
    await user.click(within(detail).getByRole('button', { name: 'Send to the workshop' }));
    await waitFor(() => expect(posts(calls, '/api/designs/motor-braketi/send')).toHaveLength(1), LOADED);
    const post = posts(calls, '/api/designs/motor-braketi/send')[0];
    expect(post.body).toEqual({ quantity: 40, due_date: null, note: '', manual_checks_confirmed_by: 'Ayşe Usta' });
    expect(post.headers.get('X-Requested-With')).toBe('jeeta-panel');
    expect(await screen.findByText('IE-motor-braketi-v2 was sent to the workshop.', undefined, LOADED)).toBeInTheDocument();
  });

  it('a_refused_send_says_why', async () => {
    const user = userEvent.setup();
    const ready: DesignOut = { ...bracketOut, design: { ...bracket, status: 'ready', open_items: 0 }, version: { ...bracketV2, open_items: [] } };
    const refusal = withStatus(409, { code: 'CONFLICT', message: 'the version has open items', details: { reason: 'open_items', open_items: plateOut.version.open_items } });
    const calls = mockFetch(answers({ 'GET /api/designs/motor-braketi': ready, 'POST /api/designs/motor-braketi/send': refusal }));
    renderAt('/designs/motor-braketi');
    const detail = await part('Motor braketi');
    // Nothing open: no name is asked for.
    await within(detail).findByLabelText(/Quantity/, undefined, LOADED);
    expect(within(detail).queryByLabelText(/Who made the manual checks/)).not.toBeInTheDocument();
    await user.click(within(detail).getByRole('button', { name: 'Send to the workshop' }));
    expect(await screen.findByText('Not sent: 2 open items.', undefined, LOADED)).toBeInTheDocument();
    expect(posts(calls, '/api/designs/motor-braketi/send')[0].body).toEqual({ quantity: 1, due_date: null, note: '', manual_checks_confirmed_by: null });
  });

  it('says_what_to_do_when_there_is_no_part_and_when_the_module_is_not_installed', async () => {
    mockFetch(answers({ 'GET /api/designs': { items: [] } }));
    const first = renderAt('/designs');
    expect(await screen.findByRole('heading', { name: 'No designs yet' }, LOADED)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Connect an agent' })).toHaveAttribute('href', '/agents');
    first.unmount();
    // A workspace without the module: the page is not read at all.
    const calls = mockFetch(answers({ 'GET /api/workspace/modules': legacyModules }));
    renderAt('/designs');
    expect(await screen.findByRole('heading', { name: 'This module is not installed' }, LOADED)).toBeInTheDocument();
    expect(calls.some((c) => c.path.startsWith('/api/designs'))).toBe(false);
  });

  it('the_menu_names_the_module_for_a_member_who_may_work_on_designs', async () => {
    mockFetch(answers());
    const first = renderAt('/designs');
    await part('Motor braketi');
    expect(screen.getAllByRole('link', { name: 'Design' })[0]).toHaveAttribute('href', '/designs');
    first.unmount();
    mockFetch(answers({ 'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], workspace_status: 'active' }] } }));
    renderAt('/');
    await screen.findAllByRole('button', { name: /^All/ }, LOADED);
    expect(screen.queryByRole('link', { name: 'Design' })).not.toBeInTheDocument();
  });

  it('leaves_no_word_empty', () => {
    for (const value of Object.values(DESIGN_COPY)) expect(value.trim()).not.toBe('');
  });
});
