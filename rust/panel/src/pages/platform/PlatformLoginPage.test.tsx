import { describe, expect, it } from 'vitest';
import { screen } from '@testing-library/react';
import en from '@/i18n/en.json';
import { mockFetch, renderAt } from '@/test/render';

describe('PlatformLoginPage', () => {
  it('renders the operator sign-in form', async () => {
    mockFetch({});
    renderAt('/platform/login');
    expect(
      await screen.findByRole('heading', { level: 1, name: en.platform.login.title }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText(en.fields.password, { exact: false, selector: 'input' })).toBeInTheDocument();
  });
});
