import { describe, expect, it } from 'vitest';
import type { TFunction } from 'i18next';
import i18n from '@/i18n/config';
import tr from '@/i18n/tr.json';
import en from '@/i18n/en.json';
import { ApiError } from '@/api/client';
import { UploadCancelled } from '@/api/fileStream';
import { droppedLine, isChanged, refusalText, uploadErrorText } from './words';

// Every refusal the studio's writes can answer (design 2026-11-29 §10.3, §10.7, §5.6.5), in the
// person's words, Turkish and English.

const conflict = (reason: string, details: Record<string, unknown> = {}) => new ApiError('CONFLICT', reason, { reason, ...details }, 409);
const invalid = (field: string, reason: string, details: Record<string, unknown> = {}) => new ApiError('VALIDATION', reason, { field, reason, ...details }, 422);

describe('the refusals, in the person’s words', () => {
  for (const [lang, words] of [['tr', tr], ['en', en]] as const) {
    it(`says each one in ${lang}`, async () => {
      await i18n.changeLanguage(lang);
      const t = i18n.t.bind(i18n) as TFunction;
      const R = words.postsStudio.refusals;
      expect(refusalText(t, conflict('edit_changed', { revision: 15, merged: {} }))).toBe(R.edit_changed);
      expect(refusalText(t, conflict('override_would_conflict', { index: 0, overrides: ['o3.0', 'o4.0'] }))).toBe(R.override_would_conflict_other.replace('{{count}}', '2'));
      expect(refusalText(t, conflict('override_would_conflict', { index: 0, overrides: ['o3.0'] }))).toBe(R.override_would_conflict_one);
      expect(refusalText(t, conflict('edit_from_later_release'))).toBe(R.edit_from_later_release);
      expect(refusalText(t, conflict('field_locked', { target: { kind: 'item', id: 'c2' }, field: 'in_ms', value: 2000 }))).toBe(R.field_locked);
      expect(refusalText(t, conflict('node_changed', { node: 'edit', fingerprint: 'x' }))).toBe(R.node_changed);
      expect(refusalText(t, conflict('step_changed', { step: 7, at: null }))).toBe(R.step_changed);
      expect(refusalText(t, conflict('settings_changed', { revision: 5 }))).toBe(R.settings_changed);
      expect(refusalText(t, conflict('node_not_complete', { node: 'edit' }))).toBe(R.node_not_complete);
      expect(refusalText(t, invalid('items.out_ms', 'clip_out_of_range', { index: 1 }))).toBe(R.clip_out_of_range);
      expect(refusalText(t, invalid('commands.override', 'not_keepable', { index: 0 }))).toBe(R.not_keepable);
      expect(refusalText(t, invalid('kind', 'kind_fixed'))).toBe(R.kind_fixed);
      expect(refusalText(t, invalid('models', 'model_unknown'))).toBe(R.model_unknown);
      expect(refusalText(t, invalid('node_id', 'node_unknown'))).toBe(R.node_unknown);
      // A person's own file for a node (`upload::check`, `files_add`).
      expect(refusalText(t, invalid('file_ids', 'one_file'))).toBe(R.one_file);
      expect(refusalText(t, invalid('file_ids', 'not_for_node'))).toBe(R.not_for_node);
      expect(refusalText(t, invalid('item', 'required'))).toBe(R.item_required);
      expect(refusalText(t, invalid('item', 'item_unknown'))).toBe(R.item_unknown);
      expect(refusalText(t, invalid('file_ids', 'source_only', { index: 0 }))).toBe(R.source_only);
      expect(refusalText(t, invalid('file_ids', 'file_not_media', { index: 0 }))).toBe(R.file_not_media);
      expect(refusalText(t, invalid('node_id', 'not_uploadable'))).toBe(R.not_uploadable);
      // What a format taken away dropped with it, in one line.
      expect(droppedLine(t, { requests: [{ id: 'q', node: 'versions:16x9', note: 'Yazıyı büyüt' }], nodes: ['versions:16x9', 'publish:16x9'] }))
        .toBe(words.postsStudio.dropped.line.replace('{{what}}', [words.postsStudio.dropped.request.replace('{{note}}', 'Yazıyı büyüt'), words.postsStudio.dropped.nodes.replace('{{names}}', words.postsStudio.aspect['16x9'])].join(words.postsStudio.dropped.and)));
      expect(droppedLine(t, { requests: [], nodes: [] })).toBeNull();
      // A revision that moved, with no reason: a change meanwhile.
      expect(refusalText(t, new ApiError('CONFLICT', 'revision', {}, 409))).toBe(R.edit_changed);
      // An upload that could not go.
      const U = words.postsPage.upload;
      expect(refusalText(t, conflict('too_many_uploads', { per: 'person', open: 5, max: 5 }))).toBe(U.too_many_uploads);
      expect(uploadErrorText(t, invalid('media', 'too_large', { max_bytes: 200_000_000 }))).toBe(U.too_large.replace('{{max}}', '200 MB'));
      expect(uploadErrorText(t, invalid('body', 'too_slow', { min_bytes_per_second: 16384 }))).toBe(U.too_slow);
      expect(uploadErrorText(t, new ApiError('UPSTREAM_UNAVAILABLE', 'upload_turns_taken', { reason: 'upload_turns_taken' }, 503))).toBe(U.busy);
      expect(uploadErrorText(t, new UploadCancelled())).toBe(U.cancelled);
      expect(uploadErrorText(t, new ApiError('INTERNAL', 'x', {}, 500))).toBeNull();
      await i18n.changeLanguage('tr');
    });
  }

  it('reads again on a change meanwhile, never on the person’s own mistake', () => {
    expect(isChanged(conflict('edit_changed'))).toBe(true);
    expect(isChanged(conflict('settings_changed'))).toBe(true);
    expect(isChanged(new ApiError('CONFLICT', 'revision', {}, 409))).toBe(true);
    expect(isChanged(conflict('override_would_conflict'))).toBe(false);
    expect(isChanged(invalid('items.out_ms', 'clip_out_of_range'))).toBe(false);
  });
});
