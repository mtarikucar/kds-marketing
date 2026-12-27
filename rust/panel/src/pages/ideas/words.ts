import type { BoardKind, Phase } from '@/api/board';

// The words of what the ideas are planned from. The fields of a kind are shown in this order.

const TR = {
  tabs: { ideas: 'Fikirler', campaigns: 'Kampanyalar', partners: 'İş birlikleri', channels: 'Kanallar', research: 'Araştırma', profile: 'Profil', writing: 'Yazım' },
  kinds: {
    campaign: 'Kampanyalar', series: 'Seriler', partner: 'Üreticiler ve markalar', team_post: 'Ekibin paylaşacakları', channel: 'Kanallar', hand_post: 'Elle paylaşılacaklar', rival: 'Rakipler', trend: 'Akımlar', search_word: 'Aranan kelimeler', tag_set: 'Etiket kümeleri', example: 'Örnekler',
    writing: 'Yazım kuralları', proof: 'Kanıtlar', profile: 'Profiller',
  } as Record<BoardKind, string>,
  add: {
    campaign: 'Kampanya ekle', series: 'Seri ekle', partner: 'Aday ekle', team_post: 'Paylaşım ekle', channel: 'Kanal ekle', hand_post: 'Paylaşım ekle', rival: 'Rakip ekle', trend: 'Akım ekle', search_word: 'Kelime ekle', tag_set: 'Küme ekle', example: 'Örnek ekle',
    writing: 'Kuralları yaz', proof: 'Kanıt ekle', profile: '',
  } as Record<BoardKind, string>,
  none: {
    campaign: 'Planlı kampanya yok', series: 'Seri yok', partner: 'Aday yok', team_post: 'Hazır paylaşım yok', channel: 'Kanal seçilmedi', hand_post: 'Elle paylaşılacak bir şey yok', rival: 'Rakip listesi boş', trend: 'Akım yok', search_word: 'Kelime yok', tag_set: 'Küme yok', example: 'Örnek yok',
    writing: 'Kural yazılmadı', proof: 'Kanıt yok', profile: 'Henüz hiçbir profile bakılmadı',
  } as Record<BoardKind, string>,
  fields: {
    campaign: { type: 'Tür', message: 'Mesaj', goal: 'Hedef', from: 'İlk gün', to: 'Son gün', measure: 'Ölçüt', audience: 'Kime', discount: 'İndirim yüzdesi', code: 'İndirim kodu', budget: 'Bütçe',
      prize: 'Ödül', rules: 'Çekiliş kuralları', permit: 'Çekiliş izni', permit_why: 'İzin numarası veya gerekmeme nedeni', draw_on: 'Çekiliş günü', announced: 'Kazananlar nerede açıklandı', place: 'Etkinlik yeri', tasks: 'Etkinlikte yapılacaklar', result: 'Sonuç' },
    partner: {
      type: 'Kim', account: 'Hesabı', why: 'Neden bu', followers: 'Takipçi', views: 'Paylaşım başına izlenme', likes: 'Paylaşım başına beğeni ve yorum', real: 'Takipçisi gerçek mi', real_why: 'Nereden belli',
      offer: 'İlk mesaj', gives: 'Biz ne veriyoruz', stage: 'Durum', terms: 'Anlaşma', signed_on: 'İmza günü', post_on: 'Yayın günü', brief: 'Brif', sent_on: 'Ürünün gittiği gün', draft: 'Taslağı', feedback: 'Taslağa cevabımız',
      post: 'Paylaşımı', label: 'Reklam etiketi', code: 'Takipçilerine verdiği kod', reach: 'Erişim', messages: 'Gelen mesaj', result: 'Sonuç', reuse: 'Yeniden kullanım',
    },
    team_post: { text: 'Yazılacak metin', link: 'Paylaşım', until: 'Son gün' },
    channel: { channel: 'Kanal', use: 'Kullanıyor muyuz', per_month: 'Ayda kaç paylaşım', why: 'Neden', link: 'Adresi', looked_on: 'Son bakış', numbers: 'Ne getirdi', advice: 'Öneri', advice_why: 'Önerinin nedeni' },
    hand_post: { channel: 'Nerede', day: 'Gün', text: 'Metin', how: 'Nasıl', done_on: 'Paylaşıldığı gün', link: 'Paylaşım' },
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
    campaign: 'Kampanya', launch: 'Yeni ürün', sale_day: 'Özel gün', contest: 'Çekiliş', event: 'Etkinlik', live: 'Canlı yayın', yes: 'Kullanılıyor', no: 'Kullanılmıyor', keep: 'Devam', close: 'Kapat', instagram: 'Instagram', facebook: 'Facebook', tiktok: 'TikTok', x: 'X', linkedin: 'LinkedIn', youtube: 'YouTube', pinterest: 'Pinterest', threads: 'Threads', google_business: 'Google İşletme Profili', whatsapp_channel: 'WhatsApp kanalı', whatsapp_status: 'WhatsApp durumu', telegram_channel: 'Telegram kanalı', instagram_channel: 'Instagram yayın kanalı', facebook_groups: 'Facebook grupları', shop: 'Instagram ve Facebook mağazası', creator: 'İçerik üreticisi', brand: 'Marka', real: 'Takipçisi gerçek', doubt: 'Takipçisi şüpheli', fake: 'Takipçisi sahte', candidate: 'Aday', offered: 'Mesaj gitti', agreed: 'Kabul etti', shown: 'Görünüyor', missing: 'Yok', needed: 'Gerekiyor, alınmadı', not_needed: 'Gerekmiyor', do: 'Yapılacak', skip: 'Geçildi', review: 'Yorum', photo: 'Fotoğraf', video: 'Video', number: 'Sayı', press: 'Haber',
    given: 'İzin var', asked: 'İzin istendi', none: 'İzin yok', sen: 'Sen', siz: 'Siz',
  } as Record<string, string>,
  parts: { name: 'Ad', bio: 'Tanıtım yazısı', links: 'Bağlantılar', photo: 'Profil fotoğrafı', contact: 'İletişim düğmesi', category: 'Kategori', pins: 'Sabitlenenler', highlights: 'Öne çıkanlar' } as Record<string, string>,
  phases: { before: 'Önce', during: 'Sırasında', after: 'Sonra' } as Record<Phase, string>,
  steps: {
    offer: 'İlk mesaj yazılıyor', send_offer: 'Mesajı gönder', answer: 'Cevabı bekleniyor', terms: 'Anlaşma yazılıyor', sign: 'Anlaşmayı imzala', brief: 'Brif yazılıyor', send_product: 'Ürünü gönder', ask_draft: 'Taslağı iste',
    feedback: 'Taslağa bakılıyor', post: 'Paylaşımın adresini gir', label: 'Reklam etiketine bakılıyor', fix_label: 'Reklam etiketini eklet', result: 'Sonuç yazılıyor', reuse: 'Yeniden kullanılacak', permit: 'Çekiliş iznini al', draw: 'Bugün çek', announce: 'Kazananları açıkla', close_channel: 'Ajan kapatmayı öneriyor', hand_post: 'Paylaşılacak',
  } as Record<string, string>,
  stepDone: { permit: 'İzni yaz', send_offer: 'Gönderdim', answer: 'Kabul etti', sign: 'İmzalandı', send_product: 'Gönderdim', fix_label: 'Eklendi', close_channel: 'Kanalı kapat', hand_post: 'Paylaştım' } as Record<string, string>,
  until: 'Son gün', team: 'Ekibe gönder', file: 'Dosya', monthly: 'ayda',
  title: 'Ad', lines: 'Her satıra bir tane', save: 'Kaydet', edit: 'Düzenle', waits: 'Onayını bekliyor', suggested: 'Ajanın önerisi', agree: 'Onayla', decline: 'Geri çevir', close: 'Kapat', cancel: 'Vazgeç',
  why: 'Neden', undecided: 'Karar bekliyor', done: 'Yaptım', check: 'Kontrol edilecek', good: 'Tamam', now: 'Şu an', want: 'Olması gereken', noWord: 'Adında aranan bir kelime yok',
  ideas: 'fikir', published: 'yayında', reach: 'erişim', orders: 'sipariş', off: 'indirim', basis: 'Dayanak',
};
export type BoardWords = typeof TR;
const EN: BoardWords = {
  tabs: { ideas: 'Ideas', campaigns: 'Campaigns', partners: 'Collaborations', channels: 'Channels', research: 'Research', profile: 'Profile', writing: 'Writing' },
  kinds: {
    campaign: 'Campaigns', series: 'Series', partner: 'Creators and brands', team_post: 'For the team to share', channel: 'Channels', hand_post: 'To post by hand', rival: 'Competitors', trend: 'Trends', search_word: 'Searched words', tag_set: 'Hashtag sets', example: 'Examples',
    writing: 'Writing rules', proof: 'Proofs', profile: 'Profiles',
  },
  add: {
    campaign: 'Add a campaign', series: 'Add a series', partner: 'Add a candidate', team_post: 'Add a post', channel: 'Add a channel', hand_post: 'Add a post', rival: 'Add a competitor', trend: 'Add a trend', search_word: 'Add a word', tag_set: 'Add a set', example: 'Add an example',
    writing: 'Write the rules', proof: 'Add a proof', profile: '',
  },
  none: {
    campaign: 'No campaign planned', series: 'No series', partner: 'No candidate', team_post: 'No post ready', channel: 'No channel chosen', hand_post: 'Nothing to post by hand', rival: 'No competitor listed', trend: 'No trend', search_word: 'No word', tag_set: 'No set', example: 'No example',
    writing: 'No rule written', proof: 'No proof', profile: 'No profile was looked at yet',
  },
  fields: {
    campaign: { type: 'Type', message: 'Message', goal: 'Goal', from: 'First day', to: 'Last day', measure: 'Measure', audience: 'For whom', discount: 'Percent off', code: 'Discount code', budget: 'Budget',
      prize: 'Prize', rules: 'Rules of the draw', permit: 'Permit of the draw', permit_why: 'Permit number, or why none is needed', draw_on: 'Day of the draw', announced: 'Where the winners were told', place: 'Place of the event', tasks: 'To do at the event', result: 'Result' },
    partner: {
      type: 'Who', account: 'Account', why: 'Why this one', followers: 'Followers', views: 'Views of a post', likes: 'Likes and comments of a post', real: 'Are the followers real', real_why: 'What says so',
      offer: 'First message', gives: 'What we give', stage: 'Stage', terms: 'Agreement', signed_on: 'Signed on', post_on: 'Goes out on', brief: 'Brief', sent_on: 'Product sent on', draft: 'Draft', feedback: 'Our answer to the draft',
      post: 'Post', label: 'Advertising label', code: 'Code for their followers', reach: 'Reach', messages: 'Messages', result: 'Result', reuse: 'Used again',
    },
    team_post: { text: 'Text to write', link: 'Post', until: 'Last day' },
    channel: { channel: 'Channel', use: 'Do we use it', per_month: 'Posts a month', why: 'Why', link: 'Address', looked_on: 'Last look', numbers: 'What it brought', advice: 'Advice', advice_why: 'Why the advice' },
    hand_post: { channel: 'Where', day: 'Day', text: 'Text', how: 'How', done_on: 'Posted on', link: 'Post' },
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
    campaign: 'Campaign', launch: 'New product', sale_day: 'Special day', contest: 'Prize draw', event: 'Event', live: 'Live stream', yes: 'In use', no: 'Not used', keep: 'Keep', close: 'Close', instagram: 'Instagram', facebook: 'Facebook', tiktok: 'TikTok', x: 'X', linkedin: 'LinkedIn', youtube: 'YouTube', pinterest: 'Pinterest', threads: 'Threads', google_business: 'Google Business Profile', whatsapp_channel: 'WhatsApp channel', whatsapp_status: 'WhatsApp status', telegram_channel: 'Telegram channel', instagram_channel: 'Instagram broadcast channel', facebook_groups: 'Facebook groups', shop: 'Instagram and Facebook shop', creator: 'Creator', brand: 'Brand', real: 'Real followers', doubt: 'Doubtful followers', fake: 'Fake followers', candidate: 'Candidate', offered: 'Message sent', agreed: 'Said yes', shown: 'Shown', missing: 'Missing', needed: 'Needed, not there yet', not_needed: 'Not needed', do: 'To do', skip: 'Skipped', review: 'Review', photo: 'Photo', video: 'Video', number: 'Number', press: 'Press',
    given: 'Allowed', asked: 'Asked', none: 'Not allowed', sen: 'Informal', siz: 'Formal',
  },
  parts: { name: 'Name', bio: 'Bio', links: 'Links', photo: 'Profile photo', contact: 'Contact button', category: 'Category', pins: 'Pinned posts', highlights: 'Highlights' },
  phases: { before: 'Before', during: 'During', after: 'After' },
  steps: {
    offer: 'First message being written', send_offer: 'Send the message', answer: 'Waiting for the answer', terms: 'Agreement being written', sign: 'Sign the agreement', brief: 'Brief being written', send_product: 'Send the product', ask_draft: 'Ask for the draft',
    feedback: 'Draft being looked at', post: 'Enter the post address', label: 'Label being checked', fix_label: 'Have the label added', result: 'Result being written', reuse: 'To be used again', permit: 'Get the permit', draw: 'Draw today', announce: 'Tell the winners', close_channel: 'The agent advises to close it', hand_post: 'To be posted',
  },
  stepDone: { permit: 'Write the permit', send_offer: 'I sent it', answer: 'They said yes', sign: 'Signed', send_product: 'I sent it', fix_label: 'Added', close_channel: 'Close the channel', hand_post: 'I posted it' },
  until: 'Last day', team: 'Send to the team', file: 'File', monthly: 'a month',
  title: 'Name', lines: 'One per line', save: 'Save', edit: 'Edit', waits: 'Waits for your yes', suggested: 'Suggested by the agent', agree: 'Approve', decline: 'Turn down', close: 'Close', cancel: 'Cancel',
  why: 'Why', undecided: 'Undecided', done: 'I did it', check: 'To be checked', good: 'Good', now: 'Now', want: 'Should be', noWord: 'No searched word in the name',
  ideas: 'ideas', published: 'published', reach: 'reach', orders: 'orders', off: 'off', basis: 'Rests on',
};
export const boardWords = (language: string | undefined): BoardWords => (language?.startsWith('en') ? EN : TR);
