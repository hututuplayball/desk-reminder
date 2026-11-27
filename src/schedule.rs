use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, TimeZone};

use crate::model::{day_bit, weekdays_label, Repeat, Reminder, ALL_DAYS};

fn at_hm(date: NaiveDate, hour: u32, minute: u32) -> Option<DateTime<Local>> {
    let naive = date.and_hms_opt(hour, minute, 0)?;
    Local.from_local_datetime(&naive).earliest()
}

fn at_minute(date: NaiveDate, minute_of_day: u32) -> Option<DateTime<Local>> {
    at_hm(date, minute_of_day / 60, minute_of_day % 60)
}

fn hhmm(minute_of_day: u32) -> String {
    format!("{:02}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

fn latest_weekly_occurrence(
    now: DateTime<Local>,
    days: u8,
    hour: u32,
    minute: u32,
) -> Option<DateTime<Local>> {
    for back in 0..=7u64 {
        let date = now.date_naive().checked_sub_days(Days::new(back))?;
        if days & day_bit(date.weekday()) == 0 {
            continue;
        }
        let Some(candidate) = at_hm(date, hour, minute) else {
            continue;
        };
        if back == 0 && candidate > now {
            continue;
        }
        return Some(candidate);
    }
    None
}

pub fn should_fire(reminder: &Reminder, now: DateTime<Local>) -> bool {
    if !reminder.enabled {
        return false;
    }
    match &reminder.repeat {
        Repeat::Once { at } => reminder.last_fired.is_none() && now >= *at,
        Repeat::Daily { hour, minute } => {
            let Some(candidate) = at_hm(now.date_naive(), *hour, *minute) else {
                return false;
            };
            now >= candidate && reminder.last_fired.map_or(true, |lf| lf < candidate)
        }
        Repeat::Weekly { days, hour, minute } => {
            let Some(candidate) = latest_weekly_occurrence(now, *days, *hour, *minute) else {
                return false;
            };
            now >= candidate && reminder.last_fired.map_or(true, |lf| lf < candidate)
        }
        Repeat::Monthly { day, hour, minute } => {
            if now.day() != *day {
                return false;
            }
            let Some(candidate) = at_hm(now.date_naive(), *hour, *minute) else {
                return false;
            };
            now >= candidate && reminder.last_fired.map_or(true, |lf| lf < candidate)
        }
        Repeat::Interval {
            every_minutes,
            start_minute,
            end_minute,
            days,
        } => {
            if *every_minutes == 0 || start_minute >= end_minute {
                return false;
            }
            let date = now.date_naive();
            if *days & day_bit(date.weekday()) == 0 {
                return false;
            }
            let (Some(start), Some(end)) =
                (at_minute(date, *start_minute), at_minute(date, *end_minute))
            else {
                return false;
            };
            if now < start || now >= end {
                return false;
            }
            let every = *every_minutes as i64;
            let elapsed = now.signed_duration_since(start).num_minutes();
            if elapsed < every {
                return false;
            }
            let candidate = start + chrono::Duration::minutes((elapsed / every) * every);
            reminder.last_fired.map_or(true, |lf| lf < candidate)
        }
    }
}

pub fn next_fire(reminder: &Reminder, now: DateTime<Local>) -> Option<DateTime<Local>> {
    if !reminder.enabled {
        return None;
    }
    match &reminder.repeat {
        Repeat::Once { at } => {
            if reminder.last_fired.is_some() {
                None
            } else {
                Some(*at)
            }
        }
        Repeat::Daily { hour, minute } => {
            let today = at_hm(now.date_naive(), *hour, *minute)?;
            if today > now {
                return Some(today);
            }
            if reminder.last_fired.map_or(true, |lf| lf < today) {
                return Some(today);
            }
            at_hm(now.date_naive().checked_add_days(Days::new(1))?, *hour, *minute)
        }
        Repeat::Weekly { days, hour, minute } => {
            for forward in 0..=7u64 {
                let date = now.date_naive().checked_add_days(Days::new(forward))?;
                if *days & day_bit(date.weekday()) == 0 {
                    continue;
                }
                let Some(candidate) = at_hm(date, *hour, *minute) else {
                    continue;
                };
                if candidate > now {
                    return Some(candidate);
                }
                if reminder.last_fired.map_or(true, |lf| lf < candidate) {
                    return Some(candidate);
                }
            }
            None
        }
        Repeat::Monthly { day, hour, minute } => {
            for forward in 0..=12u32 {
                let Some(month) = now
                    .date_naive()
                    .checked_add_months(Months::new(forward))
                else {
                    continue;
                };
                let Some(date) = month.with_day(*day) else {
                    continue;
                };
                let Some(candidate) = at_hm(date, *hour, *minute) else {
                    continue;
                };
                if candidate > now || reminder.last_fired.map_or(true, |lf| lf < candidate) {
                    return Some(candidate);
                }
            }
            None
        }
        Repeat::Interval {
            every_minutes,
            start_minute,
            end_minute,
            days,
        } => {
            if *every_minutes == 0 || start_minute >= end_minute {
                return None;
            }
            let every = *every_minutes as i64;
            for forward in 0..=7u64 {
                let date = now.date_naive().checked_add_days(Days::new(forward))?;
                if *days & day_bit(date.weekday()) == 0 {
                    continue;
                }
                let (Some(start), Some(end)) =
                    (at_minute(date, *start_minute), at_minute(date, *end_minute))
                else {
                    continue;
                };
                let first = start + chrono::Duration::minutes(every);
                if first >= end {
                    continue;
                }
                if forward > 0 || now < first {
                    return Some(first);
                }
                if now >= end {
                    continue;
                }
                let elapsed = now.signed_duration_since(start).num_minutes();
                let next = start + chrono::Duration::minutes((elapsed / every + 1) * every);
                if next < end {
                    return Some(next);
                }
            }
            None
        }
    }
}

fn fmt_when(when: DateTime<Local>, now: DateTime<Local>) -> String {
    let day_diff = when
        .date_naive()
        .signed_duration_since(now.date_naive())
        .num_days();
    let day_part = match day_diff {
        0 => "今天".to_string(),
        1 => "明天".to_string(),
        -1 => "昨天".to_string(),
        2..=6 => {
            const NAMES: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
            NAMES[when.weekday().num_days_from_monday() as usize].to_string()
        }
        _ => when.format("%m-%d").to_string(),
    };
    format!("{} {}", day_part, when.format("%H:%M"))
}

pub fn time_label(reminder: &Reminder, now: DateTime<Local>) -> String {
    match &reminder.repeat {
        Repeat::Once { at } => fmt_when(*at, now),
        Repeat::Daily { hour, minute } => format!("每天 {:02}:{:02}", hour, minute),
        Repeat::Weekly { days, hour, minute } => {
            format!("{} {:02}:{:02}", weekdays_label(*days), hour, minute)
        }
        Repeat::Monthly { day, hour, minute } => {
            format!("每月 {} 号 {:02}:{:02}", day, hour, minute)
        }
        Repeat::Interval {
            every_minutes,
            start_minute,
            end_minute,
            days,
        } => {
            let mut label = format!(
                "每 {} 分钟 · {}–{}",
                every_minutes,
                hhmm(*start_minute),
                hhmm(*end_minute)
            );
            if *days & ALL_DAYS != ALL_DAYS {
                label.push_str(&format!(" · {}", weekdays_label(*days)));
            }
            label
        }
    }
}

pub fn meta_label(reminder: &Reminder, now: DateTime<Local>, paused: bool) -> String {
    if paused {
        return "已暂停".into();
    }
    if !reminder.enabled {
        return "已关闭".into();
    }
    match next_fire(reminder, now) {
        Some(next) => {
            let when = if next <= now {
                "现在".to_string()
            } else {
                fmt_when(next, now)
            };
            format!("下次 {}", when)
        }
        None => "已结束".into(),
    }
}

// 今天被静音的提醒：下一次从明天零点起算
pub fn next_fire_from_tomorrow(reminder: &Reminder, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let tomorrow = now
        .date_naive()
        .checked_add_days(Days::new(1))?
        .and_hms_opt(0, 0, 0)?;
    let start = Local.from_local_datetime(&tomorrow).earliest()?;
    next_fire(reminder, start)
}

pub fn muted_meta_label(reminder: &Reminder, now: DateTime<Local>) -> String {
    match next_fire_from_tomorrow(reminder, now) {
        Some(next) => format!("今天已静音 · 下次 {}", fmt_when(next, now)),
        None => "今天已静音".into(),
    }
}
