use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::model::{Reminder, Repeat, ALL_DAYS, WORKDAYS};
use crate::schedule;
use crate::store::Store;
use crate::{AlertWindow, CalendarCell, MainWindow, ReminderRow, TrayIcon};

struct ActiveAlert {
    id: String,
}

// 记录哪条提醒在哪一天被「今天不再提醒」
type MuteMap = HashMap<String, chrono::NaiveDate>;

fn muted_to_store(map: &MuteMap) -> crate::store::MutedMap {
    map.iter()
        .map(|(id, day)| (id.clone(), crate::store::date_to_key(*day)))
        .collect()
}

fn muted_from_store(map: &crate::store::MutedMap) -> MuteMap {
    map.iter()
        .filter_map(|(id, key)| {
            crate::store::key_to_date(key).map(|day| (id.clone(), day))
        })
        .collect()
}

pub struct App {
    ui: MainWindow,
    alert: AlertWindow,
    tray: TrayIcon,
    store: Store,
    paused: bool,
    manage: bool,
    main_window_shown: bool,
    selected: HashSet<String>,
    search: String,
    calendar_month: (i32, u32),
    queue: VecDeque<(String, Option<DateTime<Local>>)>,
    active: Option<ActiveAlert>,
    snoozes: HashMap<String, DateTime<Local>>,
    muted_today: MuteMap,
    alert_drag_origin: slint::PhysicalPosition,
    alert_drag_cursor: (i32, i32),
    activation_flag: Arc<AtomicBool>,
    tick_timer: Timer,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let activation_flag = Arc::new(AtomicBool::new(false));
    crate::activation::listen(activation_flag.clone());

    let ui = MainWindow::new()?;
    let alert = AlertWindow::new()?;
    let tray = TrayIcon::new()?;

    let mut store = Store::load();
    store.sanitize();
    let startup_warning = store.warning.take();
    let today = Local::now().date_naive();
    let muted_today: MuteMap = muted_from_store(&store.data.muted_today)
        .into_iter()
        .filter(|(_, day)| *day == today)
        .collect();

    let app = Rc::new(RefCell::new(App {
        ui,
        alert,
        tray,
        store,
        paused: false,
        manage: false,
        main_window_shown: false,
        selected: HashSet::new(),
        search: String::new(),
        calendar_month: (0, 1),
        queue: VecDeque::new(),
        active: None,
        snoozes: HashMap::new(),
        muted_today,
        alert_drag_origin: slint::PhysicalPosition::new(0, 0),
        alert_drag_cursor: (0, 0),
        activation_flag,
        tick_timer: Timer::default(),
    }));

    setup(&app);

    {
        let app = app.borrow_mut();
        let autostart_on = crate::autostart::is_enabled();
        app.ui.set_settings_autostart(autostart_on);
        app.ui
            .set_settings_snooze(app.store.data.settings.snooze_minutes as i32);
        app.ui.set_app_version(env!("CARGO_PKG_VERSION").into());
        let icon = crate::icon::app_icon(64, false);
        app.ui.set_window_icon(icon.clone());
        app.alert.set_window_icon(icon);
        app.refresh_ui();
        if let Some(warning) = startup_warning {
            app.ui.set_banner(warning.into());
        }
        app.update_tray_label();
        app.tray.set_tray_image(crate::icon::tray_icon());
        app.tray.show()?;
    }

    {
        let weak = Rc::downgrade(&app);
        app.borrow_mut().tick_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(500),
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Ok(mut app) = app.try_borrow_mut() {
                        app.tick();
                    }
                }
            },
        );
    }

    let start_minimized = app.borrow().store.data.settings.start_minimized;
    if !start_minimized {
        app.borrow_mut().reveal_main();
    }

    slint::run_event_loop()?;
    Ok(())
}

fn with_app<F>(weak: Weak<RefCell<App>>, mut f: F) -> impl FnMut() + 'static
where
    F: FnMut(&mut App) + 'static,
{
    move || {
        if let Some(app) = weak.upgrade() {
            if let Ok(mut app) = app.try_borrow_mut() {
                f(&mut app);
            }
        }
    }
}

fn setup(app: &Rc<RefCell<App>>) {
    let weak = Rc::downgrade(app);
    let app_ref = app.borrow();

    let ui = &app_ref.ui;
    ui.on_add_requested({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.show_main();
                    app.start_new_reminder();
                }
            }
        }
    });
    ui.on_edit_requested({
        let weak = weak.clone();
        move |id: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.show_main();
                    app.edit_reminder(id.as_str());
                }
            }
        }
    });
    ui.on_delete_requested({
        let weak = weak.clone();
        move |id: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.delete_reminder(id.as_str());
                }
            }
        }
    });
    ui.on_toggle_requested({
        let weak = weak.clone();
        move |id: SharedString, enabled: bool| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.toggle_reminder(id.as_str(), enabled);
                }
            }
        }
    });
    ui.on_search_changed({
        let weak = weak.clone();
        move |text: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.set_search(text.as_str());
                }
            }
        }
    });
    ui.on_manage_toggled(with_app(weak.clone(), |app| app.toggle_manage()));
    ui.on_select_all_requested(with_app(weak.clone(), |app| app.toggle_select_all()));
    ui.on_select_toggled({
        let weak = weak.clone();
        move |id: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.toggle_select(id.as_str());
                }
            }
        }
    });
    ui.on_move_requested({
        let weak = weak.clone();
        move |id: SharedString, offset: f32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.move_reminder(id.as_str(), offset);
                }
            }
        }
    });
    ui.on_batch_delete_requested(with_app(weak.clone(), |app| app.request_batch_delete()));
    ui.on_batch_confirmed(with_app(weak.clone(), |app| app.confirm_batch_delete()));
    ui.on_batch_cancelled(with_app(weak.clone(), |app| {
        app.ui.set_batch_confirm(false)
    }));
    ui.on_save_requested(with_app(weak.clone(), |app| app.save_editor()));
    ui.on_cancel_requested(with_app(weak.clone(), |app| {
        app.ui.set_ed_confirm_delete(false);
        app.ui.set_view(0);
    }));
    ui.on_open_settings_requested(with_app(weak.clone(), |app| app.open_settings()));
    ui.on_close_settings_requested(with_app(weak.clone(), |app| app.ui.set_view(0)));
    ui.on_autostart_toggled({
        let weak = weak.clone();
        move |enabled: bool| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.set_autostart(enabled);
                }
            }
        }
    });
    ui.on_start_minimized_toggled({
        let weak = weak.clone();
        move |enabled: bool| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.set_start_minimized(enabled);
                }
            }
        }
    });
    ui.on_snooze_changed({
        let weak = weak.clone();
        move |minutes: i32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.set_snooze(minutes);
                }
            }
        }
    });
    ui.on_open_data_dir_requested(with_app(weak.clone(), |app| {
        crate::platform::open_path(&app.store.dir)
    }));
    ui.on_date_preset_requested({
        let weak = weak.clone();
        move |offset: i32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.set_ed_date_offset(offset);
                }
            }
        }
    });
    ui.on_spin_scrolled({
        let weak = weak.clone();
        move |field: slint::SharedString, direction: i32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.spin_field(field.as_str(), direction);
                }
            }
        }
    });
    ui.on_calendar_open_requested(with_app(weak.clone(), |app| app.open_calendar()));
    ui.on_calendar_month_requested({
        let weak = weak.clone();
        move |offset: i32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.shift_calendar_month(offset);
                }
            }
        }
    });
    ui.on_calendar_pick_requested({
        let weak = weak.clone();
        move |day: i32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.pick_calendar_day(day);
                }
            }
        }
    });
    ui.on_mute_requested({
        let weak = weak.clone();
        move |id: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.mute_reminder(id.as_str());
                }
            }
        }
    });
    ui.on_unmute_requested({
        let weak = weak.clone();
        move |id: SharedString| {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.unmute_reminder(id.as_str());
                }
            }
        }
    });
    ui.on_import_requested(with_app(weak.clone(), |app| app.import_data()));
    ui.on_export_requested(with_app(weak.clone(), |app| app.export_data()));
    ui.on_banner_dismissed(with_app(weak.clone(), |app| app.ui.set_banner("".into())));
    ui.on_quit_requested(|| {
        let _ = slint::quit_event_loop();
    });

    let alert_ui = &app_ref.alert;
    alert_ui.on_acknowledge(with_app(weak.clone(), |app| app.finish_alert()));
    alert_ui.on_snooze(with_app(weak.clone(), |app| app.snooze_active()));
    alert_ui.on_drag_start({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.alert_drag_origin = app.alert.window().position();
                    app.alert_drag_cursor = crate::platform::cursor_position();
                }
            }
        }
    });
    alert_ui.on_drag_move({
        let weak = weak.clone();
        move |dx: f32, dy: f32| {
            if let Some(app) = weak.upgrade() {
                if let Ok(app) = app.try_borrow_mut() {
                    let origin = app.alert_drag_origin;
                    #[cfg(windows)]
                    {
                        let _ = (dx, dy);
                        let (cx, cy) = crate::platform::cursor_position();
                        let press = app.alert_drag_cursor;
                        app.alert.window().set_position(slint::PhysicalPosition::new(
                            origin.x + cx - press.0,
                            origin.y + cy - press.1,
                        ));
                    }
                    #[cfg(not(windows))]
                    {
                        let scale = app.alert.window().scale_factor() as f32;
                        app.alert.window().set_position(slint::PhysicalPosition::new(
                            (origin.x as f32 + dx * scale).round() as i32,
                            (origin.y as f32 + dy * scale).round() as i32,
                        ));
                    }
                }
            }
        }
    });

    let tray = &app_ref.tray;
    tray.on_open_main({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.reveal_main();
                }
            }
        }
    });
    tray.on_new_reminder({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.reveal_main();
                    app.start_new_reminder();
                }
            }
        }
    });
    tray.on_toggle_pause(with_app(weak.clone(), |app| app.toggle_pause()));
    tray.on_open_settings(with_app(weak.clone(), |app| app.open_settings()));
    tray.on_quit_app(|| {
        let _ = slint::quit_event_loop();
    });
}

impl App {
    fn show_main(&mut self) {
        let _ = self.ui.show();
        self.ui.window().request_redraw();
    }

    fn reveal_main(&mut self) {
        let first_show = !self.main_window_shown;
        self.show_main();
        if first_show {
            self.main_window_shown = true;
            crate::platform::center_window_when_ready(&self.ui);
        }
        crate::platform::bring_to_front(self.ui.window());
    }

    fn activate_window(&mut self) {
        self.reveal_main();
    }

    fn refresh_ui(&self) {
        let now = Local::now();
        let today = now.date_naive();
        let query = self.search.trim().to_lowercase();
        let rows: Vec<ReminderRow> = self
            .store
            .data
            .reminders
            .iter()
            .filter(|reminder| query.is_empty() || reminder.title.to_lowercase().contains(&query))
            .map(|reminder| {
                let muted = reminder.enabled
                    && !self.paused
                    && self.muted_today.get(&reminder.id) == Some(&today);
                ReminderRow {
                    id: reminder.id.clone().into(),
                    title: reminder.title.clone().into(),
                    time_label: schedule::time_label(reminder, now).into(),
                    meta_label: if muted {
                        schedule::muted_meta_label(reminder, now)
                    } else {
                        schedule::meta_label(reminder, now, self.paused)
                    }
                    .into(),
                    enabled: reminder.enabled,
                    muted,
                    once: matches!(reminder.repeat, Repeat::Once { .. }),
                    selected: self.manage && self.selected.contains(&reminder.id),
                }
            })
            .collect();
        let all_selected = self.manage && !rows.is_empty() && rows.iter().all(|row| row.selected);
        self.ui.set_reminders(ModelRc::new(VecModel::from(rows)));
        self.ui.set_app_paused(self.paused);
        self.ui.set_manage_mode(self.manage);
        self.ui.set_all_selected(all_selected);
        self.ui
            .set_reminder_count(self.store.data.reminders.len() as i32);
        let total = self.store.data.reminders.len();
        let enabled = self
            .store
            .data
            .reminders
            .iter()
            .filter(|reminder| reminder.enabled)
            .count();
        let summary = if total == 0 {
            String::new()
        } else {
            format!("共 {total} 条 · 已开启 {enabled} 条")
        };
        self.ui.set_summary_label(summary.into());
        let batch_label = if self.selected.is_empty() {
            "删除所选".to_string()
        } else {
            format!("删除所选（{}）", self.selected.len())
        };
        self.ui.set_batch_label(batch_label.into());
    }

    fn set_search(&mut self, text: &str) {
        self.search = text.to_string();
        self.refresh_ui();
    }

    fn toggle_manage(&mut self) {
        self.manage = !self.manage;
        if !self.manage {
            self.selected.clear();
            self.ui.set_batch_confirm(false);
        }
        self.refresh_ui();
    }

    fn toggle_select(&mut self, id: &str) {
        if !self.manage {
            return;
        }
        if !self.selected.remove(id) {
            self.selected.insert(id.to_string());
        }
        self.refresh_ui();
    }

    fn toggle_select_all(&mut self) {
        if !self.manage {
            return;
        }
        let query = self.search.trim().to_lowercase();
        let visible: Vec<String> = self
            .store
            .data
            .reminders
            .iter()
            .filter(|reminder| query.is_empty() || reminder.title.to_lowercase().contains(&query))
            .map(|reminder| reminder.id.clone())
            .collect();
        if visible.is_empty() {
            return;
        }
        if visible.iter().all(|id| self.selected.contains(id)) {
            for id in &visible {
                self.selected.remove(id);
            }
        } else {
            self.selected.extend(visible);
        }
        self.refresh_ui();
    }

    fn move_reminder(&mut self, id: &str, offset: f32) {
        let delta = (offset / 94.0).round() as i64;
        if delta == 0 {
            return;
        }
        let Some(from) = self
            .store
            .data
            .reminders
            .iter()
            .position(|reminder| reminder.id == id)
        else {
            return;
        };
        let last = self.store.data.reminders.len() as i64 - 1;
        let to = (from as i64 + delta).clamp(0, last) as usize;
        if to == from {
            return;
        }
        let reminder = self.store.data.reminders.remove(from);
        self.store.data.reminders.insert(to, reminder);
        self.store.save();
        self.refresh_ui();
    }

    fn request_batch_delete(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.ui
            .set_batch_title(format!("删除选中的 {} 条提醒？", self.selected.len()).into());
        self.ui.set_batch_confirm(true);
    }

    fn confirm_batch_delete(&mut self) {
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        for id in &ids {
            self.remove_reminder_data(id);
        }
        let active_deleted = self
            .active
            .as_ref()
            .is_some_and(|active| ids.contains(&active.id));
        self.selected.clear();
        self.manage = false;
        self.ui.set_batch_confirm(false);
        if active_deleted {
            self.finish_alert();
        }
        self.store.save();
        self.refresh_ui();
    }

    fn update_tray_label(&self) {
        self.tray.set_pause_label(
            if self.paused {
                "恢复提醒"
            } else {
                "暂停提醒"
            }
            .into(),
        );
        self.tray.set_tray_image(if self.paused {
            crate::icon::tray_icon_paused()
        } else {
            crate::icon::tray_icon()
        });
    }

    fn start_new_reminder(&mut self) {
        let ui = &self.ui;
        ui.set_ed_id("".into());
        ui.set_ed_title("".into());
        ui.set_ed_hour("08".into());
        ui.set_ed_minute("00".into());
        ui.set_ed_kind(0);
        ui.set_ed_d1(true);
        ui.set_ed_d2(true);
        ui.set_ed_d3(true);
        ui.set_ed_d4(true);
        ui.set_ed_d5(true);
        ui.set_ed_d6(false);
        ui.set_ed_d7(false);
        ui.set_ed_interval("30".into());
        ui.set_ed_start_hour("09".into());
        ui.set_ed_start_minute("00".into());
        ui.set_ed_end_hour("18".into());
        ui.set_ed_end_minute("00".into());
        ui.set_ed_date(Local::now().format("%Y-%m-%d").to_string().into());
        ui.set_ed_month_day("1".into());
        ui.set_ed_error("".into());
        ui.set_ed_confirm_delete(false);
        ui.set_view(1);
        ui.window().request_redraw();
    }

    fn edit_reminder(&mut self, id: &str) {
        let Some(reminder) = self
            .store
            .data
            .reminders
            .iter()
            .find(|reminder| reminder.id == id)
            .cloned()
        else {
            return;
        };
        let ui = &self.ui;
        ui.set_ed_id(reminder.id.clone().into());
        ui.set_ed_title(reminder.title.clone().into());
        ui.set_ed_error("".into());
        ui.set_ed_confirm_delete(false);

        let (hour, minute) = match &reminder.repeat {
            Repeat::Once { at } => (at.hour(), at.minute()),
            Repeat::Daily { hour, minute }
            | Repeat::Weekly { hour, minute, .. }
            | Repeat::Monthly { hour, minute, .. } => (*hour, *minute),
            Repeat::Interval { start_minute, .. } => (start_minute / 60, start_minute % 60),
        };
        ui.set_ed_hour(format!("{:02}", hour).into());
        ui.set_ed_minute(format!("{:02}", minute).into());

        ui.set_ed_kind(match &reminder.repeat {
            Repeat::Once { .. } => 0,
            Repeat::Daily { .. } => 1,
            Repeat::Weekly { .. } => 2,
            Repeat::Monthly { .. } => 4,
            Repeat::Interval { .. } => 3,
        });

        let date = match &reminder.repeat {
            Repeat::Once { at } => at.format("%Y-%m-%d").to_string(),
            _ => Local::now().format("%Y-%m-%d").to_string(),
        };
        ui.set_ed_date(date.into());

        let month_day = match &reminder.repeat {
            Repeat::Monthly { day, .. } => day.to_string(),
            _ => "1".to_string(),
        };
        ui.set_ed_month_day(month_day.into());

        let days = match &reminder.repeat {
            Repeat::Weekly { days, .. } | Repeat::Interval { days, .. } => *days,
            _ => WORKDAYS,
        };
        ui.set_ed_d1(days & (1 << 0) != 0);
        ui.set_ed_d2(days & (1 << 1) != 0);
        ui.set_ed_d3(days & (1 << 2) != 0);
        ui.set_ed_d4(days & (1 << 3) != 0);
        ui.set_ed_d5(days & (1 << 4) != 0);
        ui.set_ed_d6(days & (1 << 5) != 0);
        ui.set_ed_d7(days & (1 << 6) != 0);

        if let Repeat::Interval {
            every_minutes,
            start_minute,
            end_minute,
            ..
        } = &reminder.repeat
        {
            ui.set_ed_interval(every_minutes.to_string().into());
            ui.set_ed_start_hour(format!("{:02}", start_minute / 60).into());
            ui.set_ed_start_minute(format!("{:02}", start_minute % 60).into());
            ui.set_ed_end_hour(format!("{:02}", end_minute / 60).into());
            ui.set_ed_end_minute(format!("{:02}", end_minute % 60).into());
        }

        ui.set_view(1);
        ui.window().request_redraw();
    }

    fn weekday_mask(&self) -> u8 {
        let ui = &self.ui;
        let mut days = 0u8;
        if ui.get_ed_d1() {
            days |= 1 << 0;
        }
        if ui.get_ed_d2() {
            days |= 1 << 1;
        }
        if ui.get_ed_d3() {
            days |= 1 << 2;
        }
        if ui.get_ed_d4() {
            days |= 1 << 3;
        }
        if ui.get_ed_d5() {
            days |= 1 << 4;
        }
        if ui.get_ed_d6() {
            days |= 1 << 5;
        }
        if ui.get_ed_d7() {
            days |= 1 << 6;
        }
        days
    }

    fn save_editor(&mut self) {
        let ui = &self.ui;
        let days = self.weekday_mask();
        let now = Local::now();
        let kind = ui.get_ed_kind();
        let repeat = if kind == 3 {
            let Some(every) = parse_range(&ui.get_ed_interval(), 1, 720) else {
                ui.set_ed_error("间隔分钟需要填写 1 到 720 之间".into());
                return;
            };
            let Some(start_minute) = parse_hm(&ui.get_ed_start_hour(), &ui.get_ed_start_minute())
            else {
                ui.set_ed_error("生效时段的开始时间不正确".into());
                return;
            };
            let Some(end_minute) = parse_hm(&ui.get_ed_end_hour(), &ui.get_ed_end_minute())
            else {
                ui.set_ed_error("生效时段的结束时间不正确".into());
                return;
            };
            if start_minute >= end_minute {
                ui.set_ed_error("生效时段的开始时间要早于结束时间".into());
                return;
            }
            Repeat::Interval {
                every_minutes: every,
                start_minute,
                end_minute,
                days: if days == 0 { ALL_DAYS } else { days },
            }
        } else {
            let Some(hour) = parse_range(&ui.get_ed_hour(), 0, 23) else {
                ui.set_ed_error("小时需要在 0 到 23 之间".into());
                return;
            };
            let Some(minute) = parse_range(&ui.get_ed_minute(), 0, 59) else {
                ui.set_ed_error("分钟需要在 0 到 59 之间".into());
                return;
            };
            match kind {
                0 => {
                    let Ok(date) = chrono::NaiveDate::parse_from_str(
                        &ui.get_ed_date().trim(),
                        "%Y-%m-%d",
                    ) else {
                        ui.set_ed_error("日期格式应为 YYYY-MM-DD".into());
                        return;
                    };
                    let Some(naive) = date.and_hms_opt(hour, minute, 0) else {
                        ui.set_ed_error("时间不正确".into());
                        return;
                    };
                    let Some(at) = Local.from_local_datetime(&naive).earliest() else {
                        ui.set_ed_error("该时间在当天不存在，请换个时间".into());
                        return;
                    };
                    if at <= now {
                        ui.set_ed_error("提醒时间需要晚于现在".into());
                        return;
                    }
                    Repeat::Once { at }
                }
                1 => Repeat::Daily { hour, minute },
                2 => {
                    if days == 0 {
                        ui.set_ed_error("每周提醒至少要选一天".into());
                        return;
                    }
                    Repeat::Weekly {
                        days,
                        hour,
                        minute,
                    }
                }
                4 => {
                    let Some(day) = parse_range(&ui.get_ed_month_day(), 1, 31) else {
                        ui.set_ed_error("每月日期需要在 1 到 31 之间".into());
                        return;
                    };
                    Repeat::Monthly {
                        day,
                        hour,
                        minute,
                    }
                }
                _ => return,
            }
        };

        let mut title = ui.get_ed_title().trim().to_string();
        if title.is_empty() {
            title = "提醒".into();
        }
        let id = ui.get_ed_id().to_string();

        if id.is_empty() {
            let mut reminder = Reminder::new(title, repeat);
            if !matches!(reminder.repeat, Repeat::Once { .. }) {
                reminder.last_fired = Some(now);
            }
            self.store.data.reminders.insert(0, reminder);
        } else if let Some(existing) = self
            .store
            .data
            .reminders
            .iter_mut()
            .find(|reminder| reminder.id == id)
        {
            existing.title = title;
            existing.repeat = repeat;
            existing.enabled = true;
            existing.last_fired = if matches!(existing.repeat, Repeat::Once { .. }) {
                None
            } else {
                Some(now)
            };
        }

        self.store.save();
        ui.set_ed_confirm_delete(false);
        ui.set_view(0);
        self.refresh_ui();
    }

    fn remove_reminder_data(&mut self, id: &str) {
        self.store.data.reminders.retain(|reminder| reminder.id != id);
        self.snoozes.remove(id);
        self.muted_today.remove(id);
        self.queue.retain(|(queued, _)| queued != id);
    }

    fn delete_reminder(&mut self, id: &str) {
        self.remove_reminder_data(id);
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.id == id)
        {
            self.finish_alert();
        }
        self.store.save();
        self.ui.set_ed_confirm_delete(false);
        self.ui.set_view(0);
        self.refresh_ui();
    }

    fn toggle_reminder(&mut self, id: &str, enabled: bool) {
        let now = Local::now();
        if let Some(reminder) = self
            .store
            .data
            .reminders
            .iter_mut()
            .find(|reminder| reminder.id == id)
        {
            reminder.enabled = enabled;
            if enabled && !matches!(reminder.repeat, Repeat::Once { .. }) {
                reminder.last_fired = Some(now);
            }
        }
        self.snoozes.remove(id);
        self.muted_today.remove(id);
        self.queue.retain(|(queued, _)| queued != id);
        if !enabled && self.active.as_ref().is_some_and(|active| active.id == id) {
            self.finish_alert();
        }
        self.store.save();
        self.refresh_ui();
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.update_tray_label();
        self.refresh_ui();
    }

    fn tick(&mut self) {
        if self.activation_flag.swap(false, Ordering::Relaxed) {
            self.activate_window();
        }
        if self.paused {
            return;
        }

        let now = Local::now();
        let today = now.date_naive();
        self.muted_today.retain(|_, day| *day == today);

        let expired_snoozes: Vec<String> = self
            .snoozes
            .iter()
            .filter(|(_, until)| **until <= now)
            .map(|(id, _)| id.clone())
            .collect();

        let mut fired = false;
        for id in expired_snoozes {
            self.snoozes.remove(&id);
            let scheduled = self
                .store
                .data
                .reminders
                .iter()
                .find(|reminder| reminder.id == id)
                .and_then(|reminder| schedule::next_fire(reminder, now));
            if self
                .store
                .data
                .reminders
                .iter()
                .any(|reminder| reminder.id == id)
            {
                self.mark_fired(&id, now);
                if !self.queue.iter().any(|(queued, _)| queued == &id) {
                    self.queue.push_back((id, scheduled));
                }
                fired = true;
            }
        }

        let due: Vec<(String, Option<DateTime<Local>>)> = self
            .store
            .data
            .reminders
            .iter()
            .filter(|reminder| !self.muted_today.contains_key(&reminder.id))
            .filter(|reminder| schedule::should_fire(reminder, now))
            .map(|reminder| (reminder.id.clone(), schedule::next_fire(reminder, now)))
            .collect();
        for (id, scheduled) in due {
            self.mark_fired(&id, now);
            let suppressed = self
                .active
                .as_ref()
                .is_some_and(|active| active.id == id)
                || self.snoozes.contains_key(&id);
            if !suppressed && !self.queue.iter().any(|(queued, _)| queued == &id) {
                self.queue.push_back((id, scheduled));
            }
            fired = true;
        }

        if fired {
            self.store.save();
            self.refresh_ui();
        }
        self.show_next_alert();
    }

    fn mark_fired(&mut self, id: &str, now: DateTime<Local>) {
        if let Some(reminder) = self
            .store
            .data
            .reminders
            .iter_mut()
            .find(|reminder| reminder.id == id)
        {
            reminder.last_fired = Some(now);
            if matches!(reminder.repeat, Repeat::Once { .. }) {
                reminder.enabled = false;
            }
        }
    }

    fn show_next_alert(&mut self) {
        if self.active.is_some() {
            return;
        }
        let Some((id, scheduled)) = self.queue.pop_front() else {
            return;
        };
        let Some(reminder) = self
            .store
            .data
            .reminders
            .iter()
            .find(|reminder| reminder.id == id)
            .cloned()
        else {
            return;
        };
        let now = Local::now();
        let late_minutes = scheduled
            .map(|at| now.signed_duration_since(at).num_minutes())
            .unwrap_or(0);
        let note = if late_minutes >= 2 {
            scheduled.map(|at| format!("错过了，原定 {}", at.format("%H:%M").to_string()))
        } else {
            None
        };
        self.alert.set_alert_title(reminder.title.clone().into());
        self.alert
            .set_alert_detail(schedule::time_label(&reminder, now).into());
        self.alert.set_alert_note(note.unwrap_or_default().into());
        self.alert.set_snooze_label(
            format!(
                "稍后 {} 分钟",
                self.store.data.settings.snooze_minutes
            )
            .into(),
        );
        let _ = self.alert.show();
        crate::platform::center_window_when_ready(&self.alert);
        self.active = Some(ActiveAlert { id });
    }

    fn finish_alert(&mut self) {
        let _ = self.alert.hide();
        self.active = None;
        self.show_next_alert();
    }

    fn snooze_active(&mut self) {
        let Some(active) = &self.active else {
            return;
        };
        let until = Local::now()
            + chrono::Duration::minutes(self.store.data.settings.snooze_minutes as i64);
        self.snoozes.insert(active.id.clone(), until);
        self.finish_alert();
    }

    fn mute_reminder(&mut self, id: &str) {
        let is_once = self
            .store
            .data
            .reminders
            .iter()
            .find(|reminder| reminder.id == id)
            .is_some_and(|reminder| matches!(reminder.repeat, Repeat::Once { .. }));
        if is_once {
            return;
        }
        self.muted_today
            .insert(id.to_string(), Local::now().date_naive());
        self.store.data.muted_today = muted_to_store(&self.muted_today);
        self.store.save();
        // 正在弹的这条也一并收起
        if self.active.as_ref().is_some_and(|active| active.id == id) {
            self.finish_alert();
        }
        self.queue.retain(|(queued, _)| queued != id);
        self.refresh_ui();
    }

    fn unmute_reminder(&mut self, id: &str) {
        if self.muted_today.remove(id).is_some() {
            self.store.data.muted_today = muted_to_store(&self.muted_today);
            self.store.save();
            self.refresh_ui();
        }
    }

    fn set_snooze(&mut self, minutes: i32) {
        let minutes = minutes.clamp(1, 120) as u32;
        self.store.data.settings.snooze_minutes = minutes;
        self.store.save();
        self.ui.set_settings_snooze(minutes as i32);
    }

    fn set_ed_date_offset(&mut self, offset: i32) {
        let Some(date) = Local::now()
            .date_naive()
            .checked_add_days(chrono::Days::new(offset.max(0) as u64))
        else {
            return;
        };
        self.ui.set_ed_date(date.format("%Y-%m-%d").to_string().into());
        self.ui.set_ed_error("".into());
    }

    fn shift_ed_date(&mut self, days: i32) {
        let text = self.ui.get_ed_date().trim().to_string();
        let current = chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d")
            .unwrap_or_else(|_| Local::now().date_naive());
        let step = days.unsigned_abs() as u64;
        let next = if days >= 0 {
            current.checked_add_days(chrono::Days::new(step))
        } else {
            current.checked_sub_days(chrono::Days::new(step))
        };
        if let Some(next) = next {
            self.ui.set_ed_date(next.format("%Y-%m-%d").to_string().into());
            self.ui.set_ed_error("".into());
        }
    }

    fn ed_date_value(&self) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(self.ui.get_ed_date().trim(), "%Y-%m-%d")
            .unwrap_or_else(|_| Local::now().date_naive())
    }

    fn open_calendar(&mut self) {
        let selected = self.ed_date_value();
        self.calendar_month = (selected.year(), selected.month());
        self.refresh_calendar();
        self.ui.set_calendar_open(true);
    }

    fn shift_calendar_month(&mut self, offset: i32) {
        let (year, month) = self.calendar_month;
        let step = chrono::Months::new(offset.unsigned_abs());
        let Some(first) = chrono::NaiveDate::from_ymd_opt(year.max(1), month.max(1).min(12), 1) else {
            return;
        };
        let next = if offset >= 0 {
            first.checked_add_months(step)
        } else {
            first.checked_sub_months(step)
        };
        let Some(next) = next else {
            return;
        };
        self.calendar_month = (next.year(), next.month());
        self.refresh_calendar();
    }

    fn refresh_calendar(&self) {
        let (year, month) = self.calendar_month;
        let Some(first) = chrono::NaiveDate::from_ymd_opt(year.max(1), month.max(1).min(12), 1) else {
            return;
        };
        let selected = self.ed_date_value();
        let today = Local::now().date_naive();

        // 周一作为一周的第一天
        let lead = first.weekday().num_days_from_monday() as i64;
        let start = first.checked_sub_signed(chrono::Duration::days(lead));

        let mut cells = Vec::with_capacity(42);
        for index in 0..42i64 {
            let Some(date) = start.and_then(|start| start.checked_add_signed(chrono::Duration::days(index))) else {
                break;
            };
            cells.push(CalendarCell {
                day: date.day() as i32,
                in_month: date.month() == first.month() && date.year() == first.year(),
                selected: date == selected,
                today: date == today,
            });
        }

        self.ui.set_calendar_title(format!("{} 年 {} 月", first.year(), first.month()).into());
        self.ui.set_calendar_cells(ModelRc::new(VecModel::from(cells)));
    }

    fn pick_calendar_day(&mut self, day: i32) {
        let (year, month) = self.calendar_month;
        let Some(date) = chrono::NaiveDate::from_ymd_opt(year.max(1), month.max(1).min(12), day.max(1) as u32) else {
            return;
        };
        self.ui.set_ed_date(date.format("%Y-%m-%d").to_string().into());
        self.ui.set_ed_error("".into());
        self.ui.set_calendar_open(false);
    }

    fn spin_field(&mut self, field: &str, direction: i32) {
        let (current, min, max, step, pad): (String, i32, i32, i32, bool) = match field {
            "date" => {
                self.shift_ed_date(direction);
                return;
            }
            "hour" => (self.ui.get_ed_hour().to_string(), 0, 23, 1, true),
            "minute" => (self.ui.get_ed_minute().to_string(), 0, 59, 5, true),
            "month-day" => (self.ui.get_ed_month_day().to_string(), 1, 31, 1, false),
            "interval" => (self.ui.get_ed_interval().to_string(), 1, 720, 5, false),
            "start-hour" => (self.ui.get_ed_start_hour().to_string(), 0, 23, 1, true),
            "start-minute" => (self.ui.get_ed_start_minute().to_string(), 0, 59, 5, true),
            "end-hour" => (self.ui.get_ed_end_hour().to_string(), 0, 23, 1, true),
            "end-minute" => (self.ui.get_ed_end_minute().to_string(), 0, 59, 5, true),
            _ => return,
        };
        let value: i32 = current.trim().parse().unwrap_or(min);
        let mut next = value + direction * step;
        if next > max {
            next = min;
        } else if next < min {
            next = max;
        }
        let text = if pad {
            format!("{:02}", next)
        } else {
            next.to_string()
        };
        match field {
            "hour" => self.ui.set_ed_hour(text.into()),
            "minute" => self.ui.set_ed_minute(text.into()),
            "month-day" => self.ui.set_ed_month_day(text.into()),
            "interval" => self.ui.set_ed_interval(text.into()),
            "start-hour" => self.ui.set_ed_start_hour(text.into()),
            "start-minute" => self.ui.set_ed_start_minute(text.into()),
            "end-hour" => self.ui.set_ed_end_hour(text.into()),
            "end-minute" => self.ui.set_ed_end_minute(text.into()),
            _ => return,
        };
        self.ui.set_ed_error("".into());
    }

    fn set_autostart(&mut self, enabled: bool) {
        let _ = crate::autostart::set_enabled(enabled);
        let actual = crate::autostart::is_enabled();
        self.ui.set_settings_autostart(actual);
    }

    fn show_settings_message(&mut self, message: String) {
        self.ui.set_settings_message(message.clone().into());
        let weak = self.ui.as_weak();
        Timer::single_shot(Duration::from_secs(3), move || {
            if let Some(ui) = weak.upgrade() {
                if ui.get_settings_message().as_str() == message {
                    ui.set_settings_message("".into());
                }
            }
        });
    }

    fn set_start_minimized(&mut self, enabled: bool) {
        self.store.data.settings.start_minimized = enabled;
        self.store.save();
        self.ui.set_settings_start_minimized(enabled);
    }

    fn open_settings(&mut self) {
        let ui = &self.ui;
        ui.set_settings_autostart(crate::autostart::is_enabled());
        ui.set_settings_start_minimized(self.store.data.settings.start_minimized);
        ui.set_settings_snooze(self.store.data.settings.snooze_minutes as i32);
        ui.set_settings_message("".into());
        ui.set_view(2);
        self.reveal_main();
    }

    fn export_data(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("desk-reminder-backup.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let result = serde_json::to_string_pretty(&self.store.data)
            .map_err(|error| error.to_string())
            .and_then(|json| std::fs::write(&path, json).map_err(|error| error.to_string()));
        match result {
            Ok(()) => self.show_settings_message(format!("已导出到 {}", path.display())),
            Err(error) => self.show_settings_message(format!("导出失败：{}", error)),
        }
    }

    fn import_data(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        let parsed = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                serde_json::from_str::<crate::store::StoreData>(&text)
                    .map_err(|error| error.to_string())
            });
        match parsed {
            Ok(data) => {
                let count = data.reminders.len();
                self.store.data = data;
                self.store.sanitize();
                self.store.save();
                self.queue.clear();
                self.snoozes.clear();
                if self.active.is_some() {
                    self.finish_alert();
                }
                self.ui
                    .set_settings_snooze(self.store.data.settings.snooze_minutes as i32);
                self.ui
                    .set_settings_start_minimized(self.store.data.settings.start_minimized);
                self.refresh_ui();
                self.show_settings_message(format!("已导入 {} 条提醒", count));
            }
            Err(_) => {
                self.show_settings_message("导入失败：文件不是有效的提醒数据".into())
            }
        }
    }
}

fn parse_range(value: &str, min: u32, max: u32) -> Option<u32> {
    let parsed: u32 = value.trim().parse().ok()?;
    (min..=max).contains(&parsed).then_some(parsed)
}

fn parse_hm(hour: &str, minute: &str) -> Option<u32> {
    Some(parse_range(hour, 0, 23)? * 60 + parse_range(minute, 0, 59)?)
}
