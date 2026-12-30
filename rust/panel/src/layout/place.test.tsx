import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { Layers } from 'lucide-react';
import { describe, expect, it } from 'vitest';
import type { FlowNode } from '@/api/flow';
import { PageFrameContext, PageHeader } from '@/components/ui/PageHeader';
import { PlaceContext, waitingIn, type Place } from './place';

const node = (id: string, over: Partial<FlowNode>) => ({ id, name: id, inputs: [], work: 0, ...over }) as FlowNode;

describe('what waits in a module', () => {
  it('is counted in its own noun, in jobs where the kinds differ, and never in a noun the panel lacks', () => {
    expect(waitingIn([node('inbox', { waits: [{ unit: 'message', count: 7 }] })])).toEqual({ count: 7, unit: 'message' });
    expect(waitingIn([node('inbox', { waits: [{ unit: 'message', count: 7 }, { unit: 'task', count: 2 }] })])).toEqual({ count: 9, unit: 'job' });
    expect(waitingIn([node('inbox', { waits: [{ unit: 'message', count: 7 }, { unit: 'task', count: 0 }] })])).toEqual({ count: 7, unit: 'message' });
    expect(waitingIn([node('own', { waits: [{ unit: 'parcel', count: 3 }] })])).toEqual({ count: 3, unit: 'job' });
  });

  it('counts for the person what waits for them, and says the rest apart', () => {
    const waits = [{ who: 'person' as const, unit: 'approval', count: 2 }, { who: 'agent' as const, unit: 'message', count: 7 }, { who: 'list' as const, unit: 'lead', count: 233 }];
    expect(waitingIn([node('inbox', { waits })])).toEqual({ count: 2, unit: 'approval' });
    expect(waitingIn([node('inbox', { waits })], 'list')).toEqual({ count: 233, unit: 'lead' });
  });

  it('falls back to the plain counts of a server that does not name the kinds yet', () => {
    expect(waitingIn([node('content', { work: 1, inputs: [{ kind: 'idea', waiting: 2, from: [] }] })])).toEqual({ count: 3, unit: 'job' });
  });
});

describe('the page bar', () => {
  const place: Place = { up: null, Icon: Layers, waiting: '7 message', from: [{ id: 'ads', name: 'Ad', to: '/ads' }], next: [{ id: 'sales', name: 'Sales', to: '/sales' }] };
  const bar = (over: Partial<Place>, title = 'Inbox') => render(
    <MemoryRouter><PlaceContext.Provider value={{ ...place, ...over }}><PageFrameContext.Provider value><PageHeader title={title} /></PageFrameContext.Provider></PlaceContext.Provider></MemoryRouter>,
  );

  it('says what waits, where work comes from and where it goes', () => {
    bar({});
    expect(screen.getByText('7 message waiting for you')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Ad' })).toHaveAttribute('href', '/ads');
    expect(screen.getByRole('link', { name: 'Sales' })).toHaveAttribute('href', '/sales');
  });

  it('says what is there for the agents and on the list apart from what waits for the person', () => {
    bar({ waiting: '', elsewhere: ['7 message for the agents', '233 lead on the list'] });
    expect(screen.getByText('Nothing waiting for you')).toBeInTheDocument();
    expect(screen.getByText('7 message for the agents')).toBeInTheDocument();
    expect(screen.getByText('233 lead on the list')).toBeInTheDocument();
  });

  it('names the two nearest on a side and keeps the rest one tap away', async () => {
    const near = ['ads', 'sales', 'calls', 'ideas'].map((id) => ({ id, name: id, to: `/${id}` }));
    bar({ next: near });
    expect(screen.getAllByRole('link').map((l) => l.textContent)).toEqual(['Ad', 'ads', 'sales']);
    await userEvent.click(screen.getByRole('button', { name: 'calls, ideas' }));
    expect(await screen.findByRole('menuitem', { name: 'calls' })).toHaveAttribute('href', '/calls');
  });

  it('leads back up on an inner page, and not to the page it already is', () => {
    const up = { id: 'inbox', name: 'Inbox', to: '/inbox' };
    const inner = bar({ up }, 'Merges');
    expect(screen.getByRole('link', { name: 'Inbox' })).toHaveAttribute('href', '/inbox');
    inner.unmount();
    bar({ up });
    expect(screen.queryByRole('link', { name: 'Inbox' })).not.toBeInTheDocument();
  });
});
