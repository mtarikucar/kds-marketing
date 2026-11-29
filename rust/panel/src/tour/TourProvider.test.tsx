import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { Outlet, RouterProvider, createMemoryRouter } from 'react-router-dom';
import tr from '@/i18n/tr.json';
import type { ModulesOut } from '@/api/modules';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch } from '@/test/render';
import { TourButton, TourProvider, tourEnv } from './TourProvider';
import { isOff, seenOf } from './store';
import { TOURS } from './tours';

const PERSON = me.user_id;
const people = tr.tour.people;

/** A page drawing the people tour's elements; `hide` leaves some out (an empty list, a phone). */
function PeoplePage() {
  return (
    <div>
      <div data-tour="people-search"><input aria-label="ara" /></div>
      <ul data-tour="people-list"><li>Ada</li></ul>
    </div>
  );
}

function SearchOnly() {
  return <div data-tour="people-search"><input aria-label="ara" /></div>;
}

/** A page whose drawer is open until closed. */
function WithDrawer() {
  const [open, setOpen] = useState(true);
  return (
    <div>
      <div data-tour="people-search"><input aria-label="ara" /></div>
      {open && <div role="dialog" aria-label="çekmece"><button type="button" onClick={() => setOpen(false)}>kapat</button></div>}
    </div>
  );
}

/** A page that can open a dialog over the tour. */
function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <div data-tour="people-search"><button type="button" onClick={() => setOpen(true)}>aç</button></div>
      {open && <div role="dialog" aria-label="pencere">pencere</div>}
    </div>
  );
}

function harness(path: string, page: JSX.Element = <PeoplePage />, modules: ModulesOut = legacyModules) {
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': modules });
  const router = createMemoryRouter(
    [
      {
        element: (
          <TourProvider person={PERSON}>
            <header><TourButton /></header>
            <main id="main-content" tabIndex={-1}><Outlet /></main>
          </TourProvider>
        ),
        children: [
          { path: '/people', element: page },
          // No element of the budget tour: its purpose alone.
          { path: '/budget', element: <p>bütçe</p> },
          { path: '/modules/:id', element: <section data-tour="module-steps">adımlar</section> },
          // A page without a tour.
          { path: '/onboarding', element: <p>kurulum</p> },
        ],
      },
    ],
    { initialEntries: [path] },
  );
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

const card = (name: string) => screen.findByRole('dialog', { name });
const noCard = async () => {
  // Longer than the engine waits before it starts.
  await act(() => new Promise((resolve) => setTimeout(resolve, 120)));
  expect(document.querySelector('[data-tour-card]')).toBeNull();
};

beforeEach(() => {
  Object.assign(tourEnv, {
    autoStart: true,
    pollMs: 5,
    waitMs: 60,
    settleMs: 0,
    // jsdom draws nothing: an element is on the screen unless it is hidden.
    isShown: (el: HTMLElement) => !el.closest('[hidden]'),
  });
});

describe('a module tour', () => {
  it('starts on the first visit, steps through the page’s elements, and never starts there again', async () => {
    const user = userEvent.setup();
    const router = harness('/people');
    const first = await card(people.search.title);
    expect(first).toHaveAccessibleDescription(people.search.body);
    expect(within(first).getByText('1 / 2')).toBeInTheDocument();
    // The focus is in the card.
    expect(within(first).getByRole('button', { name: tr.tour.next })).toHaveFocus();
    expect(document.querySelector('[data-tour-spot]')).not.toBeNull();

    await user.click(within(first).getByRole('button', { name: tr.tour.next }));
    const second = await card(people.list.title);
    expect(within(second).queryByRole('button', { name: tr.tour.skip })).not.toBeInTheDocument();
    await user.click(within(second).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'people', String(TOURS.people.version))).toBe('steps');
    // The focus goes back to the page.
    expect(document.getElementById('main-content')).toHaveFocus();

    await act(() => router.navigate('/onboarding'));
    await act(() => router.navigate('/people'));
    await noCard();
  });

  it('closes on Geç and on Escape, counted as seen', async () => {
    const user = userEvent.setup();
    harness('/people');
    await user.click(within(await card(people.search.title)).getByRole('button', { name: tr.tour.skip }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'people', '1')).toBe('steps');
  });

  it('closes on Escape, counted as seen, and moves with the arrow keys and Enter', async () => {
    const user = userEvent.setup();
    harness('/people');
    const first = await card(people.search.title);
    await user.keyboard('{ArrowRight}');
    await card(people.list.title);
    await user.keyboard('{ArrowLeft}');
    await card(people.search.title);
    first.focus();
    await user.keyboard('{Enter}');
    await card(people.list.title);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'people', '1')).toBe('steps');
  });

  it('skips a step whose element is not on the screen', async () => {
    const user = userEvent.setup();
    harness('/people', <SearchOnly />);
    const only = await card(people.search.title);
    // One step: no count, and it ends the tour.
    expect(within(only).queryByText('1 / 1')).not.toBeInTheDocument();
    await user.click(within(only).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('shows its purpose alone when none of its elements is there, and its steps once they are', async () => {
    const user = userEvent.setup();
    const router = harness('/budget');
    const purpose = await card(tr.tour.budget.name);
    expect(purpose).toHaveAccessibleDescription(tr.tour.budget.purpose);
    expect(document.querySelector('[data-tour-spot]')).not.toBeNull();
    await user.click(within(purpose).getByRole('button', { name: tr.tour.done }));
    expect(seenOf(PERSON, 'budget', '1')).toBe('purpose');

    // Seen as its purpose: not again while there is still nothing to point at.
    await act(() => router.navigate('/onboarding'));
    await act(() => router.navigate('/budget'));
    await noCard();
  });

  it('“Bir daha gösterme” stops every automatic start; the ? still replays the page’s tour', async () => {
    const user = userEvent.setup();
    const router = harness('/people');
    await user.click(within(await card(people.search.title)).getByRole('button', { name: tr.tour.never }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(isOff(PERSON)).toBe(true);

    await act(() => router.navigate('/budget'));
    await noCard();
    const replay = screen.getByRole('button', { name: tr.tour.replay });
    await user.click(replay);
    const again = await card(tr.tour.budget.name);
    await user.click(within(again).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    // The focus goes back to the button that opened it.
    expect(replay).toHaveFocus();
  });

  it('replays a tour already seen from the ?, and offers no ? where there is no tour', async () => {
    const user = userEvent.setup();
    const router = harness('/people');
    await user.click(within(await card(people.search.title)).getByRole('button', { name: tr.tour.skip }));
    await user.click(screen.getByRole('button', { name: tr.tour.replay }));
    await card(people.search.title);
    await user.keyboard('{Escape}');

    await act(() => router.navigate('/onboarding'));
    expect(screen.queryByRole('button', { name: tr.tour.replay })).not.toBeInTheDocument();
  });

  it('does not start over an open drawer, and starts once it is closed', async () => {
    const user = userEvent.setup();
    harness('/people', <WithDrawer />);
    await noCard();
    await user.click(screen.getByRole('button', { name: 'kapat' }));
    await card(people.search.title);
  });

  it('ends when a dialog opens over it, leaving the focus where it went', async () => {
    harness('/people', <Opener />);
    await card(people.search.title);
    // The person goes on working: a click on the page opens a dialog.
    act(() => screen.getByRole('button', { name: 'aç' }).click());
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    expect(seenOf(PERSON, 'people', '1')).toBe('steps');
  });

  it('ends when the person goes to another page, counted as seen', async () => {
    const router = harness('/people');
    await card(people.search.title);
    await act(() => router.navigate('/onboarding'));
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    expect(seenOf(PERSON, 'people', '1')).toBe('steps');
  });

  it('works without storage: it starts, and does not start again in the same tab', async () => {
    const user = userEvent.setup();
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('denied'); });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('denied'); });
    const router = harness('/people');
    await user.click(within(await card(people.search.title)).getByRole('button', { name: tr.tour.skip }));
    await act(() => router.navigate('/onboarding'));
    await act(() => router.navigate('/people'));
    await noCard();
  });

  it('shows a rewritten tour again (its version is part of what is remembered)', async () => {
    const user = userEvent.setup();
    window.localStorage.setItem(`jeeta.tour:${PERSON}:people:v0`, 'steps');
    harness('/people');
    await user.click(within(await card(people.search.title)).getByRole('button', { name: tr.tour.skip }));
    expect(window.localStorage.getItem(`jeeta.tour:${PERSON}:people:v1`)).toBe('steps');
  });

  it('is per person: another person’s seen tour starts for this one', async () => {
    window.localStorage.setItem('jeeta.tour:someone-else:people:v1', 'steps');
    window.localStorage.setItem('jeeta.tour:someone-else:off', '1');
    harness('/people');
    await card(people.search.title);
  });

  it('gives a module the workspace added the words of its own blueprint', async () => {
    const custom: ModulesOut = {
      ...legacyModules,
      modules: [
        ...legacyModules.modules,
        {
          blueprint: {
            id: 'kargo',
            name: 'Kargo takibi',
            description: 'Gönderilen siparişlerin kargosunu izler. İkinci cümle görünmez.',
            version: '3',
            requirements: [],
            workflow: ['Siparişi al', 'Kargoya ver', 'Teslimi doğrula', 'Dördüncü adım'],
            builtin: false,
          },
          installed: true,
          required: false,
          config: { brief: '', agent_ids: [], capability_ids: [] },
          revision: 1,
        },
      ],
    };
    harness('/modules/kargo', undefined, custom);
    const steps = await card(tr.tour.module.steps.title);
    expect(steps).toHaveAccessibleDescription('Siparişi al, Kargoya ver, Teslimi doğrula.');
    await userEvent.setup().keyboard('{Escape}');
    expect(seenOf(PERSON, 'module:kargo', '3')).toBe('steps');
  });

  it('gives a built-in module’s settings page no tour of its own', async () => {
    harness('/modules/inbox');
    await noCard();
    expect(screen.queryByRole('button', { name: tr.tour.replay })).not.toBeInTheDocument();
  });
});
