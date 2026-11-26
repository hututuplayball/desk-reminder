use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub repeat: Repeat,
    pub enabled: bool,
    #[serde(default)]
    pub last_fired: Option<DateTime<Local>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Repeat {
    Once {
        at: DateTime<Local>,
    },
    Daily {
        hour: u32,
        minute: u32,
    },
    Weekly {
        days: u8,
        hour: u32,
        minute: u32,
    },
    Monthly {
        day: u32,
        hour: u32,
        minute: u32,
    },
    Interval {
        every_minutes: u32,
        start_minute: u32,
        end_minute: u32,
        days: u8,
    },
}

impl Reminder {
    pub fn new(title: String, repeat: Repeat) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            repeat,
            enabled: true,
            last_fired: None,
        }
    }
}

pub const ALL_DAYS: u8 = 0b111_1111;
pub const WORKDAYS: u8 = 0b001_1111;

pub fn day_bit(weekday: chrono::Weekday) -> u8 {
    1 << weekday.num_days_from_monday()
}

pub fn weekday_from_index(index: usize) -> u8 {
    1 << index
}

pub fn weekdays_label(days: u8) -> String {
    if days & ALL_DAYS == ALL_DAYS {
        return "每天".into();
    }
    if days & ALL_DAYS == WORKDAYS {
        return "工作日".into();
    }
    const NAMES: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    let mut parts = Vec::new();
    for (i, name) in NAMES.iter().enumerate() {
        if days & weekday_from_index(i) != 0 {
            parts.push(*name);
        }
    }
    if parts.is_empty() {
        "未选择".into()
    } else {
        parts.join("、")
    }
}
