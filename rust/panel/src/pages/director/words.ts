import { useTranslation } from 'react-i18next';

const TR = {
  title: 'Operasyon direktörü',
  open: 'Şu an açık', closed: 'Şu an kapalı', looking: 'İşe bakıyor', answering: 'Cevap yazıyor',
  noticed: 'Gözünde {{n}} konu var',
  waiting: 'Senden cevap bekliyor',
  nothing: 'Şu an cevabını bekleyen bir şey yok',
  idea: 'Fikir', change: 'Değişiklik',
  evidence: 'Dayanağı', firstStep: 'İlk adım', measure: 'Nasıl ölçülür',
  opensIn: '{{module}} sayfasında yeni sekme', opensAlone: 'Yan menüde yeni bölüm',
  reads: 'okur', writes: 'değişiklik yapar',
  passed: '{{n}} denemenin hepsinden geçti',
  yes: 'Evet', no: 'Hayır', try: 'Önce dene', back: 'Vazgeç',
  why: 'Neden istemiyorsun? Bir daha getirmesin diye',
  sendNo: 'Hayır de',
  trying: 'Deneme: yaptıkların gerçek kayıtlara yazılmaz',
  would: 'Denemede yapılmadı: {{module}}',
  notDone: 'Yapılamadı: {{why}}',
  status: { live: 'Kullanımda', accepted: 'Kabul edildi', refused: 'İstemedin', stale: 'Yeniden hazırlanacak', failed: 'Bugünkü kayıtlarla denendi, geçmedi' },
  talk: 'Direktörle konuş', write: 'Sor ya da iste', send: 'Gönder', waits: 'Açılınca cevap verecek',
  done: 'Yapılanlar', undo: 'Geri al', undoTitle: 'Son değişiklik geri alınsın mı?', undoBody: '“{{title}}” öncesindeki hale dönülür. O arada yazılan kayıtlar silinmez.', undone: 'Geri alındı',
  learned: 'İşin hakkında öğrendikleri', learnedNone: 'İlk bakışından sonra burada birikir',
  local: 'Yerel kopya', localHint: 'Bu bilgisayardaki deneme kopyası: mesaj göndermez, paylaşım yapmaz, para harcamaz',
  screenError: 'Ekran açılamadı', views: 'Görünümler', own: 'Direktörün eklediği',
};
const EN: typeof TR = {
  title: 'Operations director',
  open: 'Open now', closed: 'Closed now', looking: 'Looking at the work', answering: 'Writing an answer',
  noticed: 'Watching {{n}} things',
  waiting: 'Waiting for your answer',
  nothing: 'Nothing waits for your answer right now',
  idea: 'Idea', change: 'Change',
  evidence: 'Evidence', firstStep: 'First step', measure: 'How it is measured',
  opensIn: 'A new tab on the {{module}} page', opensAlone: 'A new section in the side menu',
  reads: 'reads', writes: 'makes changes',
  passed: 'Passed all {{n}} trials',
  yes: 'Yes', no: 'No', try: 'Try it first', back: 'Cancel',
  why: 'Why not? So it is not brought again',
  sendNo: 'Say no',
  trying: 'Trial: what you do is not written to the real records',
  would: 'Not done in a trial: {{module}}',
  notDone: 'Could not be done: {{why}}',
  status: { live: 'In use', accepted: 'Accepted', refused: 'You refused it', stale: 'Will be prepared again', failed: 'Tried with today’s records, did not pass' },
  talk: 'Talk to the director', write: 'Ask or request something', send: 'Send', waits: 'It will answer once it is open',
  done: 'What was done', undo: 'Undo', undoTitle: 'Undo the last change?', undoBody: 'It goes back to how it was before “{{title}}”. Records written meanwhile are kept.', undone: 'Undone',
  learned: 'What it learned about your business', learnedNone: 'It gathers here after the first look',
  local: 'Local copy', localHint: 'A trial copy on this computer: it sends no messages, publishes nothing and spends nothing',
  screenError: 'The screen could not be opened', views: 'Views', own: 'Added by the director',
};
export function useDirectorWords(): typeof TR {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('en') ? EN : TR;
}
