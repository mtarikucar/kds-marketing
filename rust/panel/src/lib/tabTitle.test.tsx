import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { useTabTitle } from './tabTitle';

function Page({ name, record }: { name?: string; record?: string }) {
  return <>{record !== undefined && <Record name={record} />}<Named name={name} /></>;
}
function Named({ name }: { name?: string }) { useTabTitle(name); return null; }
function Record({ name }: { name: string }) { useTabTitle(name, { record: true }); return null; }

describe('the name of the browser tab', () => {
  it('is the page, then the record opened in it, and the page again once that closes', () => {
    const { rerender, unmount } = render(<Page name="Prospects" />);
    expect(document.title).toBe('Prospects · Jeeta');
    rerender(<Page name="Prospects" record="Sample Cafe" />);
    expect(document.title).toBe('Sample Cafe · Jeeta');
    rerender(<Page name="Prospects" />);
    expect(document.title).toBe('Prospects · Jeeta');
    unmount();
    expect(document.title).toBe('Jeeta');
  });

  it('stays the page while the record is not known yet', () => {
    render(<Page name="Prospects" record="" />);
    expect(document.title).toBe('Prospects · Jeeta');
  });
});
