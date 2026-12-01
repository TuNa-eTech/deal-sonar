//! Absence detection and catch-up: the machine slept or DealSonar was closed during active hours,
//! the missed stretch is recorded, the catch-up scan is followed, and Telegram hears about it once.

use chrono::{Local, TimeZone};
use dealsonar_core::dto::{
    AbsenceCatchup, AbsenceKind, CreateRadarDraftInput, FieldDef, FieldType, MatchPolicy,
    QuietHours, RadarStatus, WantIntent,
};
use dealsonar_core::workers::{
    absence_summary, absence_tick, active_overlap_ms, check_for_absence, refresh_absence_catchup,
    CATCHUP_WINDOW_MS,
};
use dealsonar_core::{CoreConfig, CoreService, CoreServiceBuilder};
use dealsonar_store::models::{now_ms, CrawlRunInput, DiscoveredSourceInput};
use serde_json::json;

const MIN: i64 = 60_000;

fn start(data_dir: &std::path::Path) -> CoreService {
    CoreServiceBuilder::open_for_test(CoreConfig {
        data_dir: data_dir.to_owned(),
        spawn_background_workers: false,
        ..CoreConfig::default()
    })
    .expect("open")
    .start()
    .expect("start")
}

/// A fixed local time on one day (default active hours are 07:00-23:00).
fn at(day: u32, hour: u32, minute: u32) -> i64 {
    Local
        .with_ymd_and_hms(2020, 3, day, hour, minute, 0)
        .single()
        .expect("unambiguous local time")
        .timestamp_millis()
}

fn draft(source_ids: Vec<String>) -> CreateRadarDraftInput {
    CreateRadarDraftInput {
        name: "Khách thuê".into(),
        template_id: None,
        description: "Người cần thuê căn hộ".into(),
        user_profession: None,
        language_hint: None,
        fields: vec![FieldDef {
            key: "area".into(),
            label: "Khu vực".into(),
            r#type: FieldType::Location,
            description: "Khu vực cần thuê".into(),
            required: false,
            options: None,
            show_in_alert: true,
            order: 1,
        }],
        match_policy: MatchPolicy {
            want_intent: WantIntent::Demand,
            exclude_roles: vec![],
            hard_filters: vec![],
            assumptions: vec![],
            condition: None,
        },
        source_ids,
        notify: None,
    }
}

/// Followed groups of one active radar; returns their ids.
async fn follow_groups(core: &CoreService, count: usize) -> Vec<String> {
    let sources: Vec<_> = (0..count)
        .map(|i| DiscoveredSourceInput {
            platform: "facebook".into(),
            kind: "group".into(),
            external_id: format!("g{i}"),
            name: format!("Nhóm {i}"),
            url: format!("https://www.facebook.com/groups/g{i}"),
            privacy: None,
            member_count: None,
        })
        .collect();
    core.store()
        .upsert_discovered_sources(&sources, Some(true), Some("Profile 1"), now_ms())
        .unwrap();
    let ids: Vec<String> = core
        .source_list()
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    let radar = core.radar_create_draft(draft(ids.clone())).unwrap();
    core.radar_set_status(&radar.radar.id, RadarStatus::Active)
        .await
        .unwrap();
    ids
}

fn scan(core: &CoreService, source_id: &str, at_ms: i64) {
    core.store()
        .record_crawl_run(&CrawlRunInput {
            id: format!("run-{source_id}-{at_ms}"),
            source_id: source_id.to_string(),
            reason: "scheduled".into(),
            status: "ok".into(),
            started_at: at_ms,
            ended_at: Some(at_ms + 10_000),
            posts_seen: 3,
            posts_new: 1,
            page_loads: 1,
            strategy: None,
            error: None,
            posts_dropped: 0,
        })
        .unwrap();
}

fn add_telegram_channel(core: &CoreService) {
    core.store()
        .channel_create(
            "telegram",
            "Điện thoại",
            &json!({ "chat_id": "42" }),
            now_ms(),
        )
        .unwrap();
}

fn queued_messages(core: &CoreService) -> usize {
    core.health_get().unwrap().outbox_pending
}

/// Mark the machine alive at `t0` and let it sleep until `t1` (a sleep seen by the periodic loop).
fn sleep_between(core: &CoreService, t0: i64, t1: i64) {
    let rt = core.runtime();
    assert!(check_for_absence(rt, AbsenceKind::Sleep, t0)
        .unwrap()
        .is_none());
    absence_tick(rt, t1).unwrap();
}

#[test]
fn active_time_counts_only_the_part_inside_active_hours() {
    let hours = QuietHours {
        from: "07:00".into(),
        to: "23:00".into(),
    };
    // Entirely at night: nothing was missed.
    assert_eq!(active_overlap_ms(&hours, at(10, 23, 30), at(11, 6, 30)), 0);
    // Straddling the start of active hours: only 07:00-08:00 counts.
    assert_eq!(
        active_overlap_ms(&hours, at(11, 5, 0), at(11, 8, 0)),
        60 * MIN
    );
    // Straddling the end of active hours: 21:00-23:00, counting the closing minute like
    // `is_within_active_hours` does.
    assert_eq!(
        active_overlap_ms(&hours, at(10, 21, 0), at(10, 23, 30)),
        121 * MIN
    );
    // Fully inside, and an empty/backwards range.
    assert_eq!(
        active_overlap_ms(&hours, at(10, 9, 0), at(10, 9, 45)),
        45 * MIN
    );
    assert_eq!(active_overlap_ms(&hours, at(10, 9, 0), at(10, 8, 0)), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clock_jump_in_the_loop_is_recorded_as_sleep() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    follow_groups(&core, 3).await;

    // A normal minute and a short pause are not absences.
    let rt = core.runtime();
    assert!(check_for_absence(rt, AbsenceKind::Sleep, at(10, 10, 0))
        .unwrap()
        .is_none());
    assert!(check_for_absence(rt, AbsenceKind::Sleep, at(10, 10, 1))
        .unwrap()
        .is_none());
    assert!(check_for_absence(rt, AbsenceKind::Sleep, at(10, 10, 10))
        .unwrap()
        .is_none());
    assert!(core.health_get().unwrap().absence.is_none());

    // The laptop was closed from 10:10 to 12:30.
    absence_tick(rt, at(10, 12, 30)).unwrap();
    let notice = core.health_get().unwrap().absence.expect("absence");
    assert_eq!(notice.kind, AbsenceKind::Sleep);
    assert_eq!((notice.from, notice.to), (at(10, 10, 10), at(10, 12, 30)));
    assert_eq!(notice.active_ms, 140 * MIN);
    assert_eq!(notice.catchup, AbsenceCatchup::Scanning);
    assert_eq!((notice.groups_scanned, notice.groups_total), (0, 3));

    let text = absence_summary(&notice);
    assert!(text
        .starts_with("Máy đã tắt hoặc ngủ từ 10:10 đến 12:30 (2 giờ 20 phút trong giờ hoạt động)"));
    assert!(text.contains("Đã quét bù 0/3 group"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_alive_mark_at_startup_is_recorded_as_app_closed() {
    let dir = tempfile::tempdir().unwrap();
    {
        let core = start(dir.path());
        follow_groups(&core, 2).await;
        // Active all day so the result does not depend on when the test runs.
        let mut settings = core.runtime().load_settings().unwrap();
        settings.crawl_policy.active_hours = QuietHours {
            from: "00:00".into(),
            to: "23:59".into(),
        };
        core.runtime().save_settings(&settings).unwrap();
        // The last "still alive" mark was written two hours ago.
        core.store()
            .set_setting("runtime.alive_at", &(now_ms() - 120 * MIN))
            .unwrap();
        core.shutdown().await.unwrap();
    }

    let restarted = start(dir.path());
    let notice = restarted.health_get().unwrap().absence.expect("absence");
    assert_eq!(notice.kind, AbsenceKind::AppClosed);
    assert!(notice.active_ms >= 119 * MIN);
    assert_eq!((notice.groups_scanned, notice.groups_total), (0, 2));
    assert_eq!(notice.catchup, AbsenceCatchup::Scanning);
    assert!(absence_summary(&notice).starts_with("DealSonar đã tắt từ "));

    // A quick restart is not an absence.
    restarted.shutdown().await.unwrap();
    drop(restarted);
    let again = start(dir.path());
    let after = again.health_get().unwrap().absence.expect("same absence");
    assert_eq!(
        after.id, notice.id,
        "the earlier notice is still the latest"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_absence_entirely_outside_active_hours_is_not_reported() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    follow_groups(&core, 3).await;
    add_telegram_channel(&core);

    sleep_between(&core, at(10, 23, 30), at(11, 6, 30));
    assert!(core.health_get().unwrap().absence.is_none());
    refresh_absence_catchup(core.runtime(), at(11, 7, 30)).unwrap();
    assert_eq!(queued_messages(&core), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_absence_across_the_start_of_active_hours_counts_only_the_active_part() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    follow_groups(&core, 3).await;

    sleep_between(&core, at(10, 22, 40), at(11, 7, 20));
    let notice = core.health_get().unwrap().absence.expect("absence");
    // 22:40-23:00 (inclusive of the closing minute) plus 07:00-07:20.
    assert_eq!(notice.active_ms, 41 * MIN);
    assert_eq!((notice.from, notice.to), (at(10, 22, 40), at(11, 7, 20)));
    assert!(absence_summary(&notice).contains("22:40 10/03 đến 07:20 11/03"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn catchup_finishes_when_every_group_was_scanned_after_the_absence() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    let ids = follow_groups(&core, 3).await;
    let rt = core.runtime();
    let to = at(10, 12, 30);
    sleep_between(&core, at(10, 10, 0), to);

    // A scan from before the absence does not count.
    scan(&core, &ids[0], at(10, 9, 55));
    assert!(!refresh_absence_catchup(rt, to + MIN).unwrap());

    scan(&core, &ids[0], to + 2 * MIN);
    scan(&core, &ids[1], to + 3 * MIN);
    assert!(refresh_absence_catchup(rt, to + 4 * MIN).unwrap());
    let mid = core.health_get().unwrap().absence.unwrap();
    assert_eq!(mid.catchup, AbsenceCatchup::Scanning);
    assert_eq!((mid.groups_scanned, mid.groups_total), (2, 3));

    scan(&core, &ids[2], to + 5 * MIN);
    assert!(refresh_absence_catchup(rt, to + 6 * MIN).unwrap());
    let done = core.health_get().unwrap().absence.unwrap();
    assert_eq!(done.catchup, AbsenceCatchup::Done);
    assert_eq!((done.groups_scanned, done.groups_total), (3, 3));
    assert!(!refresh_absence_catchup(rt, to + 7 * MIN).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn catchup_ends_after_sixty_minutes_even_if_groups_are_left() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    let ids = follow_groups(&core, 3).await;
    let rt = core.runtime();
    let to = at(10, 12, 30);
    sleep_between(&core, at(10, 10, 0), to);
    scan(&core, &ids[0], to + 5 * MIN);

    refresh_absence_catchup(rt, to + CATCHUP_WINDOW_MS - MIN).unwrap();
    assert_eq!(
        core.health_get().unwrap().absence.unwrap().catchup,
        AbsenceCatchup::Scanning
    );

    refresh_absence_catchup(rt, to + CATCHUP_WINDOW_MS).unwrap();
    let done = core.health_get().unwrap().absence.unwrap();
    assert_eq!(done.catchup, AbsenceCatchup::Done);
    assert_eq!((done.groups_scanned, done.groups_total), (1, 3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn telegram_gets_one_message_per_long_absence_after_the_catchup() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    let ids = follow_groups(&core, 2).await;
    add_telegram_channel(&core);
    let rt = core.runtime();
    let to = at(10, 12, 30);
    sleep_between(&core, at(10, 11, 0), to);

    // Nothing is sent while the catch-up is running.
    scan(&core, &ids[0], to + 2 * MIN);
    refresh_absence_catchup(rt, to + 3 * MIN).unwrap();
    assert_eq!(queued_messages(&core), 0);

    scan(&core, &ids[1], to + 4 * MIN);
    refresh_absence_catchup(rt, to + 5 * MIN).unwrap();
    assert_eq!(queued_messages(&core), 1);

    // Repeated passes, a dismissal and later timeouts never send it again.
    for extra in [6, 30, 70, 200] {
        refresh_absence_catchup(rt, to + extra * MIN).unwrap();
    }
    core.absence_dismiss(&core.health_get().unwrap().absence.unwrap().id)
        .unwrap();
    refresh_absence_catchup(rt, to + 300 * MIN).unwrap();
    assert_eq!(queued_messages(&core), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn telegram_is_silent_for_absences_under_thirty_minutes_of_active_time() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    let ids = follow_groups(&core, 1).await;
    add_telegram_channel(&core);
    let rt = core.runtime();
    let to = at(10, 12, 0);
    sleep_between(&core, at(10, 11, 35), to); // 25 minutes

    let notice = core
        .health_get()
        .unwrap()
        .absence
        .expect("still shown in the app");
    assert_eq!(notice.active_ms, 25 * MIN);

    scan(&core, &ids[0], to + MIN);
    refresh_absence_catchup(rt, to + 2 * MIN).unwrap();
    assert_eq!(
        core.health_get().unwrap().absence.unwrap().catchup,
        AbsenceCatchup::Done
    );
    assert_eq!(queued_messages(&core), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_gap_during_catchup_extends_the_same_absence() {
    let dir = tempfile::tempdir().unwrap();
    let core = start(dir.path());
    follow_groups(&core, 2).await;
    let rt = core.runtime();
    sleep_between(&core, at(10, 10, 0), at(10, 11, 0));
    let first = core.health_get().unwrap().absence.unwrap();

    // Closed again before the catch-up finished.
    absence_tick(rt, at(10, 12, 0)).unwrap();
    let merged = core.health_get().unwrap().absence.unwrap();
    assert_eq!(merged.id, first.id);
    assert_eq!((merged.from, merged.to), (first.from, at(10, 12, 0)));
    assert_eq!(merged.active_ms, 120 * MIN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dismissed_notice_stays_closed_across_restarts_but_a_new_absence_shows() {
    let dir = tempfile::tempdir().unwrap();
    let first_id;
    {
        let core = start(dir.path());
        follow_groups(&core, 1).await;
        sleep_between(&core, at(10, 10, 0), at(10, 12, 0));
        first_id = core.health_get().unwrap().absence.unwrap().id;

        // A wrong id closes nothing.
        assert!(core
            .absence_dismiss("absence-other")
            .unwrap()
            .absence
            .is_some());
        assert!(core.absence_dismiss(&first_id).unwrap().absence.is_none());
        // The test clock is in the past; keep the restart itself from looking like an absence.
        core.store()
            .set_setting("runtime.alive_at", &now_ms())
            .unwrap();
        core.shutdown().await.unwrap();
    }

    let restarted = start(dir.path());
    assert!(restarted.health_get().unwrap().absence.is_none());

    // The next absence is a different one and is shown.
    sleep_between(&restarted, at(11, 9, 0), at(11, 11, 0));
    let next = restarted.health_get().unwrap().absence.unwrap();
    assert_ne!(next.id, first_id);
}
