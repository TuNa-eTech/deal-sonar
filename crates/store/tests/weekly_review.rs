//! Weekly review numbers: per-group lead counts and per-radar wrong-feedback counts.

use std::collections::BTreeMap;

use dealsonar_store::{
    AuthorInput, CreateLeadInput, CreateRadarDraftInput, DiscoveredSourceInput,
    EvaluationUpsertInput, MatchPolicy, NewPost, NotifyConfig, RecordFeedbackInput, Store,
};
use serde_json::json;

const BASE_TS: i64 = 1_794_384_000_000;
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const NOW: i64 = BASE_TS + 30 * DAY_MS;

fn seed_source(store: &Store, ext_id: &str, follow: bool) -> String {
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
            Some(follow),
            None,
            BASE_TS,
        )
        .expect("upsert source")
        .source_ids[0]
        .clone()
}

fn insert_post(store: &Store, source_id: &str, ext_id: &str, captured_at: i64) -> String {
    let text = format!("Bài viết {ext_id}");
    store
        .insert_post(&NewPost {
            id: None,
            platform: "facebook".to_string(),
            external_id: ext_id.to_string(),
            source_id: source_id.to_string(),
            author: Some(AuthorInput {
                external_id: Some(format!("author_{ext_id}")),
                name: format!("Author {ext_id}"),
                is_anonymous: false,
            }),
            permalink: format!("https://www.facebook.com/groups/1/posts/{ext_id}/"),
            text: Some(text.clone()),
            text_norm: Some(text.clone()),
            text_fold: Some(dealsonar_store::fold_vi(&text)),
            text_truncated: false,
            lang: Some("vi".to_string()),
            content_hash: format!("hash_{ext_id}"),
            simhash: 0,
            attachments: None,
            counts: Some(json!({})),
            extracted_phones: Vec::new(),
            created_at: Some(captured_at - 60_000),
            captured_at,
            strategy: "network".to_string(),
            first_run_id: None,
        })
        .expect("insert post")
        .0
        .id
}

struct Radar {
    id: String,
    version_id: String,
}

fn seed_radar(store: &Store, name: &str, source_ids: &[&str]) -> Radar {
    let rw = store
        .radar_create_draft(&CreateRadarDraftInput {
            id: None,
            name: name.to_string(),
            template_id: None,
            description: "Tìm khách".to_string(),
            language_hint: Some("vi".to_string()),
            user_profession: None,
            fields: Vec::new(),
            match_policy: MatchPolicy::default(),
            notify: NotifyConfig::default(),
            source_ids: source_ids.iter().map(|s| s.to_string()).collect(),
            now_ms: BASE_TS,
        })
        .expect("radar draft");
    store
        .radar_set_status(&rw.radar.id, "active", BASE_TS)
        .expect("activate");
    Radar {
        id: rw.radar.id,
        version_id: rw.current_version.id,
    }
}

/// Insert a post in `source_id`, match it for `radar`, and turn it into a lead created at
/// `at`. Returns `(post_id, evaluation_id, lead_id)`.
fn seed_lead(
    store: &Store,
    radar: &Radar,
    source_id: &str,
    ext_id: &str,
    at: i64,
) -> (String, String, String) {
    let post_id = insert_post(store, source_id, ext_id, at - HOUR_MS);
    let eval = store
        .upsert_evaluation(&EvaluationUpsertInput {
            id: None,
            post_id: post_id.clone(),
            radar_version_id: radar.version_id.clone(),
            state: "done".to_string(),
            decided_by: Some("ai".to_string()),
            verdict: Some("match".to_string()),
            reject_reason: None,
            score: Some(0.9),
            intent: Some("demand".to_string()),
            author_role: Some("end_user".to_string()),
            summary: Some("Khách cần thuê".to_string()),
            reason: None,
            fields: None,
            ruleset_id: None,
            ai_call_id: None,
            is_preview: false,
            created_at: at,
            decided_at: Some(at),
        })
        .expect("evaluation");
    let (lead, _) = store
        .create_lead(&CreateLeadInput {
            id: None,
            radar_id: radar.id.clone(),
            radar_version_id: radar.version_id.clone(),
            post_id: post_id.clone(),
            evaluation_id: eval.id.clone(),
            contact_id: None,
            status: "new".to_string(),
            score: 0.9,
            summary: "Khách cần thuê".to_string(),
            fields: BTreeMap::new(),
            also_seen_in: None,
            notified_at: None,
            follow_up_at: None,
            note: None,
            tags: None,
            now_ms: at,
        })
        .expect("lead");
    (post_id, eval.id, lead.id)
}

fn feedback(store: &Store, evaluation_id: &str, label: &str, origin: &str, at: i64) {
    store
        .record_feedback(&RecordFeedbackInput {
            evaluation_id: evaluation_id.to_string(),
            label: label.to_string(),
            corrected_fields: None,
            post_text: None,
            origin: origin.to_string(),
            now_ms: at,
        })
        .expect("feedback");
}

#[test]
fn source_week_stats_cover_leads_no_leads_new_follow_and_merged_duplicates() {
    let store = Store::open_in_memory().expect("store");
    let has_leads = seed_source(&store, "has_leads", true);
    let no_leads = seed_source(&store, "no_leads", true);
    let just_followed = seed_source(&store, "just_followed", true);
    let repost_only = seed_source(&store, "repost_only", true);
    let empty = seed_source(&store, "empty", true);
    let radar = seed_radar(&store, "Radar", &[&has_leads]);

    // Group with leads: two in the window, one 20 days ago, plus plain posts.
    let (head_post, _, merged_lead) =
        seed_lead(&store, &radar, &has_leads, "hl_1", NOW - 2 * DAY_MS);
    seed_lead(&store, &radar, &has_leads, "hl_2", NOW - DAY_MS);
    seed_lead(&store, &radar, &has_leads, "hl_old", NOW - 20 * DAY_MS);
    insert_post(&store, &has_leads, "hl_plain", NOW - 3 * DAY_MS);

    // A duplicate of the first lead's post seen in another group, merged into that lead.
    let dup_post = insert_post(&store, &repost_only, "rp_dup", NOW - 2 * DAY_MS + HOUR_MS);
    let attach = store
        .create_or_attach_dup_cluster(&head_post, &dup_post)
        .expect("attach duplicate");
    assert_eq!(attach.updated_lead_ids, vec![merged_lead]);

    // Followed for a while, posts keep coming, never a lead.
    insert_post(&store, &no_leads, "nl_old", NOW - 12 * DAY_MS);
    insert_post(&store, &no_leads, "nl_1", NOW - 5 * DAY_MS);
    insert_post(&store, &no_leads, "nl_2", NOW - DAY_MS);

    // Only started reading two days ago.
    insert_post(&store, &just_followed, "jf_1", NOW - 2 * DAY_MS);

    let stats = store.source_week_stats(NOW).expect("stats");

    let s = &stats[&has_leads];
    assert_eq!(
        s.posts_7d, 3,
        "hl_1, hl_2 and the plain post; not the 20-day-old lead post"
    );
    assert_eq!(s.leads_7d, 2);
    assert_eq!(s.last_lead_at, Some(NOW - DAY_MS));
    assert_eq!(s.first_post_at, Some(NOW - 20 * DAY_MS - HOUR_MS));

    let s = &stats[&no_leads];
    assert_eq!(s.posts_7d, 2);
    assert_eq!(s.leads_7d, 0);
    assert_eq!(s.last_lead_at, None);
    assert!(
        s.first_post_at.unwrap() <= NOW - 7 * DAY_MS,
        "tracked long enough to judge"
    );

    let s = &stats[&just_followed];
    assert_eq!(s.posts_7d, 1);
    assert_eq!(s.leads_7d, 0);
    assert!(
        s.first_post_at.unwrap() > NOW - 7 * DAY_MS,
        "not yet 7 days of data"
    );

    // The duplicate merged into a lead counts for the group it was seen in.
    let s = &stats[&repost_only];
    assert_eq!(s.posts_7d, 1);
    assert_eq!(s.leads_7d, 1);
    assert_eq!(s.last_lead_at, Some(NOW - 2 * DAY_MS));

    let s = &stats[&empty];
    assert_eq!(s.posts_7d, 0);
    assert_eq!(s.leads_7d, 0);
    assert_eq!((s.first_post_at, s.last_lead_at), (None, None));
}

#[test]
fn source_week_stats_keep_last_lead_when_window_has_none() {
    let store = Store::open_in_memory().expect("store");
    let source = seed_source(&store, "quiet", true);
    let radar = seed_radar(&store, "Radar", &[&source]);
    seed_lead(&store, &radar, &source, "q_old", NOW - 15 * DAY_MS);

    let s = &store.source_week_stats(NOW).expect("stats")[&source];
    assert_eq!(s.leads_7d, 0);
    assert_eq!(s.last_lead_at, Some(NOW - 15 * DAY_MS));
}

fn radar_item(store: &Store, radar_id: &str) -> dealsonar_store::RadarListItem {
    store
        .radar_list(false, NOW)
        .expect("radar_list")
        .into_iter()
        .find(|i| i.radar.id == radar_id)
        .expect("radar in list")
}

#[test]
fn radar_week_stats_count_wrong_rate_and_top_reason() {
    let store = Store::open_in_memory().expect("store");
    let source = seed_source(&store, "g", true);
    let radar = seed_radar(&store, "Radar có phản hồi", &[&source]);

    let recent = NOW - 2 * DAY_MS;
    // 10 reviewed leads: 3 irrelevant, 2 peer (wrong), 5 correct. One of the "correct" ones
    // first said peer, so only its latest label counts.
    let labels = [
        "irrelevant",
        "irrelevant",
        "irrelevant",
        "peer",
        "peer",
        "correct",
        "correct",
        "correct",
        "correct",
        "correct",
    ];
    let mut evals = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        let (_, eval, _) = seed_lead(&store, &radar, &source, &format!("r_{i}"), recent);
        feedback(&store, &eval, label, "app", recent + HOUR_MS);
        evals.push(eval);
    }
    feedback(&store, &evals[9], "peer", "app", recent + 2 * HOUR_MS);
    feedback(&store, &evals[9], "correct", "app", recent + 3 * HOUR_MS);

    // Not counted: a preview-origin answer, a "missed" report, feedback older than 7 days and
    // a lead without feedback.
    let (_, eval, _) = seed_lead(&store, &radar, &source, "r_preview", recent);
    feedback(&store, &eval, "spam", "preview", recent + HOUR_MS);
    let (_, eval, _) = seed_lead(&store, &radar, &source, "r_missed", recent);
    feedback(&store, &eval, "missed", "app", recent + HOUR_MS);
    let old = NOW - 9 * DAY_MS;
    let (_, eval, _) = seed_lead(&store, &radar, &source, "r_old", old);
    feedback(&store, &eval, "spam", "app", old + HOUR_MS);
    seed_lead(&store, &radar, &source, "r_none", recent);

    let item = radar_item(&store, &radar.id);
    assert_eq!(
        item.leads_7d, 13,
        "every lead created in the window, reviewed or not"
    );
    assert_eq!(item.feedback_7d, 10);
    assert_eq!(item.wrong_7d, 5);
    assert_eq!(item.top_wrong_reason.as_deref(), Some("irrelevant"));
}

#[test]
fn radar_week_stats_pick_extraction_reason_and_break_ties_in_fixed_order() {
    let store = Store::open_in_memory().expect("store");
    let source = seed_source(&store, "g", true);
    let radar = seed_radar(&store, "Radar trích sai", &[&source]);
    let at = NOW - DAY_MS;

    for (i, label) in [
        "wrong_fields",
        "wrong_fields",
        "wrong_fields",
        "spam",
        "spam",
        "correct",
    ]
    .iter()
    .enumerate()
    {
        let (_, eval, _) = seed_lead(&store, &radar, &source, &format!("w_{i}"), at);
        feedback(&store, &eval, label, "app", at + HOUR_MS);
    }
    let item = radar_item(&store, &radar.id);
    assert_eq!((item.feedback_7d, item.wrong_7d), (6, 5));
    assert_eq!(item.top_wrong_reason.as_deref(), Some("wrong_fields"));

    // A tie between spam and duplicate resolves to the earlier label in the fixed order.
    let tie = seed_radar(&store, "Radar hoà", &[&source]);
    for (i, label) in ["spam", "duplicate"].iter().enumerate() {
        let (_, eval, _) = seed_lead(&store, &tie, &source, &format!("t_{i}"), at);
        feedback(&store, &eval, label, "app", at + HOUR_MS);
    }
    assert_eq!(
        radar_item(&store, &tie.id).top_wrong_reason.as_deref(),
        Some("duplicate")
    );
}

#[test]
fn radar_week_stats_expose_fewer_than_five_reviews_and_empty_radars() {
    let store = Store::open_in_memory().expect("store");
    let source = seed_source(&store, "g", true);
    let few = seed_radar(&store, "Ít phản hồi", &[&source]);
    let none = seed_radar(&store, "Chưa có phản hồi", &[&source]);
    let at = NOW - DAY_MS;

    // Every review is wrong, but there are only four of them: the UI must not suggest a fix.
    for i in 0..4 {
        let (_, eval, _) = seed_lead(&store, &few, &source, &format!("f_{i}"), at);
        feedback(&store, &eval, "peer", "app", at + HOUR_MS);
    }
    seed_lead(&store, &none, &source, "n_0", at);

    let item = radar_item(&store, &few.id);
    assert_eq!(item.feedback_7d, 4);
    assert_eq!(item.wrong_7d, 4);
    assert!(item.feedback_7d < 5);
    assert_eq!(item.top_wrong_reason.as_deref(), Some("peer"));

    let item = radar_item(&store, &none.id);
    assert_eq!(item.leads_7d, 1);
    assert_eq!((item.feedback_7d, item.wrong_7d), (0, 0));
    assert_eq!(item.top_wrong_reason, None);
}

#[test]
fn source_week_stats_leave_out_leads_the_user_rejected() {
    let store = Store::open_in_memory().expect("store");
    let junk = seed_source(&store, "junk", true);
    let fields = seed_source(&store, "fields", true);
    let mixed = seed_source(&store, "mixed", true);
    let radar = seed_radar(&store, "Radar", &[&junk, &fields, &mixed]);
    let at = NOW - 2 * DAY_MS;

    // Three leads, all rejected (spam or peer): the group delivered nothing worth keeping.
    for (i, label) in ["spam", "peer", "spam"].iter().enumerate() {
        let (_, eval, _) = seed_lead(&store, &radar, &junk, &format!("j_{i}"), at + i as i64);
        feedback(&store, &eval, label, "app", at + HOUR_MS);
    }
    // A lead with wrong fields is still the right need.
    let (_, eval, _) = seed_lead(&store, &radar, &fields, "f_0", at);
    feedback(&store, &eval, "wrong_fields", "app", at + HOUR_MS);

    // Mixed: rejected, rejected-then-corrected to correct, never reviewed, "missed" and a
    // preview answer do not remove a lead.
    let (_, eval, _) = seed_lead(&store, &radar, &mixed, "m_rejected", at);
    feedback(&store, &eval, "irrelevant", "app", at + HOUR_MS);
    let (_, eval, _) = seed_lead(&store, &radar, &mixed, "m_changed", at + 10);
    feedback(&store, &eval, "duplicate", "app", at + HOUR_MS);
    feedback(&store, &eval, "correct", "app", at + 2 * HOUR_MS);
    seed_lead(&store, &radar, &mixed, "m_unreviewed", at + 20);
    let (_, eval, _) = seed_lead(&store, &radar, &mixed, "m_preview", at + 30);
    feedback(&store, &eval, "spam", "preview", at + HOUR_MS);

    let stats = store.source_week_stats(NOW).expect("stats");

    let s = &stats[&junk];
    assert_eq!(s.posts_7d, 3, "the posts were still read");
    assert_eq!(s.leads_7d, 0);
    assert_eq!(
        s.last_lead_at, None,
        "a rejected lead is not the newest lead"
    );

    let s = &stats[&fields];
    assert_eq!(s.leads_7d, 1);
    assert_eq!(s.last_lead_at, Some(at));

    let s = &stats[&mixed];
    assert_eq!(s.leads_7d, 3);
    assert_eq!(s.last_lead_at, Some(at + 30));

    // Radar totals still count every lead, rejected or not.
    let item = radar_item(&store, &radar.id);
    assert_eq!(item.leads_7d, 3 + 1 + 4);
}
