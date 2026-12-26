import type { BoardKind, Phase } from '@/api/board';

// The words of what the ideas are planned from. The fields of a kind are shown in this order.

const TR = {
  tabs: { ideas: 'Fikirler', campaigns: 'Kampanyalar', research: 'Araştırma', profile: 'Profil', writing: 'Yazım' },
  kinds: {
    campaign: 'Kampanyalar', series: 'Seriler', rival: 'Rakipler', trend: 'Akımlar', search_word: 'Aranan kelimeler', tag_set: 'Etiket kümeleri', example: 'Örnekler',
    writing: 'Yazım kuralları', proof: 'Kanıtlar', profile: 'Profiller',
  } as Record<BoardKind, string>,
  add: {
    campaign: 'Kampanya ekle', series: 'Seri ekle', rival: 'Rakip ekle', trend: 'Akım ekle', search_word: 'Kelime ekle', tag_set: 'Küme ekle', example: 'Örnek ekle',
    writing: 'Kuralları yaz', proof: 'Kanıt ekle', profile: '',
  } as Record<BoardKind, string>,
  none: {
    campaign: 'Planlı kampanya yok', series: 'Seri yok', rival: 'Rakip listesi boş', trend: 'Akım yok', search_word: 'Kelime yok', tag_set: 'Küme yok', example: 'Örnek yok',
    writing: 'Kural yazılmadı', proof: 'Kanıt yok', profile: 'Henüz hiçbir profile bakılmadı',
  } as Record<BoardKind, string>,
  fields: {
    campaign: { type: 'Tür', message: 'Mesaj', goal: 'Hedef', from: 'İlk gün', to: 'Son gün', measure: 'Ölçüt', audience: 'Kime', discount: 'İndirim yüzdesi', code: 'İndirim kodu', budget: 'Bütçe', result: 'Sonuç' },
    series: { what: 'Ne gösterir', rhythm: 'Sıklık', format: 'Biçim', opening: 'Nasıl başlar' },
    rival: { accounts: 'Hesapları', why: 'Neden izliyoruz', good_at: 'İyi yaptığı', weak_at: 'Boş bıraktığı' },
    trend: { what: 'Ne yapılıyor', where: 'Örnek paylaşım', decision: 'Karar', because: 'Neden' },
    search_word: { seen: 'Nerede görüldü', use: 'Ne için' },
    tag_set: { tags: 'Etiketler', when: 'Hangi paylaşımlarda' },
    example: { link: 'Paylaşım', why: 'Neden iyi', take: 'Bize kalan' },
    proof: { type: 'Tür', text: 'Ne diyor', permission: 'İzin', person: 'Kimin', link: 'Bağlantı', until: 'Son gün' },
    writing: {
      address: 'Hitap', use: 'Kullandığımız kelimeler', avoid: 'Kullanmadığımız kelimeler', emoji_most: 'Bir metinde en çok emoji', emoji: 'Emojiler', call: 'Alışılmış çağrı',
      openings: 'Hazır girişler', second_language: 'İkinci dil', second_voice: 'İkinci dilde ses tonu', second_words: 'İkinci dilde karşılıklar',
    },
    profile: {},
  } as Record<BoardKind, Record<string, string>>,
  choices: {
    campaign: 'Kampanya', launch: 'Yeni ürün', sale_day: 'Özel gün', do: 'Yapılacak', skip: 'Geçildi', review: 'Yorum', photo: 'Fotoğraf', video: 'Video', number: 'Sayı', press: 'Haber',
    given: 'İzin var', asked: 'İzin istendi', none: 'İzin yok', sen: 'Sen', siz: 'Siz',
  } as Record<string, string>,
  parts: { name: 'Ad', bio: 'Tanıtım yazısı', links: 'Bağlantılar', photo: 'Profil fotoğrafı', contact: 'İletişim düğmesi', category: 'Kategori', pins: 'Sabitlenenler', highlights: 'Öne çıkanlar' } as Record<string, string>,
  phases: { before: 'Önce', during: 'Sırasında', after: 'Sonra' } as Record<Phase, string>,
  title: 'Ad', lines: 'Her satıra bir tane', save: 'Kaydet', edit: 'Düzenle', waits: 'Onayını bekliyor', suggested: 'Ajanın önerisi', agree: 'Onayla', decline: 'Geri çevir', close: 'Kapat', cancel: 'Vazgeç',
  why: 'Neden', undecided: 'Karar bekliyor', done: 'Yaptım', check: 'Kontrol edilecek', good: 'Tamam', now: 'Şu an', want: 'Olması gereken', noWord: 'Adında aranan bir kelime yok',
  ideas: 'fikir', published: 'yayında', reach: 'erişim', orders: 'sipariş', off: 'indirim', basis: 'Dayanak',
};
export type BoardWords = typeof TR;
const EN: BoardWords = {
  tabs: { ideas: 'Ideas', campaigns: 'Campaigns', research: 'Research', profile: 'Profile', writing: 'Writing' },
  kinds: {
    campaign: 'Campaigns', series: 'Series', rival: 'Competitors', trend: 'Trends', search_word: 'Searched words', tag_set: 'Hashtag sets', example: 'Examples',
    writing: 'Writing rules', proof: 'Proofs', profile: 'Profiles',
  },
  add: {
    campaign: 'Add a campaign', series: 'Add a series', rival: 'Add a competitor', trend: 'Add a trend', search_word: 'Add a word', tag_set: 'Add a set', example: 'Add an example',
    writing: 'Write the rules', proof: 'Add a proof', profile: '',
  },
  none: {
    campaign: 'No campaign planned', series: 'No series', rival: 'No competitor listed', trend: 'No trend', search_word: 'No word', tag_set: 'No set', example: 'No example',
    writing: 'No rule written', proof: 'No proof', profile: 'No profile was looked at yet',
  },
  fields: {
    campaign: { type: 'Type', message: 'Message', goal: 'Goal', from: 'First day', to: 'Last day', measure: 'Measure', audience: 'For whom', discount: 'Percent off', code: 'Discount code', budget: 'Budget', result: 'Result' },
    series: { what: 'What it shows', rhythm: 'Rhythm', format: 'Format', opening: 'How it opens' },
    rival: { accounts: 'Accounts', why: 'Why we watch', good_at: 'Good at', weak_at: 'Leaves open' },
    trend: { what: 'What people do', where: 'A post of it', decision: 'Decision', because: 'Why' },
    search_word: { seen: 'Where it was seen', use: 'Used for' },
    tag_set: { tags: 'Hashtags', when: 'For which posts' },
    example: { link: 'Post', why: 'Why it works', take: 'What we take' },
    proof: { type: 'Type', text: 'What it says', permission: 'Permission', person: 'Whose', link: 'Link', until: 'Last day' },
    writing: {
      address: 'Address', use: 'Words we use', avoid: 'Words we avoid', emoji_most: 'Most emoji in a text', emoji: 'Emoji', call: 'Usual call',
      openings: 'Ready openings', second_language: 'Second language', second_voice: 'Its voice', second_words: 'Its words',
    },
    profile: {},
  },
  choices: {
    campaign: 'Campaign', launch: 'New product', sale_day: 'Special day', do: 'To do', skip: 'Skipped', review: 'Review', photo: 'Photo', video: 'Video', number: 'Number', press: 'Press',
    given: 'Allowed', asked: 'Asked', none: 'Not allowed', sen: 'Informal', siz: 'Formal',
  },
  parts: { name: 'Name', bio: 'Bio', links: 'Links', photo: 'Profile photo', contact: 'Contact button', category: 'Category', pins: 'Pinned posts', highlights: 'Highlights' },
  phases: { before: 'Before', during: 'During', after: 'After' },
  title: 'Name', lines: 'One per line', save: 'Save', edit: 'Edit', waits: 'Waits for your yes', suggested: 'Suggested by the agent', agree: 'Approve', decline: 'Turn down', close: 'Close', cancel: 'Cancel',
  why: 'Why', undecided: 'Undecided', done: 'I did it', check: 'To be checked', good: 'Good', now: 'Now', want: 'Should be', noWord: 'No searched word in the name',
  ideas: 'ideas', published: 'published', reach: 'reach', orders: 'orders', off: 'off', basis: 'Rests on',
};
export const boardWords = (language: string | undefined): BoardWords => (language?.startsWith('en') ? EN : TR);
