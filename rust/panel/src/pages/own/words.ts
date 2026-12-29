import { useTranslation } from 'react-i18next';

const TR = {
  title: 'Kendi modüllerin',
  proposals: '{{n}} öneri', alertCount: '{{n}} uyarı',
  alerts: 'Şimdi bakman gerekenler', more: 'Hepsi ({{n}})',
  waiting: 'Senden cevap bekliyor', waitingOwner: 'Sahibinin cevabını bekliyor',
  nothing: 'Şu an cevap bekleyen bir öneri yok',
  opensIn: '{{module}} sayfasında yeni sekme', opensAlone: 'Yan menüde yeni modül',
  offeredBy: '{{seller}} sunuyor',
  itself: 'Kendiliğinden yapar',
  reach: { read: 'okur', write: 'değişiklik yapar', contact: 'müşteriye ulaşabilir' },
  passed: '{{n}} denemenin hepsinden geçti', changes: 'Değişenler',
  yes: 'Evet', no: 'Hayır', try: 'Önce dene', back: 'Vazgeç',
  why: 'Neden istemiyorsun?', sendNo: 'Hayır de',
  trying: 'Deneme: yaptıkların gerçek kayıtlara yazılmaz',
  would: 'Denemede yapılmadı: {{module}}', notDone: 'Yapılamadı: {{why}}',
  status: { waiting: 'Bekliyor', live: 'Kullanımda', refused: 'İstenmedi', taken_back: 'Geri çekildi', stale: 'Yeniden hazırlanacak', failed: 'Denemeden geçmedi' },
  running: 'Kullanımda', removed: 'Kaldırılanlar', faults: 'Yapamadıkları', times: '{{n}} kez',
  history: 'Geçmiş', others: 'Kullanılmayan öneriler', now: 'Şimdiki',
  undo: 'Geri al', undoTitle: 'Son değişiklik geri alınsın mı?', undoBody: '“{{title}}” öncesindeki hale dönülür. O arada yazılan kayıtlar silinmez.', undone: 'Geri alındı',
  screenError: 'Ekran açılamadı', screenLeft: 'Ekran kapatıldı: başka bir adrese gitmek istedi', views: 'Görünümler',
};
const EN: typeof TR = {
  title: 'Your own modules',
  proposals: '{{n}} to answer', alertCount: '{{n}} alerts',
  alerts: 'Needs you now', more: 'All ({{n}})',
  waiting: 'Waiting for your answer', waitingOwner: 'Waiting for the owner’s answer',
  nothing: 'No proposal waits for an answer right now',
  opensIn: 'A new tab on the {{module}} page', opensAlone: 'A new module in the side menu',
  offeredBy: 'Offered by {{seller}}',
  itself: 'Does by itself',
  reach: { read: 'reads', write: 'makes changes', contact: 'may reach customers' },
  passed: 'Passed all {{n}} trials', changes: 'What changes',
  yes: 'Yes', no: 'No', try: 'Try it first', back: 'Cancel',
  why: 'Why not?', sendNo: 'Say no',
  trying: 'Trial: what you do is not written to the real records',
  would: 'Not done in a trial: {{module}}', notDone: 'Could not be done: {{why}}',
  status: { waiting: 'Waiting', live: 'In use', refused: 'Refused', taken_back: 'Taken back', stale: 'To be prepared again', failed: 'Did not pass its trial' },
  running: 'In use', removed: 'Removed', faults: 'What they could not do', times: '{{n}} times',
  history: 'History', others: 'Proposals not in use', now: 'Current',
  undo: 'Undo', undoTitle: 'Undo the last change?', undoBody: 'It goes back to how it was before “{{title}}”. Records written meanwhile are kept.', undone: 'Undone',
  screenError: 'The screen could not be opened', screenLeft: 'The screen was closed: it tried to go to another address', views: 'Views',
};
export function useOwnWords(): typeof TR {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? EN : TR;
}
