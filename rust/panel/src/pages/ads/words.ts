import { useTranslation } from 'react-i18next';

// The words of what the advertising really cost and of what asks for a look on a campaign.

interface Read { sec: (k: string) => string; n: (k: string) => string; x: (k: string) => string; s: (k: string) => string; on: (k: string) => boolean }

const TR = {
  signs: 'Bakılması gerekenler',
  sign: {
    page_broken: (d) => `Reklamın götürdüğü sayfa açılmıyor (${d.n('status')})`,
    page_slow: (d) => `Reklamın götürdüğü sayfa ${d.sec('millis')} saniyede açılıyor`,
    no_stop_rule: () => 'Ne zaman durdurulacağı belli değil',
    learning: (d) => (d.on('stuck') ? `Öğrenemedi: yedi günde ${d.n('results')} sonuç geldi, ${d.n('needed')} gerekiyor` : `Öğreniyor: ${d.n('needed')} sonuçtan ${d.n('results')} tanesi geldi`),
    seen_too_often: (d) => `Aynı kişi yedi günde ${d.x('times_x100')} kez görmüş, sınır ${d.x('limit_x100')}`,
    nobody_kept_out: () => 'Zaten müşterin olanlara da gösteriliyor',
    list_old: (d) => `“${d.s('name')}” müşteri listesi ${d.n('days')} günlük`,
    few_clicks: (d) => `Görenlerin %${d.x('rate_bp')} kadarı tıklıyor, sektörün ortancası %${d.x('usual_bp')}`,
    ad_old: (d) => `${d.n('days')} gündür aynı görselle yayında`,
    ad_tired: (d) => `Tıklama oranı %${d.x('before_bp')} iken %${d.x('now_bp')} oldu`,
  } as Record<string, (d: Read) => string>,
  rule: 'Durdurma kuralı',
  ruleSays: (spent: string, cost: string) => `${spent} harcandığında bir sonuç ${cost} tutarından pahalıysa durur`,
  costs: 'Gerçek maliyet', tax: 'Faturadaki KDV', taxUnknown: 'Girilmedi', save: 'Kaydet', withTax: 'KDV ile', bill: 'Fatura', noBill: 'Fatura eklenmedi', addBill: 'Fatura ekle', editBill: 'Faturayı değiştir',
  number: 'Fatura numarası', amount: 'Tutar (KDV hariç)', taxAmount: 'KDV tutarı', link: 'Faturanın bağlantısı', cancel: 'Vazgeç',
  site: 'Siteden gelen sinyaller', weekEvents: 'son yedi gün', browser: 'tarayıcıdan', server: 'sunucudan', match: 'eşleşme', none: 'Gelmiyor',
  events: { PageView: 'Sayfa görüntüleme', ViewContent: 'Ürün görüntüleme', AddToCart: 'Sepete ekleme', InitiateCheckout: 'Ödemeye geçme', Purchase: 'Satın alma', Lead: 'Form doldurma' } as Record<string, string>,
};
export type AdsCopy = typeof TR;
const EN: AdsCopy = {
  signs: 'What needs a look',
  sign: {
    page_broken: (d) => `The page behind the ad does not open (${d.n('status')})`,
    page_slow: (d) => `The page behind the ad takes ${d.sec('millis')} seconds to open`,
    no_stop_rule: () => 'Nothing says when it should stop',
    learning: (d) => (d.on('stuck') ? `It could not learn: ${d.n('results')} results in seven days, ${d.n('needed')} are needed` : `Learning: ${d.n('results')} of ${d.n('needed')} results came`),
    seen_too_often: (d) => `The same person saw it ${d.x('times_x100')} times in seven days; the limit is ${d.x('limit_x100')}`,
    nobody_kept_out: () => 'It is also shown to people who are already your customers',
    list_old: (d) => `The customer list “${d.s('name')}” is ${d.n('days')} days old`,
    few_clicks: (d) => `${d.x('rate_bp')}% of those who see it click; the middle of the trade is ${d.x('usual_bp')}%`,
    ad_old: (d) => `It has run for ${d.n('days')} days with the same picture`,
    ad_tired: (d) => `Its click rate went from ${d.x('before_bp')}% to ${d.x('now_bp')}%`,
  },
  rule: 'Stop rule',
  ruleSays: (spent, cost) => `Stops once ${spent} is spent and a result costs more than ${cost}`,
  costs: 'Real cost', tax: 'Tax on the bills', taxUnknown: 'Not entered', save: 'Save', withTax: 'With tax', bill: 'Bill', noBill: 'No bill added', addBill: 'Add the bill', editBill: 'Change the bill',
  number: 'Bill number', amount: 'Amount (without tax)', taxAmount: 'Tax', link: 'Link to the bill', cancel: 'Cancel',
  site: 'Signals from the website', weekEvents: 'last seven days', browser: 'from the browser', server: 'from the server', match: 'match', none: 'Not coming',
  events: { PageView: 'Page view', ViewContent: 'Product view', AddToCart: 'Added to cart', InitiateCheckout: 'Went to checkout', Purchase: 'Purchase', Lead: 'Form filled in' },
};
export const useAdsCopy = () => (useTranslation().i18n.language?.startsWith('en') ? EN : TR);
