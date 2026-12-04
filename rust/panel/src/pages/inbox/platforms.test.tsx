import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import i18n from '@/i18n/config';
import { platformIcon, platformName, TiktokMark } from './platforms';

const t = i18n.t.bind(i18n);

describe('The TikTok platform', () => {
  it('is named TikTok in both languages', async () => {
    expect(platformName(t, 'tiktok_dm')).toBe('TikTok');
    await i18n.changeLanguage('en');
    expect(platformName(t, 'tiktok_dm')).toBe('TikTok');
  });

  it('carries its own mark, not the generic one a key without a mark gets', () => {
    expect(platformIcon('tiktok_dm')).toBe(TiktokMark);
    expect(platformIcon('tiktok_dm')).not.toBe(platformIcon('x_dm'));
    const Mark = platformIcon('tiktok_dm');
    const { container } = render(<Mark className="h-4 w-4" aria-hidden="true" />);
    const svg = container.querySelector('svg');
    expect(svg).not.toBeNull();
    expect(svg).toHaveClass('h-4', 'w-4');
    expect(svg).toHaveAttribute('aria-hidden', 'true');
    // Drawn as every mark of the panel: the current colour's 2 px stroke on a 24 px box.
    expect(svg).toHaveAttribute('stroke', 'currentColor');
    expect(svg).toHaveAttribute('viewBox', '0 0 24 24');
    expect(svg?.querySelector('path')).not.toBeNull();
  });
});
