import { describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { MEDIA, photoEdit } from '@/test/postsStudio';
import { Candidates } from './Candidates';

// A photo item's candidates (design 2026-11-29 §6.1, §11.5, §14.5): side by side with their maker,
// who picked the picked one, the AI note on AI candidates; a click picks (`replace`).

const S = en.postsStudio.candidates;
const k1 = () => photoEdit().items[0];

describe('the candidates', () => {
  it('say who made each and who picked the picked one', () => {
    render(<Candidates item={k1()} media={MEDIA} canEdit send={vi.fn()} />);
    const group = screen.getByRole('group', { name: S.label });
    expect(within(group).getAllByRole('button').map((b) => b.getAttribute('aria-label'))).toEqual([
      `${S.person} · ${S.original}`,
      S.agent,
      'Agent · Görsel-5',
      S.person,
    ]);
    const picked = within(group).getByRole('button', { pressed: true });
    expect(picked).toHaveAttribute('data-candidate', 'a2');
    expect(within(picked).getByText(S.youPicked)).toBeInTheDocument();
    expect(screen.getByText('4 candidates')).toBeInTheDocument();
  });

  it('say the agent picked it when the pick is not the person’s', () => {
    render(<Candidates item={{ ...k1(), locked: [] }} media={MEDIA} canEdit send={vi.fn()} />);
    expect(within(screen.getByRole('button', { pressed: true })).getByText(S.agentPicked)).toBeInTheDocument();
  });

  it('mark the AI candidates: generated, or made from a generated file', () => {
    render(<Candidates item={k1()} media={MEDIA} canEdit send={vi.fn()} />);
    const generated = screen.getByRole('button', { name: 'Agent · Görsel-5' });
    expect(within(generated).getByText(S.ai)).toBeInTheDocument();
    expect(within(screen.getByRole('button', { name: S.agent })).queryByText(S.ai)).not.toBeInTheDocument();
  });

  it('pick with a click, naming the pick it saw; nothing on the picked one or without the right', async () => {
    const user = userEvent.setup();
    const send = vi.fn();
    const { unmount } = render(<Candidates item={k1()} media={MEDIA} canEdit send={send} />);
    await user.click(screen.getByRole('button', { name: 'Agent · Görsel-5' }));
    expect(send).toHaveBeenLastCalledWith([{ op: 'replace', item: 'k1', candidate: 'a3', expect: { candidate: 'a2' } }]);
    await user.click(screen.getByRole('button', { name: S.agent }));
    expect(send).toHaveBeenCalledTimes(1);
    unmount();
    render(<Candidates item={k1()} media={MEDIA} canEdit={false} send={send} />);
    for (const b of screen.getAllByRole('button')) expect(b).toBeDisabled();
  });
});
