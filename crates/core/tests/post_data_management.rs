//! Raw post data management in the core: recovery of posts stored but never evaluated, the
//! retention range, manual content purge, storage stats, and crawl-run traceability over IPC.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use dealsonar_ai_bridge::MockAiProvider;
use dealsonar_core::dto::{
    AuthorRole, CreateRadarDraftInput, FieldDef, FieldType, LeadFilterQuery, MatchPolicy,
    RadarStatus, SettingsPatch, WantIntent,
};
use dealsonar_core::pipeline::{ingest_raw_post, IngestPostOutcome};
use dealsonar_core::{CoreConfig, CoreError, CoreService, CoreServiceBuilder, OsNotification};
use dealsonar_protocol::ipc::{IpcEndpoint, IpcStream};
use dealsonar_protocol::{
    parse_envelope, write_envelope_async, AuthorInfo, Body, CrawlReason, CrawlStatus, Envelope,
    ExtractionInfo, ExtractionStrategy, RawPost, SourceRef, MAX_EXT_TO_HOST_BYTES,
};
use dealsonar_rules::normalize_text;
use dealsonar_store::models::{now_ms, AuthorInput, DiscoveredSourceInput, NewPost, SourceRecord};
use dealsonar_store::Store;

const HOUR: i64 = 3_600_000;
const MATCHING_TEXT: &str =
    "Mình cần thuê căn hộ 2PN Cầu Giấy tài chính 10 triệu/tháng dọn vào ngay LH 0912999888";

fn raw_post(post_id: &str, text: &str, captured_at: i64) -> RawPost {
    RawPost {
        platform: "facebook".to_string(),
        source_external_id: "grp_data".to_string(),
        post_id: post_id.to_string(),
        permalink: format!("https://www.facebook.com/groups/grp_data/posts/{post_id}"),
        author: AuthorInfo {
            name: "Thu Hà".to_string(),
            external_id: Some(format!("uid_{post_id}")),
            is_anonymous: false,
        },
        text: text.to_string(),
        text_truncated: false,
        attachments: Vec::new(),
        created_at: Some(captured_at - 60_000),
        captured_at,
        counts: None,
        extraction: ExtractionInfo {
            strategy: ExtractionStrategy::Network,
            profile_rev: 1,
        },
    }
}

/// Store `raw` the way T0 does, but stop there: the state left when ingestion failed right
/// after `insert_post`.
fn store_without_evaluating(store: &Store, source: &SourceRecord, raw: &RawPost) -> String {
    let norm = normalize_text(&raw.text);
    store
        .insert_post(&NewPost {
            id: None,
            platform: raw.platform.clone(),
            external_id: raw.post_id.clone(),
            source_id: source.id.clone(),
            author: Some(AuthorInput {
                external_id: raw.author.external_id.clone(),
                name: raw.author.name.clone(),
                is_anonymous: false,
            }),
            permalink: raw.permalink.clone(),
            text: Some(raw.text.clone()),
            text_norm: Some(norm.text_norm),
            text_fold: Some(norm.text_fold),
            text_truncated: false,
            lang: Some(norm.lang),
            content_hash: norm.content_hash,
            simhash: norm.simhash,
            attachments: None,
            counts: None,
            extracted_phones: Vec::new(),
            created_at: raw.created_at,
            captured_at: raw.captured_at,
            strategy: "network".to_string(),
            first_run_id: None,
        })
        .expect("insert_post")
        .0
        .id
}

fn start(tmp: &tempfile::TempDir, ipc_endpoint: Option<IpcEndpoint>) -> CoreService {
    CoreServiceBuilder::new(Store::open_in_memory().expect("store"))
        .with_config(CoreConfig {
            data_dir: tmp.path().join("data"),
            ipc_endpoint,
            batch_trigger_count: 1,
            batch_max_wait_ms: 0,
            spawn_background_workers: false,
            ..CoreConfig::default()
        })
        .with_ai_provider(Arc::new(MockAiProvider::new()))
        .start()
        .expect("start service")
}

fn seed_source(service: &CoreService) -> SourceRecord {
    let id = service
        .store()
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: "grp_data".to_string(),
                name: "Thuê nhà Cầu Giấy".to_string(),
                url: "https://www.facebook.com/groups/grp_data".to_string(),
                privacy: Some("public".to_string()),
                member_count: None,
            }],
            Some(true),
            None,
            now_ms(),
        )
        .expect("source")
        .source_ids[0]
        .clone();
    service.store().source_get(&id).unwrap().unwrap()
}

async fn active_radar(service: &CoreService, source_id: &str) -> String {
    let draft = service
        .radar_create_draft(CreateRadarDraftInput {
            name: "Khách thuê".to_string(),
            template_id: None,
            description: "Tìm khách cần thuê căn hộ Cầu Giấy".to_string(),
            language_hint: Some("vi".to_string()),
            user_profession: Some("Môi giới cho thuê".to_string()),
            fields: vec![FieldDef {
                key: "budget".to_string(),
                label: "Ngân sách".to_string(),
                r#type: FieldType::Money,
                description: "Ngân sách thuê".to_string(),
                required: false,
                options: None,
                show_in_alert: true,
                order: 0,
            }],
            match_policy: MatchPolicy {
                want_intent: WantIntent::Demand,
                exclude_roles: vec![AuthorRole::Peer],
                hard_filters: Vec::new(),
                assumptions: Vec::new(),
                condition: None,
            },
            source_ids: vec![source_id.to_string()],
            notify: None,
        })
        .expect("draft");
    service
        .radar_set_status(&draft.radar.id, RadarStatus::Active)
        .await
        .expect("activate");
    draft.radar.id
}

fn count(service: &CoreService, table: &str) -> i64 {
    service.store().table_row_counts().unwrap()[table]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_post_stored_but_never_evaluated_is_evaluated_silently_when_seen_again() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start(&tmp, None);
    let notified: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&notified);
    service.set_os_notification_hook(Some(Arc::new(move |n: OsNotification| {
        sink.lock().unwrap().push(n.lead_id);
    })));
    let source = seed_source(&service);
    let radar_id = active_radar(&service, &source.id).await;
    let now = now_ms();

    let orphan = raw_post("orphan", MATCHING_TEXT, now - 1_000);
    store_without_evaluating(service.store(), &source, &orphan);
    assert_eq!(count(&service, "evaluations"), 0);

    // The extension retries the chunk: the post is already stored.
    let outcome = ingest_raw_post(service.runtime(), &source, &orphan, now).expect("ingest");
    assert!(matches!(outcome, IngestPostOutcome::DuplicateStored(_)));
    assert_eq!(count(&service, "evaluations"), 1, "evaluated on the retry");
    service.tick_workers_now().await.expect("tick");

    let leads = service
        .lead_list(LeadFilterQuery {
            radar_id: Some(radar_id.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(leads.items.len(), 1, "the recovered post reached a verdict");
    assert!(notified.lock().unwrap().is_empty(), "recovery stays silent");
    assert_eq!(count(&service, "outbox"), 0);

    // Seen a third time: already evaluated, nothing new happens.
    ingest_raw_post(service.runtime(), &source, &orphan, now).expect("ingest");
    assert_eq!(count(&service, "evaluations"), 1);

    // Control: a genuinely new post on the same radar does notify.
    let fresh = raw_post(
        "fresh",
        "Gia đình trẻ cần thuê căn hộ 2PN khu Dịch Vọng Cầu Giấy ngân sách 11 triệu/tháng LH 0912345678",
        now - 1_000,
    );
    ingest_raw_post(service.runtime(), &source, &fresh, now).expect("ingest");
    service.tick_workers_now().await.expect("tick");
    assert_eq!(notified.lock().unwrap().len(), 1);
    service.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_post_captured_more_than_a_day_ago_is_not_evaluated_again() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start(&tmp, None);
    let source = seed_source(&service);
    active_radar(&service, &source.id).await;
    let now = now_ms();

    let old = raw_post("old", MATCHING_TEXT, now - 25 * HOUR);
    store_without_evaluating(service.store(), &source, &old);
    ingest_raw_post(service.runtime(), &source, &old, now).expect("ingest");
    service.tick_workers_now().await.expect("tick");
    assert_eq!(count(&service, "evaluations"), 0);
    assert_eq!(count(&service, "leads"), 0);
    service.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retention_days_stay_within_seven_to_ninety() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start(&tmp, None);
    assert_eq!(service.settings_get().unwrap().unmatched_retention_days, 30);

    for bad in [0, 6, 91, 365] {
        let err = service
            .settings_set(SettingsPatch {
                unmatched_retention_days: Some(bad),
                ..Default::default()
            })
            .expect_err("out of range");
        assert!(matches!(err, CoreError::Validation(_)), "{bad}: {err:?}");
        assert!(matches!(
            service.data_purge(Some(bad)),
            Err(CoreError::Validation(_))
        ));
        assert!(matches!(
            service.data_purge_preview(Some(bad)),
            Err(CoreError::Validation(_))
        ));
    }
    assert_eq!(service.settings_get().unwrap().unmatched_retention_days, 30);
    for ok in [7, 90] {
        let saved = service
            .settings_set(SettingsPatch {
                unmatched_retention_days: Some(ok),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(saved.unmatched_retention_days, ok);
    }

    // A value written by an older build is used clamped, and left as stored.
    let mut stored = service.settings_get().unwrap();
    stored.unmatched_retention_days = 365;
    service
        .store()
        .set_setting("app.settings", &stored)
        .unwrap();
    assert_eq!(service.settings_get().unwrap().unmatched_retention_days, 90);
    let preview = service.data_purge_preview(None).unwrap();
    assert_eq!(preview.retention_days, 90);
    assert_eq!(
        service
            .data_storage_stats()
            .unwrap()
            .unmatched_retention_days,
        90
    );
    stored.unmatched_retention_days = 1;
    service
        .store()
        .set_setting("app.settings", &stored)
        .unwrap();
    assert_eq!(service.data_purge_preview(None).unwrap().retention_days, 7);
    service.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_content_purge_keeps_leads_and_reports_counts() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start(&tmp, None);
    let source = seed_source(&service);
    let radar_id = active_radar(&service, &source.id).await;
    let now = now_ms();

    let lead_post = raw_post("lead_post", MATCHING_TEXT, now - 1_000);
    ingest_raw_post(service.runtime(), &source, &lead_post, now).unwrap();
    service.tick_workers_now().await.unwrap();
    let lead = service
        .lead_list(LeadFilterQuery {
            radar_id: Some(radar_id),
            ..Default::default()
        })
        .unwrap()
        .items
        .remove(0);
    let plain_id = store_without_evaluating(
        service.store(),
        &source,
        &raw_post(
            "plain",
            "Bán xe máy cũ giá rẻ liên hệ chính chủ",
            now - 2 * 24 * HOUR,
        ),
    );

    assert!(matches!(
        service.post_purge_content(Vec::new()),
        Err(CoreError::Validation(_))
    ));
    assert!(matches!(
        service.post_purge_content(vec!["x".to_string(); 501]),
        Err(CoreError::Validation(_))
    ));
    assert!(matches!(
        service.source_purge_content("no-such-source"),
        Err(CoreError::NotFound { .. })
    ));

    let result = service
        .post_purge_content(vec![
            plain_id.clone(),
            lead.post_id.clone(),
            "missing".into(),
        ])
        .unwrap();
    assert_eq!(result.purged, 1);
    assert_eq!(result.skipped_with_lead, 1);
    assert_eq!(result.skipped_pending_ai, 0);
    assert_eq!(result.already_purged_or_missing, 1);
    let purged = service.post_get(&plain_id).unwrap();
    assert!(purged.text.is_none() && purged.purged_at.is_some());
    assert!(service.post_get(&lead.post_id).unwrap().text.is_some());

    let by_source = service.source_purge_content(&source.id).unwrap();
    assert_eq!(by_source.purged, 0);
    assert_eq!(by_source.skipped_with_lead, 1);

    let stats = service.data_storage_stats().unwrap();
    assert_eq!(stats.retained_posts, 1);
    assert_eq!(stats.purged_posts, 1);
    assert_eq!(stats.posts_with_lead, 1);
    assert_eq!(stats.unmatched_retention_days, 30);
    assert!(stats.db_size_bytes > 0);
    service.shutdown().await.unwrap();
}

async fn recv_ack(stream: &mut IpcStream) {
    loop {
        let bytes = tokio::time::timeout(
            Duration::from_secs(3),
            stream.read_frame(dealsonar_protocol::MAX_HOST_TO_EXT_BYTES),
        )
        .await
        .expect("IPC read timeout")
        .expect("IPC frame ok")
        .expect("IPC stream open");
        if matches!(parse_envelope(&bytes).unwrap().body, Body::Ack { .. }) {
            return;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_reports_keep_dropped_posts_and_posts_keep_their_run() {
    let tmp = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let endpoint = IpcEndpoint::from_path(format!(
        r"\\.\pipe\dealsonar-test-{}",
        dealsonar_protocol::new_ulid()
    ));
    #[cfg(not(windows))]
    let endpoint = IpcEndpoint::from_path(tmp.path().join("data-mgmt.sock"));
    let service = start(&tmp, Some(endpoint.clone()));
    let mut stream = IpcStream::connect(&endpoint).await.unwrap();
    let source_ref = SourceRef {
        platform: "facebook".into(),
        kind: "group".into(),
        external_id: "grp_data".into(),
    };
    let run_id = dealsonar_protocol::new_ulid();
    let now = now_ms();

    let push = Envelope::new(Body::PostsPush {
        run_id: run_id.clone(),
        source_ref: source_ref.clone(),
        posts: vec![raw_post("traced", MATCHING_TEXT, now - 1_000)],
    });
    write_envelope_async(&mut stream, &push, MAX_EXT_TO_HOST_BYTES)
        .await
        .unwrap();
    recv_ack(&mut stream).await;

    let report = Envelope::new(Body::CrawlReport {
        run_id: run_id.clone(),
        source_ref,
        reason: CrawlReason::Scheduled,
        status: CrawlStatus::Ok,
        started_at: now - 3_000,
        ended_at: now - 500,
        posts_seen: 5,
        posts_new: 1,
        page_loads: 1,
        strategy: Some(ExtractionStrategy::Network),
        error: None,
        dropped_posts: Some(4),
    });
    write_envelope_async(&mut stream, &report, MAX_EXT_TO_HOST_BYTES)
        .await
        .unwrap();
    recv_ack(&mut stream).await;

    let runs = service.crawl_run_list(None, 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].posts_dropped, 4);
    let post = service
        .store()
        .get_source_by_external_id("facebook", "grp_data")
        .unwrap()
        .map(|s| {
            service
                .store()
                .post_list_by_source(&s.id, None, 10)
                .unwrap()
        })
        .unwrap()
        .remove(0);
    assert_eq!(post.post.first_run_id.as_deref(), Some(run_id.as_str()));
    service.shutdown().await.unwrap();
}
