import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { CommandOut } from '@/api/devices';
import { mockFetch } from '@/test/render';
import { RemoteScreenDialog } from './RemoteScreen';

// An invented phone; the screen is 1080 by 1920 pixels.
const PHONE = '0193a000-0000-7000-8000-0000000000d1';
const SHOT_URL = 'https://files.example/shot.png';

function command(kind: string, extra: Partial<CommandOut> = {}): CommandOut {
  return {
    command_id: '0193a000-0000-7000-8000-00000000c001',
    capability_id: PHONE,
    kind: kind as CommandOut['kind'],
    command: { kind: 'observe', screenshot: true },
    status: 'done',
    attempts: 1,
    reason: null,
    detail: null,
    requested_by: { kind: 'system', component: 'test' } as unknown as CommandOut['requested_by'],
    created_at: '2026-12-16T07:00:00Z',
    expires_at: '2026-12-16T07:05:00Z',
    leased_at: null,
    done_at: '2026-12-16T07:00:01Z',
    result: null,
    file_url: null,
    ...extra,
  };
}

const shot = command('screenshot', { result: { kind: 'file', file_id: 'f' }, file_url: SHOT_URL });

type Cmd = { command: { kind: string; key?: string } };
/** Every `act` call that is a press: not a screenshot, nor the wake the view sends itself. */
const presses = (calls: { path: string; body: unknown }[]) =>
  calls.filter((c) => {
    const { command } = c.body as Cmd;
    return c.path.endsWith('/act') && command.kind !== 'screenshot' && !(command.kind === 'key' && command.key === 'wakeup');
  });

function stubBox(img: HTMLElement | SVGElement) {
  Object.defineProperty(img, 'naturalWidth', { value: 1080 });
  Object.defineProperty(img, 'naturalHeight', { value: 1920 });
  vi.spyOn(img, 'getBoundingClientRect').mockReturnValue({
    left: 0,
    top: 0,
    width: 270,
    height: 480,
    right: 270,
    bottom: 480,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  });
}

describe('RemoteScreenDialog', () => {
  it('shows the screen, taps where clicked, swipes on a drag and types privately', async () => {
    const calls = mockFetch({ [`POST /api/devices/${PHONE}/act`]: shot });
    render(<RemoteScreenDialog capabilityId={PHONE} name="Telefon" features={['tap', 'key.wakeup']} open onOpenChange={() => {}} />);
    const img = (await screen.findByRole('img')) as HTMLImageElement;
    // Opening it woke the phone before the first look, since its bridge can.
    const acts = calls.filter((c) => c.path.endsWith('/act')).map((c) => (c.body as Cmd).command);
    expect(acts[0]).toEqual({ kind: 'key', key: 'wakeup' });
    expect(acts[1]).toEqual({ kind: 'screenshot' });
    expect(img.getAttribute('src')).toBe(SHOT_URL);
    stubBox(img);

    // A click a quarter across and a quarter down taps there on the phone, in its pixels.
    fireEvent.pointerDown(img, { clientX: 67.5, clientY: 120 });
    fireEvent.pointerUp(img, { clientX: 67.5, clientY: 120 });
    await waitFor(() => expect(presses(calls)).toHaveLength(1));
    expect(presses(calls)[0].body).toMatchObject({
      command: { kind: 'tap', x: 270, y: 480 },
      private: false,
    });

    // A drag swipes from where it started to where it ended.
    await waitFor(() => expect(screen.getByRole('button', { name: 'Geri' })).toBeEnabled());
    fireEvent.pointerDown(img, { clientX: 135, clientY: 400 });
    fireEvent.pointerUp(img, { clientX: 135, clientY: 100 });
    await waitFor(() => expect(presses(calls)).toHaveLength(2));
    expect(presses(calls)[1].body).toMatchObject({
      command: { kind: 'swipe', x1: 540, y1: 1600, x2: 540, y2: 400 },
    });

    // What is typed goes as private text, and the field empties.
    await waitFor(() => expect(screen.getByRole('button', { name: 'Geri' })).toBeEnabled());
    const field = screen.getByLabelText('Telefona yaz (kayda geçmez)');
    await userEvent.type(field, 'gizli-şifre{Enter}');
    await waitFor(() => expect(presses(calls)).toHaveLength(3));
    expect(presses(calls)[2].body).toMatchObject({
      command: { kind: 'text', value: 'gizli-şifre' },
      private: true,
    });
    expect(field).toHaveValue('');

    // The wake key is offered because the bridge lists it.
    expect(screen.getByRole('button', { name: 'Ekranı uyandır' })).toBeInTheDocument();
  });

  it('draws the screen from its elements when the app refuses screenshots, and taps on them', async () => {
    const layout = command('observe', {
      result: {
        kind: 'observation',
        screen: { w: 1080, h: 1920, rotation: 0 },
        elements: [
          { text: 'Message...', desc: null, bounds: [180, 1746, 555, 1896], clickable: true, editable: true },
          { text: 'Tarık uçar', desc: null, bounds: [330, 105, 569, 159], clickable: false, editable: false },
        ],
        screenshot_file_id: null,
      },
    });
    const calls = mockFetch({
      [`POST /api/devices/${PHONE}/act`]: command('screenshot', { status: 'failed', reason: 'adb_error' }),
      [`POST /api/devices/${PHONE}/observe`]: layout,
    });
    render(<RemoteScreenDialog capabilityId={PHONE} name="Telefon" features={[]} open onOpenChange={() => {}} />);
    const drawn = await screen.findByRole('img');
    expect(drawn.tagName.toLowerCase()).toBe('svg');
    expect(drawn).toHaveTextContent('Message...');
    expect(drawn).toHaveTextContent('Tarık uçar');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    stubBox(drawn);
    // The middle of the field, a quarter of the way down a 270 by 480 box scaled to 1080 by 1920.
    fireEvent.pointerDown(drawn, { clientX: 92, clientY: 455 });
    fireEvent.pointerUp(drawn, { clientX: 92, clientY: 455 });
    await waitFor(() => expect(presses(calls)).toHaveLength(1));
    expect(presses(calls)[0].body).toMatchObject({ command: { kind: 'tap', x: 368, y: 1820 } });
  });

  it('says so when the phone gives no screen', async () => {
    mockFetch({
      [`POST /api/devices/${PHONE}/act`]: command('screenshot', { status: 'failed', reason: 'device_offline' }),
      [`POST /api/devices/${PHONE}/observe`]: command('observe', { status: 'failed', reason: 'device_offline' }),
    });
    render(<RemoteScreenDialog capabilityId={PHONE} name="Telefon" features={[]} open onOpenChange={() => {}} />);
    expect(await screen.findByRole('alert')).toHaveTextContent('Telefon cevap vermedi');
    expect(screen.queryByRole('button', { name: 'Ekranı uyandır' })).not.toBeInTheDocument();
  });
});
