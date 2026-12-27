import type { BoardItem, BoardOut } from '@/api/board';

const at = '2026-12-20T09:00:00Z';
const record = (id: string, kind: BoardItem['kind'], title: string, data: Record<string, unknown>, extra: Partial<BoardItem> = {}): BoardItem => ({
  id, kind, title, data, state: 'active', reason: null, written_by: { kind: 'agent' }, created_at: at, updated_at: at, ...extra,
});

/** What a workspace's ideas are planned from, one of each kind and what waits for a person. */
export const board: BoardOut = {
  records: [
    record('c1', 'campaign', 'Sevgililer Günü', { type: 'sale_day', message: 'İkinizin figürü, iki haftada kapında', goal: 'Şubatta 12 sipariş', measure: 'Kodla gelen sipariş', from: '2027-01-25', to: '2027-02-14', discount: 10, code: 'SEVGI10' }, {
      state: 'waiting', progress: { ideas: 0, missing: ['during'], posts: 0, published: 0, measured: {}, orders: 0, sold: {} },
    }),
    record('c2', 'campaign', 'Evcil hayvan serisi çıkıyor', { type: 'launch', message: 'Fotoğrafını yolla, dostun masanda dursun', goal: 'İlk ayda 8 sipariş', measure: 'Sipariş', from: '2026-12-10', to: '2026-12-31', audience: 'Kedi ve köpek sahipleri' }, {
      progress: { ideas: 5, missing: ['after'], posts: 4, published: 3, measured: { reach: 4120 }, orders: 2, sold: { TRY: 850000 } },
    }),
    record('s1', 'series', 'Fotoğraftan figüre', { what: 'Müşterinin fotoğrafından boyamaya kadar bir siparişin yolu', rhythm: 'İki haftada bir salı', format: 'reel', opening: 'Gelen fotoğraf' }, {
      progress: { ideas: 2, missing: [], posts: 1, published: 1, measured: {}, orders: 0, sold: {} },
    }),
    record('c3', 'campaign', 'Yılbaşı çekilişi', { type: 'contest', message: 'Bir figür kazan', goal: '300 katılım', measure: 'Katılım', from: '2027-01-02', to: '2027-01-09', prize: 'Kişiye özel figür', rules: ['Hesabı takip et', '18 yaşından küçükler katılamaz'], permit: 'needed', draw_on: '2027-01-10' }, {
      progress: { ideas: 0, missing: ['before', 'during', 'after'], posts: 0, published: 0, measured: {}, orders: 0, sold: {} }, step: { step: 'permit', by: 'person', until: '2027-01-02' },
    }),
    record('o1', 'partner', 'Ada Okur', { type: 'creator', account: 'https://example.com/ada', why: 'Takipçileri kitap hediyesi arıyor', followers: 12000, views: 5400, likes: 410, real: 'real', real_why: 'Yorumlar konuyla ilgili', offer: 'Merhaba Ada, kitaplık videonu izledik.', gives: 'Bir figür' }, { step: { step: 'send_offer', by: 'person' } }),
    record('o2', 'team_post', 'Kedi figürü', { link: 'https://www.instagram.com/p/abc', text: 'Atölyede bu hafta bunu yaptık.' }),
    record('n1', 'channel', 'YouTube', { channel: 'youtube', use: 'yes', why: 'Reels buraya da konur', per_month: 4, advice: 'close', advice_why: 'Üç ayda 40 izlenme' }, { step: { step: 'close_channel', by: 'person' } }),
    record('h1', 'hand_post', 'Kedi figürü Shorts', { channel: 'youtube', day: '2026-12-26', text: 'Bir kedi, üç saat, on saniye', how: 'Shorts olarak yükle' }, { step: { step: 'hand_post', by: 'person', until: '2026-12-26' } }),
    record('r1', 'rival', 'Mini Heykel', { accounts: ['https://www.instagram.com/miniheykel'], why: 'Aynı ürünü aynı fiyata satıyor', good_at: 'Boyama videoları', weak_at: 'Teslim süresini söylemiyor' }, { state: 'waiting' }),
    record('t1', 'trend', 'Eller önce, yüz sonra', { what: 'Önce işi yapan eller, son saniyede yapan kişi', where: 'https://www.instagram.com/reel/abc' }),
    record('t2', 'trend', 'Yılın özeti', { what: 'On iki kare, on iki ay', where: 'https://www.instagram.com/reel/def', decision: 'do', because: 'Elimizde on iki sipariş fotoğrafı var' }),
    record('w1', 'search_word', 'kişiye özel figür', { seen: 'Instagram arama önerileri', use: 'Profil adı ve sipariş anlatan paylaşımlar' }),
    record('g1', 'tag_set', 'Düğün', { tags: ['düğünhediyesi', 'gelindamat', 'kişiyeözelhediye'], when: 'Gelin damat figürleri' }),
    record('p1', 'profile', 'Instagram', { capability_id: 'cap1', parts: {
      name: { now: 'Figür Atölyesi', want: 'Figür Atölyesi | Kişiye özel figür' },
      bio: { now: 'Figür yapıyoruz', want: 'Fotoğrafını yolla, iki haftada figürün kapında.\nSipariş için yaz.', done: true },
      links: { now: 'https://example.com/siparis' },
    } }, { due: [{ part: 'name', state: 'change' }, { part: 'bio', state: 'check' }], findings: ['name_without_search_word'] }),
    record('y1', 'writing', 'Yazım kuralları', { address: 'sen', avoid: ['ucuz', 'bedava'], use: ['figür', 'atölye'], emoji_most: 2, call: 'Fotoğrafını yolla' }),
    record('k1', 'proof', 'Ayşe K. yorumu', { type: 'review', text: 'Birebir aynısı oldu, annem ağladı.', permission: 'given', person: 'Ayşe K.' }),
  ],
};
export const campaignForm: BoardOut = {
  records: [],
  form: [
    { key: 'type', required: true, shape: 'choice', choices: ['campaign', 'launch', 'sale_day'] },
    { key: 'goal', required: true, shape: 'text', most: 300 },
    { key: 'from', required: true, shape: 'day' },
    { key: 'discount', required: false, shape: 'number', most: 90 },
    { key: 'code', required: false, shape: 'text', most: 40 },
  ],
};
