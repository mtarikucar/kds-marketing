import { useTranslation } from 'react-i18next';

// The words of the first steps, one entry per module: each step's short name (the row above) and
// its question (the page's title), and the first result it leads to.

interface PathWords {
  /** By step key; `check` is the last look a person takes at what they made. */
  steps: Record<string, string>;
  titles: Record<string, string>;
  /** The title once the first result is there. */
  result: string;
}

const TR = {
  open: 'Modülü aç',
  next: 'Devam et',
  paths: {
    strategy: {
      steps: { about: 'Kendini anlat', products: 'Ne sattığını yaz', check: 'Kontrol et' },
      titles: { about: 'Kimsin, ne yapıyorsun?', products: 'Ne sunuyorsun, kaça?' },
      result: 'Ajanların okuyacağı kartlar hazır',
    },
    ideas: {
      steps: { write: 'Fikrini yaz', start: 'Üretime al' },
      titles: { write: 'Ne paylaşmak istiyorsun?', start: 'Bu fikir üretilsin mi?' },
      result: 'İlk fikrin üretimde',
    },
    materials: {
      steps: { upload: 'Fotoğraf yükle', permit: 'Kullanım iznini ver' },
      titles: { upload: 'İlk fotoğrafını yükle', permit: 'Bu fotoğraf paylaşılabilir mi?' },
      result: 'İlk fotoğrafın kullanıma hazır',
    },
    content: {
      steps: { tell: 'Ne anlatsın', make: 'Kendin ya da ajan', check: 'Kontrol et' },
      titles: { tell: 'İçeriğin ne anlatsın?', make: 'Kim hazırlasın?' },
      result: 'İlk içeriğin hazır',
    },
    prospects: {
      steps: { seek: 'Kimi arıyorsun', find: 'Kendin ekle ya da ajan bulsun', decide: 'Karar ver' },
      titles: { seek: 'Kimi arıyorsun?', find: 'Kim bulsun?', decide: 'Bu aday sana uygun mu?' },
      result: 'İlk nitelikli adayın',
    },
    sales: {
      steps: { stages: 'İşine uyanı seç', order: 'İlk siparişi yaz', pay: 'Ödeme yaz' },
      titles: { stages: 'Bir sipariş sende hangi yoldan geçiyor?', order: 'İlk siparişi yaz', pay: 'Ne kadar ödendi?' },
      result: 'İlk siparişin ilerliyor',
    },
    results: {
      steps: { goal: 'Neyle ölçersin', add: 'İlk sonucu yaz' },
      titles: { goal: 'Başarıyı neyle ölçersin?', add: 'Son sonucun neydi?' },
      result: 'İlk kaynağın listede',
    },
    social: {
      steps: { connect: 'Hesap bağla', compose: 'Dosya ve metin', day: 'Gün seç' },
      titles: { connect: 'Nerede paylaşacaksın?', compose: 'Ne paylaşacaksın?', day: 'Paylaşım zamanı' },
      result: 'Paylaşımın yayında',
    },
  } as Record<string, PathWords>,
  about: { label: 'Kendini anlat', hint: 'Ankara’da el yapımı seramik kupa yapıyorum. Siparişle çalışıyorum, bir haftada teslim ediyorum.' },
  products: { name: 'Ne', price: 'Fiyat', add: 'Bir tane daha', nameHint: 'El yapımı kupa', priceHint: '450 TL', remove: 'Sil' },
  ideas: { label: 'Fikrin', hint: 'Atölyede bir kupanın hamurdan fırına yolculuğu', angle: 'Kime, hangi açıdan', angleHint: 'Hediye arayanlara, elde yapıldığını göstererek', start: 'Üretime al', studio: 'Stüdyo’da aç' },
  materials: {
    pick: 'Fotoğraf seç', drop: 'ya da buraya bırak',
    shareable: 'Her yerde kullanılsın', shareableSub: 'Paylaşım, reklam, mesaj',
    product_only: 'Yalnız ürün görünsün', product_onlySub: 'Kişiler ve yüzler dışarıda kalır',
    not_shareable: 'Paylaşılmasın', not_shareableSub: 'Yalnız burada dursun',
  },
  content: {
    hint: 'Yeni kupalarımız fırından çıktı. Bu hafta sonu atölyeye bekleriz.', label: 'İçeriğin ne anlatsın',
    self: 'Kendim hazırlarım', selfGives: ['Metin senin yazdığın', 'Fotoğrafı sen seçersin', 'Hemen hazır'], selfDo: 'Fotoğraf seç',
    agent: 'Ajan hazırlasın', agentGives: ['Metni o yazar', 'Görseli o seçer ya da üretir', 'Bitince sen bakarsın'], agentDo: 'Ajana ver',
    text: 'Metin', files: 'Fotoğraf ya da video', upload: 'Yükle', finish: 'Hazır',
    waiting: 'Ajan hazırlıyor', instead: 'Kendim hazırlayayım', noAgent: 'Bağlı ajan yok', connect: 'Ajan bağla',
  },
  prospects: {
    sector: 'Ne iş yapanlar', sectorHint: 'Kafe', city: 'Hangi şehirde', cityHint: 'Ankara',
    self: 'Kendim eklerim', selfGives: ['Tanıdığın biri', 'Adı yeter', 'Hemen eklenir'], selfDo: 'Aday yaz',
    agent: 'Ajan bulsun', agentGives: ['İnternetten araştırır', 'İletişim bilgisiyle getirir', 'Sen karar verirsin'], agentDo: 'Aramayı başlat',
    name: 'Adı', phone: 'Telefon', email: 'E-posta', website: 'Web sitesi', source: 'Nereden biliyorsun', sourceHint: 'Kendim tanıyorum', save: 'Ekle',
    waiting: 'Ajan arıyor', instead: 'Kendim ekleyeyim', noAgent: 'Bağlı ajan yok', connect: 'Ajan bağla',
    yes: 'Uygun', no: 'Uygun değil', rejected: 'Aday elendi',
    reasons: { not_icp: 'Aradığım kişi değil', closed_business: 'Kapanmış', no_contact_data: 'Ulaşılamıyor', competitor: 'Rakip', already_customer: 'Zaten müşterim', duplicate: 'Zaten listede' } as Record<string, string>,
  },
  sales: { all: 'Tamamı', half: 'Yarısı', amount: 'Ödenen', save: 'Ödemeyi yaz' },
  results: {
    revenue: 'Kazandığım para', sales: 'Satış sayısı', leads: 'Form dolduranlar', conversations: 'Bana yazanlar',
  },
  social: {
    account: 'Hesap', noFormat: 'Bu hesap bu dosyayı kabul etmiyor. Başka bir dosya seç.', now: 'Şimdi paylaş', nowSub: 'Bir dakika içinde çıkar', later: 'Gün ve saat seç', laterSub: 'O zaman kendiliğinden çıkar',
    when: 'Gün ve saat', plan: 'Planla', see: 'Paylaşımı aç', again: 'Yeniden hazırla',
  },
  connectTitle: '{{module}} için bir hesap bağla',
  start: {
    title: 'Ne yapmak istiyorsun?',
    agency: 'Sosyal medyamı yürüt',
    inbox: 'Mesajlara tek yerden cevap ver', social: 'Paylaşım planla', prospects: 'Yeni müşteri bul', sales: 'Siparişleri takip et',
    calls: 'Telefonla ara', outreach: 'Toplu e-posta gönder', ideas: 'Ne paylaşacağını bul', materials: 'Fotoğraflarını topla',
    other: 'Başka bir iş', back: 'Geri', map: 'Haritayı aç',
  },
  agency: {
    title: 'Sosyal medyanı işe başlat',
    knowledge: 'İşini anlat', materials: 'Fotoğraflarını yükle', account: 'Hesabını bağla', agent: 'Claude hesabını çalıştır',
    map: 'Haritayı aç',
  },
  steps: '{{module}}: ilk adımlar',
  left: '{{n}} adım kaldı',
};
const EN: typeof TR = {
  open: 'Open the module',
  next: 'Continue',
  paths: {
    strategy: {
      steps: { about: 'About you', products: 'What you sell', check: 'Check' },
      titles: { about: 'Who are you and what do you do?', products: 'What do you offer, and for how much?' },
      result: 'The cards your agents read are ready',
    },
    ideas: {
      steps: { write: 'Write your idea', start: 'Start production' },
      titles: { write: 'What do you want to share?', start: 'Should this idea be made?' },
      result: 'Your first idea is in production',
    },
    materials: {
      steps: { upload: 'Upload a photo', permit: 'Allow its use' },
      titles: { upload: 'Upload your first photo', permit: 'May this photo be shared?' },
      result: 'Your first photo is ready to use',
    },
    content: {
      steps: { tell: 'What it says', make: 'You or an agent', check: 'Check' },
      titles: { tell: 'What should your content say?', make: 'Who should make it?' },
      result: 'Your first content is ready',
    },
    prospects: {
      steps: { seek: 'Who you look for', find: 'Add one or let an agent search', decide: 'Decide' },
      titles: { seek: 'Who are you looking for?', find: 'Who should find them?', decide: 'Is this one right for you?' },
      result: 'Your first qualified prospect',
    },
    sales: {
      steps: { stages: 'Pick what fits', order: 'Write the first order', pay: 'Record a payment' },
      titles: { stages: 'Which way does an order go at yours?', order: 'Write the first order', pay: 'How much was paid?' },
      result: 'Your first order is moving',
    },
    results: {
      steps: { goal: 'What you measure by', add: 'Write the first result' },
      titles: { goal: 'What do you measure success by?', add: 'What was your latest result?' },
      result: 'Your first source is listed',
    },
    social: {
      steps: { connect: 'Connect an account', compose: 'File and text', day: 'Pick a day' },
      titles: { connect: 'Where will you post?', compose: 'What will you post?', day: 'When it goes out' },
      result: 'Your post is out',
    },
  },
  about: { label: 'About you', hint: 'I make ceramic mugs by hand in Ankara. I work to order and deliver in a week.' },
  products: { name: 'What', price: 'Price', add: 'One more', nameHint: 'Handmade mug', priceHint: '450 TL', remove: 'Remove' },
  ideas: { label: 'Your idea', hint: 'A mug’s way from clay to kiln', angle: 'For whom, from which angle', angleHint: 'For people looking for a gift, showing it is made by hand', start: 'Start production', studio: 'Open in the Studio' },
  materials: {
    pick: 'Choose a photo', drop: 'or drop it here',
    shareable: 'Use it anywhere', shareableSub: 'Posts, ads, messages',
    product_only: 'Only the product shows', product_onlySub: 'People and faces stay out',
    not_shareable: 'Do not share it', not_shareableSub: 'Keep it here only',
  },
  content: {
    hint: 'Our new mugs are out of the kiln. Come by the studio this weekend.', label: 'What your content says',
    self: 'I make it', selfGives: ['The text is yours', 'You pick the photo', 'Ready at once'], selfDo: 'Pick a photo',
    agent: 'An agent makes it', agentGives: ['It writes the text', 'It picks or makes the picture', 'You look when it is done'], agentDo: 'Give it to the agent',
    text: 'Text', files: 'Photo or video', upload: 'Upload', finish: 'Ready',
    waiting: 'The agent is making it', instead: 'I will make it', noAgent: 'No agent is connected', connect: 'Connect an agent',
  },
  prospects: {
    sector: 'What they do', sectorHint: 'Café', city: 'In which city', cityHint: 'Ankara',
    self: 'I add one', selfGives: ['Someone you know', 'A name is enough', 'Added at once'], selfDo: 'Write a prospect',
    agent: 'An agent searches', agentGives: ['It looks on the internet', 'It brings contact details', 'You decide'], agentDo: 'Start the search',
    name: 'Name', phone: 'Phone', email: 'Email', website: 'Website', source: 'How you know them', sourceHint: 'I know them myself', save: 'Add',
    waiting: 'The agent is searching', instead: 'I will add one', noAgent: 'No agent is connected', connect: 'Connect an agent',
    yes: 'Right for me', no: 'Not right', rejected: 'The prospect was left out',
    reasons: { not_icp: 'Not who I look for', closed_business: 'Closed down', no_contact_data: 'Cannot be reached', competitor: 'A competitor', already_customer: 'Already a customer', duplicate: 'Already listed' },
  },
  sales: { all: 'All of it', half: 'Half', amount: 'Paid', save: 'Record the payment' },
  results: { revenue: 'Money earned', sales: 'Number of sales', leads: 'Forms filled in', conversations: 'People who wrote' },
  social: {
    account: 'Account', noFormat: 'This account does not take this file. Pick another one.', now: 'Post it now', nowSub: 'Out within a minute', later: 'Pick a day and time', laterSub: 'It goes out by itself then',
    when: 'Day and time', plan: 'Plan it', see: 'Open the post', again: 'Make it again',
  },
  connectTitle: 'Connect an account for {{module}}',
  start: {
    title: 'What do you want to do?',
    agency: 'Run my social media',
    inbox: 'Answer messages in one place', social: 'Plan posts', prospects: 'Find new customers', sales: 'Follow orders',
    calls: 'Make phone calls', outreach: 'Send email to many', ideas: 'Find what to share', materials: 'Gather your photos',
    other: 'Something else', back: 'Back', map: 'Open the map',
  },
  agency: {
    title: 'Put your social media to work',
    knowledge: 'Describe your business', materials: 'Upload your photos', account: 'Connect your account', agent: 'Put your Claude account to work',
    map: 'Open the map',
  },
  steps: '{{module}}: first steps',
  left: '{{n}} steps left',
};

export type GuideWords = typeof TR;
export function useGuideWords(): GuideWords {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? EN : TR;
}
/** `text` with `{{name}}` filled in. */
export function fill(text: string, values: Record<string, string | number>): string {
  return text.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(values[name] ?? ''));
}
