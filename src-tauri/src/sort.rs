use crate::{
    compare::{MAX_PAGE, PLAN_PREVIEW},
    convert::{millis, token_text, vpath_text},
};
use dualfile_core::sort::{Outcome, Reason, SortPlan, SortRow, SortSkipped, Truncated};
use serde::Serialize;
use std::{collections::VecDeque, sync::Mutex};

const MAX_SORT_PLANS: usize = 8;

#[derive(Default)]
pub struct SortPlanStore(Mutex<VecDeque<SortPlan>>);

impl SortPlanStore {
    pub fn insert(&self, plan: SortPlan) {
        let mut plans = self.0.lock().unwrap_or_else(|error| error.into_inner());
        plans.push_back(plan);
        if plans.len() > MAX_SORT_PLANS {
            plans.pop_front();
        }
    }

    pub fn page(&self, token: &str, offset: usize, limit: usize) -> Option<SortPlanPageDto> {
        let plans = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let plan = plans
            .iter()
            .find(|plan| token_text(plan.token.into()) == token)?;
        Some(SortPlanPageDto {
            rows: plan
                .rows
                .iter()
                .skip(offset)
                .take(limit.clamp(1, MAX_PAGE))
                .map(row_dto)
                .collect(),
        })
    }

    pub fn take_checked(
        &self,
        token: &str,
        names: &[String],
    ) -> dualfile_core::Result<Option<SortPlan>> {
        let mut plans = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let Some(index) = plans
            .iter()
            .position(|plan| token_text(plan.token.into()) == token)
        else {
            return Ok(None);
        };
        dualfile_core::sort::select(&plans[index], names)?;
        Ok(plans.remove(index))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortPlanDto {
    free_bytes: Option<u64>,
    token: String,
    source: String,
    target_root: String,
    resolved_source: String,
    resolved_target_root: String,
    total: usize,
    truncated: Option<Truncated>,
    counts: SortCounts,
    skipped: SortSkipped,
    notes: Vec<SortNoteDto>,
    ignore_unverified: bool,
    rows: Vec<SortRowDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SortNoteDto {
    rule_name: String,
    reason: &'static str,
}

#[derive(Default, Serialize)]
struct SortCounts {
    #[serde(rename = "move")]
    moves: usize,
    unassigned: usize,
    blocked: usize,
}

#[derive(Serialize)]
pub struct SortPlanPageDto {
    rows: Vec<SortRowDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SortRowDto {
    cross_drive: bool,
    symlink: bool,
    name: String,
    size: u64,
    modified: Option<i64>,
    outcome: &'static str,
    rule_id: Option<String>,
    rule_name: Option<String>,
    target_dir: Option<String>,
    target_dir_exists: Option<bool>,
    reason: Option<Reason>,
    date_text: Option<String>,
    preview_allowed: bool,
}

fn row_dto(row: &SortRow) -> SortRowDto {
    let (outcome, reason) = match row.outcome {
        Outcome::Move => ("move", None),
        Outcome::Unassigned(reason) => ("unassigned", Some(reason)),
        Outcome::Blocked(reason) => ("blocked", Some(reason)),
    };
    SortRowDto {
        cross_drive: row.cross_drive,
        symlink: row.symlink,
        name: row.name.clone(),
        size: row.size,
        modified: row.modified.map(millis),
        outcome,
        rule_id: row.rule.as_ref().map(|rule| rule.0.clone()),
        rule_name: row.rule.as_ref().map(|rule| rule.1.clone()),
        target_dir: row.target_dir.clone(),
        target_dir_exists: row.target_dir.as_ref().map(|_| row.target_dir_exists),
        reason,
        date_text: row.date_text.clone(),
        preview_allowed: row.preview_allowed,
    }
}

pub fn plan_dto(plan: &SortPlan) -> SortPlanDto {
    let mut counts = SortCounts::default();
    for row in &plan.rows {
        match row.outcome {
            Outcome::Move => counts.moves += 1,
            Outcome::Unassigned(_) => counts.unassigned += 1,
            Outcome::Blocked(_) => counts.blocked += 1,
        }
    }
    SortPlanDto {
        free_bytes: plan.free_bytes,
        token: token_text(plan.token.into()),
        source: vpath_text(&plan.source_dir),
        target_root: vpath_text(&plan.target_root),
        resolved_source: vpath_text(&plan.resolved_source),
        resolved_target_root: vpath_text(&plan.resolved_target),
        total: plan.rows.len(),
        truncated: plan.truncated,
        counts,
        skipped: plan.skipped.clone(),
        notes: plan
            .notes
            .iter()
            .map(|name| SortNoteDto {
                rule_name: name.clone(),
                reason: "invalidRule",
            })
            .collect(),
        ignore_unverified: plan.ignore_unverified,
        rows: plan.rows.iter().take(PLAN_PREVIEW).map(row_dto).collect(),
    }
}

/// Serialize nested settings with IPC naming while preserving snake_case on disk.
pub mod settings_dto {
    use dualfile_core::sort::{DateSource, SortRule, SortSettings, SortWhen};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Settings {
        rules: Vec<Rule>,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Rule {
        id: String,
        enabled: bool,
        name: String,
        when: When,
        date: DateSource,
        target: String,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct When {
        extensions: Vec<String>,
        name_pattern: Option<String>,
        ignore_case: bool,
        kinds: Vec<String>,
        size_min: Option<u64>,
        size_max: Option<u64>,
        date_from: Option<String>,
        date_to: Option<String>,
    }

    pub fn serialize<S: Serializer>(
        settings: &SortSettings,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Settings {
            rules: settings
                .rules
                .iter()
                .map(|rule| Rule {
                    id: rule.id.clone(),
                    enabled: rule.enabled,
                    name: rule.name.clone(),
                    date: rule.date,
                    target: rule.target.clone(),
                    when: When {
                        extensions: rule.when.extensions.clone(),
                        name_pattern: rule.when.name_pattern.clone(),
                        ignore_case: rule.when.ignore_case,
                        kinds: rule.when.kinds.clone(),
                        size_min: rule.when.size_min,
                        size_max: rule.when.size_max,
                        date_from: rule.when.date_from.clone(),
                        date_to: rule.when.date_to.clone(),
                    },
                })
                .collect(),
        }
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<SortSettings, D::Error> {
        let settings = Settings::deserialize(deserializer)?;
        Ok(SortSettings {
            rules: settings
                .rules
                .into_iter()
                .map(|rule| SortRule {
                    id: rule.id,
                    enabled: rule.enabled,
                    name: rule.name,
                    date: rule.date,
                    target: rule.target,
                    when: SortWhen {
                        extensions: rule.when.extensions,
                        name_pattern: rule.when.name_pattern,
                        ignore_case: rule.when.ignore_case,
                        kinds: rule.when.kinds,
                        size_min: rule.when.size_min,
                        size_max: rule.when.size_max,
                        date_from: rule.when.date_from,
                        date_to: rule.when.date_to,
                    },
                })
                .collect(),
        })
    }
}
