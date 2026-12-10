use crate::{
    exclude::check_pattern,
    filekind::FileKind,
    names::{validate_name_for, NameProfile},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const MAX_SORT_RULES: usize = 30;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const MAX_SIZE: u64 = 1 << 53;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DateSource {
    Exif,
    Modified,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SortRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub when: SortWhen,
    pub date: DateSource,
    pub target: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SortWhen {
    pub extensions: Vec<String>,
    pub name_pattern: Option<String>,
    pub ignore_case: bool,
    pub kinds: Vec<String>,
    pub size_min: Option<u64>,
    pub size_max: Option<u64>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SortSettings {
    pub rules: Vec<SortRule>,
}

impl SortSettings {
    pub fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        self.rules.len() <= MAX_SORT_RULES
            && self
                .rules
                .iter()
                .all(|rule| rule.valid() && ids.insert(&rule.id))
            && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= MAX_SETTINGS_BYTES)
    }

    /// Retain the first valid rule for each ID, in the original order.
    pub fn repair(value: Value) -> (Self, bool) {
        let mut settings = Self::default();
        let Some(object) = value.as_object() else {
            return (settings, true);
        };
        let Some(rules) = object.get("rules").and_then(Value::as_array) else {
            return (settings, true);
        };
        let mut changed = object.len() != 1
            || serde_json::to_vec(&value).is_ok_and(|bytes| bytes.len() > MAX_SETTINGS_BYTES);
        for value in rules {
            if settings.rules.len() == MAX_SORT_RULES {
                changed = true;
                break;
            }
            let Ok(rule) = serde_json::from_value::<SortRule>(value.clone()) else {
                changed = true;
                continue;
            };
            settings.rules.push(rule);
            if !settings.valid() {
                settings.rules.pop();
                changed = true;
            }
        }
        (settings, changed)
    }
}

impl SortRule {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 128
            && !self.name.is_empty()
            && self.name.chars().count() <= 60
            && !self.name.contains('\0')
            && self.when.valid()
            && valid_template(&self.target)
    }
}

impl SortWhen {
    fn valid(&self) -> bool {
        let has_condition = !self.extensions.is_empty()
            || self.name_pattern.is_some()
            || !self.kinds.is_empty()
            || self.size_min.is_some()
            || self.size_max.is_some()
            || self.date_from.is_some()
            || self.date_to.is_some();
        has_condition
            && self.extensions.len() <= 20
            && self.extensions.iter().all(|ext| {
                !ext.is_empty()
                    && ext.chars().count() <= 16
                    && !ext.contains([',', '.', '/', '\\', '\0'])
                    && !ext.contains(char::is_whitespace)
            })
            && self
                .name_pattern
                .as_deref()
                .is_none_or(|pattern| check_pattern(pattern, true).is_none())
            && self.kinds.len() <= 10
            && self
                .kinds
                .iter()
                .all(|id| FileKind::from_id(id).is_some_and(|kind| kind != FileKind::Other))
            && self
                .size_min
                .is_none_or(|min| min <= self.size_max.unwrap_or(MAX_SIZE))
            && self.size_max.is_none_or(|max| max <= MAX_SIZE)
            && self.date_from.as_deref().is_none_or(valid_date)
            && self.date_to.as_deref().is_none_or(valid_date)
            && self
                .date_from
                .as_ref()
                .zip(self.date_to.as_ref())
                .is_none_or(|(from, to)| from <= to)
    }
}

fn valid_template(template: &str) -> bool {
    if template.len() > 200 {
        return false;
    }
    let example = template
        .replace("{YYYY}", "2000")
        .replace("{MM}", "01")
        .replace("{DD}", "01")
        .replace("{ext}", "jpg");
    let mut segments = example.split('/');
    segments.clone().count() <= 4
        && segments.all(|part| {
            !part.contains(['\\', '\0']) && validate_name_for(part, NameProfile::Standard).is_ok()
        })
}

fn valid_date(date: &str) -> bool {
    let [y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = date.as_bytes() else {
        return false;
    };
    if ![y1, y2, y3, y4, m1, m2, d1, d2]
        .into_iter()
        .all(u8::is_ascii_digit)
    {
        return false;
    }
    let year = date[..4].parse::<u16>().unwrap();
    let month = date[5..7].parse::<u8>().unwrap();
    let day = date[8..].parse::<u8>().unwrap();
    (1970..=2100).contains(&year) && (1..=days_in_month(year, month)).contains(&day)
}

pub(super) fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}
