use dualfile_core::exclude::{
    BuiltinOverride, ExclusionRule, ExclusionScope, ExclusionSettings, ExclusionTally, GlobIssue,
    RuleKind, SkippedProject, Strength, Target,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExclusionSettingsDto {
    pub rules: Vec<RuleDto>,
    pub builtin: Vec<BuiltinOverride>,
    pub use_gitignore: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDto {
    id: String,
    enabled: bool,
    scope: ExclusionScope,
    #[serde(with = "IpcRuleKind")]
    kind: RuleKind,
    note: String,
}

#[derive(Deserialize, Serialize)]
#[serde(
    remote = "RuleKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum IpcRuleKind {
    Glob {
        pattern: String,
        target: Target,
        ignore_case: bool,
    },
    Marker {
        names: Vec<String>,
        strength: Strength,
        label: String,
    },
}

impl From<ExclusionSettings> for ExclusionSettingsDto {
    fn from(value: ExclusionSettings) -> Self {
        Self {
            rules: value
                .rules
                .into_iter()
                .map(
                    |ExclusionRule {
                         id,
                         enabled,
                         scope,
                         kind,
                         note,
                     }| RuleDto {
                        id,
                        enabled,
                        scope,
                        kind,
                        note,
                    },
                )
                .collect(),
            builtin: value.builtin,
            use_gitignore: value.use_gitignore,
        }
    }
}

impl From<ExclusionSettingsDto> for ExclusionSettings {
    fn from(value: ExclusionSettingsDto) -> Self {
        Self {
            rules: value
                .rules
                .into_iter()
                .map(
                    |RuleDto {
                         id,
                         enabled,
                         scope,
                         kind,
                         note,
                     }| ExclusionRule {
                        id,
                        enabled,
                        scope,
                        kind,
                        note,
                    },
                )
                .collect(),
            builtin: value.builtin,
            use_gitignore: value.use_gitignore,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PatternKind {
    Glob,
    Marker,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExclusionStatusDto {
    pub rules_active: u32,
    pub rules_invalid: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExclusionSummaryDto {
    pub rules_active: u32,
    pub rules_invalid: u32,
    pub skipped: u64,
    pub gitignore: bool,
    pub gitignore_truncated: bool,
    pub gitignore_local_only: bool,
    pub by_rule: Vec<RuleCount>,
    pub projects: Vec<Project>,
    pub projects_more: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuleCount {
    id: String,
    count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    path: String,
    rule_id: String,
    strength: Strength,
    #[serde(skip_serializing_if = "Option::is_none")]
    relative: Option<String>,
}

impl From<&ExclusionTally> for ExclusionSummaryDto {
    fn from(tally: &ExclusionTally) -> Self {
        let mut by_rule: Vec<_> = tally.by_rule.iter().collect();
        by_rule.sort_by(|(left_id, left), (right_id, right)| {
            right.cmp(left).then(left_id.cmp(right_id))
        });
        Self {
            rules_active: tally.rules_active,
            rules_invalid: tally.rules_invalid,
            skipped: tally.skipped,
            gitignore: tally.gitignore,
            gitignore_truncated: tally.gitignore_truncated,
            gitignore_local_only: tally.gitignore_local_only,
            by_rule: by_rule
                .into_iter()
                .take(50)
                .map(|(id, count)| RuleCount {
                    id: id.clone(),
                    count: *count,
                })
                .collect(),
            projects: tally
                .projects
                .iter()
                .map(
                    |SkippedProject {
                         path,
                         rule_id,
                         strength,
                         relative,
                     }| Project {
                        path: path.clone(),
                        rule_id: rule_id.clone(),
                        strength: *strength,
                        relative: relative.clone(),
                    },
                )
                .collect(),
            projects_more: tally.projects_more,
        }
    }
}

pub fn check(pattern: &str, kind: PatternKind) -> Option<GlobIssue> {
    use dualfile_core::exclude::check_pattern;
    if matches!(kind, PatternKind::Glob) {
        return check_pattern(pattern, false);
    }
    if pattern.len() > crate::validate::MAX_PATH_BYTES {
        return Some(GlobIssue::TooLong);
    }
    if pattern.split('\n').take(9).count() > 8 {
        return Some(GlobIssue::TooMany);
    }
    pattern
        .split('\n')
        .find_map(|name| check_pattern(name, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dualfile_core::exclude::{Hit, HitKind};

    #[test]
    fn exclusion_summary_limits_projects_and_rule_counts() {
        let mut tally = ExclusionTally::default();
        for index in 0..203 {
            tally.record(
                Hit {
                    rule_id: "builtin.git",
                    kind: HitKind::Marker,
                    strength: Some(Strength::Strong),
                    label: "Git",
                },
                format!("/project-{index}"),
            );
        }
        for index in 0..60 {
            tally.by_rule.insert(format!("rule-{index}"), index);
        }
        let dto = ExclusionSummaryDto::from(&tally);
        assert_eq!(dto.projects.len(), 200);
        assert_eq!(dto.projects_more, 3);
        assert_eq!(dto.skipped, 203);
        assert_eq!(dto.by_rule.len(), 50);
        assert_eq!(dto.by_rule[0].id, "builtin.git");
        assert_eq!(dto.by_rule[0].count, 203);
        assert!(dto
            .by_rule
            .windows(2)
            .all(|pair| pair[0].count >= pair[1].count));
    }

    #[test]
    fn pattern_command_returns_only_fixed_codes() {
        assert_eq!(check("a/b", PatternKind::Marker), Some(GlobIssue::Slash));
        assert_eq!(
            check(&["a"; 9].join("\n"), PatternKind::Marker),
            Some(GlobIssue::TooMany)
        );
        assert_eq!(check(".git\n*.uproject", PatternKind::Marker), None);
        assert_eq!(check("[bad", PatternKind::Glob), Some(GlobIssue::BadClass));
        assert_eq!(check("**/*.tmp", PatternKind::Glob), None);
    }
}
