//! Tenant-owned typed identities, shared with application ports through re-exports.
use jt_tenancy::define_id;
define_id!(ArmId);
define_id!(SlotId);
define_id!(PieceId);
define_id!(FileId);
define_id!(PublicationId);
define_id!(PublishAttemptId);
define_id!(MeasurementId);
define_id!(TrendSignalId);
define_id!(AdSetBindingId);
define_id!(BudgetMoveId);
define_id!(ReservationId);
define_id!(OlayId);
define_id!(MaterialId);
define_id!(ShootRequestId);
define_id!(PackageRequestId);
// The content studio (design 2026-11-29 "İçerik üretim stüdyosu"): a production's edit document
// (§4), a piece of work recorded at a node (§8.1), a generation model an agent declared (§9.2).
define_id!(EditId);
define_id!(StudioRunId);
define_id!(StudioModelId);
define_id!(IdeaId);
