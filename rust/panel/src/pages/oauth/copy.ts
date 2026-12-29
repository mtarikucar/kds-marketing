import { useTranslation } from 'react-i18next';
import type { Permission } from '@/api/types';

// The consent page's own words (the agents page's way): one table per language, the parity test
// holds them to the same keys. Turkish addresses the person as "sen". Every permission is said as
// a sentence about what the connection could do: a permission a person cannot read is one they
// cannot meaningfully refuse.

const tr = {
  title: '{client} Jeeta’ya bağlanmak istiyor',
  loading: 'Bağlantı isteği okunuyor…',
  verifiedHost: 'Doğrulanmış adres',
  unverifiedClient: 'Doğrulanmamış uygulama',
  unverifiedHelp: 'Bu uygulama kendini kaydetti: adını kendisi söylüyor, hiçbir alan adı ona kefil değil. Kesin olan yalnızca döneceği adres: {host}. Uygulamayı sen başlatmadıysan onaylama.',
  identity: 'Kimlik belgesi',
  returnTo: 'Kararından sonra {host} adresine döneceksin.',
  signedInAs: '{name} olarak oturum açtın.',
  workspaceLegend: 'Hangi çalışma alanında çalışacak?',
  workspaceHelp: 'Bir bağlantı tek bir çalışma alanında çalışır. Başka bir alan için bağlantıyı o alanın kendi adresiyle yeniden ekle.',
  workspaceLocked: 'Bu bağlantı adresi yalnızca {name} çalışma alanı için.',
  roleLine: 'Rolün: {role}',
  notMember: 'Bu bağlantı adresi, ajan bağlayabileceğin çalışma alanlarından birine ait değil. İsteği reddedebilirsin.',
  noWorkspace: 'Ajan bağlayabileceğin etkin bir çalışma alanın yok. Bunun için bir sahipten “API anahtarlarını yönetme” iznini istemen gerekir.',
  permissionsLegend: 'Neler yapabilecek?',
  permissionsHelp: 'Yalnızca rolünün bu çalışma alanında taşıdığı izinler listelenir; istediğini kaldırabilirsin. Ekibi yönetmek ve anahtar çıkarmak hiçbir bağlantıya kendi başına verilmez; ajan bunları yalnızca sen sohbette isteyince, sözlerin kayda geçerek yapar. Rolün daralırsa bağlantı da hemen daralır.',
  nothingOffered: 'Bu çalışma alanında bu bağlantıya verilebilecek bir izin yok.',
  startedHere: 'Bu bağlantı isteğini az önce sen başlattıysan devam et. Sana gönderilen bir bağlantıyla buraya geldiysen onaylama.',
  approve: 'İzin ver',
  refuse: 'Reddet',
  noneChosen: 'En az bir izin seç.',
  revokeLater: 'Bu bağlantıyı istediğin zaman Ajanlar sayfasından kesebilirsin.',
  redirecting: '{host} adresine dönülüyor…',
  missing: 'Bu adreste bir bağlantı isteği yok. Bağlanmak istediğin uygulamaya dön ve yeniden dene.',
  gone: 'Bu bağlantı isteğinin süresi doldu ya da isteğe zaten yanıt verildi. Bağlanmak istediğin uygulamaya dön ve yeniden dene.',
  taken: 'Bu bağlantı isteğini başka bir hesap açtı. Bağlanmak istediğin uygulamadan yeniden başlat.',
  stale: 'Bu sayfa eskidi. Sayfayı yenileyip yeniden dene.',
};

const en: typeof tr = {
  title: '{client} wants to connect to Jeeta',
  loading: 'Reading the connection request…',
  verifiedHost: 'Verified address',
  unverifiedClient: 'Unverified application',
  unverifiedHelp: 'This application registered itself: it names itself, and no domain vouches for it. All that is certain is where it goes back to: {host}. Do not approve it unless you started it yourself.',
  identity: 'Identity document',
  returnTo: 'After you decide you will go back to {host}.',
  signedInAs: 'You are signed in as {name}.',
  workspaceLegend: 'Which workspace will it work in?',
  workspaceHelp: 'A connection works in one workspace. For another one, add the connection again with that workspace’s own address.',
  workspaceLocked: 'This connection address is for the {name} workspace only.',
  roleLine: 'Your role: {role}',
  notMember: 'This connection address belongs to none of the workspaces where you may connect agents. You can refuse the request.',
  noWorkspace: 'You have no active workspace where you may connect agents. For that, ask an owner for the “Manage API keys” permission.',
  permissionsLegend: 'What will it be able to do?',
  permissionsHelp: 'Only the permissions your role holds in this workspace are listed; remove any you like. Managing the team and issuing keys are never granted to a connection by themselves; an agent does them only when you ask in the chat, with your words on record. If your role narrows, so does the connection, at once.',
  nothingOffered: 'Nothing this connection could be granted in this workspace.',
  startedHere: 'Go on only if you started this connection request yourself just now. If you came here through a link someone sent you, do not approve it.',
  approve: 'Allow',
  refuse: 'Refuse',
  noneChosen: 'Choose at least one permission.',
  revokeLater: 'You can cut this connection off at any time on the Agents page.',
  redirecting: 'Going back to {host}…',
  missing: 'There is no connection request at this address. Go back to the application you want to connect and try again.',
  gone: 'This connection request has expired or was already answered. Go back to the application you want to connect and try again.',
  taken: 'Another account opened this connection request. Start again from the application you want to connect.',
  stale: 'This page is out of date. Reload it and try again.',
};

/** What a connection with each permission could do, as a sentence. */
const PERMISSION_TR: Record<Permission, string> = {
  'workspace.read': 'Çalışma alanının adını, durumunu ve ayarlarını görebilir.',
  'team.manage': 'Ekibi yönetebilir.',
  'api_keys.manage': 'API anahtarı çıkarıp kesebilir.',
  'ledger.read': 'Çalışma alanının günlüğünü (kim ne yaptı) okuyabilir.',
  'capabilities.manage': 'Kanalları ve bağlı hesapları ekleyip değiştirebilir.',
  'budget.manage': 'Bütçe kalemlerini açıp değiştirebilir.',
  'inbox.work': 'Gelen kutusundaki konuşmaları okuyup yanıtlayabilir, görev ve not ekleyebilir.',
  'inbox.manage': 'Gelen kutusunun ayarlarını ve sözlüğünü değiştirebilir.',
  'materials.work': 'Materyal kütüphanesindeki dosyaları inceleyip etiketleyebilir.',
  'content.work': 'İçerik hazırlayabilir.',
  'content.manage': 'İçerik üretiminin ayarlarını yönetebilir.',
  'social.work': 'Sosyal medya paylaşımlarını planlayabilir.',
  'social.manage': 'Sosyal medya hesaplarını ve paylaşım kurallarını yönetebilir.',
  'ads.work': 'Reklamları hazırlayıp yürütebilir.',
  'ads.manage': 'Reklam bütçelerini ve kurallarını yönetebilir.',
  'calls.work': 'Telefon araması yapabilir ve arama kayıtlarını görebilir.',
  'calls.manage': 'Arama kurallarını değiştirebilir ve aranan numaraları görebilir.',
  'calls.bridge': 'Santral köprüsü olarak çalışabilir.',
  'devices.work': 'Çalışma alanının telefonlarını görebilir ve onlara komut gönderebilir.',
  'devices.bridge': 'Telefon köprüsü olarak çalışabilir.',
  'prospects.work': 'Aday havuzunda araştırma yapabilir, adayları kaydedip puanlayabilir.',
  'prospects.manage': 'Aday havuzunu yönetebilir: adayları yeniden açabilir, silebilir, saklama sürelerini değiştirebilir.',
  'outreach.work': 'E-posta kampanyaları yazıp başlatabilir.',
  'outreach.manage': 'E-posta kampanyalarını onaylayabilir, iptal edebilir ve gönderim ayarlarını değiştirebilir.',
  'design.work': 'Tasarımları kaydedebilir, dosyalarını yükleyebilir ve atölyeye gönderebilir.',
  'flow.work': 'Modüller arasında akan kayıtları bırakabilir ve işlendi diye işaretleyebilir.',
  'person.relay': 'Sen ona evet deyince, normalde yalnız senin yapabildiğin adımları da yapabilir: onay, bütçe, reklam, paylaşım izni. Söylediğin söz günlüğe yazılır.',
};

const PERMISSION_EN: Record<Permission, string> = {
  'workspace.read': 'See the workspace’s name, status and settings.',
  'team.manage': 'Manage the team.',
  'api_keys.manage': 'Issue and revoke API keys.',
  'ledger.read': 'Read the workspace’s ledger (who did what).',
  'capabilities.manage': 'Add and change channels and connected accounts.',
  'budget.manage': 'Open and change budget items.',
  'inbox.work': 'Read and answer conversations in the inbox, and add tasks and notes.',
  'inbox.manage': 'Change the inbox’s settings and dictionary.',
  'materials.work': 'Review and tag the files of the materials library.',
  'content.work': 'Prepare content.',
  'content.manage': 'Manage the content production settings.',
  'social.work': 'Plan social media posts.',
  'social.manage': 'Manage social media accounts and posting rules.',
  'ads.work': 'Prepare and run ads.',
  'ads.manage': 'Manage ad budgets and rules.',
  'calls.work': 'Place phone calls and see the call log.',
  'calls.manage': 'Change the call rules and see the numbers called.',
  'calls.bridge': 'Work as the phone system bridge.',
  'devices.work': 'See the workspace’s phones and send them commands.',
  'devices.bridge': 'Work as the phone bridge.',
  'prospects.work': 'Research the prospect pool, and record and score prospects.',
  'prospects.manage': 'Manage the prospect pool: reopen and erase prospects, change how long they are kept.',
  'outreach.work': 'Write and launch email campaigns.',
  'outreach.manage': 'Approve and cancel email campaigns and change the sending settings.',
  'design.work': 'Record designs, upload their files and send them to the workshop.',
  'flow.work': 'Put down the records that flow between modules and mark them handled.',
  'person.relay': 'Once you tell it yes, also take the steps only you could take: approvals, budgets, ads, permission to share. What you said is written in the ledger.',
};

export type ConsentCopyKey = keyof typeof tr;
export type ConsentCopy = ((key: ConsentCopyKey, vars?: Record<string, string | number>) => string) & {
  language: string;
  permission: (p: Permission) => string;
};

export function useConsentCopy(): ConsentCopy {
  const { i18n } = useTranslation();
  const language = i18n.resolvedLanguage ?? i18n.language;
  const isTurkish = language.startsWith('tr');
  const table = isTurkish ? tr : en;
  const sentences = isTurkish ? PERMISSION_TR : PERMISSION_EN;
  const copy = ((key: ConsentCopyKey, vars: Record<string, string | number> = {}) =>
    table[key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''))) as ConsentCopy;
  copy.language = language;
  copy.permission = (p) => sentences[p] ?? p;
  return copy;
}

/** Both tables, for the parity test. */
export const CONSENT_COPY = { tr, en, PERMISSION_TR, PERMISSION_EN };
