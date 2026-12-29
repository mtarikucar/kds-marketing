import { expect, it } from 'vitest';
import { fireEvent, screen, within, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { mockFetch, renderAt } from '@/test/render';
import { inboxAnswers, openDrawer } from '@/test/inbox';

it('books internal appointments and keeps notification refusal visible', async () => {
  const calls = mockFetch({ ...inboxAnswers,
    'POST /api/inbox/journeys/journey-1/appointments': { appointment: { id: 'appointment-1' }, reminder: {}, notification: { state: 'refused', message_id: null } },
  });
  renderAt('/inbox?person=person-1');
  await openDrawer();
  await userEvent.click(await screen.findByRole('button', { name: /Appointments/ }));
  const form = await screen.findByRole('form', { name: 'Book appointment' });
  const user = userEvent.setup();
  fireEvent.change(within(form).getByLabelText('Start'), { target: { value: '2099-01-02T10:00' } });
  fireEvent.change(within(form).getByLabelText('End'), { target: { value: '2099-01-02T09:00' } });
  await user.type(within(form).getByLabelText('Location'), 'Ofis');
  const submit = within(form).getByRole('button', { name: 'Book appointment' });
  expect(submit).toBeDisabled();
  fireEvent.change(within(form).getByLabelText('End'), { target: { value: '2099-01-02T11:00' } });
  await user.click(submit);
  await waitFor(() => expect(calls.find(c => c.path.endsWith('/appointments'))?.body).toEqual({
    starts_at: new Date('2099-01-02T10:00').toISOString(), ends_at: new Date('2099-01-02T11:00').toISOString(), location: 'Ofis', intent: 'reply',
  }));
  expect(await within(form).findByText(/Notification: Refused/)).toBeInTheDocument();
});

it.each(['cancel', 'held'])('loads existing appointments and performs %s after navigation', async action => {
  const appointment = { id: 'appointment-1', starts_at: '2099-01-02T10:00:00Z', ends_at: '2099-01-02T11:00:00Z', location: 'Ofis', state: 'booked' };
  const calls = mockFetch({ ...inboxAnswers,
    'GET /api/inbox/journeys/journey-1': { ...(inboxAnswers['GET /api/inbox/journeys/journey-1'] as object), appointments: [appointment] },
    [`POST /api/inbox/appointments/appointment-1/${action}`]: { ...appointment, state: action === 'held' ? 'held' : 'cancelled' },
  });
  renderAt('/inbox?person=person-1');
  await openDrawer();
  await userEvent.click(await screen.findByRole('button', { name: /Appointments/ }));
  await userEvent.click(await screen.findByRole('button', { name: action === 'held' ? 'Meeting held' : 'Cancel appointment' }));
  await waitFor(() => expect(calls.some(c => c.path.endsWith(`/appointment-1/${action}`))).toBe(true));
});
