use super::Reason;
use crate::{archive::local_offset_for_system, mediatags::CaptureDate};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn civil_from_unix(seconds: i64, offset: i32) -> (i64, i64, i64) {
    let days = (i128::from(seconds) + i128::from(offset)).div_euclid(86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year_of_era = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day_of_month)
}

pub(super) fn modified(time: Option<SystemTime>) -> Option<String> {
    let time = time?;
    let seconds = i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let (year, month, day) = civil_from_unix(seconds, local_offset_for_system(time));
    (1..=9999)
        .contains(&year)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

pub(super) fn capture(value: CaptureDate, now: SystemTime) -> Result<String, Reason> {
    let value = match value {
        CaptureDate::Found(value) => value,
        CaptureDate::Missing => return Err(Reason::DateMissing),
        CaptureDate::Invalid => return Err(Reason::DateInvalid),
        CaptureDate::Unreadable => return Err(Reason::DateUnreadable),
    };
    if value.len() != 19
        || !value.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 | 13 | 16 => byte == b':',
            10 => byte == b' ',
            _ => byte.is_ascii_digit(),
        })
    {
        return Err(Reason::DateInvalid);
    }
    let year: u16 = value[..4].parse().unwrap();
    let month = value[5..7].parse().unwrap();
    let day = value[8..10].parse::<u8>().unwrap();
    let hour = value[11..13].parse::<u8>().unwrap();
    let minute = value[14..16].parse::<u8>().unwrap();
    let second = value[17..].parse::<u8>().unwrap();
    if year == 0
        || !(1..=super::rules::days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return Err(Reason::DateInvalid);
    }
    let current_year = civil_from_unix(
        now.duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_secs() as i64),
        local_offset_for_system(now),
    )
    .0;
    if i64::from(year) < 1990 || i64::from(year) > current_year + 1 {
        return Err(Reason::DateImplausible);
    }
    Ok(format!(
        "{}-{}-{}",
        &value[..4],
        &value[5..7],
        &value[8..10]
    ))
}
