use std::fs;
use std::path::PathBuf;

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
}

pub struct Store {
    pub dir: PathBuf,
    path: PathBuf,
    pub data: StoreData,
}

impl Store {
    pub fn load() -> Self {
        let dir = ProjectDirs::from("dev", "yuanbowei", "DeskReminder")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("reminders.json");
        let data = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<StoreData>(&text) {
                Ok(data) => data,
                Err(_) => {
                    let _ = fs::rename(&path, dir.join("reminders.json.bak"));
                    StoreData::default()
                }
            },
            Err(_) => StoreData::default(),
        };
        Self { dir, path, data }
    }

    pub fn save(&self) {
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
