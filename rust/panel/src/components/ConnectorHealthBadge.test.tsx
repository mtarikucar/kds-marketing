import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import tr from '@/i18n/tr.json';
import type { ConnectorHealth } from '@/api/types';
import { ConnectorHealthReason } from './ConnectorHealthBadge';

const failed = (kind_key: string, error_kind: string, reason: string | null = null): ConnectorHealth =>
  ({
    capability_id: 'cap-1',
    kind_key,
    name: 'figurunicaa',
    provider: 'tiktok',
    status: 'unreachable',
    last_probe_at: '2026-12-04T10:00:00Z',
    ok: false,
    error_kind,
    reason,
    token_expires_at: null,
    reconnect_required: false,
    updated_at: '2026-12-04T10:00:00Z',
  }) as unknown as ConnectorHealth;

describe('A TikTok messages connection refused for lack of access', () => {
  it('says what TikTok most likely lacks: Business Messaging access or a business account', () => {
    render(<ConnectorHealthReason health={failed('tiktok_dm', 'permission', 'HTTP 200 40001: No permission')} />);
    expect(screen.getByText(tr.capabilities.connector.tiktokDmAccess)).toBeInTheDocument();
  });

  it('says it even when the provider gave no reason, and nowhere else', () => {
    const { unmount } = render(<ConnectorHealthReason health={failed('tiktok_dm', 'permission')} />);
    expect(screen.getByText(tr.capabilities.connector.tiktokDmAccess)).toBeInTheDocument();
    unmount();
    render(<ConnectorHealthReason health={failed('tiktok', 'permission', 'HTTP 401 scope_not_authorized')} />);
    expect(screen.queryByText(tr.capabilities.connector.tiktokDmAccess)).not.toBeInTheDocument();
    render(<ConnectorHealthReason health={failed('tiktok_dm', 'transient', 'HTTP 200 51065: System error')} />);
    expect(screen.queryByText(tr.capabilities.connector.tiktokDmAccess)).not.toBeInTheDocument();
  });
});
