import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { delayed, mockFetch, renderAt, withStatus } from '@/test/render';
import { material, materialsAnswers, olay, repMe } from '@/test/materials';
import { tree } from '@/test/contentPage';

// Materyal (spec §10): tags (an agent's suggestion shown as such), permission, freeing, another
// olay and deletion, the consent decisions an owner or manager takes in person (D4).

const suggested = material('m1', {
  title: 'Diorama yakın çekim',
  tags_reviewed_by: null,
  created_by: { kind: 'agent', connection_id: 'a1', user_id: 'u1' },
  tags: {
    product_groups: ['diorama_tablo'],
    doors: [],
    content_types: ['bitmis_urun'],
    quality: 'publishable',
    depicts: [],
  },
  share: null,
});
const answers = {
  ...materialsAnswers,
  'GET /api/studio/olays': [
    { olay: olay('o1', { title: 'Kadıköy atölyesi' }), materials: 1 },
    { olay: olay('o2', { title: 'Moda atölyesi' }), materials: 0 },
  ],
  'GET /api/studio/materials/m1': { material: suggested, used_in: [] },
  'GET /api/content/tree': tree(),
  'GET /api/studio/materials/m1/intelligence': { material: suggested, intelligence: null },
  'GET /api/studio/materials/m1/preview': { url: '/material-test.jpg', expires_at: '2030-01-01T00:00:00Z' },
};
// A file opens in Paylaşımlar' Dosyalar drawer (design 2026-11-19 §2.9.1).
const open = () => renderAt('/materials?files=1&file=m1');

describe('Materyaller · Materyal', () => {
  it('preserves a hidden draft after another section saves and submits it at the refreshed revision', async () => {
    const user = userEvent.setup();
    let latest = { ...suggested, tags: { ...suggested.tags, depicts: [] as string[] } };
    const calls = mockFetch({
      ...answers,
      get ['GET /api/studio/materials/m1']() {
        return { material: latest, used_in: [] };
      },
      get ['PUT /api/studio/materials/m1/permission']() {
        latest = {
          ...suggested,
          revision: 3,
          share: { permission: 'not_shareable', at: '2026-11-05T10:00:00Z', by: 'u1' },
        };
        return latest;
      },
      get ['PATCH /api/studio/materials/m1/tags']() {
        latest = { ...latest, revision: 4, tags: { ...latest.tags, depicts: ['face'] } };
        return latest;
      },
    });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    await user.click(await within(editor).findByRole('checkbox', { name: /Face/ }));
    await user.click(within(editor).getByRole('button', { name: 'Permission and location' }));
    await user.click(within(editor).getByRole('radio', { name: 'Not shareable' }));
    await user.click(within(editor).getByRole('button', { name: 'Save the permission' }));
    await waitFor(() => expect(within(editor).getByRole('button', { name: 'Save the permission' })).toBeDisabled());
    expect(calls.find((call) => call.method === 'PUT')?.body).toMatchObject({ expected_revision: 2 });
    await user.click(within(editor).getByRole('button', { name: 'Tags and people' }));
    expect(within(editor).getByRole('checkbox', { name: /Face/ })).toBeChecked();
    await user.click(within(editor).getByRole('button', { name: 'Confirm the tags' }));
    await waitFor(() =>
      expect(calls.find((call) => call.method === 'PATCH')?.body).toMatchObject({
        expected_revision: 3,
        depicts: ['face'],
      }),
    );
  });

  it('shows one task group at a time and preserves unsaved tags when changing groups', async () => {
    const calls = mockFetch({ ...answers, 'PATCH /api/studio/materials/m1/tags': suggested });
    const user = userEvent.setup();
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    await user.click(await within(editor).findByRole('checkbox', { name: /Face/ }));
    expect(within(editor).queryByRole('button', { name: 'Save the permission' })).not.toBeInTheDocument();
    await user.click(within(editor).getByRole('button', { name: 'Permission and location' }));
    expect(within(editor).getByRole('button', { name: 'Save the permission' })).toBeVisible();
    expect(within(editor).queryByRole('button', { name: 'Confirm the tags' })).not.toBeInTheDocument();
    await user.click(within(editor).getByRole('button', { name: 'Usage history' }));
    expect(within(editor).getByRole('button', { name: 'Delete the file' })).toBeVisible();
    expect(within(editor).queryByRole('radio', { name: 'Not shareable' })).not.toBeInTheDocument();
    await user.click(within(editor).getByRole('button', { name: 'Tags and people' }));
    expect(within(editor).getByRole('checkbox', { name: /Face/ })).toBeChecked();
    expect(calls.some((call) => call.method !== 'GET')).toBe(false);
    await user.click(within(editor).getByRole('button', { name: 'Confirm the tags' }));
    await waitFor(() =>
      expect(calls.find((call) => call.method === 'PATCH')?.body).toMatchObject({
        depicts: ['face'],
        expected_revision: 2,
      }),
    );
  });

  it("shows an agent's tags as a suggestion and saving them confirms them", async () => {
    const calls = mockFetch({ ...answers, 'PATCH /api/studio/materials/m1/tags': suggested });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    expect(await within(editor).findByText(/Tags suggested/)).toBeInTheDocument();
    expect(within(editor).getByRole('checkbox', { name: /Diorama panel/ })).toBeChecked();
    expect(within(editor).getByRole('checkbox', { name: /Diorama panel suggested/ })).toBeInTheDocument();
    await userEvent.click(within(editor).getByRole('checkbox', { name: /Face/ }));
    await userEvent.click(within(editor).getByRole('button', { name: 'Confirm the tags' }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({
        expected_revision: 2,
        depicts: ['face'],
      }),
    );
  });

  it('asks who agreed where somebody is seen, and sends it with the permission', async () => {
    const seen = { ...suggested, tags: { ...suggested.tags, depicts: ['face'] } };
    const calls = mockFetch({
      ...answers,
      'GET /api/studio/materials/m1': { material: seen, used_in: [] },
      'PUT /api/studio/materials/m1/permission': seen,
    });
    open();
    const editor = await screen.findByTestId('material-editor');
    await userEvent.click(await within(editor).findByRole('button', { name: 'Permission and location' }));
    expect(within(editor).queryByLabelText('Who agreed, and how?')).toBeNull();
    await userEvent.click(within(editor).getByRole('radio', { name: 'Shareable' }));
    await userEvent.type(within(editor).getByLabelText('Who agreed, and how?'), 'Ada, WhatsApp');
    await userEvent.click(within(editor).getByRole('button', { name: 'Save the permission' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/permission'))?.body).toEqual({
        expected_revision: 2,
        permission: 'shareable',
        consent: 'Ada, WhatsApp',
      }),
    );
  });

  it('sets the permission, frees and rebinds at the current revision', async () => {
    const calls = mockFetch({
      ...answers,
      'PUT /api/studio/materials/m1/permission': suggested,
      'POST /api/studio/materials/m1/free': suggested,
      'POST /api/studio/materials/m1/bind': suggested,
    });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    await userEvent.click(await within(editor).findByRole('button', { name: 'Permission and location' }));
    await userEvent.click(within(editor).getByRole('radio', { name: 'Not shareable' }));
    await userEvent.click(within(editor).getByRole('button', { name: 'Save the permission' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/permission'))?.body).toEqual({
        expected_revision: 2,
        permission: 'not_shareable',
      }),
    );
    await userEvent.click(within(editor).getByRole('button', { name: 'Make usable as general' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/free'))?.body).toEqual({ expected_revision: 2, free: true }),
    );
    await userEvent.selectOptions(within(editor).getByLabelText('Category'), 'o2');
    await userEvent.click(within(editor).getByRole('button', { name: 'Move' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/bind'))?.body).toEqual({
        expected_revision: 2,
        binding: { kind: 'olay', olay_id: 'o2' },
      }),
    );
  });

  it('makes a picture the fixed example of a product and takes it back', async () => {
    let latest: typeof suggested & { reference?: string | null } = suggested;
    const calls = mockFetch({
      ...answers,
      get ['GET /api/studio/materials/m1']() {
        return { material: latest, used_in: [] };
      },
      get ['PATCH /api/studio/materials/m1/tags']() {
        latest = { ...suggested, revision: latest.revision + 1, reference: latest.reference ? null : 'Couple figurine' };
        return latest;
      },
    });
    open();
    const card = () => screen.findByRole('form', { name: 'Fixed example' });
    await userEvent.type(within(await card()).getByLabelText(/product or/), 'Couple figurine');
    await userEvent.click(within(await card()).getByRole('button', { name: 'Make it the example' }));
    expect(await screen.findByText('New pictures are made from this one')).toBeInTheDocument();
    await userEvent.click(within(await card()).getByRole('button', { name: 'Remove' }));
    await waitFor(() =>
      expect(calls.filter((c) => c.method === 'PATCH').map((c) => c.body)).toEqual([
        { expected_revision: 2, reference: 'Couple figurine' },
        { expected_revision: 3, reference: null },
      ]),
    );
  });

  it('deletes only after a confirmation that explains what KVKK keeps', async () => {
    const calls = mockFetch({
      ...answers,
      'POST /api/studio/materials/m1/delete': { ...suggested, erased_at: '2026-11-04T09:00:00Z' },
    });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    await userEvent.click(await within(editor).findByRole('button', { name: 'Usage history' }));
    await userEvent.click(within(editor).getByRole('button', { name: 'Delete the file' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete this file?' });
    expect(within(dialog).getByText(/its bytes\) is deleted/)).toBeInTheDocument();
    expect(
      within(dialog).getByText(/Its record stays as evidence of the content it was used in/),
    ).toBeInTheDocument();
    expect(calls.some((c) => c.path.endsWith('/delete'))).toBe(false);
    await userEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() =>
      expect(calls.find((c) => c.path.endsWith('/delete'))?.body).toEqual({
        expected_revision: 2,
        confirm: true,
      }),
    );
  });

  it('keeps the consent decisions from a member who is no owner or manager', async () => {
    mockFetch({ ...answers, 'GET /api/auth/me': repMe });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    await userEvent.click(await within(editor).findByRole('button', { name: 'Permission and location' }));
    expect(
      within(editor).getByText('Only an owner or manager can change the share permission.'),
    ).toBeInTheDocument();
    expect(
      within(editor).queryByRole('button', { name: 'Make usable as general' }),
    ).not.toBeInTheDocument();
    expect(within(editor).queryByRole('button', { name: 'Move' })).not.toBeInTheDocument();
    await userEvent.click(within(editor).getByRole('button', { name: 'Usage history' }));
    expect(within(editor).queryByRole('button', { name: 'Delete the file' })).not.toBeInTheDocument();
  });

  it('names where a material was used, with its published post', async () => {
    mockFetch({
      ...answers,
      'GET /api/studio/materials/m1': {
        material: { ...suggested, erased_at: '2026-11-01T09:00:00Z' },
        used_in: [
          {
            slot_id: 's1',
            piece_id: 'p1',
            revision: 2,
            role: 'support',
            slot_state: 'measured',
            scheduled_at: '2026-10-20T09:00:00Z',
            publications: [
              {
                publication_id: 'x',
                capability_id: 'c1',
                external_id: 'ig-9',
                url: null,
                published_at: '2026-10-20T09:01:00Z',
              },
            ],
          },
        ],
      },
    });
    open();
    const editor = await screen.findByTestId('material-editor');
    const tagsTab = await within(editor)
      .findByRole('button', { name: 'Tags and people' })
      .catch(() => null);
    if (tagsTab) await userEvent.click(tagsTab);
    expect(await within(editor).findByText(/post ig-9/)).toBeInTheDocument();
    expect(within(editor).getByText(/Supporting visual/)).toBeInTheDocument();
    expect(within(editor).getByText(/post ig-9/)).toBeInTheDocument();
    expect(within(editor).getByRole('button', { name: 'Open the content' })).toBeInTheDocument();
  });
});

it('keeps the material location available during loading and retries a failed read in place', async () => {
  const user = userEvent.setup();
  mockFetch({
    ...answers,
    'GET /api/studio/materials/m1': delayed(200, { material: suggested, used_in: [] }),
  });
  const first = open();
  const editor = await screen.findByTestId('material-editor');
  expect(within(editor).getByRole('status', { name: 'Loading' })).toBeInTheDocument();
  await user.click(await within(editor).findByRole('button', { name: 'Tags and people' }));
  await within(editor).findByRole('button', { name: 'Confirm the tags' });
  first.unmount();

  mockFetch({
    ...answers,
    'GET /api/studio/materials/m1': withStatus(503, {
      code: 'INTERNAL',
      message: 'unavailable',
      details: {},
    }),
  });
  open();
  const retry = await screen.findByRole('button', { name: 'Try again' });
  mockFetch(answers);
  await user.click(retry);
  await user.click(await screen.findByRole('button', { name: 'Tags and people' }));
  expect(await screen.findByRole('button', { name: 'Confirm the tags' })).toBeInTheDocument();
});
