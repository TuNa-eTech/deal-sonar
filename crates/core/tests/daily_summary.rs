//! Scheduling and content of the end-of-day Telegram summary.

use std::path::Path;
use std::sync::Arc;

use chrono::{Local, TimeZone};
use dealsonar_core::dto::{
    AiHealthState, CrawlPauseReason, FacebookSessionState, HealthStatus, SettingsPatch,
};
use dealsonar_core::workers::{
    daily_summary_incidents, run_daily_summary_tick, DAILY_SUMMARY_LAST_SENT_KEY,
};
use dealsonar_core::{CoreConfig, CoreService, CoreServiceBuilder};
use dealsonar_notify::{DailySummaryIncident, InMemorySecretStore};
use dealsonar_store::Store;
use serde_json::json;

fn at(day: u32, h: u32, m: u32) -> i64 {
    Local
        .with_ymd_and_hms(2026, 11, day, h, m, 0)
        .single()
        .expect("local time")
        .timestamp_millis()
}

fn open(dir: &Path) -> CoreService {
    let store = Store::open(dir.join("db.sqlite3"), dir.join("backups")).expect("open store");
    CoreServiceBuilder::new(store)
        .with_config(CoreConfig {
            data_dir: dir.join("data"),
            spawn_background_workers: false,
            ..CoreConfig::default()
        })
        .with_secrets(Arc::new(InMemorySecretStore::new()))
        .start()
        .expect("start service")
}

fn add_telegram(service: &CoreService) {
    service
        .store()
        .channel_create("telegram", "Bot", &json!({ "chat_id": "42" }), at(1, 0, 0))
        .expect("create channel");
}

fn pending(service: &CoreService) -> usize {
    service.health_get().expect("health").outbox_pending
}

fn queued_text(service: &CoreService) -> String {
    let item = service
        .store()
        .claim_due_outbox(i64::MAX / 2)
        .expect("claim")
        .expect("one queued message");
    item.payload["text"].as_str().expect("text").to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_sent_before_the_summary_time() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);

    assert!(!run_daily_summary_tick(service.runtime(), at(30, 20, 59)).unwrap());
    assert_eq!(pending(&service), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sends_once_after_the_summary_time_even_with_no_leads() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);

    assert!(run_daily_summary_tick(service.runtime(), at(30, 21, 0)).unwrap());
    assert_eq!(pending(&service), 1);
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 21, 1)).unwrap());
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 23, 59)).unwrap());
    assert_eq!(pending(&service), 1);

    let text = queued_text(&service);
    assert!(text.contains("Tổng kết hôm nay (30/11)"), "{text}");
    assert!(
        text.contains("Hôm nay chưa đọc được bài nào: chưa có radar nào đang bật"),
        "{text}"
    );
    assert!(text.contains("Chưa xử lý: 0 tin mới"), "{text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_after_sending_does_not_send_again() {
    let tmp = tempfile::tempdir().unwrap();
    {
        let service = open(tmp.path());
        add_telegram(&service);
        assert!(run_daily_summary_tick(service.runtime(), at(30, 21, 5)).unwrap());
        let sent: Option<String> = service
            .store()
            .get_setting(DAILY_SUMMARY_LAST_SENT_KEY)
            .unwrap();
        assert_eq!(sent.as_deref(), Some("2026-11-30"));
    }

    let restarted = open(tmp.path());
    assert!(!run_daily_summary_tick(restarted.runtime(), at(30, 22, 0)).unwrap());
    // Only the message from before the restart is in the outbox.
    assert_eq!(pending(&restarted), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_started_late_sends_at_the_first_check_of_the_day() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);
    assert!(run_daily_summary_tick(service.runtime(), at(30, 22, 40)).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missed_day_is_dropped_and_the_new_day_sends_at_its_own_time() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);
    assert!(run_daily_summary_tick(service.runtime(), at(28, 21, 0)).unwrap());

    // The app was off on the 29th. On the 30th, before 21:00, nothing old is sent.
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 0, 10)).unwrap());
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 20, 59)).unwrap());
    assert_eq!(pending(&service), 1);

    assert!(run_daily_summary_tick(service.runtime(), at(30, 21, 0)).unwrap());
    assert_eq!(pending(&service), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_sent_without_a_telegram_channel() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 22, 0)).unwrap());
    assert_eq!(pending(&service), 0);
    // It was not marked as sent, so it goes out once Telegram is connected the same evening.
    add_telegram(&service);
    assert!(run_daily_summary_tick(service.runtime(), at(30, 22, 1)).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabled_setting_and_paused_notifications_block_sending() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);

    service
        .settings_set(SettingsPatch {
            daily_summary_enabled: Some(false),
            ..SettingsPatch::default()
        })
        .unwrap();
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 22, 0)).unwrap());

    service
        .settings_set(SettingsPatch {
            daily_summary_enabled: Some(true),
            ..SettingsPatch::default()
        })
        .unwrap();
    service
        .store()
        .set_setting("telegram.notifications_paused", &true)
        .unwrap();
    assert!(!run_daily_summary_tick(service.runtime(), at(30, 22, 0)).unwrap());

    service
        .store()
        .set_setting("telegram.notifications_paused", &false)
        .unwrap();
    assert!(run_daily_summary_tick(service.runtime(), at(30, 22, 5)).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_time_is_honoured_and_bad_time_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);

    let saved = service
        .settings_set(SettingsPatch {
            daily_summary_time: Some("8:30".to_string()),
            ..SettingsPatch::default()
        })
        .unwrap();
    assert_eq!(saved.daily_summary_time, "08:30");
    assert!(service
        .settings_set(SettingsPatch {
            daily_summary_time: Some("24:10".to_string()),
            ..SettingsPatch::default()
        })
        .is_err());
    assert_eq!(service.settings_get().unwrap().daily_summary_time, "08:30");

    assert!(!run_daily_summary_tick(service.runtime(), at(30, 8, 29)).unwrap());
    assert!(run_daily_summary_tick(service.runtime(), at(30, 8, 30)).unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settings_saved_before_this_feature_still_load_with_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    let mut legacy = serde_json::to_value(service.settings_get().unwrap()).unwrap();
    let fields = legacy.as_object_mut().unwrap();
    fields.remove("daily_summary_enabled");
    fields.remove("daily_summary_time");
    service
        .store()
        .set_setting("app.settings", &legacy)
        .unwrap();

    let loaded = service.settings_get().unwrap();
    assert!(loaded.daily_summary_enabled);
    assert_eq!(loaded.daily_summary_time, "21:00");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_test_queues_without_using_up_the_daily_slot() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    assert!(!service.daily_summary_send_test().unwrap().ok);
    assert_eq!(pending(&service), 0);

    add_telegram(&service);
    assert!(service.daily_summary_send_test().unwrap().ok);
    assert_eq!(pending(&service), 1);
    assert!(run_daily_summary_tick(service.runtime(), at(30, 22, 0)).unwrap());
}

fn healthy(service: &CoreService) -> HealthStatus {
    let mut h = service.health_get().unwrap();
    h.extension_connected = true;
    h.facebook_session = FacebookSessionState::Ok;
    h.crawl_paused = false;
    h.crawl_pause_reason = None;
    h.automatic_scanning = Some(true);
    h.ai_state = AiHealthState::Ok;
    h
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn incidents_follow_the_health_signals() {
    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    let base = healthy(&service);
    assert!(daily_summary_incidents(&base, 1).is_empty());

    let mut h = base.clone();
    h.extension_connected = false;
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::ExtensionDisconnected]
    );
    // No active radar: nothing is expected to run, so nothing is reported.
    assert!(daily_summary_incidents(&h, 0).is_empty());

    let mut h = base.clone();
    h.facebook_session = FacebookSessionState::LoggedOut;
    h.crawl_paused = true;
    h.crawl_pause_reason = Some(CrawlPauseReason::LoggedOut);
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::FacebookLoggedOut]
    );
    h.facebook_session = FacebookSessionState::Checkpoint;
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::FacebookCheckpoint]
    );

    let mut h = base.clone();
    h.automatic_scanning = Some(false);
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::ScanningOff]
    );
    h.crawl_paused = true;
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::ScanningPaused]
    );

    let mut h = base.clone();
    h.ai_state = AiHealthState::Error;
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![DailySummaryIncident::AiError]
    );
    h.extension_connected = false;
    assert_eq!(
        daily_summary_incidents(&h, 1),
        vec![
            DailySummaryIncident::ExtensionDisconnected,
            DailySummaryIncident::AiError
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn summary_text_reports_the_days_reads_matches_and_problems() {
    use dealsonar_store::{
        AuthorInput, CrawlRunInput, CreateLeadInput, CreateRadarDraftInput, DiscoveredSourceInput,
        EvaluationUpsertInput, MatchPolicy, NewPost, NotifyConfig,
    };
    use std::collections::BTreeMap;

    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);
    let store = service.store();
    let now = at(30, 21, 0);
    let t = at(30, 10, 0);

    let source_id = store
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: "g1".to_string(),
                name: "Group 1".to_string(),
                url: "https://www.facebook.com/groups/g1".to_string(),
                privacy: None,
                member_count: None,
            }],
            Some(true),
            None,
            t,
        )
        .unwrap()
        .source_ids[0]
        .clone();
    store
        .record_crawl_run(&CrawlRunInput {
            id: "run1".to_string(),
            source_id: source_id.clone(),
            reason: "scheduled".to_string(),
            status: "ok".to_string(),
            started_at: t,
            ended_at: Some(t + 1_000),
            posts_seen: 12,
            posts_new: 1,
            page_loads: 1,
            strategy: None,
            error: None,
            posts_dropped: 0,
        })
        .unwrap();
    let radar = store
        .radar_create_draft(&CreateRadarDraftInput {
            id: None,
            name: "Thuê <căn hộ> & nhà".to_string(),
            template_id: None,
            description: "mô tả".to_string(),
            language_hint: Some("vi".to_string()),
            user_profession: None,
            fields: Vec::new(),
            match_policy: MatchPolicy::default(),
            notify: NotifyConfig::default(),
            source_ids: vec![source_id.clone()],
            now_ms: t,
        })
        .unwrap();
    store
        .radar_set_status(&radar.radar.id, "active", t)
        .unwrap();
    let (post, _) = store
        .insert_post(&NewPost {
            id: None,
            platform: "facebook".to_string(),
            external_id: "p1".to_string(),
            source_id: source_id.clone(),
            author: Some(AuthorInput {
                external_id: Some("u1".to_string()),
                name: "A".to_string(),
                is_anonymous: false,
            }),
            permalink: "https://www.facebook.com/groups/g1/posts/p1/".to_string(),
            text: Some("bài".to_string()),
            text_norm: Some("bài".to_string()),
            text_fold: Some("bai".to_string()),
            text_truncated: false,
            lang: Some("vi".to_string()),
            content_hash: "h1".to_string(),
            simhash: 1,
            attachments: None,
            counts: None,
            extracted_phones: Vec::new(),
            created_at: Some(t),
            captured_at: t,
            strategy: "network".to_string(),
            first_run_id: None,
        })
        .unwrap();
    let evaluation = store
        .upsert_evaluation(&EvaluationUpsertInput {
            id: None,
            post_id: post.id.clone(),
            radar_version_id: radar.current_version.id.clone(),
            state: "done".to_string(),
            decided_by: Some("ai".to_string()),
            verdict: Some("match".to_string()),
            reject_reason: None,
            score: Some(0.9),
            intent: None,
            author_role: None,
            summary: Some("khớp".to_string()),
            reason: None,
            fields: Some(BTreeMap::new()),
            ruleset_id: None,
            ai_call_id: None,
            is_preview: false,
            created_at: t,
            decided_at: Some(t),
        })
        .unwrap();
    store
        .create_lead(&CreateLeadInput {
            id: None,
            radar_id: radar.radar.id.clone(),
            radar_version_id: radar.current_version.id.clone(),
            post_id: post.id,
            evaluation_id: evaluation.id,
            contact_id: None,
            status: "new".to_string(),
            score: 0.9,
            summary: "khớp".to_string(),
            fields: BTreeMap::new(),
            also_seen_in: None,
            notified_at: None,
            follow_up_at: None,
            note: None,
            tags: None,
            now_ms: t + 5_000,
        })
        .unwrap();

    assert!(run_daily_summary_tick(service.runtime(), now).unwrap());
    let text = queued_text(&service);
    assert!(text.contains("Tổng kết hôm nay (30/11)"), "{text}");
    assert!(text.contains("Đã đọc 1 bài mới ở 1 group"), "{text}");
    assert!(
        text.contains("Tin khớp: 1 (Thuê &lt;căn hộ&gt; &amp; nhà: 1)"),
        "{text}"
    );
    assert!(text.contains("Chưa xử lý: 1 tin mới"), "{text}");
    // No Chrome is connected in this test, and a radar is active.
    assert!(text.contains("⚠️ Không thấy Chrome"), "{text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scanning_with_no_new_posts_is_not_reported_as_unread() {
    use dealsonar_store::{CrawlRunInput, DiscoveredSourceInput};

    let tmp = tempfile::tempdir().unwrap();
    let service = open(tmp.path());
    add_telegram(&service);
    let store = service.store();
    let t = at(30, 10, 0);
    let source_id = store
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: "quiet".to_string(),
                name: "Group yên ắng".to_string(),
                url: "https://www.facebook.com/groups/quiet".to_string(),
                privacy: None,
                member_count: None,
            }],
            Some(true),
            None,
            t,
        )
        .unwrap()
        .source_ids[0]
        .clone();
    // One finished scan that found only posts already known, one preview scan, one failed scan.
    for (id, reason, status, offset) in [
        ("q1", "scheduled", "empty", 0),
        ("q2", "preview", "ok", 1),
        ("q3", "scheduled", "error", 2),
    ] {
        store
            .record_crawl_run(&CrawlRunInput {
                id: id.to_string(),
                source_id: source_id.clone(),
                reason: reason.to_string(),
                status: status.to_string(),
                started_at: t + offset * 60_000,
                ended_at: Some(t + offset * 60_000 + 1_000),
                posts_seen: 9,
                posts_new: 0,
                page_loads: 1,
                strategy: None,
                error: None,
                posts_dropped: 0,
            })
            .unwrap();
    }

    assert!(run_daily_summary_tick(service.runtime(), at(30, 21, 0)).unwrap());
    let text = queued_text(&service);
    assert!(
        text.contains("Đã quét 1 group, hôm nay chưa có bài mới"),
        "{text}"
    );
    assert!(!text.contains("chưa đọc được bài nào"), "{text}");
    assert!(!text.contains("Đã đọc"), "{text}");
}
