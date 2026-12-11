import type { ModulesOut } from '@/api/modules';

export const legacyModules: ModulesOut = {
  modules: [
    ['inbox', 'Gelen kutusu'], ['strategy', 'Bilgi bankası'], ['content', 'İçerik oluşturma'], ['social', 'Sosyal medya yönetimi'], ['ads', 'Reklam yönetimi'], ['materials', 'Materyal kütüphanesi'],
    ['people', 'Kişiler'], ['prospects', 'Aday havuzu'], ['outreach', 'Kampanyalar'], ['calls', 'Aramalar'],
  ].map(([id, name]) => ({
    blueprint: { id, name, description: '', version: '1', requirements: [], workflow: [], builtin: true },
    required: id === 'strategy', installed: true,
    config: { brief: '', agent_ids: [], capability_ids: [] }, revision: 1,
  })),
  catalog: [],
};

export const coreModules: ModulesOut = {
  ...legacyModules,
  modules: legacyModules.modules.map(m => ({ ...m, installed: m.required })),
};

/** The legacy modules with Fikir ve kampanya installed, and its routes for `/ideas`. */
export const withIdeas: ModulesOut = {
  ...legacyModules,
  modules: [...legacyModules.modules, { ...legacyModules.modules[0], blueprint: { ...legacyModules.modules[0].blueprint, id: 'ideas', name: 'Fikir ve kampanya' } }],
};
export const ideasRoutes = {
  'GET /api/workspace/modules': withIdeas,
  'GET /api/flow/modules/ideas/records': { module_id: 'ideas', view: 'produced', records: [] },
};

/** The legacy modules with Geçmiş sonuçlar installed, and its routes for `/results`. */
export const resultsRoutes = {
  'GET /api/workspace/modules': {
    ...legacyModules,
    modules: [...legacyModules.modules, { ...legacyModules.modules[0], blueprint: { ...legacyModules.modules[0].blueprint, id: 'results', name: 'Geçmiş sonuçlar' } }],
  } satisfies ModulesOut,
  'GET /api/flow/modules/results/records': { module_id: 'results', view: 'produced', records: [] },
};
