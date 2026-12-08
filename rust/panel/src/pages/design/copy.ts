import { useTranslation } from 'react-i18next';

// The design page's own words. Errors the server names keep the panel's shared copy.

const tr = {
  title: 'Tasarım',
  description: 'Yazıyla tarif edilen parçalar: ölçülmüş, atölyeyle karşılaştırılmış, dosyaları hazır.',
  listLabel: 'Parçalar', versionsLabel: 'Sürümler', version: 'v{n}', versionSent: 'v{n}, atölyeye gönderildi',
  processSheet: 'Sac', processCnc: 'CNC', processPrinting: '3B baskı', processNone: 'Süreç seçilmedi',
  statusReady: 'Hazır', statusOpen: '{n} açık madde', statusSent: 'Atölyeye gönderildi',
  updated: 'güncelleme {when}',
  // The model.
  viewerLabel: '{name} 3B görünümü', viewerHint: 'Sürükle: döndür · Tekerlek: yaklaş', viewerLoading: '3B model yükleniyor',
  viewerFailed: '3B model gösterilemedi', noModel: 'Bu sürüm için 3B model yüklenmemiş', imageAlt: '{name} görünümü',
  holes: '{count} × Ø{diameter}', bends: '{n} büküm', flat: 'açınım {size} mm',
  // The files.
  files: 'Dosyalar', noFiles: 'Bu sürüm için dosya yüklenmemiş.',
  fileStep: 'STEP', fileStepHint: 'CAD programları açar', fileGlb: '3B model', fileGlbHint: 'GLB',
  fileImage: 'Görünüm', fileImageHint: 'PNG', fileDrawing: 'Teknik resim', fileDrawingHint: 'PDF',
  fileFlat: 'Açınım', fileFlatHint: 'DXF, lazer için', fileSource: 'Kaynak',
  // The record.
  request: 'İstek', noRequest: 'İstek metni kaydedilmemiş.', changes: 'v{from} → v{to}',
  openItems: 'Açık maddeler', openItemsHelp: 'Açık madde varken bu sürüm atölyeye gönderilemez.',
  openDimensionFailed: '{code} {what}: istenen {wanted}, ölçülen {measured}',
  openDimensionUnchecked: '{code} {what}: bakılmadı', openDimensionManual: '{code} {what}: bir kişi kontrol edecek',
  openNoTable: 'Ölçü tablosu yok: istekteki ölçüler kontrol edilmedi.',
  openWorkshopFailed: 'Atölye: {rule}', openWorkshopUnchecked: 'Atölye: {rule} (bakılmadı)',
  openWorkshopNotChecked: 'Parça atölyeyle karşılaştırılmadı.',
  measuredAndLimit: 'ölçülen {value} · sınır {limit}', measuredOnly: 'ölçülen {value}', limitOnly: 'sınır {limit}',
  dimensions: 'Ölçü kontrolü', dimensionsPassed: '{passed} / {total} geçti', noTable: 'Tablo yok',
  colCode: 'Kod', colWhat: 'Ölçü', colWanted: 'İstenen', colMeasured: 'Ölçülen', colResult: 'Sonuç',
  manual: 'elle kontrol',
  passed: 'Geçti', failed: 'Kaldı', unchecked: 'Bakılmadı', warning: 'Uyarı',
  workshop: 'Atölye kontrolü', workshopPassed: 'Üretilebilir', workshopFailed: 'Üretilemez', workshopUnchecked: 'Karar yok',
  workshopWarning: 'Uyarı var', workshopSource: 'Kaynak: {source}', workshopPrevious: 'Önceki kontrol: {result}',
  assumptions: 'Varsayımlar',
  // The work order.
  workOrder: 'İş emri', orderNumber: 'İş emri no', orderQuantity: 'Adet', orderDue: 'Termin', orderSent: 'Gönderim',
  orderManual: 'Elle kontrol', orderNote: 'Not',
  send: 'Atölyeye gönder', sendTitle: 'Atölyeye gönder', quantity: 'Adet', dueDate: 'Termin (isteğe bağlı)',
  note: 'Not (isteğe bağlı)', confirmedBy: 'Elle kontrolleri yapan kişi',
  confirmedByHint: 'Yalnızca elle yapılan kontrolleri kapatır: {codes}.',
  sendBlocked: 'Kalan ya da bakılmamış maddeler kapanmadan gönderilemez.',
  sendOldVersion: 'Yalnızca son sürüm gönderilir.',
  quantityInvalid: 'Adet 1 ile 1.000.000 arasında bir tam sayı olmalı.', confirmedByMissing: 'Kontrolü yapan kişinin adını yazın.',
  sent: '{number} atölyeye gönderildi.', refusedOpen: 'Gönderilmedi: {n} açık madde var.', refusedSent: 'Bu sürüm zaten gönderilmiş.',
  // When there is nothing.
  emptyTitle: 'Henüz tasarım yok',
  emptyBody: 'Parçaları, kendi CAD motoruyla çalışan bir ajan kaydeder: parçayı kurar, ölçer, atölyeyle karşılaştırır ve dosyalarını buraya yükler.',
  emptyAction: 'Ajan bağla',
};

const en: typeof tr = {
  title: 'Design',
  description: 'Parts described in words: measured, compared with the workshop, their files ready.',
  listLabel: 'Parts', versionsLabel: 'Versions', version: 'v{n}', versionSent: 'v{n}, sent to the workshop',
  processSheet: 'Sheet metal', processCnc: 'CNC', processPrinting: '3D printing', processNone: 'No process chosen',
  statusReady: 'Ready', statusOpen: '{n} open items', statusSent: 'Sent to the workshop',
  updated: 'updated {when}',
  viewerLabel: '3D view of {name}', viewerHint: 'Drag: rotate · Wheel: zoom', viewerLoading: 'Loading the 3D model',
  viewerFailed: 'The 3D model could not be shown', noModel: 'No 3D model was uploaded for this version', imageAlt: 'View of {name}',
  holes: '{count} × Ø{diameter}', bends: '{n} bends', flat: 'flat pattern {size} mm',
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
  sent: '{number} was sent to the workshop.', refusedOpen: 'Not sent: {n} open items.', refusedSent: 'This version was already sent.',
  emptyTitle: 'No designs yet',
  emptyBody: 'Parts are recorded by an agent with a CAD engine of its own: it builds the part, measures it, compares it with the workshop and uploads its files here.',
  emptyAction: 'Connect an agent',
};

export type DesignCopyKey = keyof typeof tr;
export type DesignCopy = ((key: DesignCopyKey, vars?: Record<string, string | number>) => string) & { language: string };

export function useDesignCopy(): DesignCopy {
  const { i18n } = useTranslation();
  const language = i18n.resolvedLanguage ?? i18n.language;
  const table = language.startsWith('tr') ? tr : en;
  const copy = ((key: DesignCopyKey, vars: Record<string, string | number> = {}) =>
    table[key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''))) as DesignCopy;
  copy.language = language;
  return copy;
}

/** Both tables, for the parity test. */
export const DESIGN_COPY = { tr, en };
