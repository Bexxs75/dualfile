//! Local file sorting uses a read-only plan and an explicitly selected subset.
mod date;
mod journal;
pub use journal::{discard_interrupted_move, interrupted_moves, InterruptedMove};
mod plan;
mod rules;
mod run;
pub(crate) mod transfer;
pub(crate) use plan::Review;
pub(crate) use run::{entry_mount_id, mount_id, ReviewedMove};

pub use plan::{
    plan, Outcome, PlanError, SortPlan, SortRequest, SortRow, SortSkipped, Truncated,
    PLAN_ROW_LIMIT,
};
pub use rules::{DateSource, SortRule, SortSettings, SortWhen, MAX_SORT_RULES};
pub use run::{run, select, writable_directory, SortReport};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    NoRule,
    DateMissing,
    DateInvalid,
    DateImplausible,
    DateUnreadable,
    ModifiedMissing,
    ExtMissing,
    TemplateInvalid,
    TypeAmbiguous,
    AlreadyInPlace,
    TargetExists,
    DuplicateTarget,
    TargetSymlink,
    TargetNotFolder,
    TargetNameInvalid,
    TargetUnverified,
    DifferentDrive,
    ProtectedObject,
    SourceReadOnly,
    NoSpace,
    VerificationFailed,
    SourceRetained,
    JournalFailed,
    Cancelled,
    Excluded,
    IgnoreUnverified,
    SourceChanged,
    SourceMissing,
    RolledBack,
    RollbackFailed,
    MoveFailed,
    CleanupFailed,
    UnsupportedPlace,
}

#[cfg(test)]
mod tests;
