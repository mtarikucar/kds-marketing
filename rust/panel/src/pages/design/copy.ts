// The design page's own words. Errors the server names keep the panel's shared copy.

const WORDS = {
  title: 'Design',
  description: 'Parts described in words: measured, compared with the workshop, their files ready.',
  listLabel: 'Parts', versionsLabel: 'Versions', version: 'v{n}', versionSent: 'v{n}, sent to the workshop',
  processSheet: 'Sheet metal', processCnc: 'CNC', processPrinting: '3D printing', processNone: 'No process chosen',
  statusReady: 'Ready', statusOpenOne: '1 open item', statusOpen: '{n} open items', statusSent: 'Sent to the workshop',
  updated: 'updated {when}',
  viewerLabel: '3D view of {name}', viewerHint: 'Drag: rotate · Wheel: zoom', viewerLoading: 'Loading the 3D model',
  viewerFailed: 'The 3D model could not be shown', noModel: 'No 3D model was uploaded for this version', imageAlt: 'View of {name}',
  holes: '{count} × Ø{diameter}', bend: '1 bend', bends: '{n} bends', flat: 'flat pattern {size} mm',
  files: 'Files', noFiles: 'No file was uploaded for this version.',
  fileStep: 'STEP', fileStepHint: 'opens in CAD programs', fileGlb: '3D model', fileGlbHint: 'GLB',
  fileImage: 'View', fileImageHint: 'PNG', fileDrawing: 'Drawing', fileDrawingHint: 'PDF',
  fileFlat: 'Flat pattern', fileFlatHint: 'DXF, for the laser', fileSource: 'Source',
  request: 'Request', noRequest: 'No request text was recorded.', changes: 'v{from} → v{to}',
  openItems: 'Open items', openItemsHelp: 'A version with an open item cannot be sent to the workshop.',
  openDimensionFailed: '{code} {what}: wanted {wanted}, measured {measured}',
  openDimensionUnchecked: '{code} {what}: not checked', openDimensionManual: '{code} {what}: a person will check',
  openNoTable: 'No dimension table: the request’s dimensions were not checked.',
  openWorkshopFailed: 'Workshop: {rule}', openWorkshopUnchecked: 'Workshop: {rule} (not checked)',
  openWorkshopNotChecked: 'The part was not compared with the workshop.',
  measuredAndLimit: 'measured {value} · limit {limit}', measuredOnly: 'measured {value}', limitOnly: 'limit {limit}',
  dimensions: 'Dimension check', dimensionsPassed: '{passed} / {total} passed', noTable: 'No table',
  colCode: 'Code', colWhat: 'Dimension', colWanted: 'Wanted', colMeasured: 'Measured', colResult: 'Result',
  manual: 'manual check',
  passed: 'Passed', failed: 'Failed', unchecked: 'Not checked', warning: 'Warning',
  workshop: 'Workshop check', workshopPassed: 'Can be made', workshopFailed: 'Cannot be made', workshopUnchecked: 'No verdict',
  workshopWarning: 'Has a warning', workshopSource: 'Source: {source}', workshopPrevious: 'Previous check: {result}',
  assumptions: 'Assumptions',
  workOrder: 'Work order', orderNumber: 'Work order no.', orderQuantity: 'Quantity', orderDue: 'Due', orderSent: 'Sent',
  orderManual: 'Manual check', orderNote: 'Note',
  send: 'Send to the workshop', sendTitle: 'Send to the workshop', quantity: 'Quantity', dueDate: 'Due date (optional)',
  note: 'Note (optional)', confirmedBy: 'Who made the manual checks',
  confirmedByHint: 'Closes only the checks a person makes: {codes}.',
  sendBlocked: 'It cannot be sent until the failed and unchecked items are closed.',
  sendOldVersion: 'Only the latest version is sent.',
  quantityInvalid: 'The quantity is a whole number from 1 to 1,000,000.', confirmedByMissing: 'Write the name of the person who made the check.',
  sent: '{number} was sent to the workshop.', refusedOpen: 'Not sent: {items}.', refusedSent: 'This version was already sent.',
  emptyTitle: 'No designs yet',
  emptyBody: 'Parts are recorded by an agent with a CAD engine of its own: it builds the part, measures it, compares it with the workshop and uploads its files here.',
  emptyAction: 'Connect an agent',
};

export type DesignCopyKey = keyof typeof WORDS;
export type DesignCopy = (key: DesignCopyKey, vars?: Record<string, string | number>) => string;

export function useDesignCopy(): DesignCopy {
  return (key: DesignCopyKey, vars: Record<string, string | number> = {}) =>
    WORDS[key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''));
}

/** The whole table, for tests. */
export const DESIGN_COPY = WORDS;
