import { tabAddress } from './tab';
import { request, seg } from './client';

// The design module (`jt_app::usecases::design`): parts an agent builds with a CAD engine of its
// own and records here with what it measured, what it checked against the workshop and the files
// it wrote. Jeeta derives the open items itself and keeps a version with any from the workshop.

export type DesignProcess = 'sheet' | 'cnc' | 'printing' | 'none';
export type DesignStatus = 'ready' | 'open_items' | 'sent';
export type CheckResult = 'passed' | 'failed' | 'unchecked' | 'warning';
export type DesignFileRole = 'step' | 'glb' | 'image' | 'drawing' | 'flat_pattern' | 'source';

export interface Design {
  id: string;
  key: string;
  name: string;
  request: string;
  process: DesignProcess;
  material: string;
  status: DesignStatus;
  latest_version: number;
  open_items: number;
  image_file_id: string | null;
  created_at: string;
  updated_at: string;
}
export interface DimensionCheck {
  code: string;
  what: string;
  note: string;
  /** A person makes this check; the engine cannot. */
  manual: boolean;
  wanted: string;
  measured: string;
  result: CheckResult;
  reason: string;
}
export interface WorkshopItem {
  rule: string;
  value: string;
  limit: string;
  result: CheckResult;
  source: string;
  advice: string;
}
export interface WorkshopCheck {
  result: CheckResult;
  summary: string;
  /** The knowledge the workshop's limits were read from (its card and revision). */
  source: string;
  items: WorkshopItem[];
  previous: { source: string; result: CheckResult; summary: string }[];
}
/** What the agent measured: free keys, of which the page shows the ones named here. */
export interface Measurements {
  box_mm?: number[];
  mass_kg?: number | null;
  volume_mm3?: number;
  area_mm2?: number;
  /** Hole count by diameter in mm. */
  holes?: Record<string, number>;
  sheet?: { thickness_mm?: number; bends?: number; flat_mm?: number[] } | null;
  [key: string]: unknown;
}
export interface VersionRecord {
  model_ref: string;
  measurements: Measurements;
  dimension_checks: DimensionCheck[];
  workshop_check: WorkshopCheck;
  changes: string[];
  assumptions: string[];
  input: Record<string, unknown>;
}
export type OpenItem =
  | { kind: 'dimension_failed'; code: string; what: string; wanted: string; measured: string }
  | { kind: 'dimension_unchecked'; code: string; what: string; reason: string; manual: boolean }
  | { kind: 'no_dimension_table' }
  | { kind: 'workshop_failed'; rule: string; value: string; limit: string }
  | { kind: 'workshop_unchecked'; rule: string; value: string; limit: string }
  | { kind: 'workshop_not_checked' };
export interface DesignFile {
  id: string;
  version: number;
  role: DesignFileRole;
  filename: string;
  mime: string;
  size_bytes: number;
  created_at: string;
}
export interface WorkOrder {
  design_id: string;
  version: number;
  number: string;
  quantity: number;
  /** `YYYY-MM-DD`. */
  due_date: string | null;
  note: string;
  /** Who made the checks a person makes, and which. */
  manual_approval: { by: string; codes: string[] } | null;
  sent_at: string;
}
export interface DesignVersion {
  version: number;
  note: string;
  created_at: string;
  checked_at: string;
  record: VersionRecord;
  open_items: OpenItem[];
  files: DesignFile[];
  work_order: WorkOrder | null;
}
export interface DesignOut {
  design: Design;
  /** Every version, the newest first. */
  versions: { version: number; note: string; created_at: string; sent: boolean }[];
  /** The version asked for (the latest when none was). */
  version: DesignVersion;
}
export interface SendDesignInput {
  quantity: number;
  due_date?: string | null;
  note?: string;
  /** Closes the checks a person makes, and only those. */
  manual_checks_confirmed_by?: string | null;
}

/** `GET /api/designs`: the workspace's parts, the one changed last first, 50 at a time. */
export function listDesigns(cursor?: string): Promise<{ items: Design[]; next_cursor: string | null }> {
  return request('GET', '/api/designs', { query: { limit: 50, cursor } });
}
/** `GET /api/designs/{key}`: a part with one of its versions (the latest when none is named). */
export function getDesign(key: string, version?: number | null): Promise<DesignOut> {
  return request('GET', `/api/designs/${seg(key)}`, { query: { version } });
}
/** `POST /api/designs/{key}/send`: refused with `CONFLICT` (`details.reason`: `open_items`, `already_sent`). */
export function sendDesign(key: string, input: SendDesignInput): Promise<DesignOut> {
  return request('POST', `/api/designs/${seg(key)}/send`, { body: input });
}
/** Where a design file's bytes are read from (`GET /api/design-files/{file_id}`). */
export function designFilePath(id: string): string {
  return tabAddress(`/api/design-files/${seg(id)}`);
}
/** The same picture as the small copy a list shows. */
export function designSmallPath(id: string): string {
  return tabAddress(`/api/design-files/${seg(id)}?small=true`);
}
