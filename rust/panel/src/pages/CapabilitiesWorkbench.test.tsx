import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import {
  capabilities,
  connectorHealth,
  groups,
  budgetItems,
  me,
  repMe,
  lostPage,
  hooks,
} from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
const routes = {
  'GET /api/auth/me': me,
  'GET /api/capabilities': [...capabilities, lostPage],
  'GET /api/capability-groups': groups,
  'GET /api/budget/items': budgetItems,
  'GET /api/connectors/health': connectorHealth,
  'GET /api/connectors/hooks': hooks,
};
const copy = en.capabilities.workbench;
const row = (name: string) => screen.queryByRole('button', { name: new RegExp(`^${name}`) });
const shown = (name: string) => waitFor(() => expect(row(name)).toBeInTheDocument());
describe('purpose-driven connections', () => {
  it('narrows by purpose, keeping it in the address, and clears back to everything', async () => {
    const user = userEvent.setup();
    mockFetch(routes);
    const { router } = renderAt('/capabilities');
    await shown('Atölye Instagram');
    await user.selectOptions(screen.getByRole('combobox', { name: copy.purposeLabel }), 'publishing');
    expect(router.state.location.search).toBe('?goal=publishing');
    expect(row('Destek kutusu')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: copy.clear }));
    await shown('Destek kutusu');
  });
  it('starts every new connection from one picker, the same one the canvas offers', async () => {
    const user = userEvent.setup();
    mockFetch(routes);
    const { router } = renderAt('/capabilities');
    await shown('Atölye Instagram');
    await user.click(screen.getByRole('button', { name: en.connections.new }));
    expect(router.state.location.search).toBe('?new=1');
    const sheet = within(await screen.findByRole('dialog'));
    expect(sheet.getByRole('button', { name: /^Your own source/ })).toBeInTheDocument();
    expect(sheet.getByRole('button', { name: 'Instagram' })).toBeInTheDocument();
  });
  it('combines search and status, and resets an empty result', async () => {
    const user = userEvent.setup();
    mockFetch(routes);
    renderAt('/capabilities');
    await shown('Atölye Instagram');
    await user.selectOptions(screen.getByRole('combobox', { name: copy.statusLabel }), 'attention');
    expect(row('Atölye Instagram')).toBeInTheDocument();
    expect(row('Eski hat')).not.toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: copy.search }), 'no-such-account');
    expect(await screen.findByText(copy.noMatch)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: copy.clear }));
    expect(screen.getByRole('textbox', { name: copy.search })).toHaveValue('');
    await shown('Atölye Instagram');
  });
  it('keeps technical data unrequested until its tab opens and hides it from representatives', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(routes);
    const view = renderAt('/capabilities');
    await shown('Atölye Instagram');
    expect(calls.some((c) => c.path === '/api/connectors/hooks')).toBe(false);
    await user.click(screen.getByRole('tab', { name: copy.technicalTab }));
    await waitFor(() => expect(calls.some((c) => c.path === '/api/connectors/hooks')).toBe(true));
    view.unmount();
    mockFetch({ ...routes, 'GET /api/auth/me': repMe });
    renderAt('/capabilities?goal=publishing');
    await shown('Atölye Instagram');
    expect(screen.queryByRole('tab', { name: copy.technicalTab })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: en.connections.new })).not.toBeInTheDocument();
  });
  it('pages long lists and resets the page when searching', async () => {
    const user = userEvent.setup();
    const many = Array.from({ length: 25 }, (_, i) => ({
      ...capabilities[0],
      capability: {
        ...capabilities[0].capability,
        id: `fixture-${i}`,
        name: `Account ${String(i).padStart(2, '0')}`,
      },
    }));
    mockFetch({ ...routes, 'GET /api/capabilities': many });
    renderAt('/capabilities');
    await shown('Account 00');
    expect(row('Account 21')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: copy.next }));
    expect(row('Account 21')).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: copy.search }), 'Account 00');
    expect(row('Account 00')).toBeInTheDocument();
    expect(screen.queryByRole('navigation', { name: copy.pagination })).not.toBeInTheDocument();
  });
  it('offers one setup step instead of empty filters, respecting management permission', async () => {
    mockFetch({ ...routes, 'GET /api/capabilities': [] });
    const view = renderAt('/capabilities');
    await waitFor(() => expect(screen.getAllByRole('button', { name: en.connections.new }).length).toBe(2));
    expect(screen.queryByRole('textbox', { name: copy.search })).not.toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: copy.statusLabel })).not.toBeInTheDocument();
    view.unmount();
    mockFetch({ ...routes, 'GET /api/capabilities': [], 'GET /api/auth/me': repMe });
    renderAt('/capabilities');
    expect(await screen.findByText(copy.managerNeeded)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: en.connections.new })).not.toBeInTheDocument();
  });
});
