import { useTranslation } from 'react-i18next';

const tr = {
  title: 'Yetenekler ve bağlantılar',
  description: 'Modüllerin kullanacağı servisleri, cihazları ve araçları yönetin.',
  custom: 'Özel yetenek tanımla',
  catalog: 'Katalogdan tanımla',
  catalogBody: 'Hazır türlerden bir araç seçin ve kullanım bilgilerini kaydedin.',
  customDescription: 'Yeteneğin ne yaptığını ve ona nasıl erişileceğini tarif edin. Çalıştırma, bu yeteneği kullanabilen bağlı ajan veya adaptör üzerinden yapılır.',
  customIdentifier: 'Yetenek kimliği',
  customIdentifierHint: '2–40 küçük harf, rakam, tire veya alt çizgi. Örneğin: atolye-cad veya depo-sensor.',
  customName: 'Görünen ad',
  customInstructions: 'Ne yapabilir, nasıl kullanılır?',
  advanced: 'Erişim bilgileri ve ek ayarlar',
  customLabel: 'Özel yetenek',
  customGoal: 'Özel yetenekler',
  moduleFilter: 'Kullanan modül',
  allModules: 'Tüm modüller',
  unassigned: 'Modüle bağlanmamış',
  inventory: 'Yetenek envanteri',
  allAbilities: 'Tüm yetenekler',
  countSuffix: 'yetenek gösteriliyor',
  emptyTitle: 'İlk yeteneğinizi ekleyin',
  emptyBody: 'Bir servis bağlayın, cihaz eşleştirin veya size özel bir yetenek tanımlayın. Modüller bu ortak envanteri kullanır.',
};

const en: Record<keyof typeof tr, string> = {
  title: 'Abilities & connections',
  description: 'Manage the services, devices and tools your modules can use.',
  custom: 'Define a custom ability',
  catalog: 'Define from catalog',
  catalogBody: 'Choose an existing tool type and record how to use it.',
  customDescription: 'Describe what this ability does and how to access it. Execution requires a connected agent or adapter that can use it.',
  customIdentifier: 'Ability identifier',
  customIdentifierHint: '2–40 lowercase letters, digits, hyphens or underscores. For example: workshop-cad or warehouse-sensor.',
  customName: 'Display name',
  customInstructions: 'What can it do, and how is it used?',
  advanced: 'Access details and additional settings',
  customLabel: 'Custom ability',
  customGoal: 'Custom abilities',
  moduleFilter: 'Used by module',
  allModules: 'All modules',
  unassigned: 'Not assigned to a module',
  inventory: 'Ability inventory',
  allAbilities: 'All abilities',
  countSuffix: 'abilities shown',
  emptyTitle: 'Add your first ability',
  emptyBody: 'Connect a service, pair a device or define an ability of your own. Modules share this inventory.',
};

export function useAbilityCopy() {
  const { i18n } = useTranslation();
  const copy = i18n.language.startsWith('tr') ? tr : en;
  return (key: keyof typeof tr) => copy[key];
}
