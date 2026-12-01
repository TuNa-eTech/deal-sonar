//! The raw post browser and post detail through `CoreService`, plus previewing a radar on
//! hand-picked posts without side effects.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use dealsonar_ai_bridge::MockAiProvider;
use dealsonar_core::dto::{
    AuthorRole, CreateRadarDraftInput, FieldDef, FieldType, MatchPolicy, PostBrowseCursor,
    PostBrowseQuery, PostStatus, PostStatusFilter, PreviewStartInput, PreviewStatus, RadarStatus,
    WantIntent,
};
use dealsonar_core::{CoreConfig, CoreError, CoreService, CoreServiceBuilder, OsNotification};
use dealsonar_protocol::{AuthorInfo, ExtractionInfo, ExtractionStrategy, RawPost};
use dealsonar_store::models::{now_ms, DiscoveredSourceInput};
use dealsonar_store::Store;
use serde_json::json;

const GROUP: &str = "grp_browse";
const DAY_MS: i64 = 86_400_000;

fn raw_post(post_id: &str, text: &str, captured_at: i64) -> RawPost {
    RawPost {
        platform: "facebook".to_string(),
        source_external_id: GROUP.to_string(),
        post_id: post_id.to_string(),
        permalink: format!("https://www.facebook.com/groups/{GROUP}/posts/{post_id}"),
        author: AuthorInfo {
            name: format!("Người đăng {post_id}"),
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

fn draft(name: &str, source_ids: Vec<String>) -> CreateRadarDraftInput {
    CreateRadarDraftInput {
        name: name.to_string(),
        template_id: None,
        description: "Tìm khách cần thuê căn hộ Cầu Giấy".to_string(),
        language_hint: Some("vi".to_string()),
        user_profession: Some("Môi giới cho thuê".to_string()),
        fields: vec![FieldDef {
            key: "price".to_string(),
            label: "Giá thuê".to_string(),
            r#type: FieldType::Money,
            description: "Giá thuê nêu trong bài".to_string(),
            required: false,
            options: None,
            show_in_alert: true,
            order: 1,
        }],
        match_policy: MatchPolicy {
            want_intent: WantIntent::Demand,
            exclude_roles: vec![AuthorRole::Peer],
            hard_filters: Vec::new(),
            assumptions: Vec::new(),
            condition: None,
        },
        source_ids,
        notify: None,
    }
}

fn start_service(tmp: &tempfile::TempDir) -> CoreService {
    CoreServiceBuilder::new(Store::open_in_memory().expect("store"))
        .with_config(CoreConfig {
            data_dir: tmp.path().join("data"),
            batch_trigger_count: 1,
            batch_max_wait_ms: 0,
            spawn_background_workers: false,
            ..CoreConfig::default()
        })
        .with_ai_provider(Arc::new(MockAiProvider::new()))
        .start()
        .expect("start service")
}

/// One followed group; returns its source id.
fn seed_group(service: &CoreService, now: i64) -> String {
    service
        .store()
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: GROUP.to_string(),
                name: "Thuê nhà Cầu Giấy".to_string(),
                url: format!("https://www.facebook.com/groups/{GROUP}"),
                privacy: Some("public".to_string()),
                member_count: None,
            }],
            Some(true),
            None,
            now,
        )
        .expect("source");
    service.source_list().unwrap()[0].id.clone()
}

fn ingest(service: &CoreService, source_id: &str, posts: &[(&str, &str, i64)]) {
    let source = service.store().source_get(source_id).unwrap().unwrap();
    for (id, text, at) in posts {
        dealsonar_core::pipeline::ingest_raw_post(
            service.runtime(),
            &source,
            &raw_post(id, text, *at),
            *at,
        )
        .expect("ingest");
    }
}

fn query() -> PostBrowseQuery {
    PostBrowseQuery::default()
}

fn post_id_of(service: &CoreService, external_id: &str) -> String {
    let page = service
        .post_browse(PostBrowseQuery {
            limit: Some(100),
            ..query()
        })
        .unwrap();
    page.items
        .into_iter()
        .find(|p| p.permalink.ends_with(&format!("/posts/{external_id}")))
        .map(|p| p.id)
        .unwrap_or_else(|| panic!("post {external_id} not browsable"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browse_validates_input_and_pages_with_a_capped_total() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start_service(&tmp);
    let now = now_ms();
    let source_id = seed_group(&service, now);
    let texts = [
        "Thanh lý tủ lạnh Sanyo cũ còn chạy tốt",
        "Ai có xe máy Wave đời cũ muốn bán không",
        "Tuyển nhân viên phục vụ quán cà phê ca tối",
        "Cho mình hỏi lịch tiêm phòng cho bé 6 tháng",
        "Nhóm mình có ai đi Đà Lạt cuối tuần này không",
    ];
    let posts: Vec<(String, String, i64)> = (0..5)
        .map(|i| {
            (
                format!("n{i}"),
                texts[i as usize].to_string(),
                now - i * 60_000,
            )
        })
        .collect();
    let refs: Vec<(&str, &str, i64)> = posts
        .iter()
        .map(|(a, b, c)| (a.as_str(), b.as_str(), *c))
        .collect();
    ingest(&service, &source_id, &refs);

    for bad in [0, 101] {
        let err = service
            .post_browse(PostBrowseQuery {
                limit: Some(bad),
                ..query()
            })
            .unwrap_err();
        assert!(matches!(err, CoreError::Validation(_)), "limit {bad}");
    }
    let err = service
        .post_browse(PostBrowseQuery {
            since: Some(now),
            until: Some(now - 1),
            ..query()
        })
        .unwrap_err();
    assert!(matches!(err, CoreError::Validation(_)));
    let err = service
        .post_browse(PostBrowseQuery {
            radar_id: Some("missing".into()),
            ..query()
        })
        .unwrap_err();
    assert!(matches!(
        err,
        CoreError::NotFound {
            entity: "radar",
            ..
        }
    ));

    let default_page = service.post_browse(query()).unwrap();
    assert_eq!(default_page.items.len(), 5);
    assert!(default_page.next_cursor.is_none());
    assert_eq!(default_page.total_capped, 5);
    assert!(!default_page.total_is_capped);
    assert!(default_page
        .items
        .iter()
        .all(|p| p.status == PostStatus::NotEvaluated && p.source_id == source_id));

    let mut seen = Vec::new();
    let mut cursor: Option<PostBrowseCursor> = None;
    let mut pages = 0;
    loop {
        let page = service
            .post_browse(PostBrowseQuery {
                limit: Some(2),
                cursor: cursor.clone(),
                ..query()
            })
            .unwrap();
        pages += 1;
        assert_eq!(page.total_capped, 5);
        seen.extend(page.items.iter().map(|p| p.id.clone()));
        if let Some(last) = page.items.last() {
            if let Some(next) = &page.next_cursor {
                assert_eq!(
                    (next.at, next.id.as_str()),
                    (last.captured_at, last.id.as_str())
                );
            }
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    let all: Vec<String> = default_page.items.iter().map(|p| p.id.clone()).collect();
    assert_eq!(seen, all);

    // Wire shape the UI sends and reads.
    let parsed: PostBrowseQuery = serde_json::from_value(json!({
        "status": "not_evaluated",
        "source_ids": [source_id],
        "cursor": {"at": now, "id": "zzz"},
        "limit": 10
    }))
    .unwrap();
    assert_eq!(parsed.status, Some(PostStatusFilter::NotEvaluated));
    let page = service.post_browse(parsed).unwrap();
    assert_eq!(page.items.len(), 5);
    let item = serde_json::to_value(&page.items[0]).unwrap();
    assert_eq!(item["status"], "not_evaluated");
    assert_eq!(item["reject_reasons"], json!([]));
    let page_json = serde_json::to_value(&page).unwrap();
    assert_eq!(page_json["total_capped"], 5);
    assert_eq!(page_json["total_is_capped"], false);
    assert!(page_json["next_cursor"].is_null());
    assert!(serde_json::from_value::<PostBrowseQuery>(json!({}))
        .unwrap()
        .status
        .is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detail_shows_evaluations_leads_and_purged_posts() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start_service(&tmp);
    let now = now_ms();
    let source_id = seed_group(&service, now);
    let radar = service
        .radar_create_draft(draft("Thuê Cầu Giấy", vec![source_id.clone()]))
        .unwrap();
    let radar_id = radar.radar.id.clone();
    service
        .radar_set_status(&radar_id, RadarStatus::Active)
        .await
        .unwrap();
    ingest(
        &service,
        &source_id,
        &[
            (
                "want",
                "Gia đình em cần thuê căn hộ 2PN Cầu Giấy giá 12 triệu/tháng LH 0912345678",
                now - 1_000,
            ),
            (
                "old",
                "Thanh lý bàn ghế văn phòng cũ giá rẻ",
                now - 40 * DAY_MS,
            ),
        ],
    );
    service.tick_workers_now().await.unwrap();

    let leads = service
        .post_browse(PostBrowseQuery {
            status: Some(PostStatusFilter::Lead),
            radar_id: Some(radar_id.clone()),
            ..query()
        })
        .unwrap();
    assert_eq!(leads.items.len(), 1, "{leads:?}");
    let lead_item = &leads.items[0];
    assert_eq!(lead_item.status, PostStatus::Lead);
    assert_eq!(lead_item.lead_ids.len(), 1);
    assert_eq!(lead_item.radars_evaluated, 1);

    let detail = service.post_detail(&lead_item.id).unwrap();
    assert_eq!(detail.status, PostStatus::Lead);
    assert!(detail.post.text.is_some());
    assert_eq!(detail.leads.len(), 1);
    assert_eq!(detail.leads[0].lead_id, lead_item.lead_ids[0]);
    assert_eq!(detail.evaluations.len(), 1);
    assert_eq!(detail.evaluations[0].radar_id, radar_id);
    assert_eq!(
        detail.evaluations[0].lead_id.as_deref(),
        Some(lead_item.lead_ids[0].as_str())
    );
    assert_eq!(detail.watching_radars.len(), 1);
    assert_eq!(detail.watching_radars[0].status, RadarStatus::Active);
    let wire = serde_json::to_value(&detail).unwrap();
    assert_eq!(wire["status"], "lead");
    assert_eq!(wire["evaluations"][0]["state"], "done");
    assert_eq!(wire["evaluations"][0]["verdict"], "match");

    // Purge the old unmatched post: gone from the browser, still explained by the detail.
    let old_id = post_id_of(&service, "old");
    service.store().purge_expired(now, 30).unwrap();
    let all = service.post_browse(query()).unwrap();
    assert!(all.items.iter().all(|p| p.id != old_id));
    assert_eq!(all.total_capped, 1);
    let purged = service.post_detail(&old_id).unwrap();
    assert!(purged.post.text.is_none());
    assert!(purged.post.purged_at.is_some());
    assert_eq!(purged.status, PostStatus::Rejected);

    let err = service.post_detail("missing").unwrap_err();
    assert!(matches!(err, CoreError::NotFound { entity: "post", .. }));
}

async fn wait_preview(
    service: &CoreService,
    radar_id: &str,
    preview_id: &str,
) -> dealsonar_core::dto::PreviewRunState {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let state = service
                .radar_preview_get(radar_id, Some(preview_id))
                .unwrap();
            if matches!(state.status, PreviewStatus::Done | PreviewStatus::Error) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("preview completes")
}

fn preview_input(radar_id: &str, post_ids: Option<Vec<String>>) -> PreviewStartInput {
    PreviewStartInput {
        radar_id: radar_id.to_string(),
        description: None,
        user_profession: None,
        fields: None,
        match_policy: None,
        // Ignored for post selection when `post_ids` is set.
        source_ids: Some(vec!["unknown-group".to_string()]),
        post_ids,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_on_chosen_posts_evaluates_only_them_without_side_effects() {
    let tmp = tempfile::tempdir().unwrap();
    let service = start_service(&tmp);
    let notified: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&notified);
    service.set_os_notification_hook(Some(Arc::new(move |n: OsNotification| {
        sink.lock().unwrap().push(n.lead_id);
    })));
    let now = now_ms();
    let source_id = seed_group(&service, now);
    ingest(
        &service,
        &source_id,
        &[
            (
                "want",
                "Gia đình em cần thuê căn hộ 2PN Cầu Giấy giá 12 triệu/tháng LH 0912345678",
                now - 1_000,
            ),
            (
                "also",
                "Em cần thuê căn hộ 1PN Cầu Giấy ngân sách 9 triệu/tháng LH 0912000111",
                now - 2_000,
            ),
            (
                "other",
                "Chính chủ cho thuê căn hộ 2PN Cầu Giấy giá 13 triệu/tháng LH 0988777666",
                now - 3_000,
            ),
            ("old", "Thanh lý tủ lạnh cũ", now - 40 * DAY_MS),
        ],
    );
    let want = post_id_of(&service, "want");
    let other = post_id_of(&service, "other");
    let old = post_id_of(&service, "old");
    service.store().purge_expired(now, 30).unwrap();

    let radar = service
        .radar_create_draft(draft("Xem thử bài chọn", vec![source_id.clone()]))
        .unwrap();
    let radar_id = radar.radar.id.clone();
    let rows_before = service.store().table_row_counts().unwrap();

    let started = service
        .radar_preview_start(preview_input(
            &radar_id,
            Some(vec![
                want.clone(),
                "nope".to_string(),
                want.clone(),
                old.clone(),
                other.clone(),
            ]),
        ))
        .await
        .expect("preview on chosen posts");
    assert_eq!(started.total_posts, 2);
    assert_eq!(
        started.source_ids.as_deref(),
        Some(&[source_id.clone()][..])
    );
    assert_eq!(started.skipped_post_ids, ["nope".to_string(), old.clone()]);
    let done = wait_preview(&service, &radar_id, &started.preview_id).await;
    assert_eq!(done.status, PreviewStatus::Done, "{:?}", done.error);
    assert_eq!(done.total_posts, 2);
    assert_eq!(done.evaluated_posts, 2);
    let mut previewed: Vec<&str> = done.items.iter().map(|i| i.post_id.as_str()).collect();
    previewed.sort();
    let mut expected = vec![want.as_str(), other.as_str()];
    expected.sort();
    assert_eq!(previewed, expected, "exactly the chosen retained posts");
    assert_eq!(done.skipped_post_ids, ["nope".to_string(), old.clone()]);
    assert!(
        done.items.iter().any(|i| i.verdict == "match"),
        "a match that a live run would turn into a lead"
    );

    let rows_after = service.store().table_row_counts().unwrap();
    assert_eq!(rows_after["leads"], rows_before["leads"], "no leads");
    assert_eq!(
        rows_after["outbox"], rows_before["outbox"],
        "no notifications"
    );
    assert!(notified.lock().unwrap().is_empty());
    let live = service
        .post_browse(PostBrowseQuery {
            radar_id: Some(radar_id.clone()),
            ..query()
        })
        .unwrap();
    assert!(
        live.items
            .iter()
            .all(|p| p.status == PostStatus::NotEvaluated && p.radars_evaluated == 0),
        "preview rows never count as live evaluations"
    );

    let err = service
        .radar_preview_start(preview_input(&radar_id, Some(vec![old.clone()])))
        .await
        .unwrap_err();
    assert!(matches!(err, CoreError::Validation(_)));
}
