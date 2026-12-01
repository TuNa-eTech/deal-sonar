use std::collections::BTreeMap;

use dealsonar_store::{
    AuthorInput, CrawlRunInput, CreateLeadInput, CreateRadarDraftInput, DiscoveredSourceInput,
    EvaluationUpsertInput, MatchPolicy, NewPost, NotifyConfig, PostRecord, Store,
};

const DAY_START: i64 = 1_794_355_200_000;
const DAY_END: i64 = DAY_START + 86_400_000;

fn seed_source(store: &Store, ext_id: &str) -> String {
    store
        .upsert_discovered_sources(
            &[DiscoveredSourceInput {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: ext_id.to_string(),
                name: format!("Group {ext_id}"),
                url: format!("https://www.facebook.com/groups/{ext_id}"),
                privacy: None,
                member_count: None,
            }],
            Some(true),
            None,
            DAY_START,
        )
        .expect("upsert source")
        .source_ids[0]
        .clone()
}

/// Records a crawl run that lasted one second.
fn run(store: &Store, id: &str, source_id: &str, reason: &str, status: &str, started_at: i64) {
    store
        .record_crawl_run(&CrawlRunInput {
            id: id.to_string(),
            source_id: source_id.to_string(),
            reason: reason.to_string(),
            status: status.to_string(),
            started_at,
            ended_at: Some(started_at + 1_000),
            posts_seen: 5,
            posts_new: 5,
            page_loads: 1,
            strategy: None,
            error: None,
            posts_dropped: 0,
        })
        .expect("record crawl run");
}

fn new_post(store: &Store, source_id: &str, n: &str, captured_at: i64) -> PostRecord {
    store
        .insert_post(&sample_post(source_id, n, captured_at))
        .expect("insert post")
        .0
}

fn sample_post(source_id: &str, n: &str, captured_at: i64) -> NewPost {
    {
        NewPost {
            id: None,
            platform: "facebook".to_string(),
            external_id: format!("post_{n}"),
            source_id: source_id.to_string(),
            author: Some(AuthorInput {
                external_id: Some(format!("u_{n}")),
                name: "Người đăng".to_string(),
                is_anonymous: false,
            }),
            permalink: format!("https://www.facebook.com/groups/g/posts/{n}/"),
            text: Some(format!("bài {n}")),
            text_norm: Some(format!("bài {n}")),
            text_fold: Some(format!("bai {n}")),
            text_truncated: false,
            lang: Some("vi".to_string()),
            content_hash: format!("h_{n}"),
            simhash: n.bytes().map(i64::from).sum::<i64>() * 7_919,
            attachments: None,
            counts: None,
            extracted_phones: Vec::new(),
            created_at: Some(captured_at),
            captured_at,
            strategy: "network".to_string(),
            first_run_id: None,
        }
    }
}

fn radar(store: &Store, name: &str, source_id: &str) -> (String, String) {
    let r = store
        .radar_create_draft(&CreateRadarDraftInput {
            id: None,
            name: name.to_string(),
            template_id: None,
            description: "mô tả".to_string(),
            language_hint: Some("vi".to_string()),
            user_profession: None,
            fields: Vec::new(),
            match_policy: MatchPolicy::default(),
            notify: NotifyConfig::default(),
            source_ids: vec![source_id.to_string()],
            now_ms: DAY_START,
        })
        .expect("create radar");
    (r.radar.id, r.current_version.id)
}

/// Creates one lead for `radar` at `created_at` with the given status.
fn lead(
    store: &Store,
    radar: &(String, String),
    source_id: &str,
    n: &str,
    created_at: i64,
    status: &str,
) {
    let post = new_post(store, source_id, n, created_at);
    let evaluation = store
        .upsert_evaluation(&EvaluationUpsertInput {
            id: None,
            post_id: post.id.clone(),
            radar_version_id: radar.1.clone(),
            state: "done".to_string(),
            decided_by: Some("ai".to_string()),
            verdict: Some("match".to_string()),
            reject_reason: None,
            score: Some(0.9),
            intent: Some("demand".to_string()),
            author_role: Some("end_user".to_string()),
            summary: Some("khớp".to_string()),
            reason: None,
            fields: Some(BTreeMap::new()),
            ruleset_id: None,
            ai_call_id: None,
            is_preview: false,
            created_at,
            decided_at: Some(created_at),
        })
        .expect("upsert evaluation");
    let (created, _) = store
        .create_lead(&CreateLeadInput {
            id: None,
            radar_id: radar.0.clone(),
            radar_version_id: radar.1.clone(),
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
            now_ms: created_at,
        })
        .expect("create lead");
    if status != "new" {
        store
            .lead_set_status(&created.id, status, created_at + 1)
            .expect("set status");
    }
}

fn counts(store: &Store) -> (i64, i64) {
    let c = store.daily_read_counts(DAY_START, DAY_END).unwrap();
    (c.new_posts, c.groups_scanned)
}

#[test]
fn nothing_scanned_gives_zero_posts_and_zero_groups() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(counts(&store), (0, 0));

    // Failed and blocked scans, and previews, are not a read.
    let a = seed_source(&store, "a");
    run(&store, "r1", &a, "scheduled", "error", DAY_START + 1_000);
    run(&store, "r2", &a, "scheduled", "blocked", DAY_START + 2_000);
    run(&store, "r3", &a, "preview", "ok", DAY_START + 3_000);
    assert_eq!(counts(&store), (0, 0));
}

#[test]
fn scanned_groups_with_no_new_posts_still_count_as_read() {
    let store = Store::open_in_memory().unwrap();
    let a = seed_source(&store, "a");
    let b = seed_source(&store, "b");
    run(&store, "r1", &a, "scheduled", "empty", DAY_START + 1_000);
    run(&store, "r2", &a, "scheduled", "ok", DAY_START + 2_000);
    run(&store, "r3", &b, "manual", "ok", DAY_START + 3_000);
    // A post from an earlier day is not new today.
    new_post(&store, &a, "old", DAY_START - 5_000);
    assert_eq!(counts(&store), (0, 2));
}

#[test]
fn new_posts_are_unique_and_limited_to_the_window() {
    let store = Store::open_in_memory().unwrap();
    let a = seed_source(&store, "a");
    let b = seed_source(&store, "b");
    // Several scans of the same group do not multiply the posts they found.
    run(&store, "r1", &a, "scheduled", "ok", DAY_START + 1_000);
    run(&store, "r2", &a, "scheduled", "ok", DAY_START + 100_000);
    run(&store, "r3", &b, "passive", "ok", DAY_START + 200_000);
    new_post(&store, &a, "a1", DAY_START + 1_200);
    new_post(&store, &a, "a2", DAY_START + 1_300);
    new_post(&store, &b, "b1", DAY_START + 200_500);
    // First instant of the day counts; the first instant of the next day and the last of the
    // previous day do not.
    new_post(&store, &b, "start", DAY_START);
    new_post(&store, &b, "next", DAY_END);
    new_post(&store, &b, "prev", DAY_START - 1);
    // Re-inserting a known post is a duplicate, not a new post.
    let (_, inserted) = store
        .insert_post(&sample_post(&a, "a1", DAY_START + 50_000))
        .unwrap();
    assert!(!inserted);

    assert_eq!(counts(&store), (4, 2));
}

#[test]
fn posts_captured_only_during_a_preview_scan_are_not_counted() {
    let store = Store::open_in_memory().unwrap();
    let a = seed_source(&store, "a");
    let b = seed_source(&store, "b");
    let c = seed_source(&store, "c");

    // `a`: only a preview run, so its posts are preview reads.
    run(&store, "p1", &a, "preview", "ok", DAY_START + 1_000);
    new_post(&store, &a, "a1", DAY_START + 1_500);
    // `b`: a preview and a real scan overlap; the post may belong to either, so it counts.
    run(&store, "p2", &b, "preview", "ok", DAY_START + 10_000);
    run(&store, "s2", &b, "scheduled", "ok", DAY_START + 10_000);
    new_post(&store, &b, "b1", DAY_START + 10_500);
    // `c`: a preview run, then a post captured outside any run window.
    run(&store, "p3", &c, "preview", "ok", DAY_START + 20_000);
    new_post(&store, &c, "c1", DAY_START + 90_000);

    assert_eq!(counts(&store), (2, 2));
}

#[test]
fn leads_by_radar_group_sort_and_respect_window() {
    let store = Store::open_in_memory().unwrap();
    let src = seed_source(&store, "g");
    let thue = radar(&store, "Thuê căn hộ", &src);
    let xe = radar(&store, "Xe cũ", &src);
    let _idle = radar(&store, "Không có tin", &src);

    lead(&store, &thue, &src, "t1", DAY_START + 10, "new");
    lead(&store, &thue, &src, "t2", DAY_START + 20, "contacted");
    lead(&store, &thue, &src, "t3", DAY_END - 1, "new");
    lead(&store, &xe, &src, "x1", DAY_START + 30, "new");
    // Outside the window on both sides.
    lead(&store, &xe, &src, "x2", DAY_START - 1, "new");
    lead(&store, &xe, &src, "x3", DAY_END, "new");

    let by_radar = store.daily_leads_by_radar(DAY_START, DAY_END).unwrap();
    let flat: Vec<(&str, i64)> = by_radar
        .iter()
        .map(|r| (r.radar_name.as_str(), r.count))
        .collect();
    assert_eq!(flat, vec![("Thuê căn hộ", 3), ("Xe cũ", 1)]);
    assert_eq!(by_radar[0].radar_id, thue.0);
}

#[test]
fn leads_by_radar_break_ties_by_name() {
    let store = Store::open_in_memory().unwrap();
    let src = seed_source(&store, "g");
    let zeta = radar(&store, "Zeta", &src);
    let alpha = radar(&store, "Alpha", &src);
    lead(&store, &zeta, &src, "z1", DAY_START + 1, "new");
    lead(&store, &alpha, &src, "a1", DAY_START + 2, "new");

    let names: Vec<String> = store
        .daily_leads_by_radar(DAY_START, DAY_END)
        .unwrap()
        .into_iter()
        .map(|r| r.radar_name)
        .collect();
    assert_eq!(names, vec!["Alpha", "Zeta"]);
}

#[test]
fn new_lead_count_ignores_handled_and_out_of_window_leads() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(
        store.count_new_leads_between(DAY_START, DAY_END).unwrap(),
        0
    );

    let src = seed_source(&store, "g");
    let r = radar(&store, "Thuê căn hộ", &src);
    lead(&store, &r, &src, "n1", DAY_START + 1, "new");
    lead(&store, &r, &src, "n2", DAY_START + 2, "new");
    lead(&store, &r, &src, "v1", DAY_START + 3, "viewed");
    lead(&store, &r, &src, "c1", DAY_START + 4, "contacted");
    // A `new` lead from another day is not "today's unhandled".
    lead(&store, &r, &src, "old", DAY_START - 5, "new");
    lead(&store, &r, &src, "next", DAY_END, "new");

    assert_eq!(
        store.count_new_leads_between(DAY_START, DAY_END).unwrap(),
        2
    );
}
