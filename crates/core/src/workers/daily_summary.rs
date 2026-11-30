//! End-of-day Telegram summary: one message per local day, even when nothing matched, so a quiet
//! day can be told apart from a broken app.

use dealsonar_notify::{
    format_daily_summary_html, DailySummaryIncident, DailySummaryInput, DailySummaryRadarCount,
};

use super::health::is_within_active_hours;
use super::*;
use crate::dto::{AiHealthState, HealthStatus};

/// Settings key holding the local day (`YYYY-MM-DD`) of the last summary handed to the outbox.
pub const DAILY_SUMMARY_LAST_SENT_KEY: &str = "runtime.daily_summary_last_sent_day";

/// Used when `daily_summary_time` cannot be parsed.
const DEFAULT_SUMMARY_TIME: &str = "21:00";

/// Parse `HH:MM` (24h). Returns `None` for anything else.
pub fn parse_summary_time(raw: &str) -> Option<(u32, u32)> {
    let (h, m) = raw.trim().split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// Local calendar day of `now` as `YYYY-MM-DD`.
fn local_day_key(now: i64) -> String {
    Local
        .timestamp_millis_opt(now)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| (now.div_euclid(86_400_000)).to_string())
}

/// Whether the summary for the local day containing `now` should go out now.
///
/// Only the current local day is ever considered, so a summary missed while the app was off is
/// dropped once the day has passed. Local time is read the same way `is_within_active_hours`
/// does: from the time that day's window opens until the end of the day.
pub fn daily_summary_due(
    enabled: bool,
    summary_time: &str,
    last_sent_day: Option<&str>,
    telegram_configured: bool,
    now: i64,
) -> bool {
    if !enabled || !telegram_configured {
        return false;
    }
    if last_sent_day == Some(local_day_key(now).as_str()) {
        return false;
    }
    let (h, m) = parse_summary_time(summary_time)
        .or_else(|| parse_summary_time(DEFAULT_SUMMARY_TIME))
        .unwrap_or((21, 0));
    let from_summary_time_to_midnight = QuietHours {
        from: format!("{h:02}:{m:02}"),
        to: "23:59".to_string(),
    };
    is_within_active_hours(&from_summary_time_to_midnight, now)
}

/// Open problems worth a `⚠️` line, from the same health signals the app already tracks.
/// Nothing is reported while no radar is active: nothing is expected to run then.
pub fn daily_summary_incidents(
    health: &HealthStatus,
    active_radars: i64,
) -> Vec<DailySummaryIncident> {
    if active_radars <= 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    if !health.extension_connected {
        out.push(DailySummaryIncident::ExtensionDisconnected);
    }
    match health.facebook_session {
        FacebookSessionState::Ok => {
            if health.crawl_paused {
                out.push(DailySummaryIncident::ScanningPaused);
            } else if health.automatic_scanning == Some(false) {
                out.push(DailySummaryIncident::ScanningOff);
            }
        }
        FacebookSessionState::LoggedOut => out.push(DailySummaryIncident::FacebookLoggedOut),
        FacebookSessionState::Checkpoint => out.push(DailySummaryIncident::FacebookCheckpoint),
        FacebookSessionState::RateLimited => out.push(DailySummaryIncident::FacebookRateLimited),
    }
    match health.ai_state {
        AiHealthState::Ok => {}
        AiHealthState::NotConfigured => out.push(DailySummaryIncident::AiNotConfigured),
        AiHealthState::Error => out.push(DailySummaryIncident::AiError),
        AiHealthState::RateLimited => out.push(DailySummaryIncident::AiRateLimited),
        AiHealthState::DailyCapReached => out.push(DailySummaryIncident::AiDailyCapReached),
    }
    out
}

/// Gather the numbers for the local day containing `now`.
pub fn build_daily_summary_input(rt: &CoreRuntime, now: i64) -> CoreResult<DailySummaryInput> {
    let day_start = start_of_local_day_ms(now);
    // 30h after midnight is always inside the next local day, whatever DST does.
    let day_end = start_of_local_day_ms(day_start + 30 * 3_600_000);

    let read = rt.store.daily_read_counts(day_start, day_end)?;
    let by_radar = rt.store.daily_leads_by_radar(day_start, day_end)?;
    let unhandled_new = rt.store.count_new_leads_between(day_start, day_end)?;
    let active_radars = rt.store.count_active_radars()?;
    let followed_groups = rt.store.count_followed_sources()?;
    let health = rt.compute_health_status(now)?;

    let date_label = Local
        .timestamp_millis_opt(now)
        .single()
        .map(|dt| dt.format("%d/%m").to_string())
        .unwrap_or_default();

    Ok(DailySummaryInput {
        date_label,
        new_posts: read.new_posts.max(0) as u64,
        groups_scanned: read.groups_scanned.max(0) as u64,
        matched_by_radar: by_radar
            .into_iter()
            .map(|r| DailySummaryRadarCount {
                radar_name: r.radar_name,
                count: r.count.max(0) as u64,
            })
            .collect(),
        unhandled_new: unhandled_new.max(0) as u64,
        active_radars: active_radars.max(0) as u64,
        followed_groups: followed_groups.max(0) as u64,
        incidents: daily_summary_incidents(&health, active_radars),
    })
}

/// `(channel_id, chat_id)` of every healthy Telegram channel, as system alerts use.
fn telegram_targets(rt: &CoreRuntime) -> CoreResult<Vec<(String, i64)>> {
    Ok(rt
        .store
        .channel_list()?
        .into_iter()
        .filter(|ch| ch.kind == "telegram" && ch.state == "ok")
        .filter_map(|ch| {
            let chat_id = ch.config.get("chat_id").and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| v.as_i64())
            })?;
            Some((ch.id, chat_id))
        })
        .collect())
}

/// Put the summary for `now`'s local day into the outbox of every healthy Telegram channel.
/// Returns how many messages were queued.
pub fn queue_daily_summary(rt: &CoreRuntime, now: i64) -> CoreResult<usize> {
    let targets = telegram_targets(rt)?;
    if targets.is_empty() {
        return Ok(0);
    }
    let html = format_daily_summary_html(&build_daily_summary_input(rt, now)?);
    let mut queued = 0usize;
    for (channel_id, chat_id) in targets {
        let payload = serde_json::to_value(SendMessageRequest::html(chat_id, html.clone(), None))?;
        rt.enqueue_outbox_tracked(&EnqueueOutboxInput {
            id: None,
            channel_id,
            lead_id: None,
            kind: "system".to_string(),
            payload,
            next_try_at: now,
            now_ms: now,
        })?;
        queued += 1;
    }
    rt.outbox_wake.notify_one();
    Ok(queued)
}

/// One scheduler check. Queues today's summary when it is due and remembers the day so a restart
/// does not send it again. Returns whether a summary was queued.
pub fn run_daily_summary_tick(rt: &Arc<CoreRuntime>, now: i64) -> CoreResult<bool> {
    let settings = rt.load_settings()?;
    if !settings.daily_summary_enabled {
        return Ok(false);
    }
    let last_sent: Option<String> = rt.store.get_setting(DAILY_SUMMARY_LAST_SENT_KEY)?;
    let telegram_configured = !telegram_targets(rt)?.is_empty();
    if !daily_summary_due(
        true,
        &settings.daily_summary_time,
        last_sent.as_deref(),
        telegram_configured,
        now,
    ) {
        return Ok(false);
    }
    // `/pause` silences every notification; the summary goes out after `/resume` the same day.
    let paused = rt
        .store
        .get_setting::<bool>("telegram.notifications_paused")?
        .unwrap_or(false);
    if paused {
        return Ok(false);
    }

    if queue_daily_summary(rt, now)? == 0 {
        return Ok(false);
    }
    rt.store
        .set_setting(DAILY_SUMMARY_LAST_SENT_KEY, &local_day_key(now))?;
    Ok(true)
}

pub fn spawn_daily_summary_worker(
    rt: Arc<CoreRuntime>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        // The first tick fires at once, so an app started after the summary time catches up.
        let mut tick = tokio::time::interval(rt.config.health_check_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = tick.tick() => {
                    if !rt.shutting_down.load(Ordering::SeqCst) {
                        if let Err(err) = run_daily_summary_tick(&rt, now_ms()) {
                            tracing::warn!(error = %err, "daily summary check failed");
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32, day: u32) -> i64 {
        Local
            .with_ymd_and_hms(2026, 11, day, h, m, 0)
            .single()
            .expect("local time")
            .timestamp_millis()
    }

    #[test]
    fn before_summary_time_nothing_is_sent() {
        assert!(!daily_summary_due(
            true,
            "21:00",
            None,
            true,
            at(20, 59, 30)
        ));
        assert!(!daily_summary_due(true, "21:00", None, true, at(0, 5, 30)));
    }

    #[test]
    fn at_or_after_summary_time_and_not_yet_sent_it_is_sent() {
        assert!(daily_summary_due(true, "21:00", None, true, at(21, 0, 30)));
        assert!(daily_summary_due(true, "21:00", None, true, at(23, 59, 30)));
        // The app was started late: still today, still unsent.
        assert!(daily_summary_due(
            true,
            "21:00",
            Some("2026-11-29"),
            true,
            at(22, 30, 30)
        ));
    }

    #[test]
    fn already_sent_today_nothing_is_sent() {
        assert!(!daily_summary_due(
            true,
            "21:00",
            Some("2026-11-30"),
            true,
            at(21, 30, 30)
        ));
        assert!(!daily_summary_due(
            true,
            "21:00",
            Some("2026-11-30"),
            true,
            at(23, 59, 30)
        ));
    }

    #[test]
    fn missed_summary_of_a_past_day_is_dropped_and_next_day_waits_for_its_time() {
        // Nothing went out on the 29th. At 00:10 and 09:00 on the 30th the old summary stays
        // dropped; the new day's summary waits for 21:00.
        assert!(!daily_summary_due(true, "21:00", None, true, at(0, 10, 30)));
        assert!(!daily_summary_due(
            true,
            "21:00",
            Some("2026-11-28"),
            true,
            at(9, 0, 30)
        ));
        assert!(daily_summary_due(
            true,
            "21:00",
            Some("2026-11-28"),
            true,
            at(21, 0, 30)
        ));
    }

    #[test]
    fn disabled_or_without_telegram_nothing_is_sent() {
        assert!(!daily_summary_due(
            false,
            "21:00",
            None,
            true,
            at(22, 0, 30)
        ));
        assert!(!daily_summary_due(
            true,
            "21:00",
            None,
            false,
            at(22, 0, 30)
        ));
    }

    #[test]
    fn custom_and_invalid_times() {
        assert!(!daily_summary_due(true, "08:30", None, true, at(8, 29, 30)));
        assert!(daily_summary_due(true, "08:30", None, true, at(8, 30, 30)));
        // An unreadable time falls back to 21:00 instead of firing at once.
        assert!(!daily_summary_due(true, "soon", None, true, at(9, 0, 30)));
        assert!(daily_summary_due(true, "25:99", None, true, at(21, 0, 30)));
    }

    #[test]
    fn parse_summary_time_accepts_only_hh_mm() {
        assert_eq!(parse_summary_time("21:00"), Some((21, 0)));
        assert_eq!(parse_summary_time(" 7:05 "), Some((7, 5)));
        assert_eq!(parse_summary_time("24:00"), None);
        assert_eq!(parse_summary_time("12:60"), None);
        assert_eq!(parse_summary_time("1200"), None);
        assert_eq!(parse_summary_time(""), None);
    }
}
