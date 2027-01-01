import { request, seg } from './client';

/** A portable description of work; it cannot contain executable code or navigation URLs. */
export interface Blueprint {
  id: string;
  name: string;
  description: string;
  version: string;
  requirements: string[];
  workflow: string[];
  builtin: boolean;
  /** Record kinds it takes in (the module graph); left out when none. */
  consumes?: string[];
  /** Record kinds it puts out. */
  produces?: string[];
  /** The formats of the kinds it brings that are not Jeeta's: what a record of each carries. */
  formats?: { kind: string; fields: import('./flow').FormatField[] }[];
}
/** What a module must achieve here and the number it is judged by, in the person's words. */
export interface ModuleGoal { text: string; measure: string; target: string }
/** A document that says how the module's job is done here. */
export interface ModuleLink { title: string; url: string }
export interface ModuleConfig {
  brief: string;
  agent_ids: string[];
  capability_ids: string[];
  /** Left out when the person set none. */
  goal?: ModuleGoal;
  /** The `user_id` of the member who answers for the module's work, the agents' included. */
  owner?: string;
  links?: ModuleLink[];
}
export interface WorkspaceModule {
  blueprint: Blueprint;
  installed: boolean;
  required: boolean;
  config: ModuleConfig;
  revision: number;
}
/** Whether a module's capability requirements are met (spec 2026-11-10 module gating). */
export interface ModuleAvailability {
  ready: boolean;
  /** Unmet requirement expressions: kind or group keys joined by `|`. */
  missing: string[];
}
/** A module standing a second time here: its own name, accounts and agents, the same job. */
export interface ModuleCopy { id: string; of: string; name: string; config: ModuleConfig; revision: number }
export interface ModulesOut {
  modules: WorkspaceModule[];
  /** The modules that stand here more than once; absent when none does. */
  copies?: ModuleCopy[];
  catalog: Blueprint[];
  /** By module id; absent for a module the server did not judge (treated as ready). */
  availability?: Record<string, ModuleAvailability>;
  /** The modules that stand in everybody's menu, in order. */
  pinned?: string[];
  /** Jeeta's own modules that only the showcase offers and that are not installed here. */
  shelf?: string[];
}
export function getModules(): Promise<ModulesOut> {
  return request('GET', '/api/workspace/modules');
}
export function installModule(id: string, blueprint?: Blueprint): Promise<ModulesOut> {
  return request('PUT', `/api/workspace/modules/${seg(id)}`, { body: blueprint ? { blueprint } : {} });
}
export function updateModule(id: string, config: ModuleConfig, revision: number): Promise<ModulesOut> {
  return request('PATCH', `/api/workspace/modules/${seg(id)}`, { body: { config, revision } });
}
export function removeModule(id: string): Promise<ModulesOut> {
  return request('DELETE', `/api/workspace/modules/${seg(id)}`);
}
/** Adds a copy of module `of`, or changes the one named by `copy_id` at its `revision`. */
export function saveCopy(of: string, body: { copy_id?: string; revision?: number; name: string; config: ModuleConfig }): Promise<ModulesOut> {
  return request('POST', `/api/workspace/modules/${seg(of)}/copies`, { body });
}
/** Takes a copy away; its accounts and their posts are the module's own again. */
export function removeCopy(id: string): Promise<ModulesOut> {
  return request('DELETE', `/api/workspace/copies/${seg(id)}`);
}
/** Sets the whole menu, in order. */
export function pinModules(ids: string[]): Promise<ModulesOut> {
  return request('PUT', '/api/workspace/pins', { body: { module_ids: ids } });
}
