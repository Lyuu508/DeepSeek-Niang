#[cfg(any(target_os = "windows", target_os = "android"))]
use companion_chat::runtime::HostSample;
use companion_chat::service::ChatService;
use std::sync::Weak;

pub(super) fn start(_app: &tauri::AppHandle, service: Weak<ChatService>) {
    #[cfg(any(target_os = "windows", target_os = "android"))]
    {
        use std::time::Duration;
        let app = _app.clone();
        let interval = Duration::from_secs(if cfg!(target_os = "windows") { 30 } else { 60 });
        tauri::async_runtime::spawn(companion_chat::runtime::run(service, interval, move || {
            observe(&app)
        }));
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let _ = service;
}

#[cfg(target_os = "windows")]
fn observe(app: &tauri::AppHandle) -> Option<HostSample> {
    use tauri::Manager;
    let window = app.get_webview_window("main")?;
    let foreground = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true);
    // This monotonic source includes time spent in system sleep.
    let monotonic_ms = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    Some(HostSample {
        utc_ms: companion_core::chat::now_ms(),
        monotonic_ms: monotonic_ms.min(i64::MAX as u64) as i64,
        foreground,
        timezone: iana_time_zone::get_timezone().ok(),
    })
}

#[cfg(target_os = "android")]
fn observe(app: &tauri::AppHandle) -> Option<HostSample> {
    use tauri::Manager;
    let runtime = app
        .state::<tauri_plugin_companion_keystore::KeystoreHandle<tauri::Wry>>()
        .runtime_state()?;
    Some(HostSample {
        utc_ms: companion_core::chat::now_ms(),
        monotonic_ms: runtime.uptime_ms,
        foreground: runtime.foreground,
        timezone: Some(runtime.timezone),
    })
}
