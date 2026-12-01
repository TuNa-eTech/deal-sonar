//! Raw post data management: retention purge guards, purge preview, manual content purge,
//! storage stats, crawl-run drop counts and post provenance (`04-data-model.md §5`).

use std::collections::BTreeMap;

use dealsonar_store::{
    AuthorInput, CrawlRunInput, CreateLeadInput, CreateRadarDraftInput, DiscoveredSourceInput,
    EvaluationUpsertInput, ManualPurgeReport, MatchPolicy, NewPost, NotifyConfig, RadarWithVersion,
    Store,
};

const BASE_TS: i64 = 1_794_384_000_000; // 2026-11-11T08:00:00Z
const DAY_MS: i64 = 86_400_000;

fn seed_source(store: &Store, ext_id: &str) -> String {
    store
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: ext_id.to_string(),
                name: format!("Nhóm {ext_id}"),
                url: format!("https://www.facebook.com/groups/{ext_id}"),
                privacy: Some("public".to_string()),
                member_count: None,
            }],
            Some(true),
            None,
            BASE_TS,
        )
        .expect("source")
        .source_ids[0]
        .clone()
}

fn seed_radar(store: &Store, source_id: &str) -> RadarWithVersion {
    store
        .radar_create_draft(&CreateRadarDraftInput {
            id: None,
            name: "Radar".to_string(),
            template_id: None,
            description: "Tìm khách thuê".to_string(),
            language_hint: None,
            user_profession: None,
            fields: Vec::new(),
            match_policy: MatchPolicy::default(),
            notify: NotifyConfig::default(),
            source_ids: vec![source_id.to_string()],
            now_ms: BASE_TS,
        })
        .expect("radar")
}

fn insert(store: &Store, source_id: &str, ext_id: &str, captured_at: i64) -> String {
    store
        .insert_post(&NewPost {
            id: Some(ext_id.to_string()),
            platform: "facebook".to_string(),
            external_id: ext_id.to_string(),
            source_id: source_id.to_string(),
            author: Some(AuthorInput {
                external_id: Some(format!("author_{ext_id}")),
                name: format!("Tác giả {ext_id}"),
                is_anonymous: false,
            }),
            permalink: format!("https://www.facebook.com/groups/g/posts/{ext_id}/"),
            text: Some(format!("Cần thuê căn hộ {ext_id} khu Cầu Giấy")),
            text_norm: Some(format!("can thue can ho {ext_id} khu cau giay")),
            text_fold: Some(format!("can thue can ho {ext_id} khu cau giay")),
            text_truncated: false,
            lang: Some("vi".to_string()),
            content_hash: format!("hash_{ext_id}"),
            simhash: 7,
            attachments: None,
            counts: None,
            extracted_phones: Vec::new(),
            created_at: Some(captured_at),
            captured_at,
            strategy: "network".to_string(),
            first_run_id: Some("run_1".to_string()),
        })
        .expect("post")
        .0
        .id
}

fn evaluate(
    store: &Store,
    post_id: &str,
    version_id: &str,
    state: &str,
    is_preview: bool,
) -> String {
    store
        .upsert_evaluation(&EvaluationUpsertInput {
            id: None,
            post_id: post_id.to_string(),
            radar_version_id: version_id.to_string(),
            state: state.to_string(),
            decided_by: Some("ai".to_string()),
            verdict: (state == "done").then(|| "no_match".to_string()),
            reject_reason: None,
            score: None,
            intent: None,
            author_role: None,
            summary: Some("Tóm tắt".to_string()),
            reason: Some("Lý do".to_string()),
            fields: None,
            ruleset_id: None,
            ai_call_id: None,
            is_preview,
            created_at: BASE_TS,
            decided_at: None,
        })
        .expect("evaluation")
        .id
}

fn lead(store: &Store, radar: &RadarWithVersion, post_id: &str) {
    let evaluation_id = evaluate(store, post_id, &radar.current_version.id, "done", false);
    store
        .create_lead(&CreateLeadInput {
            id: None,
            radar_id: radar.radar.id.clone(),
            radar_version_id: radar.current_version.id.clone(),
            post_id: post_id.to_string(),
            evaluation_id,
            contact_id: None,
            status: "new".to_string(),
            score: 0.9,
            summary: "Lead".to_string(),
            fields: BTreeMap::new(),
            also_seen_in: None,
            notified_at: None,
            follow_up_at: None,
            note: None,
            tags: None,
            now_ms: BASE_TS,
        })
        .expect("lead");
}

fn text_of(store: &Store, post_id: &str) -> Option<String> {
    store.post_get(post_id).unwrap().unwrap().post.text
}

#[test]
fn retention_purge_keeps_posts_still_waiting_for_ai_and_preview_matches_purge() {
    let store = Store::open_in_memory().unwrap();
    let source = seed_source(&store, "g1");
    let radar = seed_radar(&store, &source);
    let version = radar.current_version.id.clone();
    let old = BASE_TS - 40 * DAY_MS;

    let plain = insert(&store, &source, "plain", old);
    let pending = insert(&store, &source, "pending", old);
    let failed = insert(&store, &source, "failed", old);
    let preview_pending = insert(&store, &source, "preview_pending", old);
    let with_lead = insert(&store, &source, "with_lead", old);
    let recent = insert(&store, &source, "recent", BASE_TS - DAY_MS);
    evaluate(&store, &plain, &version, "done", false);
    evaluate(&store, &pending, &version, "pending_ai", false);
    evaluate(&store, &failed, &version, "ai_failed", false);
    // A preview row waiting for AI does not hold the post: previews are scratch data.
    evaluate(&store, &preview_pending, &version, "pending_ai", true);
    lead(&store, &radar, &with_lead);

    assert_eq!(store.count_expired_posts(BASE_TS, 30).unwrap(), 2);
    assert_eq!(store.count_expired_posts(BASE_TS, 90).unwrap(), 0);

    let report = store.purge_expired(BASE_TS, 30).unwrap();
    assert_eq!(report.posts_purged, 2);
    // plain's done row + the preview row are scrubbed.
    assert_eq!(report.evaluations_scrubbed, 2);
    assert_eq!(report.authors_deleted, 2);
    assert_eq!(store.count_expired_posts(BASE_TS, 30).unwrap(), 0);

    for kept in [&pending, &failed, &with_lead, &recent] {
        assert!(text_of(&store, kept).is_some(), "{kept} must keep its text");
    }
    for gone in [&plain, &preview_pending] {
        let post = store.post_get(gone).unwrap().unwrap().post;
        assert!(post.text.is_none() && post.text_norm.is_none());
        assert_eq!(post.purged_at, Some(BASE_TS));
        assert_eq!(post.content_hash, format!("hash_{gone}"));
        assert!(
            post.author_id.is_none(),
            "tombstone detached from its deleted author"
        );
    }
    store.verify_fts_integrity().unwrap();

    // Once the AI is done with it, the next purge removes it.
    evaluate(&store, &pending, &version, "done", false);
    assert_eq!(
        store.purge_expired(BASE_TS + 1, 30).unwrap().posts_purged,
        1
    );
    assert!(text_of(&store, &pending).is_none());
}

#[test]
fn manual_purge_skips_leads_and_pending_ai_and_counts_missing() {
    let store = Store::open_in_memory().unwrap();
    let source = seed_source(&store, "g1");
    let other_source = seed_source(&store, "g2");
    let radar = seed_radar(&store, &source);
    let version = radar.current_version.id.clone();

    let a = insert(&store, &source, "a", BASE_TS);
    let b = insert(&store, &source, "b", BASE_TS);
    let with_lead = insert(&store, &source, "with_lead", BASE_TS);
    let pending = insert(&store, &source, "pending", BASE_TS);
    let elsewhere = insert(&store, &other_source, "elsewhere", BASE_TS);
    let eval_a = evaluate(&store, &a, &version, "done", false);
    evaluate(&store, &pending, &version, "pending_ai", false);
    lead(&store, &radar, &with_lead);

    let report = store
        .purge_posts_content(
            &[
                a.clone(),
                a.clone(),
                with_lead.clone(),
                pending.clone(),
                "missing".to_string(),
            ],
            BASE_TS + 10,
        )
        .unwrap();
    assert_eq!(
        report,
        ManualPurgeReport {
            purged: 1,
            skipped_with_lead: 1,
            skipped_pending_ai: 1,
            already_purged_or_missing: 1,
        }
    );
    assert!(text_of(&store, &a).is_none());
    assert_eq!(
        store.post_get(&a).unwrap().unwrap().post.purged_at,
        Some(BASE_TS + 10)
    );
    let scrubbed = store.get_evaluation(&eval_a).unwrap().unwrap();
    assert!(scrubbed.summary.is_none() && scrubbed.reason.is_none());
    assert!(text_of(&store, &with_lead).is_some());
    assert!(text_of(&store, &pending).is_some());
    assert!(store
        .post_search("cau giay a", None, 10)
        .unwrap()
        .is_empty());

    // Purging again reports it as already purged.
    let again = store
        .purge_posts_content(&[a.clone()], BASE_TS + 20)
        .unwrap();
    assert_eq!(again.already_purged_or_missing, 1);
    assert_eq!(again.purged, 0);

    // Whole source: only b is left to purge; the other source is untouched.
    let by_source = store.purge_source_content(&source, BASE_TS + 30).unwrap();
    assert_eq!(
        by_source,
        ManualPurgeReport {
            purged: 1,
            skipped_with_lead: 1,
            skipped_pending_ai: 1,
            already_purged_or_missing: 0,
        }
    );
    assert!(text_of(&store, &b).is_none());
    assert!(text_of(&store, &elsewhere).is_some());
    store.verify_fts_integrity().unwrap();

    let stats = store.storage_stats().unwrap();
    assert_eq!(stats.retained_posts, 3);
    assert_eq!(stats.purged_posts, 2);
    assert_eq!(stats.posts_with_lead, 1);
    assert_eq!(stats.oldest_retained_captured_at, Some(BASE_TS));
    assert!(stats.db_size_bytes > 0);

    let sources = store.source_list(BASE_TS + 60_000).unwrap();
    let counts: BTreeMap<_, _> = sources
        .iter()
        .map(|s| (s.source.id.clone(), (s.stored_post_count, s.posts_last_24h)))
        .collect();
    assert_eq!(counts[&source], (2, 4));
    assert_eq!(counts[&other_source], (1, 1));
}

#[test]
fn crawl_runs_keep_dropped_counts_and_posts_keep_their_first_run() {
    let store = Store::open_in_memory().unwrap();
    let source = seed_source(&store, "g1");
    let run = |posts_dropped| CrawlRunInput {
        id: "run_1".to_string(),
        source_id: source.clone(),
        reason: "scheduled".to_string(),
        status: "ok".to_string(),
        started_at: BASE_TS,
        ended_at: Some(BASE_TS + 1_000),
        posts_seen: 10,
        posts_new: 4,
        page_loads: 1,
        strategy: Some("network".to_string()),
        error: None,
        posts_dropped,
    };
    assert_eq!(store.record_crawl_run(&run(3)).unwrap().posts_dropped, 3);
    // A repeated report of the same run updates the count.
    store.record_crawl_run(&run(5)).unwrap();
    let runs = store.crawl_run_list(Some(&source), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].posts_dropped, 5);

    let post = insert(&store, &source, "p", BASE_TS);
    assert_eq!(
        store
            .post_get(&post)
            .unwrap()
            .unwrap()
            .post
            .first_run_id
            .as_deref(),
        Some("run_1")
    );
}
