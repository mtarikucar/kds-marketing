import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Link, Outlet, RouterProvider, createMemoryRouter } from 'react-router-dom';
import { useState } from 'react';
import { describe, expect, it } from 'vitest';
import { Dialog, DialogContent, DialogTitle, Sheet, SheetContent, SheetTitle } from '@/components/ui';
import en from '@/i18n/en.json';
import { PROVIDER_FUTURE, ROUTER_FUTURE } from '@/App';
import { goToFirstInvalid } from './firstInvalid';
import { KeepForm, LeaveGuard } from './keepForm';

function open() {
  const router = createMemoryRouter([{
    element: <><LeaveGuard /><Link to="/other">Other</Link><Link to="/login">Sign in</Link><Outlet /></>,
    children: [
      { path: '/', element: <KeepForm onSubmit={(e) => e.preventDefault()}><input aria-label="Name" defaultValue="Ada" /><button>Save</button></KeepForm> },
      { path: '/other', element: <p>Other page</p> },
      { path: '/login', element: <p>Sign in page</p> },
    ],
  }], { future: ROUTER_FUTURE });
  render(<RouterProvider router={router} future={PROVIDER_FUTURE} />);
  return userEvent.setup();
}

describe('a form on a page', () => {
  it('asks before typed words are left, stays when they are kept and leaves when they are dropped', async () => {
    const user = open();
    await user.type(screen.getByLabelText('Name'), ' L');
    await user.click(screen.getByRole('link', { name: 'Other' }));
    await user.click(await screen.findByRole('button', { name: en.kit.discard.keep }));
    expect(screen.getByLabelText('Name')).toHaveValue('Ada L');
    await user.click(screen.getByRole('link', { name: 'Other' }));
    await user.click(await screen.findByRole('button', { name: en.kit.discard.drop }));
    expect(await screen.findByText('Other page')).toBeInTheDocument();
  });

  it('does not ask when nothing changed, once saved, or when the session ends', async () => {
    const user = open();
    await user.type(screen.getByLabelText('Name'), ' L');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await user.click(screen.getByRole('link', { name: 'Other' }));
    expect(await screen.findByText('Other page')).toBeInTheDocument();
  });

  it('lets an ended session go to the sign-in page', async () => {
    const user = open();
    await user.type(screen.getByLabelText('Name'), ' L');
    await user.click(screen.getByRole('link', { name: 'Sign in' }));
    expect(await screen.findByText('Sign in page')).toBeInTheDocument();
  });
});

describe.each(['dialog', 'sheet'])('a form in a %s', (kind) => {
  function Example() {
    const [shown, setShown] = useState(true);
    const form = <form onSubmit={(e) => e.preventDefault()}><input aria-label="Name" /><input type="search" aria-label="Search" /><button type="button" onClick={() => setShown(false)}>Cancel</button></form>;
    return kind === 'dialog'
      ? <Dialog open={shown} onOpenChange={setShown}><DialogContent aria-describedby={undefined}><DialogTitle>Edit</DialogTitle>{form}</DialogContent></Dialog>
      : <Sheet open={shown} onOpenChange={setShown}><SheetContent aria-describedby={undefined}><SheetTitle>Edit</SheetTitle>{form}</SheetContent></Sheet>;
  }

  it('asks on Escape and on the X once something was typed', async () => {
    const user = userEvent.setup();
    render(<Example />);
    await user.type(screen.getByLabelText('Name'), 'Ada');
    await user.keyboard('{Escape}');
    await user.click(await screen.findByRole('button', { name: en.kit.discard.keep }));
    expect(screen.getByLabelText('Name')).toHaveValue('Ada');
    await user.click(screen.getByRole('button', { name: en.kit.close }));
    await user.click(await screen.findByRole('button', { name: en.kit.discard.drop }));
    await waitFor(() => expect(screen.queryByLabelText('Name')).not.toBeInTheDocument());
  });

  it('closes at once when nothing was typed, on a search, and on its own Cancel', async () => {
    const user = userEvent.setup();
    const { unmount } = render(<Example />);
    await user.type(screen.getByLabelText('Search'), 'Ada');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByLabelText('Name')).not.toBeInTheDocument());
    unmount();
    render(<Example />);
    await user.type(screen.getByLabelText('Name'), 'Ada');
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByLabelText('Name')).not.toBeInTheDocument());
  });
});

it('takes the person to the first field that has to change', async () => {
  function Form() {
    const [bad, setBad] = useState(false);
    return <form onSubmit={(e) => { e.preventDefault(); setBad(true); }}><input aria-label="Fine" /><input aria-label="Wrong" aria-invalid={bad} /><button>Save</button></form>;
  }
  const stop = goToFirstInvalid();
  render(<Form />);
  await userEvent.setup().click(screen.getByRole('button', { name: 'Save' }));
  await waitFor(() => expect(screen.getByLabelText('Wrong')).toHaveFocus());
  stop();
});
