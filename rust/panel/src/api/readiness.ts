// What stands between a module and its first use (`jt_app::usecases::readiness`): the same shape
// for every module, drawn by `components/setup/ReadinessLights`.

export type CheckState = 'ok' | 'missing' | 'failing' | 'unknown';

/** What repairs a check: an action the module's screen knows, at the provider's page when it has one. */
export interface CheckFix {
  action: string;
  url?: string;
}

export interface ReadinessCheck {
  key: string;
  state: CheckState;
  /** Whether the module cannot be used while the check is missing or failing. */
  blocks: boolean;
  /** What was found, as a person reads it: a number, a balance. */
  value?: string;
  fix?: CheckFix;
}

export const stops = (check: ReadinessCheck): boolean =>
  check.blocks && (check.state === 'missing' || check.state === 'failing');
