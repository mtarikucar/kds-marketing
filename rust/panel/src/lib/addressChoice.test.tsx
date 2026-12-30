import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { describe, expect, it } from 'vitest';
import { useAddressChoice } from './addressChoice';

const at = (path: string) =>
  renderHook(() => ({ choice: useAddressChoice('show', ['open', 'closed']), search: useLocation().search }), {
    wrapper: ({ children }: { children: ReactNode }) => <MemoryRouter initialEntries={[path]}>{children}</MemoryRouter>,
  });

describe('useAddressChoice', () => {
  it('reads the filter from the address, and an unknown one as the first', () => {
    expect(at('/x?show=closed').result.current.choice[0]).toBe('closed');
    expect(at('/x?show=nonsense').result.current.choice[0]).toBe('open');
    expect(at('/x').result.current.choice[0]).toBe('open');
  });

  it('writes the filter beside what the address already says, and leaves the first unsaid', () => {
    const { result } = at('/x?connect=1');
    act(() => result.current.choice[1]('closed'));
    expect(result.current.search).toBe('?connect=1&show=closed');
    act(() => result.current.choice[1]('open'));
    expect(result.current.search).toBe('?connect=1');
  });
});
