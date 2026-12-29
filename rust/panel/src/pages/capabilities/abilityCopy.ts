
const WORDS = {
  title: 'Connections',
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
  const copy = WORDS;
  return (key: keyof typeof WORDS) => copy[key];
}
