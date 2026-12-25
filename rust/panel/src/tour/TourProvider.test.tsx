import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState, type ReactNode } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { Outlet, RouterProvider, createMemoryRouter } from 'react-router-dom';
import tr from '@/i18n/tr.json';
import type { WorkspaceModule } from '@/api/modules';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch } from '@/test/render';
import { TourButton, TourHere, TourProvider, shownOnScreen, tourEnv } from './TourProvider';
import { isOff, seenOf } from './store';
import { TOURS } from './tours';

const PERSON = me.user_id;
const people = tr.tour.agents;

/** A page drawing a two-step tour's elements, the list matching what is typed in its search. */
function PeoplePage({ list = true }: { list?: boolean }) {
  const [q, setQ] = useState('');
  return (
    <div>
      <TourHere tour="agents" />
      <div data-tour="agents-connect"><input aria-label="ara" value={q} onChange={(e) => setQ(e.target.value)} /></div>
      {list && (q === '' || 'ada'.startsWith(q)) && <ul data-tour="agents-list"><li>Ada</li></ul>}
    </div>
  );
}

/** A page whose drawer is open until closed. */
function WithDrawer() {
  const [open, setOpen] = useState(true);
  return (
    <div>
      <TourHere tour="agents" />
      <div data-tour="agents-connect"><input aria-label="ara" /></div>
      {open && <div role="dialog" aria-label="çekmece"><button type="button" onClick={() => setOpen(false)}>kapat</button></div>}
    </div>
  );
}

/** A page that can open a dialog over the tour. */
function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <TourHere tour="agents" />
      <div data-tour="agents-connect"><button type="button" onClick={() => setOpen(true)}>aç</button></div>
      {open && <div role="dialog" aria-label="pencere">pencere</div>}
    </div>
  );
}

/** A list that comes only once its answer arrives (`show` from outside). */
let showLate: (() => void) | null = null;
function LateList() {
  const [shown, setShown] = useState(false);
  showLate = () => setShown(true);
  return (
    <div>
      <TourHere tour="agents" />
      <div data-tour="agents-connect"><input aria-label="ara" /></div>
      {shown && <ul data-tour="agents-list"><li>Ada</li></ul>}
    </div>
  );
}

/** A list that blinks (reloading) when asked. */
let blink: ((gone: boolean) => void) | null = null;
function Blinking() {
  const [gone, setGone] = useState(false);
  blink = setGone;
  return (
    <div>
      <TourHere tour="agents" />
      <div data-tour="agents-connect"><input aria-label="ara" /></div>
      {!gone && <ul data-tour="agents-list"><li>Ada</li></ul>}
    </div>
  );
}

/** The home tour's three sections; the first can go away (`dropAgents`). */
let dropAgents: (() => void) | null = null;
function HomeLike() {
  const [agents, setAgents] = useState(true);
  dropAgents = () => setAgents(false);
  return (
    <div>
      <TourHere tour="calls" />
      {agents && <section data-tour="calls-place">ara</section>}
      <section data-tour="calls-tabs">sekmeler</section>
      <section data-tour="calls-list">liste</section>
    </div>
  );
}

const custom = (description: string): WorkspaceModule => ({
  blueprint: {
    id: 'kargo',
    name: 'Kargo takibi',
    description,
    version: '3',
    requirements: [],
    workflow: ['Siparişi al', 'Kargoya ver', 'Teslimi doğrula', 'Dördüncü adım'],
    builtin: false,
  },
  installed: true,
  required: false,
  config: { brief: '', agent_ids: [], capability_ids: [] },
  revision: 1,
});

function harness(path: string, page: ReactNode = <PeoplePage />, module: WorkspaceModule = custom('Gönderilen siparişlerin kargosunu izler. İkinci cümle görünmez.')) {
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': legacyModules });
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
          { path: '/', element: <HomeLike /> },
          // Open, but none of the budget tour's elements: its purpose alone.
          { path: '/budget', element: <><TourHere tour="budget" /><p>bütçe</p></> },
          { path: '/modules/kargo', element: <><TourHere module={module} /><section data-tour="module-steps">adımlar</section></> },
          // A page with no tour (or a module's gate): it draws no TourHere.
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
/** What the tours' live region says now. */
const said = () => document.querySelector('[data-tour-said]')?.textContent ?? null;
const pause = (ms: number) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
const noCard = async () => {
  // Longer than the engine waits before it starts.
  await pause(150);
  expect(document.querySelector('[data-tour-card]')).toBeNull();
};

beforeEach(() => {
  Object.assign(tourEnv, {
    autoStart: true,
    pollMs: 5,
    waitMs: 60,
    settleMs: 0,
    afterDialogMs: 0,
    graceMs: 120,
    // jsdom draws nothing: an element is on the screen unless it is hidden.
    isShown: (el: HTMLElement) => !el.closest('[hidden]'),
  });
});

describe('a module tour', () => {
  it('starts on the first visit, steps through the page’s elements, and never starts there again', async () => {
    const user = userEvent.setup();
    const router = harness('/people');
    const first = await card(people.connect.title);
    expect(first).toHaveAccessibleDescription(people.connect.body);
    expect(within(first).getByText('1 / 2')).toBeInTheDocument();
    // The focus is in the card.
    expect(within(first).getByRole('button', { name: tr.tour.next })).toHaveFocus();
    expect(document.querySelector('[data-tour-spot]')).not.toBeNull();

    await user.click(within(first).getByRole('button', { name: tr.tour.next }));
    const second = await card(people.list.title);
    expect(within(second).getByText('2 / 2')).toBeInTheDocument();
    expect(within(second).queryByRole('button', { name: tr.tour.skip })).not.toBeInTheDocument();
    await user.click(within(second).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'agents', String(TOURS.agents.version))).toBe('steps');
    // Closed from inside the card: the focus goes back to the page.
    expect(document.getElementById('main-content')).toHaveFocus();

    await act(() => router.navigate('/onboarding'));
    await act(() => router.navigate('/people'));
    await noCard();
  });

  it('has the focus in its card the moment the card is drawn, never a moment later', async () => {
    // Read when the card enters the page (a mutation observer runs right after the commit that
    // draws it): what anything that sees the card sees, the test above and a person alike.
    let focusedWhenDrawn: Element | null | undefined;
    const observer = new MutationObserver(() => {
      if (focusedWhenDrawn === undefined && document.querySelector('[data-tour-card]')) focusedWhenDrawn = document.activeElement;
    });
    observer.observe(document.body, { childList: true, subtree: true });
    harness('/people');
    const first = await card(people.connect.title);
    observer.disconnect();
    expect(focusedWhenDrawn).toBe(within(first).getByRole('button', { name: tr.tour.next }));
  });

  it('closes on Geç, counted as seen', async () => {
    const user = userEvent.setup();
    harness('/people');
    await user.click(within(await card(people.connect.title)).getByRole('button', { name: tr.tour.skip }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('moves with the arrow keys and Enter, and closes on Escape', async () => {
    const user = userEvent.setup();
    harness('/people');
    const first = await card(people.connect.title);
    await user.keyboard('{ArrowRight}');
    await card(people.list.title);
    await user.keyboard('{ArrowLeft}');
    await card(people.connect.title);
    first.focus();
    await user.keyboard('{Enter}');
    await card(people.list.title);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('closes on Escape pressed on the page, leaving the focus where the person is', async () => {
    harness('/people');
    await card(people.connect.title);
    const input = screen.getByLabelText('ara');
    act(() => input.focus());
    fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    expect(input).toHaveFocus();
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('skips a step whose element is not on the screen', async () => {
    const user = userEvent.setup();
    harness('/people', <PeoplePage list={false} />);
    const only = await card(people.connect.title);
    // One step: no count, and it ends the tour.
    expect(within(only).queryByText('1 / 1')).not.toBeInTheDocument();
    await user.click(within(only).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('finds a step whose list came late when İleri is pressed, the count following it', async () => {
    const user = userEvent.setup();
    harness('/people', <LateList />);
    const first = await card(people.connect.title);
    // Only the search is there: one step, its button closes.
    expect(within(first).getByRole('button', { name: tr.tour.done })).toBeInTheDocument();
    act(() => showLate?.());
    // The list arrives: the step after it is offered.
    await waitFor(() => expect(within(first).getByRole('button', { name: tr.tour.next })).toBeInTheDocument());
    expect(within(first).getByText('1 / 2')).toBeInTheDocument();
    await user.click(within(first).getByRole('button', { name: tr.tour.next }));
    await card(people.list.title);
  });

  it('keeps the step through a blink of its element, and leaves it quietly when it stays gone', async () => {
    // A grace well over the blink, however busy the machine running this is.
    tourEnv.graceMs = 400;
    harness('/people', <Blinking />);
    const first = await card(people.connect.title);
    act(() => within(first).getByRole('button', { name: tr.tour.next }).click());
    await card(people.list.title);
    // A reload: gone for less than the grace, back again; the step stays.
    act(() => blink?.(true));
    await pause(40);
    act(() => blink?.(false));
    await pause(500);
    expect(screen.getByRole('dialog', { name: people.list.title })).toBeInTheDocument();

    // The person types in the search meanwhile, and the list goes for good: no step after it.
    const input = screen.getByLabelText('ara');
    act(() => input.focus());
    act(() => blink?.(true));
    // Still there within the grace.
    await pause(40);
    expect(screen.getByRole('dialog', { name: people.list.title })).toBeInTheDocument();
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull(), { timeout: 3000 });
    // Closed without taking the focus from the person.
    expect(input).toHaveFocus();
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('goes on to the next step there when the shown step’s element goes for good', async () => {
    harness('/');
    // The first steps lead a person into Aramalar; its tour waits for the "?".
    await userEvent.click(await screen.findByRole('button', { name: tr.tour.replay }));
    const first = await card(tr.tour.calls.place.title);
    expect(within(first).getByText('1 / 3')).toBeInTheDocument();
    act(() => dropAgents?.());
    const next = await card(tr.tour.calls.tabs.title);
    // The count follows what is on the screen.
    await waitFor(() => expect(within(next).getByText('1 / 2')).toBeInTheDocument());
  });

  it('lets the person type in the page while a step is shown, the tour staying', async () => {
    const user = userEvent.setup();
    harness('/people');
    await card(people.connect.title);
    const input = screen.getByLabelText('ara') as HTMLInputElement;
    await user.click(input);
    // Typed text matching no one: the list goes, but it was not the step shown; the tour stays.
    await user.type(input, 'zzz');
    expect(input.value).toBe('zzz');
    expect(input).toHaveFocus();
    expect(screen.getByRole('dialog', { name: people.connect.title })).toBeInTheDocument();
  });

  it('opened automatically over a field being typed in, leaves the focus there and says it is open', async () => {
    // The list has not come yet: the tour waits a while for it, the person is in the search.
    Object.assign(tourEnv, { settleMs: 800, waitMs: 3000 });
    const user = userEvent.setup();
    harness('/people', <PeoplePage list={false} />);
    const input = (await screen.findByLabelText('ara')) as HTMLInputElement;
    act(() => input.focus());
    expect(document.querySelector('[data-tour-card]')).toBeNull();
    const opened = await screen.findByRole('dialog', { name: people.connect.title }, { timeout: 3000 });
    expect(input).toHaveFocus();
    expect(opened).toBeInTheDocument();
    expect(said()).toBe(tr.tour.announce.replace('{{title}}', people.connect.title));
    // Typing (Space and Enter too) goes into the field, never through the tour.
    await user.type(input, 'ad {Enter}');
    expect(input.value).toBe('ad ');
    expect(screen.getByRole('dialog', { name: people.connect.title })).toBeInTheDocument();
    expect(seenOf(PERSON, 'agents', '1')).toBeNull();
  });

  it('says, in one live region there all along, that the tour opened, then each step once, and is empty once it closes', async () => {
    const user = userEvent.setup();
    harness('/people');
    // The region is there before the tour, empty. It is said into after the card is drawn (an
    // effect), so each check waits for the words rather than reading them the moment it shows.
    const region = document.querySelector('[data-tour-said]')!;
    const says = (text: string) => waitFor(() => expect(region.textContent).toBe(text));
    expect(region.textContent).toBe('');
    const opening = tr.tour.announce.replace('{{title}}', people.connect.title);
    const first = await card(people.connect.title);
    await says(opening);
    await user.click(within(first).getByRole('button', { name: tr.tour.next }));
    await card(people.list.title);
    await says(`${people.list.title}. ${people.list.body}`);
    await user.click(screen.getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    // Nothing left to hear with no tour open; the region stays, emptied, not announcing a close.
    await says('');
    expect(region.isConnected).toBe(true);
    expect(region).toHaveAttribute('aria-relevant', 'additions text');

    // Closed on its FIRST step, the region held the very words a replay opens with: it is emptied,
    // so the replay's opening is set again (new text, read), not left unchanged.
    await user.click(screen.getByRole('button', { name: tr.tour.replay }));
    await card(people.connect.title);
    await says(opening);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    await says('');
    await user.click(screen.getByRole('button', { name: tr.tour.replay }));
    await card(people.connect.title);
    await says(opening);
  });

  it('shows its purpose alone where the page is open with none of its elements', async () => {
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
    await user.click(within(await card(people.connect.title)).getByRole('button', { name: tr.tour.never }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(isOff(PERSON)).toBe(true);

    await act(() => router.navigate('/budget'));
    await noCard();
    const replay = screen.getByRole('button', { name: tr.tour.replay });
    await user.click(replay);
    const again = await card(tr.tour.budget.name);
    // A replay asked for takes the focus.
    expect(within(again).getByRole('button', { name: tr.tour.done })).toHaveFocus();
    await user.click(within(again).getByRole('button', { name: tr.tour.done }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    // The focus goes back to the button that opened it.
    expect(replay).toHaveFocus();
  });

  it('replays a tour already seen from the ?, and offers no ? where no page says it is open', async () => {
    const user = userEvent.setup();
    const router = harness('/people');
    await user.click(within(await card(people.connect.title)).getByRole('button', { name: tr.tour.skip }));
    await user.click(screen.getByRole('button', { name: tr.tour.replay }));
    await card(people.connect.title);
    await user.keyboard('{Escape}');

    await act(() => router.navigate('/onboarding'));
    expect(screen.queryByRole('button', { name: tr.tour.replay })).not.toBeInTheDocument();
    await noCard();
  });

  it('does not start over an open drawer, and starts once it is closed and settled', async () => {
    tourEnv.afterDialogMs = 200;
    const user = userEvent.setup();
    harness('/people', <WithDrawer />);
    await noCard();
    await user.click(screen.getByRole('button', { name: 'kapat' }));
    // Not at once: the focus the drawer gave back settles first.
    await pause(60);
    expect(document.querySelector('[data-tour-card]')).toBeNull();
    await card(people.connect.title);
  });

  it('ends when a dialog opens over it, leaving the focus where it went', async () => {
    harness('/people', <Opener />);
    await card(people.connect.title);
    act(() => screen.getByRole('button', { name: 'aç' }).click());
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('ends when the person goes to another page, counted as seen', async () => {
    const router = harness('/people');
    await card(people.connect.title);
    await act(() => router.navigate('/onboarding'));
    await waitFor(() => expect(document.querySelector('[data-tour-card]')).toBeNull());
    expect(seenOf(PERSON, 'agents', '1')).toBe('steps');
  });

  it('works without storage: it starts, and does not start again in the same tab', async () => {
    const user = userEvent.setup();
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('denied'); });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('denied'); });
    const router = harness('/people');
    await user.click(within(await card(people.connect.title)).getByRole('button', { name: tr.tour.skip }));
    await act(() => router.navigate('/onboarding'));
    await act(() => router.navigate('/people'));
    await noCard();
  });

  it('shows a rewritten tour again (its version is part of what is remembered)', async () => {
    const user = userEvent.setup();
    window.localStorage.setItem(`jeeta.tour:${PERSON}:agents:v0`, 'steps');
    harness('/people');
    await user.click(within(await card(people.connect.title)).getByRole('button', { name: tr.tour.skip }));
    expect(window.localStorage.getItem(`jeeta.tour:${PERSON}:agents:v1`)).toBe('steps');
  });

  it('is per person: another person’s seen tour starts for this one', async () => {
    window.localStorage.setItem('jeeta.tour:someone-else:agents:v1', 'steps');
    window.localStorage.setItem('jeeta.tour:someone-else:off', '1');
    harness('/people');
    await card(people.connect.title);
  });

  it('gives a module the workspace added the words of its own blueprint', async () => {
    harness('/modules/kargo');
    const steps = await card(tr.tour.module.steps.title);
    expect(steps).toHaveAccessibleDescription('Siparişi al, Kargoya ver, Teslimi doğrula.');
    await userEvent.setup().keyboard('{Escape}');
    expect(seenOf(PERSON, 'module:kargo', '3')).toBe('steps');
  });

  it('wraps a long unbroken word (an address) inside the card', async () => {
    const url = `https://example.com/${'a'.repeat(120)}`;
    harness('/modules/kargo', undefined, { ...custom(url), blueprint: { ...custom(url).blueprint, workflow: [url] } });
    const steps = await card(tr.tour.module.steps.title);
    for (const el of [within(steps).getByRole('heading'), steps.querySelector('p[id]') as HTMLElement]) {
      expect(el.className).toContain('[overflow-wrap:anywhere]');
    }
  });
});

describe('whether an element is on the screen', () => {
  const box = (el: Element, rect: Partial<DOMRect>) => {
    const full = { top: 0, left: 0, width: 0, height: 0, ...rect };
    vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
      ...full,
      right: full.left + full.width,
      bottom: full.top + full.height,
      x: full.left,
      y: full.top,
      toJSON: () => full,
    } as DOMRect);
  };
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('is, with a size, inside a scrolling box even below its fold', () => {
    document.body.innerHTML = '<div id="scroller" style="overflow-y:auto"><section id="el">x</section></div>';
    box(document.getElementById('scroller')!, { top: 0, left: 0, width: 400, height: 200 });
    box(document.getElementById('el')!, { top: 500, left: 10, width: 100, height: 40 });
    expect(shownOnScreen(document.getElementById('el')!)).toBe(true);
  });

  it('is not without a size, hidden, or clipped away by a box that hides its overflow', () => {
    document.body.innerHTML = [
      '<section id="none">x</section>',
      '<section id="hidden" style="visibility:hidden">x</section>',
      '<div id="canvas" style="overflow-x:hidden;overflow-y:hidden"><button id="clipped">x</button><button id="inside">x</button></div>',
    ].join('');
    const el = (id: string) => document.getElementById(id)!;
    box(el('none'), { width: 0, height: 0 });
    box(el('hidden'), { top: 10, left: 10, width: 100, height: 40 });
    box(el('canvas'), { top: 0, left: 0, width: 600, height: 300 });
    box(el('clipped'), { top: 100, left: -400, width: 180, height: 60 });
    box(el('inside'), { top: 100, left: 200, width: 180, height: 60 });
    expect(shownOnScreen(el('none'))).toBe(false);
    expect(shownOnScreen(el('hidden'))).toBe(false);
    expect(shownOnScreen(el('clipped'))).toBe(false);
    expect(shownOnScreen(el('inside'))).toBe(true);
  });
});
