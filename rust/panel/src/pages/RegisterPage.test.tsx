import { describe, expect, it } from 'vitest';
import { screen } from '@testing-library/react';
import en from '@/i18n/en.json';
import { mockFetch, renderAt } from '@/test/render';

describe('RegisterPage', () => {
  it('renders the registration form', async () => {
    mockFetch({});
    renderAt('/register');
    expect(
      await screen.findByRole('heading', { level: 1, name: en.register.title }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText(en.fields.workspace_name, { exact: false })).toBeInTheDocument();
  });
});
