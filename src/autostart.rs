use auto_launch::{AutoLaunch, AutoLaunchBuilder, MacOSLaunchMode};

fn manager() -> Option<AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    AutoLaunchBuilder::new()
        .set_app_name("DeskReminder")
        .set_app_path(&exe.to_string_lossy())
        .set_macos_launch_mode(MacOSLaunchMode::LaunchAgent)
        .build()
        .ok()
}

pub fn is_enabled() -> bool {
    manager()
        .and_then(|manager| manager.is_enabled().ok())
        .unwrap_or(false)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let manager = manager().ok_or_else(|| "无法定位程序路径".to_string())?;
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|error| error.to_string())
}
