import { useTranslation } from 'react-i18next';
import type { SavedReply, Situation } from '@/api/community';
import type { CommentLabel } from '@/api/types';

const tr = {
  tabs: { comments: 'Yorumlar', cases: 'Şikâyetler', hands: 'Telefonda', crisis: 'Kriz', answers: 'Hazır cevaplar', rules: 'Kurallar', numbers: 'Rakamlar' },
  save: 'Kaydet', saved: 'Kaydedildi', cancel: 'Vazgeç', add: 'Ekle', remove: 'Sil', close: 'Kapat', open: 'Aç', edit: 'Düzenle',
  labels: { question: 'Soru', praise: 'Övgü', complaint: 'Şikâyet', sale: 'Satın alma', spam: 'Spam', abuse: 'Hakaret', other: 'Diğer' } as Record<CommentLabel, string>,
  label: 'Etiket', noLabel: 'Etiketsiz',
  cases: {
    none: 'Açık şikâyet yok.', add: 'Şikâyet ekle', what: 'Ne oldu?', topic: 'Konu', topicHint: 'kargo, fiyat, kalite…', note: 'Not',
    take: 'Üstlen', replied: 'Yanıtlandı', end: 'Şikâyeti kapat', outcome: 'Nasıl bitti?', owner: 'İlgilenen', conversation: 'Konuşma', ended: 'Biten şikâyetler',
    waiting: 'Yanıt bekliyor', answered: 'Yanıtlandı', elsewhere: 'Başka yerlerdeki yorumlar', noElsewhere: 'Bağlı olmayan yerlerden yorum kaydedilmedi.', look: 'Aç', stars: '{{n}} yıldız',
  },
  hands: {
    none: 'Telefonda bitirilecek iş yok.', add: 'İş ekle', job: 'İş', what: 'Ne yapılacak?', url: 'Adres', reply: 'Yazılacak metin', done: 'Bitti', copy: 'Metni kopyala', copied: 'Kopyalandı', look: 'Aç',
    jobs: { pin: 'Yorumu sabitle', block: 'Hesabı engelle', engage: 'Yorum yaz', hide: 'Yorumu gizle', reply: 'Yanıtla', other: 'Diğer' },
  },
  crisis: {
    calm: 'Sakin', level: '{{n}}. seviye', voices: 'Son 24 saatte olumsuz ses', usual: 'Önceki 14 gün', open: 'Kriz başlat', what: 'Ne oldu?', raise: '{{n}}. seviyeye çıkar', end: 'Krizi bitir',
    outcome: 'Nasıl bitti?', resume: 'Paylaşımlar yeniden başlasın', stopped: 'Paylaşımlar durduruldu', since: 'Başlangıç', review: 'Ne öğrendik?', plan: 'Kriz planı',
    from: '{{n}}. seviye kaç olumsuz sesle başlasın?', stop: 'Paylaşımlar ne zaman dursun?', never: 'Hiç', at: '{{n}}. seviyede', decides: 'Kararı veren', backup: 'Yedeği', name: 'Ad', phone: 'Telefon',
    mail: 'Şikâyet ve krizde yöneticilere e-posta gönder', past: 'Geçmiş krizler', statement: 'Hazır açıklamalar',
    recovery: 'Hesap ele geçirilirse', twoStep: 'İki adımlı giriş açık', backupAdmin: 'Yedek yönetici', recover: 'Kurtarma sayfası', recoveryNote: 'Not', platform: 'Platform',
  },
  answers: {
    none: 'Henüz hazır cevap yok.', start: 'Örneklerle başla', add: 'Cevap ekle', situation: 'Durum', text: 'Metin', approve: 'Onayla', approved: 'Onaylı', waiting: 'Onayını bekliyor',
    away: 'Çalışma saatleri dışında', awayOn: 'Mesai dışında yazana bu metni gönder', setHours: 'Çalışma saatini seç', pick: 'Hazır cevap',
    situations: {
      praise: 'Övgü', question: 'Soru', price: 'Fiyat', complaint: 'Şikâyet', abuse: 'Hakaret', sale: 'Satın alma', after_hours: 'Mesai dışı', other: 'Diğer',
      crisis_product: 'Kriz: ürün', crisis_post: 'Kriz: paylaşım', crisis_account: 'Kriz: hesap',
    } as Record<Situation, string>,
  },
  rules: {
    guard: 'Gizlenen yorumlar', words: 'Bu kelimeler geçerse gizle', wordsHint: 'Her satıra bir kelime ya da ifade', links: 'Bağlantı içeren yorumları gizle', labelled: 'Spam ve hakaret etiketlilerini gizle', people: 'Yorumları gizlenen kişiler', noPeople: 'Kimse yok.', rule: 'Kimi engelliyoruz?', unblock: 'Çıkar',
    keyword: 'Kelimeye otomatik yanıt', noKeyword: 'Henüz kural yok.', addRule: 'Kural ekle', name: 'Kural adı', keywords: 'Kelimeler (virgülle)', privateText: 'Özel mesaj', publicText: 'Yorumun altına', auto: 'Jeeta hemen göndersin', active: 'Açık',
    places: 'Değerlendirme yerleri', place: 'Yer', url: 'Adres', noPlaces: 'Henüz yer eklenmedi.', pace: 'Günlük işler', engage: 'Günde kaç yorum önerisi', follow: 'Sessiz müşteriye kaç gün sonra hatırlatma', off: '0: kapalı',
  },
  numbers: { days: '{{n}} gün', comments: 'Yorumlar', messages: 'Mesajlar', inTarget: '{{h}} saat içinde yanıt', median: 'Ortadaki yanıt süresi', waiting: 'Bekleyen', labels: 'Yorumlar ne diyor', topics: 'Şikâyet konuları', cases: 'Şikâyet', opened: 'açıldı', closed: 'kapandı', regulars: 'En sık yazanlar', wrote: '{{d}} gün, {{m}} mesaj', none: 'Bu aralıkta kayıt yok.', min: '{{n}} dk', hour: '{{n}} sa' },
  inbox: { add: 'Ekle', person: 'Kişi', complaint: 'Şikâyet', hand: 'Telefonda bitecek iş', setup: 'Yanıtlar ve kurallar', numbers: 'Rakamlar', gone: 'Bu kayıt artık yok.', kinds: { case: 'Şikâyet', crisis: 'Kriz', hand: 'Telefonda', outside: 'Başka yerde yorum' } },
  gaps: { replies: 'Hazır cevap', crisis_statements: 'Kriz açıklaması', guard_rule: 'Engelleme kuralı', approve_statements: 'Açıklama onayı', deciders: 'Krizde karar veren', recovery: 'Hesap kurtarma' },
  missing: 'Eksik',
};
export type Words = typeof tr;

const en: Words = {
  tabs: { comments: 'Comments', cases: 'Complaints', hands: 'On the phone', crisis: 'Crisis', answers: 'Saved replies', rules: 'Rules', numbers: 'Numbers' },
  save: 'Save', saved: 'Saved', cancel: 'Cancel', add: 'Add', remove: 'Remove', close: 'Close', open: 'Open', edit: 'Edit',
  labels: { question: 'Question', praise: 'Praise', complaint: 'Complaint', sale: 'Wants to buy', spam: 'Spam', abuse: 'Abuse', other: 'Other' },
  label: 'Label', noLabel: 'No label',
  cases: {
    none: 'No open complaint.', add: 'Add a complaint', what: 'What happened?', topic: 'Topic', topicHint: 'delivery, price, quality…', note: 'Note',
    take: 'Take it', replied: 'Answered', end: 'Close the complaint', outcome: 'How did it end?', owner: 'Handled by', conversation: 'Conversation', ended: 'Closed complaints',
    waiting: 'Waiting for an answer', answered: 'Answered', elsewhere: 'Comments elsewhere', noElsewhere: 'No comment recorded from places that are not connected.', look: 'Open', stars: '{{n}} stars',
  },
  hands: {
    none: 'Nothing to finish on the phone.', add: 'Add a job', job: 'Job', what: 'What is to be done?', url: 'Address', reply: 'Text to write', done: 'Done', copy: 'Copy the text', copied: 'Copied', look: 'Open',
    jobs: { pin: 'Pin the comment', block: 'Block the account', engage: 'Write a comment', hide: 'Hide the comment', reply: 'Answer', other: 'Other' },
  },
  crisis: {
    calm: 'Calm', level: 'Level {{n}}', voices: 'Negative voices in 24 hours', usual: 'The 14 days before', open: 'Start a crisis', what: 'What happened?', raise: 'Raise to level {{n}}', end: 'End the crisis',
    outcome: 'How did it end?', resume: 'Let the posts go out again', stopped: 'Posts are stopped', since: 'Began', review: 'What did we learn?', plan: 'Crisis plan',
    from: 'From how many negative voices does level {{n}} begin?', stop: 'When do the posts stop?', never: 'Never', at: 'At level {{n}}', decides: 'Who decides', backup: 'Their backup', name: 'Name', phone: 'Phone',
    mail: 'Email the managers about complaints and crises', past: 'Past crises', statement: 'Prepared statements',
    recovery: 'If an account is taken over', twoStep: 'Two-step sign-in is on', backupAdmin: 'Backup manager', recover: 'Recovery page', recoveryNote: 'Note', platform: 'Platform',
  },
  answers: {
    none: 'No saved replies yet.', start: 'Start with examples', add: 'Add a reply', situation: 'Situation', text: 'Text', approve: 'Approve', approved: 'Approved', waiting: 'Waits for your approval',
    away: 'Outside working hours', awayOn: 'Send this text to whoever writes outside working hours', setHours: 'Choose working hours', pick: 'Saved reply',
    situations: {
      praise: 'Praise', question: 'Question', price: 'Price', complaint: 'Complaint', abuse: 'Abuse', sale: 'Wants to buy', after_hours: 'After hours', other: 'Other',
      crisis_product: 'Crisis: product', crisis_post: 'Crisis: post', crisis_account: 'Crisis: account',
    },
  },
  rules: {
    guard: 'Hidden comments', words: 'Hide when these words appear', wordsHint: 'One word or phrase per line', links: 'Hide comments with a link', labelled: 'Hide those labelled spam or abuse', people: 'People whose comments are hidden', noPeople: 'Nobody.', rule: 'Whom do we block?', unblock: 'Remove',
    keyword: 'Automatic answer to a word', noKeyword: 'No rule yet.', addRule: 'Add a rule', name: 'Rule name', keywords: 'Words (comma separated)', privateText: 'Private message', publicText: 'Under the comment', auto: 'Jeeta sends it at once', active: 'On',
    places: 'Review places', place: 'Place', url: 'Address', noPlaces: 'No place added yet.', pace: 'Daily work', engage: 'Comment ideas per day', follow: 'Days before reminding a quiet customer', off: '0: off',
  },
  numbers: { days: '{{n}} days', comments: 'Comments', messages: 'Messages', inTarget: 'Answered within {{h}} hours', median: 'Middle answer time', waiting: 'Waiting', labels: 'What the comments say', topics: 'Complaint topics', cases: 'Complaints', opened: 'opened', closed: 'closed', regulars: 'Who writes most', wrote: '{{d}} days, {{m}} messages', none: 'Nothing recorded in this period.', min: '{{n}} min', hour: '{{n}} h' },
  inbox: { add: 'Add', person: 'Person', complaint: 'Complaint', hand: 'Job for the phone', setup: 'Replies and rules', numbers: 'Numbers', gone: 'This record is gone.', kinds: { case: 'Complaint', crisis: 'Crisis', hand: 'On the phone', outside: 'Comment elsewhere' } },
  gaps: { replies: 'Saved replies', crisis_statements: 'Crisis statements', guard_rule: 'Blocking rule', approve_statements: 'Statement approval', deciders: 'Who decides in a crisis', recovery: 'Account recovery' },
  missing: 'Missing',
};

export function useWords(): Words {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? en : tr;
}
/** `text` with `{{name}}` filled in. */
export const fill = (text: string, values: Record<string, string | number>) =>
  text.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(values[name] ?? ''));

/** A first set of answers in plain words, for the person to change; nothing here names a business. */
export function starterReplies(english: boolean): SavedReply[] {
  const rows: [Situation, string, string][] = [
    ['praise', 'Çok teşekkür ederiz, böyle güzel bir yorum okumak bizi mutlu etti.', 'Thank you so much, reading this made our day.'],
    ['praise', 'Beğenmene çok sevindik, iyi günlerde kullan.', 'We are so glad you like it, enjoy it.'],
    ['question', 'Merhaba, sorunu gördük. Ayrıntıyı hemen buradan yazıyoruz.', 'Hello, we saw your question. The details are on their way here.'],
    ['price', 'Merhaba, fiyat seçimine göre değişiyor. Ne istediğini yazarsan sana net fiyatı iletelim.', 'Hello, the price depends on what you choose. Tell us what you have in mind and we will send the exact price.'],
    ['sale', 'Merhaba, sipariş için bize mesaj atman yeterli. Birlikte tamamlayalım.', 'Hello, just send us a message to order and we will finish it together.'],
    ['complaint', 'Bunu yaşadığın için üzgünüz. Çözmek istiyoruz, sipariş bilgini özel mesajla yazar mısın?', 'We are sorry this happened. We want to put it right, could you send us your order details in a private message?'],
    ['complaint', 'Haklısın, daha iyi olmalıydı. Şimdi ilgileniyoruz ve sana bugün dönüyoruz.', 'You are right, it should have been better. We are on it now and will get back to you today.'],
    ['abuse', 'Seni dinlemek isteriz, ama burada saygılı bir dil kullanmanı rica ediyoruz.', 'We want to hear you out, but please keep the language respectful here.'],
    ['after_hours', 'Merhaba, mesajını aldık. Şu an kapalıyız, açılır açılmaz sana yazacağız.', 'Hello, we got your message. We are closed right now and will write to you as soon as we open.'],
    ['other', 'Merhaba, yazdığın için teşekkürler. Sana nasıl yardımcı olabiliriz?', 'Hello, thank you for writing. How can we help you?'],
    ['crisis_product', 'Ürünümüzle ilgili yazdıklarınızı gördük ve inceliyoruz. Etkilenen herkesle tek tek ilgileneceğiz, sonucu buradan paylaşacağız.', 'We have seen what you wrote about our product and are looking into it. We will take care of everyone affected and share the outcome here.'],
    ['crisis_post', 'Paylaşımımızın bazılarınızı üzdüğünü gördük. Amacımız bu değildi, özür dileriz. Paylaşımı kaldırdık.', 'We saw that our post upset some of you. That was not our intention and we are sorry. We have taken it down.'],
    ['crisis_account', 'Hesabımıza izinsiz girildi. Bu sürede gelen mesajlara ve bağlantılara lütfen yanıt vermeyin. Hesabı geri aldığımızda buradan yazacağız.', 'Someone got into our account. Please do not answer messages or open links sent during this time. We will write here once we have it back.'],
  ];
  return rows.map(([situation, trText, enText], n) => ({ key: `${situation}-${n + 1}`, situation, text: english ? enText : trText, approved: false }));
}

/** The platforms' own pages for an account that was taken over. */
export const RECOVERY_PAGES: Record<string, string> = {
  Instagram: 'https://www.instagram.com/hacked/',
  Facebook: 'https://www.facebook.com/hacked',
  TikTok: 'https://support.tiktok.com/en/log-in-troubleshoot/log-in/my-account-has-been-hacked',
};
