import { describe, expect, it } from 'vitest';

// Jeeta speaks English only (owner, 29 December 2026). The server's half of the rule is
// `rust/crates/jt_archtest/tests/english_only.rs`.

// `lib/outreach.ts` shows the footer a customer gets, in the language of the template.
const raw = (files: Record<string, unknown>) => Object.entries(files as Record<string, string>);
const sources = [
  ...raw(import.meta.glob(['/src/**/*.{ts,tsx}', '!/src/**/*.test.*', '!/src/test/**', '!/src/lib/outreach.ts'], { query: '?raw', import: 'default', eager: true })),
  ...raw(import.meta.glob('/src/i18n/*.json', { query: '?raw', import: 'default', eager: true })),
  ...raw(import.meta.glob('/release-notes/*.json', { query: '?raw', import: 'default', eager: true })),
];

/** Names with no English form, and the menus of Turkish phone companies a person follows there. */
const NAMES = ['İYS', 'Ayarlar › API Kullanıcıları', 'CRM Erişimi', 'Telefon Hattı Görüntüleme', 'Ürün Mağazası › Netsipp Webhook › Ayarlar › Webhook Ekle', 'Ayşe Yılmaz', 'Ayşe', 'İzmir'];
const WORDS = /(?<![\p{L}\p{N}_])(?:bir|ve|için|yok|kaydet|vazgeç|onayla|kapat|yeniden|ekle|ayarlar)(?![\p{L}\p{N}_])/iu;

const spoken = (text: string) => NAMES.reduce((t, name) => t.split(name).join(''), text
  .replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, ''))
  .replace(/(^|\s)\/\/.*$/gm, '$1')
  // One letter in quotes or as a key, and a class of letters, fold names for a search.
  .replace(/\[[çğıöşüâîûéñ]+\]/g, '')
  .replace(/(?<![\p{L}])['"/]?[çğıöşüâîûéñÇĞİÖŞÜ]['"/]?(?![\p{L}])/gu, ''));
const turkish = (text: string) => spoken(text).split('\n')
  .map((line, i) => ({ line: i + 1, text: line.trim() }))
  .filter(({ text: line }) => /[çğıöşüÇĞİÖŞÜ]/.test(line) || WORDS.test(line));

describe('the panel speaks English only', () => {
  it('has no Turkish in a page, the catalog or a release note', () => {
    expect(sources.length).toBeGreaterThan(400);
    const found = sources.flatMap(([path, text]) => turkish(text).map((t) => `${path}:${t.line}: ${t.text.slice(0, 100)}`));
    expect(found).toEqual([]);
  });

  it('tells Turkish from English, names and folded letters', () => {
    expect(turkish("title: 'Son paylaşım',\nok: 'Kaydet'").map((t) => t.line)).toEqual([1, 2]);
    expect(turkish("a('İYS is not connected') // Türkçe\nconst F = { ç: 'c', ı: 'i' };\ntext.replace(/ı/g, 'i')")).toEqual([]);
  });
});
