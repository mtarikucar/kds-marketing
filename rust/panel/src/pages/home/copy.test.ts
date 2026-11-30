import { readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '@/i18n/config';
import i18n from '@/i18n/config';
import { actionCodes, ownWords, useHomeCopy } from './copy';

/** Where the use cases write their ledger entries. */
const USE_CASES = resolve(__dirname, '../../../../crates/jt_app/src');
/** Files that list use-case names, which look like actions but are not written to the ledger. */
const NAME_TABLES = new Set(['catalog.rs', 'gate.rs']);
/** Actions the server names at run time (`inbox.<job name>`, `usecases/jobs.rs`). */
const ASSEMBLED = new Set(['inbox.response_sla', 'inbox.snooze_wake']);
/**
 * Actions of the knowledge base's server step that is built beside this page (design 2026-11-19
 * §7.4, PR 2: the frame apply). Remove a name once the server writes it.
 */
const COMING = new Set(['strategy.frame_applied']);
/**
 * Actions the server wrote before and no longer writes, still in the ledger: an automatic
 * hand-over, before the agent kept every conversation (`inbox.autoreply.needs_owner` since).
 */
const RETIRED = new Set(['inbox.autoreply.handed_over']);

function rustSources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const path = resolve(dir, entry.name);
    if (entry.isDirectory()) return entry.name === 'tests' ? [] : rustSources(path);
    return entry.name.endsWith('.rs') && !NAME_TABLES.has(entry.name) ? [readFileSync(path, 'utf8')] : [];
  });
}

describe('the home log’s wording of ledger actions', () => {
  it('words the same actions in both languages', () => {
    expect([...actionCodes.en].sort()).toEqual([...actionCodes.tr].sort());
  });

  // A guard against a name nobody writes (`strategy.approved` for `strategy.approve`), which
  // would leave the real action showing as a raw code. It proves the name exists, not its use.
  it('words only actions the server names', () => {
    const source = rustSources(USE_CASES).join('\n');
    const codes = [...new Set(actionCodes.tr.map(code => code.split(':')[0]))];
    expect(codes.filter(code => !ASSEMBLED.has(code) && !COMING.has(code) && !RETIRED.has(code) && !source.includes(`"${code}"`))).toEqual([]);
  });

  it('says an abandoned customer message as one, any other abandoned event as a record', () => {
    const copy = renderHook(() => useHomeCopy()).result.current;
    expect(copy.action('inbox.event.abandoned', { event_id: 'e1', state: 'message' })).toBe('bir müşteri mesajını işleyemedi');
    expect(copy.action('inbox.event.abandoned', { event_id: 'e1', reason: 'failing' })).toBe('gelen bir kaydı işleyemedi');
  });

  it('words a send result by how it ended', () => {
    const copy = renderHook(() => useHomeCopy()).result.current;
    const words = (state?: string) => copy.action('inbox.reply.result', state ? { state } : {});
    expect(new Set([words('sent'), words('failed'), words('refused'), words('unknown'), words()]).size).toBe(5);
    // A state without wording of its own, and an entry without a payload, read as the plain result.
    expect(words('sending')).toBe(words());
    expect(copy.action('inbox.reply.result')).toBe(words());
    expect(copy.action('strategy.approve')).not.toBeNull();
    expect(copy.action('no.such_action')).toBeNull();
  });

  // Said of the person reading, a line is "Sen" + its own written words, or the phrase alone where
  // its subject is not who did it: every action is decided by hand, a new one fails here.
  it('decides, for every Turkish action, how it reads when the person reading did it', () => {
    expect(actionCodes.tr.filter((code) => !Object.prototype.hasOwnProperty.call(ownWords.tr, code))).toEqual([]);
    expect(Object.keys(ownWords.tr).filter((code) => !actionCodes.tr.includes(code))).toEqual([]);
    const copy = renderHook(() => useHomeCopy()).result.current;
    const third = (key: string) => {
      const [code, state] = key.split(':');
      return copy.action(code, state ? { state } : {});
    };
    for (const [key, own] of Object.entries(ownWords.tr)) {
      // A written form is the person's own words, never the third person again or empty.
      if (own !== null) expect(own.trim(), key).not.toBe('');
      if (own !== null) expect(own, key).not.toBe(third(key));
    }
  });

  it('says the person’s own actions to them, and a phrase about something else on its own', () => {
    const copy = renderHook(() => useHomeCopy()).result.current;
    expect(copy.own('modules.installed')).toEqual({ phrase: 'bir modül ekledin', subject: true });
    expect(copy.own('strategy.note_released')).toEqual({ phrase: 'üstlendiğin notu bıraktın', subject: true });
    // The rules' clause stays the rules'.
    expect(copy.own('inbox.reply.result', { state: 'refused' })).toEqual({ phrase: 'bir mesajı gönderemedin: kurallar izin vermedi', subject: true });
    expect(copy.own('calls.refused')).toEqual({ phrase: 'arama yapmak istedin, kurallar izin vermedi', subject: true });
    // Its subject is not who did it: no "Sen", the phrase as it is.
    expect(copy.own('budget.over_cap')).toEqual({ phrase: 'bir bütçe kalemi üst sınırını aştı', subject: false });
    expect(copy.own('studio.material.erased')).toEqual({ phrase: 'bir materyalin dosyası kalıcı olarak silindi', subject: false });
    expect(copy.own('studio.slot.replanned')).toEqual({ phrase: 'bir paylaşımın zamanı değişti', subject: false });
    expect(copy.own('no.such_action')).toBeNull();
  });

  it('leaves English as it is: "You" takes the same past tense', async () => {
    await i18n.changeLanguage('en');
    const copy = renderHook(() => useHomeCopy()).result.current;
    expect(copy.own('modules.installed')).toEqual({ phrase: copy.action('modules.installed'), subject: true });
    expect(copy.own('budget.over_cap')).toEqual({ phrase: copy.action('budget.over_cap'), subject: true });
  });
});
