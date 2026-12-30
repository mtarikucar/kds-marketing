import { describe, expect, it } from 'vitest';
import { screen } from '@testing-library/react';
import en from '@/i18n/en.json';
import { mockFetch, renderAt } from '@/test/render';

describe('LoginPage', () => {
  it('renders the sign-in form', async () => {
    mockFetch({});
    renderAt('/login');
    expect(await screen.findByRole('heading', { level: 1, name: en.login.title })).toBeInTheDocument();
    expect(screen.getByLabelText(en.fields.email, { exact: false })).toBeInTheDocument();
    expect(screen.getByLabelText(en.fields.password, { exact: false, selector: 'input' })).toBeInTheDocument();
  });
});
