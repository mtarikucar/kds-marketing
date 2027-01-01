import { request, seg } from './client';
import type { Uuid } from './types';

// The fields a business adds to the record of a module (`jt_app::usecases::own_fields`, #784).

export const FIELD_TYPES = ['text', 'number', 'date', 'yes_no', 'choice', 'link'] as const;
export type OwnFieldType = (typeof FIELD_TYPES)[number];
export type OwnValue = string | number | boolean | null;

/** `jt_app::ports::own_fields::Field`. */
export interface OwnField {
  key: string;
  name: string;
  type: OwnFieldType;
  choices?: string[];
}
/** `jt_app::usecases::own_fields::FieldsOut`. */
export interface OwnFieldsOut {
  module_id: string;
  record: string;
  fields: OwnField[];
  /** Fields taken off; putting one back brings back what the records said in it. */
  taken_off?: OwnField[];
  records?: { record_id: Uuid; values: Record<string, OwnValue> }[];
}
/** One without a key is new; one that is left out of the list is taken off. */
export interface OwnFieldInput { key?: string; name: string; type?: OwnFieldType; choices?: string[] }

const at = (module: string) => `/api/workspace/modules/${seg(module)}/fields`;

export const readOwnFields = (module: string, record?: Uuid) =>
  request<OwnFieldsOut>('GET', record ? `${at(module)}?record_id=${seg(record)}` : at(module));
export const saveOwnFields = (module: string, fields: OwnFieldInput[]) =>
  request<OwnFieldsOut>('PUT', at(module), { body: { fields } });
export const saveOwnValues = (module: string, record: Uuid, values: Record<string, OwnValue>) =>
  request<OwnFieldsOut>('PUT', `${at(module)}/${seg(record)}`, { body: { values } });
