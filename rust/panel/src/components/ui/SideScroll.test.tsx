import { afterEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { SideScroll } from './SideScroll';

const wide = (px: number) => vi.spyOn(Element.prototype, 'scrollWidth', 'get').mockReturnValue(px);
afterEach(() => vi.restoreAllMocks());

describe('what scrolls sideways', () => {
  it('is reached by the keyboard and named while it is wider than its place', () => {
    wide(900);
    render(<SideScroll label="Budget"><p>Wide</p></SideScroll>);
    expect(screen.getByRole('group', { name: 'Budget' })).toHaveAttribute('tabindex', '0');
  });

  it('is no stop for the keyboard while everything fits', () => {
    render(<SideScroll label="Budget"><p>Fits</p></SideScroll>);
    expect(screen.queryByRole('group')).not.toBeInTheDocument();
    expect(screen.getByText('Fits').parentElement).not.toHaveAttribute('tabindex');
  });
});
