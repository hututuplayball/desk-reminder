use std::fs;
use std::path::PathBuf;

use chrono::Local;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::model::{Reminder, Repeat};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_snooze")]
    pub snooze_minutes: u32,
    #[serde(default)]
    pub start_minimized: bool,
}

fn default_snooze() -> u32 {
    5
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            snooze_minutes: default_snooze(),
            start_minimized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoreData {
    #[serde(default)]
    pub reminders: Vec<Reminder>,
    #[serde(default)]
    pub settings: Settings,
    // 被静音的提醒 ID 到静音当天日期（YYYY-MM-DD），跨天后自动失效
    #[serde(default)]
    pub muted_today: MutedMap,
}

pub type MutedMap = std::collections::BTreeMap<String, String>;

pub fn date_to_key(date: chrono::NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn key_to_date(key: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(key, "%Y-%m-%d").ok()
}

pub struct Store {
    pub dir: PathBuf,
    path: PathBuf,
    pub data: StoreData,
    // 启动时数据文件有问题，需要在界面上告知用户
    pub warning: Option<String>,
}

fn parse(path: &std::path::Path) -> Option<StoreData> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str::<StoreData>(&text) {
        Ok(data) => Some(data),
        Err(_) => None,
    }
}

impl Store {
    pub fn load() -> Self {
        let dir = ProjectDirs::from("dev", "yuanbowei", "DeskReminder")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("reminders.json");
        let backup = dir.join("reminders.json.bak");

        let mut warning = None;
        let data = if path.exists() {
            match parse(&path) {
                Some(data) => data,
                None => {
                    // 主文件坏了：先保住现场，再尝试从备份恢复
                    let stamp = Local::now().format("%Y%m%d-%H%M%S");
                    let _ = fs::rename(&path, dir.join(format!("reminders.json.corrupt-{stamp}")));
                    match parse(&backup) {
                        Some(data) => {
                            warning = Some("数据文件损坏，已从备份恢复，请检查提醒是否完整".into());
                            data
                        }
                        None => {
                            warning = Some("数据文件损坏且没有可用备份，已重置为空列表".into());
                            StoreData::default()
                        }
                    }
                }
            }
        } else {
            StoreData::default()
        };
        Self { dir, path, data, warning }
    }

    pub fn save(&self) {
        // 写入前先把当前有效文件留一份，损坏时才有东西可恢复
        if let Ok(text) = fs::read_to_string(&self.path) {
            if serde_json::from_str::<StoreData>(&text).is_ok() {
                let _ = fs::write(self.path.with_extension("json.bak"), text);
            }
        }
        let Ok(json) = serde_json::to_string_pretty(&self.data) else {
            return;
        };
        let tmp = self.path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &self.path);
        }
    }

    pub fn sanitize(&mut self) {
        for reminder in &mut self.data.reminders {
            if matches!(reminder.repeat, Repeat::Once { .. }) && reminder.last_fired.is_some() {
                reminder.enabled = false;
            }
        }
    }
}
