import { useTranslation } from 'react-i18next';

type Words = {
  [key: string]: string | ((...args: never[]) => string);
};

const tr = {
  title: 'Akış',
  lead: 'Modüller birbirini besler: her modül başka modüllerin ürettiğini alır, işler ve sonucunu bir sonrakine verir. Bir modüle tıkla, ekranını aç.',
  hideOthers: 'Yalnızca eklenenler', showOthers: 'Eklenebilecekleri de göster', newModule: 'Kendi modülünü ekle',
  mapLabel: 'Modül haritası', notInstalled: 'Ekli değil',
  waitingN: (n: number) => `${n} kayıt bekliyor`, workN: (n: number) => `${n} iş bekliyor`,
  needsConnection: 'Bağlantı gerekiyor', builtin: 'Hazır modül', own: 'Kendi modülün', ownShort: 'SENİN',
  legendNative: 'Hazır modüller arası akış', legendShared: 'Kendi modülünle ortak kayıtlar üzerinden akış',
  legendMaybe: 'Eklenirse bağlanır', legendUnfed: 'Beslenmeyen girdi',
  legendHow: 'Bir modülün ürettiği tür, o türü alan her modüle kendiliğinden bağlanır. Oklardaki sayı son 7 günde gerçekten geçen kayıtlardır.',
  legendStalled: 'Son 7 günde hiçbir şey geçmedi',
  stalledTitle: 'Son 7 günde akmayanlar', stalledLine: (from: string, to: string, kind: string) => `${from} → ${to}: ${kind} geçmedi`,
  movedN: (n: number) => n ? `7 günde ${n}` : '7 günde yok', notCounted: 'Bu yol henüz sayılmıyor',
  pickTitle: 'Bir modül seç', pickBody: 'Ne aldığını, ne ürettiğini ve nerede bir şeyin beklediğini görmek için haritada bir modüle tıkla.',
  brokenTitle: 'Beslenmeyen girdiler',
  unfedLine: (module: string, kind: string) => `${module}: ${kind} alıyor ama hiçbir modül üretmiyor`,
  consumes: 'Aldıkları', source: 'Başka modülden bir şey almıyor; akışın başı.',
  fedBy: (list: string) => `Besleyen: ${list}`, nobodyMakes: 'Bunu üreten ekli bir modül yok.',
  produces: 'Ürettikleri', sink: 'Başka modüle bir şey üretmiyor; akışın sonu.',
  goesTo: (list: string) => `Gidiyor: ${list}`, nobodyTakes: 'Bunu alan ekli bir modül yok.',
  workLabel: 'Bekleyen iş', agentsLabel: 'Atanmış ajan', anyAgent: 'Herkes',
  openScreen: 'Ekranını aç', install: 'Ekle', settings: 'Ayarlar',
  // Module screen: its records.
  tab: 'Gelen ve giden kayıtlar', tabBody: 'Bu modüle diğer modüllerden gelenler ve bu modülün ürettikleri.',
  inbox: 'Bekleyenler', received: 'İşlenenler', producedTab: 'Üretilenler',
  emptyInbox: 'Bekleyen kayıt yok.', emptyReceived: 'Henüz işlenen kayıt yok.', emptyProduced: 'Bu modül henüz kayıt üretmedi.',
  noConsumes: 'Bu modül başka modülden kayıt almıyor. Ayarlardan aldığı türleri seçebilirsin.',
  noProduces: 'Bu modül kayıt üretmiyor. Ayarlardan ürettiği türleri seçebilirsin.',
  from: (module: string) => `Gönderen: ${module}`, used: 'Kullanıldı', skipped: 'Atlandı', use: 'Kullanıldı', skip: 'Atla',
  open: 'Aç', marked: 'İşaretlendi.',
  emit: 'Kayıt gönder', emitBody: 'Bu modülün ürettiği bir kaydı, onu alan modüllere gönder.',
  kind: 'Tür', recordTitle: 'Başlık', summary: 'Özet', link: 'Bağlantı', linkHint: 'İsteğe bağlı: /posts gibi bir panel yolu ya da https adresi.',
  send: 'Gönder', sent: (n: number) => n ? `Gönderildi, ${n} modül alacak.` : 'Gönderildi. Bu türü alan ekli bir modül yok.',
  noPermission: 'Kayıt göndermek ve işaretlemek için akış yetkisi gerekiyor.',
  declares: 'Akıştaki yeri', consumesKinds: 'Aldığı türler', producesKinds: 'Ürettiği türler', none: 'Yok',
  viewOnMap: 'Haritada gör',
  save: 'Kaydet', cancel: 'Vazgeç', edit: 'Değiştir',
  consumesHint: 'Bu modüle hangi kayıtlar gelsin?', producesHint: 'Bu modül hangi kayıtları üretir?',
  runner: 'Bağlı araç çalıştırsın', runnerBody: 'Bekleyen her kayıt beş dakikada bir bağlı MCP aracına gönderilir; cevabı bu modülün kaydı olur.',
  runnerNoTool: 'Önce Bağlantılar\'dan bir MCP aracı bağla (tür: Kendi aracın).', runnerTool: 'Bağlantı', runnerToolName: 'Aracın adı',
  runnerProduces: 'Cevap ne olarak kaydedilsin?', runnerNothing: 'Kaydedilmesin', runnerArgs: 'Argümanlar (JSON, isteğe bağlı)',
  runnerArgsHint: '{{title}}, {{summary}}, {{data}} gibi alanlar kaydın değeriyle doldurulur. Boş bırakırsan başlık, özet, tür ve veri gider.',
  runnerArgsBad: 'Argümanlar bir JSON nesnesi olmalı.', runnerOn: 'Açık', runnerSaved: 'Çalıştırıcı kaydedildi.',
  runnerActive: (tool: string, name: string) => `${name} üzerinden ${tool} çalışıyor.`, runnerOff: (tool: string) => `${tool} kapalı.`,
};

const en: typeof tr = {
  title: 'Flow',
  lead: 'Modules feed each other: each takes what other modules produce, works on it and hands the result on. Click a module to open its screen.',
  hideOthers: 'Installed only', showOthers: 'Show modules you could add', newModule: 'Add your own module',
  mapLabel: 'Module map', notInstalled: 'Not installed',
  waitingN: (n: number) => `${n} records waiting`, workN: (n: number) => `${n} jobs waiting`,
  needsConnection: 'Needs a connection', builtin: 'Built-in module', own: 'Your module', ownShort: 'YOURS',
  legendNative: 'Flow between built-in modules', legendShared: 'Flow through shared records with your module',
  legendMaybe: 'Connects once added', legendUnfed: 'Input nothing feeds',
  legendHow: 'A kind one module produces connects by itself to every module that takes it. The numbers on the arrows are the records that really went along them in the last 7 days.',
  legendStalled: 'Nothing went along it in the last 7 days',
  stalledTitle: 'Not moving in the last 7 days', stalledLine: (from: string, to: string, kind: string) => `${from} → ${to}: no ${kind}`,
  movedN: (n: number) => n ? `${n} in 7 days` : 'none in 7 days', notCounted: 'This path is not counted yet',
  pickTitle: 'Pick a module', pickBody: 'Click a module on the map to see what it takes, what it produces and where something waits.',
  brokenTitle: 'Inputs nothing feeds',
  unfedLine: (module: string, kind: string) => `${module} takes ${kind} but no module produces it`,
  consumes: 'Takes', source: 'Takes nothing from other modules; the flow starts here.',
  fedBy: (list: string) => `Fed by: ${list}`, nobodyMakes: 'No installed module produces this.',
  produces: 'Produces', sink: 'Produces nothing for other modules; the flow ends here.',
  goesTo: (list: string) => `Goes to: ${list}`, nobodyTakes: 'No installed module takes this.',
  workLabel: 'Jobs waiting', agentsLabel: 'Agents assigned', anyAgent: 'Anyone',
  openScreen: 'Open screen', install: 'Add', settings: 'Settings',
  tab: 'Records in and out', tabBody: 'What other modules sent to this module and what this module produced.',
  inbox: 'Waiting', received: 'Handled', producedTab: 'Produced',
  emptyInbox: 'Nothing is waiting.', emptyReceived: 'Nothing handled yet.', emptyProduced: 'This module has produced nothing yet.',
  noConsumes: 'This module takes no records from other modules. Choose the kinds it takes in its settings.',
  noProduces: 'This module produces no records. Choose the kinds it produces in its settings.',
  from: (module: string) => `From: ${module}`, used: 'Used', skipped: 'Skipped', use: 'Used', skip: 'Skip',
  open: 'Open', marked: 'Marked.',
  emit: 'Send a record', emitBody: 'Send a record this module produced to the modules that take it.',
  kind: 'Kind', recordTitle: 'Title', summary: 'Summary', link: 'Link', linkHint: 'Optional: a panel path such as /posts, or an https address.',
  send: 'Send', sent: (n: number) => n ? `Sent; ${n} modules will take it.` : 'Sent. No installed module takes this kind.',
  noPermission: 'Sending and marking records needs the flow permission.',
  declares: 'Place in the flow', consumesKinds: 'Kinds it takes', producesKinds: 'Kinds it produces', none: 'None',
  viewOnMap: 'See on the map',
  save: 'Save', cancel: 'Cancel', edit: 'Change',
  consumesHint: 'Which records should come to this module?', producesHint: 'Which records does this module produce?',
  runner: 'Let a connected tool run it', runnerBody: 'Every five minutes each waiting record is sent to a connected MCP tool; its answer becomes this module\'s record.',
  runnerNoTool: 'First connect an MCP tool under Connections (kind: Your own tool).', runnerTool: 'Connection', runnerToolName: 'Tool name',
  runnerProduces: 'Save the answer as', runnerNothing: 'Do not save', runnerArgs: 'Arguments (JSON, optional)',
  runnerArgsHint: 'Fields such as {{title}}, {{summary}}, {{data}} are filled from the record. Left empty: title, summary, kind and data are sent.',
  runnerArgsBad: 'The arguments must be a JSON object.', runnerOn: 'On', runnerSaved: 'Runner saved.',
  runnerActive: (tool: string, name: string) => `${tool} runs through ${name}.`, runnerOff: (tool: string) => `${tool} is off.`,
};

export type FlowCopy = typeof tr;
type Args<K extends keyof FlowCopy> = FlowCopy[K] extends (...args: infer A) => string ? A : [];

export function useFlowCopy() {
  const { i18n } = useTranslation();
  const words: FlowCopy = (i18n.resolvedLanguage ?? i18n.language).startsWith('tr') ? tr : en;
  return <K extends keyof FlowCopy>(key: K, ...args: Args<K>): string => {
    const value = words[key] as Words[string];
    return typeof value === 'function' ? (value as (...a: unknown[]) => string)(...args) : value;
  };
}
