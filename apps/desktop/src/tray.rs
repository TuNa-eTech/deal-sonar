//! Vietnamese System Tray menu, live status item & window visibility helpers (`03-desktop.md §2`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use std::time::{SystemTime, UNIX_EPOCH};

use dealsonar_core::dto::{
    AiHealthState, FacebookSessionState, HealthStatus, Lead, LeadFilterQuery, TelegramHealthState,
};
use tauri::menu::{Menu, MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

use crate::state::DesktopState;

/// Coordinates graceful shutdown (`DesktopState::shutdown`) across both the system tray
/// `"Thoát DealSonar"` action and OS/Dock quit events (`RunEvent::ExitRequested` / `Cmd+Q`).
#[derive(Clone, Default)]
pub struct ExitCoordinator {
    shutdown_started: Arc<AtomicBool>,
    allow_immediate_exit: Arc<AtomicBool>,
}

impl ExitCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` once `DesktopState::shutdown()` has completed and the event loop
    /// may exit immediately without interception.
    pub fn should_allow_exit(&self) -> bool {
        self.allow_immediate_exit.load(Ordering::SeqCst)
    }

    /// Marks graceful shutdown as started; returns `true` only on the first call so
    /// concurrent quit signals never spawn duplicate shutdown tasks.
    pub fn begin_shutdown_once(&self) -> bool {
        !self.shutdown_started.swap(true, Ordering::SeqCst)
    }

    /// Marks graceful shutdown as finished so the subsequent `app.exit(0)` proceeds cleanly.
    pub fn mark_shutdown_complete(&self) {
        self.allow_immediate_exit.store(true, Ordering::SeqCst);
    }

    /// Runs `DesktopState::shutdown().await` once (waiting up to 10s for in-flight AI calls,
    /// closing IPC & flushing logs) before calling `app_handle.exit(0)`.
    pub fn trigger_graceful_exit<R: Runtime>(&self, app_handle: AppHandle<R>) {
        if !self.begin_shutdown_once() {
            return;
        }
        let coord = self.clone();
        let state_opt = app_handle
            .try_state::<DesktopState>()
            .map(|s| s.inner().clone());
        tauri::async_runtime::spawn(async move {
            if let Some(state) = state_opt {
                if let Err(err) = state.shutdown().await {
                    tracing::warn!(error = %err, "error during graceful shutdown");
                }
            }
            coord.mark_shutdown_complete();
            app_handle.exit(0);
        });
    }
}

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const TRAY_ID: &str = "dealsonar-tray";

pub const MENU_ID_HEADER: &str = "header";
pub const MENU_ID_SCHEDULE: &str = "schedule";
pub const MENU_ID_NEW_LEADS: &str = "new_leads";
pub const MENU_ID_LATEST_LEAD: &str = "latest_lead";
pub const MENU_ID_TOGGLE_PAUSE: &str = "toggle_pause";
pub const MENU_ID_OPEN: &str = "open";
pub const MENU_ID_ISSUES: &str = "issues";
pub const MENU_ID_QUIT: &str = "quit";

const LATEST_LEAD_MAX_CHARS: usize = 34;

/// Formats the Vietnamese system tray status line from the current [`HealthStatus`].
/// Used as the tray icon tooltip.
pub fn format_tray_status_label(health: &HealthStatus) -> String {
    if health.crawl_paused {
        return "Trạng thái: Đang tạm dừng quét".to_string();
    }
    match health.facebook_session {
        FacebookSessionState::Checkpoint => {
            return "Trạng thái: Cần xác minh phiên Facebook".to_string();
        }
        FacebookSessionState::LoggedOut => {
            return "Trạng thái: Facebook đã đăng xuất".to_string();
        }
        FacebookSessionState::RateLimited => {
            return "Trạng thái: Đang giãn nhịp Facebook".to_string();
        }
        FacebookSessionState::Ok => {}
    }
    if matches!(health.ai_state, AiHealthState::Error) {
        return "Trạng thái: Lỗi kết nối AI CLI".to_string();
    }
    if !health.extension_connected {
        return "Trạng thái: Chờ kết nối tiện ích Chrome".to_string();
    }
    "Trạng thái: Sẵn sàng".to_string()
}

/// First (disabled) menu row: whether DealSonar is scanning or paused.
pub fn format_tray_header_label(health: &HealthStatus) -> String {
    if health.crawl_paused {
        "DealSonar đang tạm dừng quét".to_string()
    } else {
        "DealSonar đang chạy".to_string()
    }
}

/// Short Vietnamese duration: "dưới 1 phút", "8 phút", "2 giờ", "3 ngày".
pub fn format_relative_duration(ms: i64) -> String {
    let minutes = ms.max(0) / 60_000;
    if minutes < 1 {
        "dưới 1 phút".to_string()
    } else if minutes < 60 {
        format!("{minutes} phút")
    } else if minutes < 60 * 24 {
        format!("{} giờ", minutes / 60)
    } else {
        format!("{} ngày", minutes / (60 * 24))
    }
}

/// Second (disabled) menu row: last and next scan, relative to `now_ms`
/// (e.g. "Quét 5 phút trước · lần tới sau 10 phút").
pub fn format_tray_schedule_label(health: &HealthStatus, now_ms: i64) -> String {
    let last = match health.last_crawl_at {
        Some(at) if now_ms - at < 60_000 => "Vừa quét xong".to_string(),
        Some(at) => format!("Quét {} trước", format_relative_duration(now_ms - at)),
        None => "Chưa quét lần nào".to_string(),
    };
    if health.crawl_paused {
        return last;
    }
    if health.automatic_scanning == Some(false) {
        return format!("{last} · quét tự động đang tắt");
    }
    match health.next_crawl_at {
        Some(at) if at > now_ms + 60_000 => {
            format!(
                "{last} · lần tới sau {}",
                format_relative_duration(at - now_ms)
            )
        }
        Some(_) => format!("{last} · sắp quét lần tới"),
        None => last,
    }
}

/// Number of broken connections the user has to fix (Facebook, AI CLI, extension, Telegram).
pub fn tray_issue_count(health: &HealthStatus) -> usize {
    [
        health.facebook_session != FacebookSessionState::Ok,
        matches!(health.ai_state, AiHealthState::Error),
        !health.extension_connected,
        matches!(health.telegram_state, TelegramHealthState::Error),
    ]
    .into_iter()
    .filter(|broken| *broken)
    .count()
}

pub fn format_tray_issue_label(count: usize) -> String {
    format!("{count} sự cố kết nối…")
}

pub fn format_tray_new_leads_label(count: usize) -> String {
    if count == 0 {
        "Không có tin mới".to_string()
    } else {
        format!("{count} tin mới")
    }
}

pub fn format_tray_pause_label(health: &HealthStatus) -> &'static str {
    if health.crawl_paused {
        "Tiếp tục quét"
    } else {
        "Tạm dừng quét"
    }
}

/// Newest unread lead row: "8 phút · Vios 2019 · 385 triệu" (summary truncated).
pub fn format_tray_latest_lead_label(lead: &Lead, now_ms: i64) -> String {
    let posted = lead.post_created_at.unwrap_or(lead.created_at);
    let summary = lead
        .summary
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let summary = if summary.chars().count() > LATEST_LEAD_MAX_CHARS {
        let cut: String = summary.chars().take(LATEST_LEAD_MAX_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        summary
    };
    format!(
        "{} · {}",
        format_relative_duration(now_ms - posted),
        summary
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Un-minimizes, shows, and focuses the main DealSonar window (`03-desktop.md §2`).
pub fn show_and_focus_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Live handles to the dynamic rows of the tray menu so health and lead events can
/// refresh their text (and show/hide the optional rows).
pub struct TrayMenu<R: Runtime> {
    app: AppHandle<R>,
    menu: Menu<R>,
    header: MenuItem<R>,
    schedule: MenuItem<R>,
    new_leads: MenuItem<R>,
    latest_lead: MenuItem<R>,
    toggle_pause: MenuItem<R>,
    issues: MenuItem<R>,
}

impl<R: Runtime> Clone for TrayMenu<R> {
    fn clone(&self) -> Self {
        Self {
            app: self.app.clone(),
            menu: self.menu.clone(),
            header: self.header.clone(),
            schedule: self.schedule.clone(),
            new_leads: self.new_leads.clone(),
            latest_lead: self.latest_lead.clone(),
            toggle_pause: self.toggle_pause.clone(),
            issues: self.issues.clone(),
        }
    }
}

impl<R: Runtime> TrayMenu<R> {
    /// Updates the status header, schedule line, pause label, issue row and tooltip.
    pub fn apply_health(&self, health: &HealthStatus) {
        let _ = self.header.set_text(format_tray_header_label(health));
        let _ = self
            .schedule
            .set_text(format_tray_schedule_label(health, now_ms()));
        let _ = self.toggle_pause.set_text(format_tray_pause_label(health));
        let issues = tray_issue_count(health);
        if issues > 0 {
            let _ = self.issues.set_text(format_tray_issue_label(issues));
        }
        self.set_row_visible(&self.issues, MENU_ID_ISSUES, issues > 0, MENU_ID_QUIT, 0);
        if let Some(tray) = self.app.tray_by_id(TRAY_ID) {
            let _ = tray.set_tooltip(Some(format!(
                "DealSonar · {}",
                format_tray_status_label(health).trim_start_matches("Trạng thái: ")
            )));
        }
    }

    /// Updates the unread-lead count and the newest unread lead row.
    pub fn apply_leads(&self, unread: usize, latest: Option<&Lead>) {
        let _ = self.new_leads.set_text(format_tray_new_leads_label(unread));
        if let Some(lead) = latest {
            let _ = self
                .latest_lead
                .set_text(format_tray_latest_lead_label(lead, now_ms()));
        }
        self.set_row_visible(
            &self.latest_lead,
            MENU_ID_LATEST_LEAD,
            latest.is_some(),
            MENU_ID_NEW_LEADS,
            1,
        );
    }

    /// Re-reads health and unread leads from the core and refreshes every dynamic row.
    pub fn refresh(&self, state: &DesktopState) {
        if let Ok(health) = state.core().health_get() {
            self.apply_health(&health);
        }
        self.refresh_leads(state);
    }

    /// Re-reads unread leads from the core (count + newest one).
    pub fn refresh_leads(&self, state: &DesktopState) {
        let query = LeadFilterQuery {
            unread_only: Some(true),
            expired: Some(false),
            limit: Some(1),
            ..LeadFilterQuery::default()
        };
        match state.core().lead_list(query) {
            Ok(page) => self.apply_leads(page.total, page.items.first()),
            Err(err) => tracing::warn!(error = %err, "tray unread lead refresh failed"),
        }
    }

    /// Inserts `item` at `anchor index + offset` when it should be visible, removes it otherwise.
    fn set_row_visible(
        &self,
        item: &MenuItem<R>,
        id: &str,
        visible: bool,
        anchor_id: &str,
        offset: usize,
    ) {
        let present = self.menu.get(id).is_some();
        if visible == present {
            return;
        }
        if !visible {
            let _ = self.menu.remove(item);
            return;
        }
        let Ok(items) = self.menu.items() else {
            return;
        };
        if let Some(anchor) = items.iter().position(|i| i.id().as_ref() == anchor_id) {
            let _ = self.menu.insert(item, anchor + offset);
        }
    }
}

/// Builds and registers the Vietnamese system tray icon and menu (`03-desktop.md §2`),
/// returning the [`TrayMenu`] handles so core events can refresh its live rows.
///
/// Layout (DealSora tray artboard): status header + schedule, new leads + newest lead,
/// pause/resume + open window, connection issues + quit.
pub fn setup_system_tray<R: Runtime>(
    app: &AppHandle<R>,
    state: DesktopState,
    exit_coord: ExitCoordinator,
) -> tauri::Result<TrayMenu<R>> {
    let header = MenuItem::with_id(
        app,
        MENU_ID_HEADER,
        "DealSonar đang chạy",
        false,
        None::<&str>,
    )?;
    let schedule = MenuItem::with_id(
        app,
        MENU_ID_SCHEDULE,
        "Chưa quét lần nào",
        false,
        None::<&str>,
    )?;
    let new_leads = MenuItem::with_id(
        app,
        MENU_ID_NEW_LEADS,
        format_tray_new_leads_label(0),
        true,
        Some("CmdOrCtrl+1"),
    )?;
    let latest_lead = MenuItem::with_id(app, MENU_ID_LATEST_LEAD, "", true, None::<&str>)?;
    let toggle_pause = MenuItem::with_id(
        app,
        MENU_ID_TOGGLE_PAUSE,
        "Tạm dừng quét",
        true,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(
        app,
        MENU_ID_OPEN,
        "Mở cửa sổ DealSonar",
        true,
        Some("CmdOrCtrl+O"),
    )?;
    let issues = MenuItem::with_id(app, MENU_ID_ISSUES, "", true, None::<&str>)?;
    let quit = MenuItem::with_id(
        app,
        MENU_ID_QUIT,
        "Thoát DealSonar",
        true,
        Some("CmdOrCtrl+Q"),
    )?;

    // `latest_lead` and `issues` start hidden; `TrayMenu::refresh` inserts them when needed.
    let menu = MenuBuilder::new(app)
        .items(&[&header, &schedule])
        .separator()
        .items(&[&new_leads])
        .separator()
        .items(&[&toggle_pause, &open])
        .separator()
        .items(&[&quit])
        .build()?;

    let tray_menu = TrayMenu {
        app: app.clone(),
        menu: menu.clone(),
        header,
        schedule,
        new_leads,
        latest_lead,
        toggle_pause,
        issues,
    };

    let menu_handles = tray_menu.clone();
    let state_for_menu = state.clone();
    let click_handles = tray_menu.clone();
    let state_for_click = state.clone();

    let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("DealSonar")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id().as_ref() {
            MENU_ID_OPEN | MENU_ID_NEW_LEADS | MENU_ID_LATEST_LEAD | MENU_ID_ISSUES => {
                show_and_focus_main_window(app_handle);
            }
            MENU_ID_TOGGLE_PAUSE => match state_for_menu.core().toggle_crawl_paused() {
                Ok(health) => menu_handles.apply_health(&health),
                Err(err) => {
                    tracing::warn!(error = %err, "tray toggle_crawl_paused rejected");
                }
            },
            MENU_ID_QUIT => {
                exit_coord.trigger_graceful_exit(app_handle.clone());
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => show_and_focus_main_window(tray.app_handle()),
            // Relative times ("5 phút trước") go stale; refresh just before the menu opens.
            TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Down,
                ..
            }
            | TrayIconEvent::Enter { .. } => click_handles.refresh(&state_for_click),
            _ => {}
        });

    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    let _tray = tray_builder.build(app)?;
    tray_menu.refresh(&state);
    Ok(tray_menu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dealsonar_core::dto::CrawlPauseReason;

    fn sample_health() -> HealthStatus {
        HealthStatus {
            automatic_scanning: Some(true),
            next_crawl_at: None,
            last_crawl_at: None,
            runtime_checked_at: None,
            extension_connected: true,
            extension_compat: None,
            extension_version: Some("0.1.0".to_string()),
            facebook_session: FacebookSessionState::Ok,
            crawl_paused: false,
            crawl_pause_reason: None,
            page_loads_last_hour: 2,
            page_loads_today: 10,
            ai_state: AiHealthState::Ok,
            ai_provider: None,
            ai_error: None,
            ai_rate_limit_reset_at: None,
            pending_ai_posts: 0,
            telegram_state: TelegramHealthState::NotConfigured,
            telegram_channel_count: 0,
            outbox_pending: 0,
            outbox_failed: 0,
            flood_radars: Vec::new(),
            absence: None,
            checked_at: 1_700_000_000_000,
        }
    }

    #[test]
    fn formats_vietnamese_tray_status_for_each_health_condition() {
        let mut h = sample_health();
        assert_eq!(format_tray_status_label(&h), "Trạng thái: Sẵn sàng");

        h.extension_connected = false;
        assert_eq!(
            format_tray_status_label(&h),
            "Trạng thái: Chờ kết nối tiện ích Chrome"
        );

        h.facebook_session = FacebookSessionState::Checkpoint;
        assert_eq!(
            format_tray_status_label(&h),
            "Trạng thái: Cần xác minh phiên Facebook"
        );

        h.crawl_paused = true;
        h.crawl_pause_reason = Some(CrawlPauseReason::Manual);
        assert_eq!(
            format_tray_status_label(&h),
            "Trạng thái: Đang tạm dừng quét"
        );
    }

    #[test]
    fn formats_tray_header_pause_and_lead_rows() {
        let mut h = sample_health();
        assert_eq!(format_tray_header_label(&h), "DealSonar đang chạy");
        assert_eq!(format_tray_pause_label(&h), "Tạm dừng quét");
        h.crawl_paused = true;
        assert_eq!(format_tray_header_label(&h), "DealSonar đang tạm dừng quét");
        assert_eq!(format_tray_pause_label(&h), "Tiếp tục quét");

        assert_eq!(format_tray_new_leads_label(0), "Không có tin mới");
        assert_eq!(format_tray_new_leads_label(14), "14 tin mới");
        assert_eq!(format_tray_issue_label(1), "1 sự cố kết nối…");
    }

    #[test]
    fn formats_tray_schedule_relative_to_now() {
        let now = 1_700_000_000_000;
        let mut h = sample_health();
        assert_eq!(format_tray_schedule_label(&h, now), "Chưa quét lần nào");

        h.last_crawl_at = Some(now - 5 * 60_000);
        h.next_crawl_at = Some(now + 10 * 60_000);
        assert_eq!(
            format_tray_schedule_label(&h, now),
            "Quét 5 phút trước · lần tới sau 10 phút"
        );

        h.next_crawl_at = Some(now + 2 * 3_600_000);
        assert_eq!(
            format_tray_schedule_label(&h, now),
            "Quét 5 phút trước · lần tới sau 2 giờ"
        );

        h.automatic_scanning = Some(false);
        assert_eq!(
            format_tray_schedule_label(&h, now),
            "Quét 5 phút trước · quét tự động đang tắt"
        );

        h.crawl_paused = true;
        h.last_crawl_at = Some(now - 10_000);
        assert_eq!(format_tray_schedule_label(&h, now), "Vừa quét xong");
    }

    #[test]
    fn counts_broken_connections_for_tray_issue_row() {
        let mut h = sample_health();
        assert_eq!(tray_issue_count(&h), 0);
        h.extension_connected = false;
        h.facebook_session = FacebookSessionState::LoggedOut;
        h.ai_state = AiHealthState::Error;
        h.telegram_state = TelegramHealthState::Error;
        assert_eq!(tray_issue_count(&h), 4);
        h.ai_state = AiHealthState::NotConfigured;
        h.telegram_state = TelegramHealthState::NotConfigured;
        assert_eq!(tray_issue_count(&h), 2);
    }

    #[test]
    fn exit_coordinator_deduplicates_concurrent_quit_signals() {
        let coord = ExitCoordinator::new();
        assert!(!coord.should_allow_exit());
        assert!(coord.begin_shutdown_once());
        assert!(
            !coord.begin_shutdown_once(),
            "second quit signal must not start a duplicate shutdown"
        );
        assert!(!coord.should_allow_exit());
        coord.mark_shutdown_complete();
        assert!(coord.should_allow_exit());
    }
}
