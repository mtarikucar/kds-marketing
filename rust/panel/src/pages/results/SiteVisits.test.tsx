import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import '@/i18n/config';
import { SiteSources, siteTotals } from './SiteVisits';

describe('SiteSources', () => {
  it('lists the sources by visits with what went into the cart', () => {
    const sources = { direct: { visits: 3, carts: 0 }, instagram: { visits: 1500, carts: 12 } };
    render(<SiteSources sources={sources} />);
    expect(screen.getAllByRole('rowheader').map((r) => r.textContent)).toEqual(['Instagram', 'Doğrudan']);
    expect(screen.getByText('1.500')).toBeInTheDocument();
    expect(siteTotals(sources)).toEqual({ visits: 1503, carts: 12 });
    expect(siteTotals(undefined)).toEqual({ visits: 0, carts: 0 });
  });
});
