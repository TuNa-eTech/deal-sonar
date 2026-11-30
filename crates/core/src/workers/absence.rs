//! Absence detection and catch-up tracking: when the machine slept or DealSonar was closed during
//! active hours, record the missed stretch, follow the extension's catch-up scan, and tell the user
//! once it is over (`02-extension.md §6`, `07-notifications-export.md §3`).
//!
//! The extension already scans overdue groups earliest-due first (see `selectNextDueSource` in
//! `apps/extension/src/background/scheduler/selection.ts`), so the desktop only observes progress.

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::health::is_within_active_hours;
use super::*;
use crate::dto::{AbsenceCatchup, AbsenceKind, AbsenceNotice};

/// A gap longer than this between two "still alive" marks counts as an absence.
pub const ABSENCE_MIN_GAP_MS: i64 = 10 * 60_000;
/// The catch-up scan is declared over this long after the machine came back, whatever was scanned.
pub const CATCHUP_WINDOW_MS: i64 = 60 * 60_000;
/// Telegram is only told about absences with at least this much time inside active hours.
pub const ABSENCE_TELEGRAM_MIN_ACTIVE_MS: i64 = 30 * 60_000;

const ALIVE_KEY: &str = "runtime.alive_at";
const ABSENCE_KEY: &str = "runtime.absence";
const MINUTE_MS: i64 = 60_000;
/// Active time is measured minute by minute over at most this long a stretch.
const MAX_MEASURED_SPAN_MS: i64 = 14 * 24 * 60 * MINUTE_MS;

/// The persisted latest absence plus the bookkeeping that must survive a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AbsenceRecord {
    notice: AbsenceNotice,
    #[serde(default)]
    finished_at: Option<i64>,
    #[serde(default)]
    dismissed: bool,
    #[serde(default)]
    telegram_sent: bool,
}

fn load_record(store: &dealsonar_store::Store) -> CoreResult<Option<AbsenceRecord>> {
    Ok(store.get_setting::<AbsenceRecord>(ABSENCE_KEY)?)
}

fn save_record(store: &dealsonar_store::Store, record: &AbsenceRecord) -> CoreResult<()> {
    store.set_setting(ABSENCE_KEY, record)?;
    Ok(())
}

/// Milliseconds of `from..to` that fall inside `active_hours` (minute resolution).
pub fn active_overlap_ms(active_hours: &QuietHours, from: i64, to: i64) -> i64 {
    if to <= from {
        return 0;
    }
    let mut t = from.max(to - MAX_MEASURED_SPAN_MS);
    let mut total = 0;
    while t < to {
        if is_within_active_hours(active_hours, t) {
            total += (to - t).min(MINUTE_MS);
        }
        t += MINUTE_MS;
    }
    total
}

/// Followed groups in the crawl plan (active radars, not inaccessible) and how many of them were
/// scanned at or after `since`.
pub fn catchup_progress(store: &dealsonar_store::Store, since: i64) -> CoreResult<(usize, usize)> {
    let groups: Vec<_> = store
        .list_sources_for_active_radars()?
        .into_iter()
        .filter(|s| s.followed && s.state != "inaccessible")
        .collect();
    let scanned = groups
        .iter()
        .filter(|s| s.last_crawl_at.is_some_and(|t| t >= since))
        .count();
    Ok((scanned, groups.len()))
}

/// Refresh the "still alive" mark and, when the previous mark is older than the allowed gap, record
/// an absence of `kind` for the part of the gap that fell inside active hours.
///
/// `AppClosed` is meant for startup (gap over 10 minutes); `Sleep` for the periodic loop (the
/// clock jumped by more than 10 minutes beyond the loop period).
pub fn check_for_absence(
    rt: &CoreRuntime,
    kind: AbsenceKind,
    now: i64,
) -> CoreResult<Option<AbsenceNotice>> {
    let last = rt.store.get_setting::<i64>(ALIVE_KEY)?;
    rt.store.set_setting(ALIVE_KEY, &now)?;
    let Some(last) = last else {
        return Ok(None);
    };

    let allowed_gap = match kind {
        AbsenceKind::AppClosed => ABSENCE_MIN_GAP_MS,
        AbsenceKind::Sleep => {
            ABSENCE_MIN_GAP_MS
                + i64::try_from(rt.config.health_check_interval.as_millis()).unwrap_or(0)
        }
    };
    if now.saturating_sub(last) <= allowed_gap {
        return Ok(None);
    }

    let settings = rt.load_settings()?;
    let active_hours = &settings.crawl_policy.active_hours;

    // A new gap that arrives while the previous catch-up is still running (and its notice is still
    // open) extends that absence instead of starting another one.
    let previous = load_record(&rt.store)?
        .filter(|r| r.notice.catchup == AbsenceCatchup::Scanning && !r.dismissed);
    let (from, kind) = match &previous {
        Some(r) => (r.notice.from.min(last), r.notice.kind),
        None => (last, kind),
    };

    let active_ms = active_overlap_ms(active_hours, from, now);
    if active_ms == 0 {
        return Ok(None);
    }
    let (groups_scanned, groups_total) = catchup_progress(&rt.store, now)?;
    if groups_total == 0 {
        return Ok(None);
    }

    let notice = AbsenceNotice {
        id: previous
            .as_ref()
            .map_or_else(|| format!("absence-{from}"), |r| r.notice.id.clone()),
        kind,
        from,
        to: now,
        active_ms,
        catchup: AbsenceCatchup::Scanning,
        groups_scanned,
        groups_total,
    };
    save_record(
        &rt.store,
        &AbsenceRecord {
            notice: notice.clone(),
            finished_at: None,
            dismissed: false,
            telegram_sent: false,
        },
    )?;
    Ok(Some(notice))
}

/// Follow the catch-up scan: update `scanned/total`, close it when every tracked group was scanned
/// after `to` or [`CATCHUP_WINDOW_MS`] has passed, and send the single Telegram message when the
/// absence was long enough. Returns whether anything the UI shows changed.
pub fn refresh_absence_catchup(rt: &CoreRuntime, now: i64) -> CoreResult<bool> {
    let Some(mut record) = load_record(&rt.store)? else {
        return Ok(false);
    };
    let mut changed = false;

    if record.notice.catchup == AbsenceCatchup::Scanning {
        let (scanned, total) = catchup_progress(&rt.store, record.notice.to)?;
        if scanned != record.notice.groups_scanned || total != record.notice.groups_total {
            record.notice.groups_scanned = scanned;
            record.notice.groups_total = total;
            changed = true;
        }
        let over = now >= record.notice.to.saturating_add(CATCHUP_WINDOW_MS);
        if total == 0 || scanned >= total || over {
            record.notice.catchup = AbsenceCatchup::Done;
            record.finished_at = Some(now);
            changed = true;
        }
    }

    let send_telegram = record.notice.catchup == AbsenceCatchup::Done && !record.telegram_sent;
    if send_telegram {
        record.telegram_sent = true;
        changed = true;
    }
    if changed {
        // Persist first so a crash can never lead to a second Telegram message.
        save_record(&rt.store, &record)?;
    }
    if send_telegram
        && record.notice.active_ms >= ABSENCE_TELEGRAM_MIN_ACTIVE_MS
        && record.notice.groups_total > 0
    {
        let _ = rt.queue_system_incident_alert(
            &SystemIncidentKind::AbsenceCatchup {
                summary: absence_summary(&record.notice),
            },
            false,
            now,
        );
    }
    Ok(changed)
}

/// One pass of the periodic loop: detect a sleep, then follow the catch-up scan.
pub fn absence_tick(rt: &CoreRuntime, now: i64) -> CoreResult<()> {
    check_for_absence(rt, AbsenceKind::Sleep, now)?;
    refresh_absence_catchup(rt, now)?;
    Ok(())
}

/// The absence the UI should show: the latest one, unless the user closed it.
pub fn current_absence_notice(store: &dealsonar_store::Store) -> CoreResult<Option<AbsenceNotice>> {
    Ok(load_record(store)?
        .filter(|r| !r.dismissed)
        .map(|r| r.notice))
}

/// Remember that the user closed the notice for absence `id`. Returns whether it matched.
pub fn dismiss_absence(store: &dealsonar_store::Store, id: &str) -> CoreResult<bool> {
    match load_record(store)? {
        Some(mut record) if record.notice.id == id && !record.dismissed => {
            record.dismissed = true;
            save_record(store, &record)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Plain-text message shown to the user (also sent to Telegram once the catch-up is over).
pub fn absence_summary(notice: &AbsenceNotice) -> String {
    let who = match notice.kind {
        AbsenceKind::Sleep => "Máy đã tắt hoặc ngủ",
        AbsenceKind::AppClosed => "DealSonar đã tắt",
    };
    let (from, to) = (local_time(notice.from), local_time(notice.to));
    let (from_label, to_label) = if from.0 == to.0 {
        (from.1, to.1)
    } else {
        (
            format!("{} {}", from.1, from.0),
            format!("{} {}", to.1, to.0),
        )
    };
    format!(
        "{who} từ {from_label} đến {to_label} ({} trong giờ hoạt động). Đã quét bù {}/{} group. Bài đăng trong khoảng này có thể đã có người liên hệ trước.",
        format_duration(notice.active_ms),
        notice.groups_scanned,
        notice.groups_total,
    )
}

/// `("dd/MM", "HH:MM")` in the machine's local time zone.
fn local_time(ms: i64) -> (String, String) {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => (
            format!("{:02}/{:02}", dt.day(), dt.month()),
            format!("{:02}:{:02}", dt.hour(), dt.minute()),
        ),
        None => ("--/--".to_string(), "--:--".to_string()),
    }
}

fn format_duration(ms: i64) -> String {
    let minutes = (ms / MINUTE_MS).max(1);
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("{m} phút"),
        (h, 0) => format!("{h} giờ"),
        (h, m) => format!("{h} giờ {m} phút"),
    }
}
