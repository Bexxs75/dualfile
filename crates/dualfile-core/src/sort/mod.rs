//! Local file sorting uses a read-only plan and an explicitly selected subset.
mod date;
mod plan;
mod rules;
mod run;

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
