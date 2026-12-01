//! Raw post browser: computed status and its precedence, radar scoping, filters, FTS search,
//! keyset pagination, capped counts, the post detail (including purged posts), plus an
//! `#[ignore]` benchmark on a large generated database.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use dealsonar_store::{PostBrowseFilter, PostBrowseRow, PostBrowseStatus, PostStatusFilter, Store};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const BASE_TS: i64 = 1_794_384_000_000; // 2026-11-11T08:00:00Z
const MIN_MS: i64 = 60_000;

/// Indexes added by migration 0005 (created here until it lands).
const BROWSE_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS posts_retained_captured ON posts(captured_at DESC, id DESC) WHERE text IS NOT NULL;
CREATE INDEX IF NOT EXISTS posts_retained_source ON posts(source_id, captured_at DESC, id DESC) WHERE text IS NOT NULL;
CREATE INDEX IF NOT EXISTS leads_post ON leads(post_id);
";

/// A file-backed store plus a second raw connection used to seed rows directly.
struct Fx {
    _tmp: TempDir,
    store: Store,
    db: Connection,
}

fn open_raw(path: &Path) -> Connection {
    let db = Connection::open(path).expect("raw connection");
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    db.execute_batch(BROWSE_INDEXES).expect("browse indexes");
    db
}

fn fixture() -> Fx {
    let tmp = TempDir::new().expect("tempdir");
    let path = tmp.path().join("dealsonar.db");
    let store = Store::open(&path, tmp.path().join("backups")).expect("store");
    let db = open_raw(&path);
    Fx {
        _tmp: tmp,
        store,
        db,
    }
}

#[derive(Clone, Copy, Default)]
struct PostOpts<'a> {
    copy: bool,
    cluster: Option<&'a str>,
    truncated: bool,
    attachments: Option<&'a str>,
    purged: bool,
}

impl Fx {
    fn source(&self, id: &str, name: &str) {
        self.db
            .execute(
                "INSERT INTO sources (id, external_id, name, url, created_at)
                 VALUES (?1, ?1, ?2, 'https://www.facebook.com/groups/' || ?1, ?3)",
                params![id, name, BASE_TS],
            )
            .unwrap();
    }

    /// Radar `id` with version 1 (`{id}_v1`), watching `sources`.
    fn radar(&self, id: &str, name: &str, sources: &[&str]) {
        self.db
            .execute(
                "INSERT INTO radars (id, name, status, notify, created_at, updated_at)
                 VALUES (?1, ?2, 'active', '{}', ?3, ?3)",
                params![id, name, BASE_TS],
            )
            .unwrap();
        self.version(id, 1);
        for sid in sources {
            self.db
                .execute(
                    "INSERT INTO radar_sources (radar_id, source_id) VALUES (?1, ?2)",
                    params![id, sid],
                )
                .unwrap();
        }
    }

    fn version(&self, radar: &str, version: i64) {
        self.db
            .execute(
                "INSERT INTO radar_versions (id, radar_id, version, description, fields, match_policy, created_at)
                 VALUES (?1 || '_v' || ?2, ?1, ?2, 'mô tả', '[]', '{}', ?3)",
                params![radar, version, BASE_TS],
            )
            .unwrap();
    }

    fn cluster(&self, id: &str, head: &str, size: i64) {
        self.db
            .execute(
                "INSERT INTO dup_clusters (id, head_post_id, size, source_count, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4)",
                params![id, head, size, BASE_TS],
            )
            .unwrap();
    }

    fn post(&self, id: &str, source: &str, captured_at: i64, text: &str, o: PostOpts<'_>) {
        self.db
            .execute(
                "INSERT INTO posts (id, platform, external_id, source_id, permalink, text,
                                    text_truncated, content_hash, simhash, dup_cluster_id,
                                    is_cluster_head, attachments, created_at, captured_at,
                                    strategy, purged_at)
                 VALUES (?1, 'facebook', ?1, ?2, 'https://fb.test/' || ?1, ?3, ?4, 'h_' || ?1, 0,
                         ?5, ?6, ?7, ?8, ?9, 'network', ?10)",
                params![
                    id,
                    source,
                    (!o.purged).then_some(text),
                    o.truncated as i64,
                    o.cluster,
                    (!o.copy) as i64,
                    o.attachments,
                    captured_at - MIN_MS,
                    captured_at,
                    o.purged.then_some(captured_at + MIN_MS),
                ],
            )
            .unwrap();
    }

    fn purge(&self, id: &str) {
        self.db
            .execute(
                "UPDATE posts SET text = NULL, text_norm = NULL, text_fold = NULL, purged_at = ?2 WHERE id = ?1",
                params![id, BASE_TS],
            )
            .unwrap();
    }

    /// Evaluation `{post}_{version}_{is_preview}`. `outcome` is `pending`, `failed`,
    /// `match`, or a reject reason (`done` / `no_match`).
    fn eval(&self, post: &str, version: &str, outcome: &str, is_preview: i64) -> String {
        let id = format!("{post}_{version}_{is_preview}");
        let (state, verdict, reason, decided_by) = match outcome {
            "pending" => ("pending_ai", None, None, None),
            "failed" => ("ai_failed", None, None, None),
            "match" => ("done", Some("match"), None, Some("ai")),
            "duplicate" => ("done", Some("no_match"), Some("duplicate"), Some("dedup")),
            other => ("done", Some("no_match"), Some(other), Some("rule")),
        };
        self.db
            .execute(
                "INSERT INTO evaluations (id, post_id, radar_version_id, state, decided_by, verdict,
                                          reject_reason, score, summary, reason, is_preview,
                                          created_at, decided_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0.5, 'tóm tắt', 'lý do', ?8, ?9, ?9)",
                params![
                    id,
                    post,
                    version,
                    state,
                    decided_by,
                    verdict,
                    reason,
                    is_preview,
                    BASE_TS
                ],
            )
            .unwrap();
        id
    }

    /// Lead `L_{post}_{radar}` from a `match` evaluation of `{radar}_v1`.
    fn lead(&self, post: &str, radar: &str) -> String {
        let eval = self.eval(post, &format!("{radar}_v1"), "match", 0);
        let id = format!("L_{post}_{radar}");
        self.db
            .execute(
                "INSERT INTO leads (id, radar_id, radar_version_id, post_id, evaluation_id, score,
                                    summary, fields, created_at, updated_at)
                 VALUES (?1, ?2, ?2 || '_v1', ?3, ?4, 0.9, 'khách thuê', '{}', ?5, ?5)",
                params![id, radar, post, eval, BASE_TS],
            )
            .unwrap();
        id
    }

    fn browse(&self, filter: &PostBrowseFilter) -> Vec<PostBrowseRow> {
        self.store.post_browse(filter, None, 500).expect("browse")
    }

    fn ids(&self, filter: &PostBrowseFilter) -> BTreeSet<String> {
        self.browse(filter).into_iter().map(|r| r.id).collect()
    }
}

fn status_filter(status: PostStatusFilter) -> PostBrowseFilter {
    PostBrowseFilter {
        status,
        ..PostBrowseFilter::default()
    }
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

const ALL_FILTERS: [PostStatusFilter; 6] = [
    PostStatusFilter::Lead,
    PostStatusFilter::PendingAi,
    PostStatusFilter::AiFailed,
    PostStatusFilter::Duplicate,
    PostStatusFilter::Rejected,
    PostStatusFilter::NotEvaluated,
];

/// Two radars (A watches g1+g2, B watches g1) and one post per precedence case.
fn seed_statuses(fx: &Fx) {
    fx.source("g1", "Nhóm Một");
    fx.source("g2", "Nhóm Hai");
    fx.source("g3", "Nhóm Ba");
    fx.radar("rA", "Radar A", &["g1", "g2"]);
    fx.radar("rB", "Radar B", &["g1"]);
    let t = |n: i64| BASE_TS - n * MIN_MS;
    let plain = PostOpts::default();

    // Lead beats pending.
    fx.post("p_lead", "g1", t(1), "Cần thuê căn hộ Cầu Giấy", plain);
    fx.lead("p_lead", "rA");
    fx.eval("p_lead", "rB_v1", "pending", 0);
    // Pending beats rejected.
    fx.post("p_pending", "g1", t(2), "Tìm phòng trọ Đống Đa", plain);
    fx.eval("p_pending", "rA_v1", "pending", 0);
    fx.eval("p_pending", "rB_v1", "irrelevant", 0);
    // Failed beats duplicate.
    fx.post("p_failed", "g1", t(3), "Cho thuê nhà nguyên căn", plain);
    fx.eval("p_failed", "rA_v1", "failed", 0);
    fx.eval("p_failed", "rB_v1", "duplicate", 0);
    // Cluster copy, even when rejected for another reason.
    fx.cluster("c1", "p_rejected", 2);
    fx.post(
        "p_copy",
        "g2",
        t(4),
        "Cần thuê căn hộ Cầu Giấy gấp",
        PostOpts {
            copy: true,
            cluster: Some("c1"),
            ..plain
        },
    );
    fx.eval("p_copy", "rA_v1", "irrelevant", 0);
    // Rejected as duplicate by a radar.
    fx.post("p_dup_eval", "g2", t(5), "Bán đất Hoài Đức", plain);
    fx.eval("p_dup_eval", "rA_v1", "duplicate", 0);
    // Plain rejection by both radars; head of cluster c1.
    fx.post(
        "p_rejected",
        "g1",
        t(6),
        "Môi giới cho thuê căn hộ",
        PostOpts {
            cluster: Some("c1"),
            attachments: Some(r#"[{"kind":"photo"},{"kind":"photo"}]"#),
            ..plain
        },
    );
    fx.eval("p_rejected", "rA_v1", "prefilter", 0);
    fx.eval("p_rejected", "rB_v1", "irrelevant", 0);
    // Never evaluated.
    fx.post("p_none", "g3", t(7), "Nhóm không có radar", plain);
    // Only preview / compare-scratch evaluations: still not evaluated.
    fx.post("p_preview", "g1", t(8), "Chỉ có xem thử", plain);
    fx.eval("p_preview", "rA_v1", "irrelevant", 1);
    fx.eval("p_preview", "rB_v1", "pending", 2);
    // A purged lead post is never browsed.
    fx.post("p_purged", "g1", t(9), "đã xoá", plain);
    fx.lead("p_purged", "rA");
    fx.purge("p_purged");
}

#[test]
fn each_status_filter_returns_exactly_the_posts_with_that_status() {
    let fx = fixture();
    seed_statuses(&fx);

    let all = fx.browse(&PostBrowseFilter::default());
    let statuses: BTreeMap<&str, PostBrowseStatus> =
        all.iter().map(|r| (r.id.as_str(), r.status)).collect();
    let expected = BTreeMap::from([
        ("p_lead", PostBrowseStatus::Lead),
        ("p_pending", PostBrowseStatus::PendingAi),
        ("p_failed", PostBrowseStatus::AiFailed),
        ("p_copy", PostBrowseStatus::Duplicate),
        ("p_dup_eval", PostBrowseStatus::Duplicate),
        ("p_rejected", PostBrowseStatus::Rejected),
        ("p_none", PostBrowseStatus::NotEvaluated),
        ("p_preview", PostBrowseStatus::NotEvaluated),
    ]);
    assert_eq!(
        statuses, expected,
        "computed statuses, purged post excluded"
    );
    let order: Vec<&str> = all.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        order,
        [
            "p_lead",
            "p_pending",
            "p_failed",
            "p_copy",
            "p_dup_eval",
            "p_rejected",
            "p_none",
            "p_preview"
        ],
        "newest capture first"
    );

    for filter in ALL_FILTERS {
        let want: BTreeSet<String> = expected
            .iter()
            .filter(|(_, s)| Some(**s) == filter.status())
            .map(|(id, _)| id.to_string())
            .collect();
        let rows = fx.browse(&status_filter(filter));
        assert!(rows.iter().all(|r| Some(r.status) == filter.status()));
        let got: BTreeSet<String> = rows.into_iter().map(|r| r.id).collect();
        assert_eq!(got, want, "{filter:?}");
        assert_eq!(
            fx.store
                .post_browse_count(&status_filter(filter), 1000)
                .unwrap(),
            want.len(),
            "count {filter:?}"
        );
    }

    let by_id: BTreeMap<&str, &PostBrowseRow> = all.iter().map(|r| (r.id.as_str(), r)).collect();
    let lead = by_id["p_lead"];
    assert_eq!(lead.lead_ids, ["L_p_lead_rA"]);
    assert_eq!(lead.radars_evaluated, 2);
    assert_eq!(lead.source_name, "Nhóm Một");
    let rejected = by_id["p_rejected"];
    assert_eq!(rejected.reject_reasons, ["irrelevant", "prefilter"]);
    assert_eq!(rejected.radars_evaluated, 2);
    assert_eq!(rejected.attachment_count, 2);
    assert_eq!(rejected.cluster_size, 2);
    assert!(rejected.is_cluster_head);
    let copy = by_id["p_copy"];
    assert!(!copy.is_cluster_head);
    assert_eq!(copy.cluster_size, 2);
    assert_eq!(copy.attachment_count, 0);
    assert_eq!(by_id["p_failed"].reject_reasons, ["duplicate"]);
    let none = by_id["p_none"];
    assert_eq!(none.cluster_size, 1);
    assert_eq!(none.radars_evaluated, 0);
    assert!(none.lead_ids.is_empty() && none.reject_reasons.is_empty());
    assert_eq!(
        by_id["p_preview"].radars_evaluated, 0,
        "preview rows ignored"
    );
}

#[test]
fn radar_scope_computes_status_from_that_radar_only() {
    let fx = fixture();
    seed_statuses(&fx);
    let scoped = |radar: &str| {
        let rows = fx.browse(&PostBrowseFilter {
            radar_id: Some(radar.to_string()),
            ..PostBrowseFilter::default()
        });
        rows.into_iter()
            .map(|r| (r.id.clone(), r))
            .collect::<BTreeMap<_, _>>()
    };

    let b = scoped("rB");
    assert_eq!(b["p_lead"].status, PostBrowseStatus::PendingAi);
    assert!(b["p_lead"].lead_ids.is_empty(), "rA's lead is out of scope");
    assert_eq!(b["p_lead"].radars_evaluated, 1);
    assert_eq!(b["p_pending"].status, PostBrowseStatus::Rejected);
    assert_eq!(b["p_failed"].status, PostBrowseStatus::Duplicate);
    assert_eq!(
        b["p_copy"].status,
        PostBrowseStatus::Duplicate,
        "a copy stays a copy"
    );
    assert_eq!(b["p_dup_eval"].status, PostBrowseStatus::NotEvaluated);
    assert_eq!(b["p_rejected"].status, PostBrowseStatus::Rejected);
    assert_eq!(b["p_rejected"].reject_reasons, ["irrelevant"]);

    let a = scoped("rA");
    assert_eq!(a["p_lead"].status, PostBrowseStatus::Lead);
    assert_eq!(a["p_pending"].status, PostBrowseStatus::PendingAi);
    assert_eq!(a["p_failed"].status, PostBrowseStatus::AiFailed);
    assert_eq!(a["p_rejected"].reject_reasons, ["prefilter"]);

    for (radar, rows) in [("rA", &a), ("rB", &b)] {
        for filter in ALL_FILTERS {
            let want: BTreeSet<String> = rows
                .values()
                .filter(|r| Some(r.status) == filter.status())
                .map(|r| r.id.clone())
                .collect();
            let f = PostBrowseFilter {
                radar_id: Some(radar.to_string()),
                status: filter,
                ..PostBrowseFilter::default()
            };
            assert_eq!(fx.ids(&f), want, "{radar} {filter:?}");
            assert_eq!(fx.store.post_browse_count(&f, 1000).unwrap(), want.len());
        }
    }
    let f = PostBrowseFilter {
        radar_id: Some("rB".into()),
        status: PostStatusFilter::Lead,
        ..PostBrowseFilter::default()
    };
    assert!(fx.ids(&f).is_empty());

    // A second live version of the same radar counts as the same radar.
    fx.version("rB", 2);
    fx.eval("p_dup_eval", "rB_v2", "pending", 0);
    let b = scoped("rB");
    assert_eq!(b["p_dup_eval"].status, PostBrowseStatus::PendingAi);
    let all = fx.browse(&PostBrowseFilter::default());
    let p = all.iter().find(|r| r.id == "p_dup_eval").unwrap();
    assert_eq!(p.status, PostBrowseStatus::PendingAi);
    assert_eq!(p.radars_evaluated, 2);
}

#[test]
fn source_time_and_truncated_filters_combine() {
    let fx = fixture();
    fx.source("g1", "Một");
    fx.source("g2", "Hai");
    fx.source("g3", "Ba");
    for i in 0..30i64 {
        let src = ["g1", "g2", "g3"][(i % 3) as usize];
        fx.post(
            &format!("p{i:02}"),
            src,
            BASE_TS - i * MIN_MS,
            "bài",
            PostOpts {
                truncated: i % 4 == 0,
                ..PostOpts::default()
            },
        );
    }
    let expect = |pred: &dyn Fn(i64) -> bool| -> BTreeSet<String> {
        (0..30)
            .filter(|i| pred(*i))
            .map(|i| format!("p{i:02}"))
            .collect()
    };

    let one = PostBrowseFilter {
        source_ids: vec!["g2".into()],
        ..PostBrowseFilter::default()
    };
    assert_eq!(fx.ids(&one), expect(&|i| i % 3 == 1));
    let two = PostBrowseFilter {
        source_ids: vec!["g1".into(), "g3".into(), "g1".into()],
        ..PostBrowseFilter::default()
    };
    assert_eq!(fx.ids(&two), expect(&|i| i % 3 != 1));
    let rows = fx.browse(&two);
    assert!(rows.windows(2).all(|w| w[0].captured_at > w[1].captured_at));

    let window = PostBrowseFilter {
        since: Some(BASE_TS - 20 * MIN_MS),
        until: Some(BASE_TS - 10 * MIN_MS),
        ..PostBrowseFilter::default()
    };
    assert_eq!(fx.ids(&window), expect(&|i| (10..=20).contains(&i)));

    let combined = PostBrowseFilter {
        source_ids: vec!["g1".into()],
        since: Some(BASE_TS - 20 * MIN_MS),
        truncated_only: true,
        ..PostBrowseFilter::default()
    };
    assert_eq!(
        fx.ids(&combined),
        expect(&|i| i % 3 == 0 && i <= 20 && i % 4 == 0)
    );
    assert!(fx.browse(&combined).iter().all(|r| r.text_truncated));
    let unknown = PostBrowseFilter {
        source_ids: vec!["nope".into()],
        ..PostBrowseFilter::default()
    };
    assert!(fx.ids(&unknown).is_empty());
}

#[test]
fn search_is_diacritic_insensitive_and_combines_with_filters() {
    let fx = fixture();
    seed_statuses(&fx);

    let search = |q: &str, status: PostStatusFilter, sources: Vec<String>| {
        fx.ids(&PostBrowseFilter {
            search: Some(q.to_string()),
            status,
            source_ids: sources,
            ..PostBrowseFilter::default()
        })
    };
    assert_eq!(
        search("cau giay", PostStatusFilter::All, vec![]),
        set(&["p_lead", "p_copy"])
    );
    assert_eq!(
        search("CĂN HỘ", PostStatusFilter::All, vec![]),
        set(&["p_lead", "p_copy", "p_rejected"])
    );
    assert_eq!(
        search("căn hộ", PostStatusFilter::Duplicate, vec![]),
        set(&["p_copy"])
    );
    assert_eq!(
        search("căn hộ", PostStatusFilter::All, vec!["g1".into()]),
        set(&["p_lead", "p_rejected"])
    );
    assert_eq!(
        search("dong da", PostStatusFilter::PendingAi, vec![]),
        set(&["p_pending"])
    );
    // Purged text is not searchable, and searches without a word token are ignored.
    assert!(search("xoá", PostStatusFilter::All, vec![]).is_empty());
    assert_eq!(search(" !! ", PostStatusFilter::All, vec![]).len(), 8);
    assert_eq!(search("", PostStatusFilter::All, vec![]).len(), 8);
    let f = PostBrowseFilter {
        search: Some("căn hộ".into()),
        ..PostBrowseFilter::default()
    };
    assert_eq!(fx.store.post_browse_count(&f, 1000).unwrap(), 3);
}

#[test]
fn keyset_pages_have_no_duplicates_or_gaps() {
    let fx = fixture();
    fx.source("g1", "Một");
    fx.source("g2", "Hai");
    fx.radar("rA", "Radar A", &["g1"]);
    // Pairs of posts share a capture time so the id tie-break matters.
    for i in 0..95i64 {
        let id = format!("p{:03}", (i * 37) % 95);
        let src = if i % 5 == 0 { "g2" } else { "g1" };
        fx.post(
            &id,
            src,
            BASE_TS - (i / 2) * MIN_MS,
            "bài",
            PostOpts::default(),
        );
        if i % 3 == 0 {
            fx.eval(&id, "rA_v1", "irrelevant", 0);
        }
    }
    for filter in [
        PostBrowseFilter::default(),
        status_filter(PostStatusFilter::Rejected),
        status_filter(PostStatusFilter::NotEvaluated),
        PostBrowseFilter {
            source_ids: vec!["g1".into(), "g2".into()],
            ..PostBrowseFilter::default()
        },
    ] {
        let full = fx.browse(&filter);
        let mut paged = Vec::new();
        let mut cursor: Option<(i64, String)> = None;
        loop {
            let page = fx
                .store
                .post_browse(&filter, cursor.as_ref().map(|(a, i)| (*a, i.as_str())), 7)
                .unwrap();
            if page.is_empty() {
                break;
            }
            cursor = page.last().map(|r| (r.captured_at, r.id.clone()));
            paged.extend(page.into_iter().map(|r| r.id));
        }
        let full_ids: Vec<String> = full.iter().map(|r| r.id.clone()).collect();
        assert_eq!(paged, full_ids, "{filter:?}");
        assert!(full
            .windows(2)
            .all(|w| (w[0].captured_at, &w[0].id) > (w[1].captured_at, &w[1].id)));
    }
    assert_eq!(fx.browse(&PostBrowseFilter::default()).len(), 95);
}

#[test]
fn count_is_capped_at_cap_plus_one() {
    let fx = fixture();
    fx.source("g1", "Một");
    for i in 0..25i64 {
        fx.post(
            &format!("p{i}"),
            "g1",
            BASE_TS - i * MIN_MS,
            "bài",
            PostOpts::default(),
        );
    }
    fx.post(
        "gone",
        "g1",
        BASE_TS,
        "x",
        PostOpts {
            purged: true,
            ..PostOpts::default()
        },
    );
    let all = PostBrowseFilter::default();
    assert_eq!(fx.store.post_browse_count(&all, 10).unwrap(), 11);
    assert_eq!(fx.store.post_browse_count(&all, 25).unwrap(), 25);
    assert_eq!(fx.store.post_browse_count(&all, 1000).unwrap(), 25);
    assert_eq!(fx.store.post_browse_count(&all, 0).unwrap(), 1);
    assert!(fx.store.post_browse(&all, None, 0).unwrap().is_empty());
}

#[test]
fn post_detail_explains_purged_posts_and_cluster_copies() {
    let fx = fixture();
    seed_statuses(&fx);
    fx.radar("rC", "Radar C (nháp)", &["g1"]);
    fx.db
        .execute("UPDATE radars SET status = 'draft' WHERE id = 'rC'", [])
        .unwrap();

    let purged = fx.store.post_detail("p_purged").unwrap().expect("purged");
    assert!(purged.post.post.text.is_none());
    assert!(purged.post.post.purged_at.is_some());
    assert_eq!(purged.status, PostBrowseStatus::Lead);
    assert_eq!(purged.leads.len(), 1);
    assert_eq!(purged.leads[0].radar_name, "Radar A");
    assert_eq!(purged.evaluations.len(), 1);
    assert_eq!(
        purged.evaluations[0].lead_id.as_deref(),
        Some("L_p_purged_rA")
    );
    assert_eq!(purged.evaluations[0].lead_status.as_deref(), Some("new"));
    let watching: Vec<&str> = purged
        .watching_radars
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(watching, ["rA", "rB", "rC"]);
    assert_eq!(purged.watching_radars[2].status, "draft");

    let head = fx.store.post_detail("p_rejected").unwrap().unwrap();
    assert_eq!(head.status, PostBrowseStatus::Rejected);
    assert_eq!(head.cluster_size, 2);
    assert_eq!(head.post.source_name, "Nhóm Một");
    let evals: Vec<(&str, &str, Option<&str>)> = head
        .evaluations
        .iter()
        .map(|e| {
            (
                e.radar_name.as_str(),
                e.state.as_str(),
                e.reject_reason.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        evals,
        [
            ("Radar A", "done", Some("prefilter")),
            ("Radar B", "done", Some("irrelevant"))
        ]
    );
    assert_eq!(head.evaluations[0].radar_version, 1);
    assert!(head.evaluations.iter().all(|e| e.lead_id.is_none()));
    assert_eq!(head.cluster_copies.len(), 1);
    assert_eq!(head.cluster_copies[0].id, "p_copy");
    assert!(!head.cluster_copies[0].is_cluster_head);
    assert!(!head.cluster_copies[0].purged);

    fx.purge("p_copy");
    let head = fx.store.post_detail("p_rejected").unwrap().unwrap();
    assert!(head.cluster_copies[0].purged);
    let copy = fx.store.post_detail("p_copy").unwrap().unwrap();
    assert_eq!(copy.status, PostBrowseStatus::Duplicate);
    assert_eq!(copy.cluster_copies[0].id, "p_rejected");
    assert!(copy.cluster_copies[0].is_cluster_head);
    assert_eq!(copy.post.source_name, "Nhóm Hai");
    assert_eq!(
        copy.watching_radars
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["rA"]
    );

    let none = fx.store.post_detail("p_none").unwrap().unwrap();
    assert_eq!(none.status, PostBrowseStatus::NotEvaluated);
    assert!(none.evaluations.is_empty() && none.watching_radars.is_empty());
    let preview = fx.store.post_detail("p_preview").unwrap().unwrap();
    assert!(preview.evaluations.is_empty(), "only live evaluations");
    assert!(fx.store.post_detail("missing").unwrap().is_none());
}

// ============================================================================
// Benchmark
// ============================================================================

/// xorshift64*: deterministic data without a rand dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const WORDS: &[&str] = &[
    "cần",
    "thuê",
    "căn",
    "hộ",
    "phòng",
    "trọ",
    "giá",
    "triệu",
    "tháng",
    "liên",
    "hệ",
    "chính",
    "chủ",
    "nhà",
    "nguyên",
    "đất",
    "bán",
    "gấp",
    "quận",
    "Cầu",
    "Giấy",
    "Đống",
    "Đa",
    "Ba",
    "Đình",
    "Thanh",
    "Xuân",
    "Hoàng",
    "Mai",
    "full",
    "đồ",
    "ban",
    "công",
    "điều",
    "hoà",
    "máy",
    "giặt",
    "gần",
    "chợ",
    "trường",
    "học",
    "khu",
    "đô",
    "thị",
    "mới",
    "rộng",
    "thoáng",
    "sạch",
    "sẽ",
    "an",
    "ninh",
    "tốt",
    "ở",
    "ngay",
    "gia",
    "đình",
    "sinh",
    "viên",
    "đi",
    "làm",
];

fn bench_text(rng: &mut Rng) -> String {
    let n = 12 + rng.below(20) as usize;
    let mut words: Vec<&str> = (0..n)
        .map(|_| WORDS[rng.below(WORDS.len() as u64) as usize])
        .collect();
    if rng.below(200) == 0 {
        words.push("penthouse");
    }
    words.push("LH 09");
    words.join(" ")
}

/// Bulk-load `n` posts over 50 sources: radar A watches sources 0..30, radar B 20..45, the rest
/// are unwatched. Every 10th post is a cluster copy; ~1% of evaluations are leads, 0.5% pending,
/// 0.3% failed; ~3% of posts are purged.
fn bench_seed(db: &mut Connection, n: usize) {
    let tx = db.transaction().unwrap();
    for s in 0..50 {
        tx.execute(
            "INSERT INTO sources (id, external_id, name, url, created_at)
             VALUES (?1, ?1, ?2, 'https://www.facebook.com/groups/' || ?1, ?3)",
            params![format!("s{s:02}"), format!("Nhóm {s}"), BASE_TS],
        )
        .unwrap();
    }
    for (radar, range) in [("rA", 0..30), ("rB", 20..45), ("rZ", 0..0)] {
        tx.execute(
            "INSERT INTO radars (id, name, status, notify, created_at, updated_at)
             VALUES (?1, ?1, 'active', '{}', ?2, ?2)",
            params![radar, BASE_TS],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO radar_versions (id, radar_id, version, description, fields, match_policy, created_at)
             VALUES (?1 || '_v1', ?1, 1, 'mô tả', '[]', '{}', ?2)",
            params![radar, BASE_TS],
        )
        .unwrap();
        for s in range {
            tx.execute(
                "INSERT INTO radar_sources (radar_id, source_id) VALUES (?1, ?2)",
                params![radar, format!("s{s:02}")],
            )
            .unwrap();
        }
    }
    for a in 0..5000 {
        tx.execute(
            "INSERT INTO authors (id, platform, external_id, name, first_seen_at, last_seen_at)
             VALUES (?1, 'facebook', ?1, ?2, ?3, ?3)",
            params![format!("a{a}"), format!("Người {a}"), BASE_TS],
        )
        .unwrap();
    }
    {
        let mut post = tx
            .prepare(
                "INSERT INTO posts (id, platform, external_id, source_id, author_id, permalink, text,
                                    text_truncated, content_hash, simhash, dup_cluster_id,
                                    is_cluster_head, attachments, created_at, captured_at,
                                    strategy, purged_at)
                 VALUES (?1, 'facebook', ?1, ?2, ?3, 'https://fb.test/' || ?1, ?4, ?5, ?1, 0, ?6,
                         ?7, ?8, ?9, ?10, 'network', ?11)",
            )
            .unwrap();
        let mut cluster = tx
            .prepare(
                "INSERT INTO dup_clusters (id, head_post_id, size, source_count, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, 2, 2, ?3, ?3)",
            )
            .unwrap();
        let mut eval = tx
            .prepare(
                "INSERT INTO evaluations (id, post_id, radar_version_id, state, decided_by, verdict,
                                          reject_reason, score, summary, reason, is_preview,
                                          created_at, decided_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, ?11)",
            )
            .unwrap();
        let mut lead = tx
            .prepare(
                "INSERT INTO leads (id, radar_id, radar_version_id, post_id, evaluation_id, score,
                                    summary, fields, created_at, updated_at)
                 VALUES (?1, ?2, ?2 || '_v1', ?3, ?4, 0.9, ?5, '{}', ?6, ?6)",
            )
            .unwrap();
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let ai_summary =
            "Khách cần thuê căn hộ 2 phòng ngủ khu Cầu Giấy, ngân sách khoảng 10 triệu";
        let ai_reason = "Người đăng là môi giới đang chào thuê, không phải khách có nhu cầu";
        for i in 0..n {
            let id = format!("P{i:07}");
            let source = (i * 7 + i / 50) % 50;
            let captured_at = BASE_TS - (i as i64 / 2) * 20_000;
            let copy = i % 10 == 9;
            let head_of_next = i % 10 == 8;
            let cluster_id = if copy {
                Some(format!("C{:07}", i - 1))
            } else if head_of_next {
                Some(format!("C{i:07}"))
            } else {
                None
            };
            if head_of_next {
                cluster
                    .execute(params![cluster_id, id, captured_at])
                    .unwrap();
            }
            let purged = rng.below(100) < 3;
            let text = (!purged).then(|| bench_text(&mut rng));
            post.execute(params![
                id,
                format!("s{source:02}"),
                format!("a{}", rng.below(5000)),
                text,
                (rng.below(100) < 5) as i64,
                cluster_id,
                (!copy) as i64,
                (rng.below(100) < 20).then_some(r#"[{"kind":"photo"}]"#),
                captured_at - 120_000,
                captured_at,
                purged.then_some(captured_at + 86_400_000),
            ])
            .unwrap();
            for (radar, watched) in [("rA", source < 30), ("rB", (20..45).contains(&source))] {
                if !watched {
                    continue;
                }
                let eval_id = format!("E{i:07}{radar}");
                let r = rng.below(1000);
                let (state, decided_by, verdict, reason, summary, why) = if copy {
                    (
                        "done",
                        Some("dedup"),
                        Some("no_match"),
                        Some("duplicate"),
                        None,
                        None,
                    )
                } else if r < 10 {
                    (
                        "done",
                        Some("ai"),
                        Some("match"),
                        None,
                        Some(ai_summary),
                        None,
                    )
                } else if r < 15 {
                    ("pending_ai", None, None, None, None, None)
                } else if r < 18 {
                    ("ai_failed", None, None, None, None, None)
                } else if r < 400 {
                    (
                        "done",
                        Some("prefilter"),
                        Some("no_match"),
                        Some("prefilter"),
                        None,
                        Some("Không có từ khoá"),
                    )
                } else if r < 700 {
                    (
                        "done",
                        Some("rule"),
                        Some("no_match"),
                        Some("irrelevant"),
                        None,
                        Some("Bài chào thuê"),
                    )
                } else {
                    (
                        "done",
                        Some("ai"),
                        Some("no_match"),
                        Some(["irrelevant", "peer", "spam"][(r % 3) as usize]),
                        Some(ai_summary),
                        Some(ai_reason),
                    )
                };
                eval.execute(params![
                    eval_id,
                    id,
                    format!("{radar}_v1"),
                    state,
                    decided_by,
                    verdict,
                    reason,
                    (state == "done").then_some(0.4),
                    summary,
                    why,
                    captured_at + 1_000,
                ])
                .unwrap();
                if verdict == Some("match") {
                    lead.execute(params![
                        format!("L{i:07}{radar}"),
                        radar,
                        id,
                        eval_id,
                        ai_summary,
                        captured_at + 2_000
                    ])
                    .unwrap();
                }
            }
        }
    }
    tx.commit().unwrap();
}

fn time_ms(mut f: impl FnMut()) -> f64 {
    // Best of three warm runs.
    f();
    (0..3)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::MAX, f64::min)
}

/// `cargo test -p dealsonar-store --test post_browse --release -- --ignored --nocapture`
/// (`DEALSONAR_PERF_POSTS` posts, default 300 000).
#[test]
#[ignore = "benchmark; run explicitly in release mode"]
fn bench_post_browse() {
    let n: usize = std::env::var("DEALSONAR_PERF_POSTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300_000);
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("bench.db");
    let store = Store::open(&path, tmp.path().join("backups")).unwrap();
    let mut db = open_raw(&path);
    db.execute_batch("PRAGMA synchronous = OFF;").unwrap();
    let t = Instant::now();
    bench_seed(&mut db, n);
    let counts = store.table_row_counts().unwrap();
    println!(
        "seeded {n} posts in {:.1}s: evaluations={} leads={}",
        t.elapsed().as_secs_f64(),
        counts["evaluations"],
        counts["leads"]
    );
    if std::env::var("DEALSONAR_PERF_ANALYZE").is_ok() {
        db.execute_batch("ANALYZE;").unwrap();
        println!("(ANALYZE run)");
    }

    // A cursor from the middle of the full list: a "deep" keyset page.
    let mid = format!("P{:07}", n / 2);
    let mid_at: i64 = db
        .query_row(
            "SELECT captured_at FROM posts WHERE id = ?1",
            params![mid],
            |r| r.get(0),
        )
        .unwrap();
    let deep = Some((mid_at, mid.as_str()));

    let f = |status: PostStatusFilter| PostBrowseFilter {
        status,
        ..PostBrowseFilter::default()
    };
    let mut variants: Vec<(String, PostBrowseFilter)> =
        vec![("all".into(), f(PostStatusFilter::All))];
    for s in ALL_FILTERS {
        variants.push((format!("{s:?}"), f(s)));
    }
    for s in [
        PostStatusFilter::Lead,
        PostStatusFilter::PendingAi,
        PostStatusFilter::AiFailed,
        PostStatusFilter::Duplicate,
        PostStatusFilter::Rejected,
        PostStatusFilter::NotEvaluated,
    ] {
        variants.push((
            format!("radar rB + {s:?}"),
            PostBrowseFilter {
                radar_id: Some("rB".into()),
                status: s,
                ..PostBrowseFilter::default()
            },
        ));
    }
    variants.extend([
        (
            "1 source".into(),
            PostBrowseFilter {
                source_ids: vec!["s07".into()],
                ..PostBrowseFilter::default()
            },
        ),
        (
            "3 sources".into(),
            PostBrowseFilter {
                source_ids: vec!["s07".into(), "s25".into(), "s40".into()],
                ..PostBrowseFilter::default()
            },
        ),
        (
            "1 source + Lead".into(),
            PostBrowseFilter {
                source_ids: vec!["s07".into()],
                status: PostStatusFilter::Lead,
                ..PostBrowseFilter::default()
            },
        ),
        (
            "1 source + Rejected".into(),
            PostBrowseFilter {
                source_ids: vec!["s07".into()],
                status: PostStatusFilter::Rejected,
                ..PostBrowseFilter::default()
            },
        ),
        (
            "last 24h".into(),
            PostBrowseFilter {
                since: Some(BASE_TS - 86_400_000),
                ..PostBrowseFilter::default()
            },
        ),
        (
            "truncated".into(),
            PostBrowseFilter {
                truncated_only: true,
                ..PostBrowseFilter::default()
            },
        ),
        (
            "search rare 'penthouse'".into(),
            PostBrowseFilter {
                search: Some("penthouse".into()),
                ..PostBrowseFilter::default()
            },
        ),
        (
            "search common 'cau giay'".into(),
            PostBrowseFilter {
                search: Some("cau giay".into()),
                ..PostBrowseFilter::default()
            },
        ),
        (
            "search 'cau giay' + Rejected".into(),
            PostBrowseFilter {
                search: Some("cau giay".into()),
                status: PostStatusFilter::Rejected,
                ..PostBrowseFilter::default()
            },
        ),
        (
            "search 'penthouse' + Lead".into(),
            PostBrowseFilter {
                search: Some("penthouse".into()),
                status: PostStatusFilter::Lead,
                ..PostBrowseFilter::default()
            },
        ),
        // Worst cases: nothing matches, so the whole range is scanned.
        (
            "0 rows: new radar rZ + Rejected".into(),
            PostBrowseFilter {
                radar_id: Some("rZ".into()),
                status: PostStatusFilter::Rejected,
                ..PostBrowseFilter::default()
            },
        ),
        (
            "0 rows: rA + NotEvaluated, rA srcs".into(),
            PostBrowseFilter {
                radar_id: Some("rA".into()),
                status: PostStatusFilter::NotEvaluated,
                source_ids: (0..30).map(|s| format!("s{s:02}")).collect(),
                ..PostBrowseFilter::default()
            },
        ),
    ]);
    variants.push((
        "0 rows: rA + NotEvaluated, 1 src".into(),
        PostBrowseFilter {
            radar_id: Some("rA".into()),
            status: PostStatusFilter::NotEvaluated,
            source_ids: vec!["s07".into()],
            ..PostBrowseFilter::default()
        },
    ));
    if std::env::var("DEALSONAR_PERF_FAILED_INDEX").is_ok() {
        db.execute_batch(
            "CREATE INDEX evaluations_failed ON evaluations(state, radar_version_id)
             WHERE state = 'ai_failed';",
        )
        .unwrap();
        println!("(evaluations_failed index created)");
    }

    println!(
        "\n{:<34} {:>9} {:>9} {:>9} {:>6}",
        "variant", "first ms", "deep ms", "count ms", "count"
    );
    let mut worst: f64 = 0.0;
    for (name, filter) in &variants {
        let first = time_ms(|| {
            store.post_browse(filter, None, 31).unwrap();
        });
        let deep_ms = time_ms(|| {
            store.post_browse(filter, deep, 31).unwrap();
        });
        let mut count = 0;
        let count_ms = time_ms(|| {
            count = store.post_browse_count(filter, 1000).unwrap();
        });
        worst = worst.max(first).max(deep_ms);
        println!("{name:<34} {first:>9.2} {deep_ms:>9.2} {count_ms:>9.2} {count:>6}");
    }
    let detail_id = format!("P{:07}", 8);
    let detail = time_ms(|| {
        store.post_detail(&detail_id).unwrap().unwrap();
    });
    println!("{:<34} {detail:>9.2}", "post_detail");
    println!("worst page: {worst:.2} ms");

    for (name, filter) in variants.iter().filter(|(name, _)| {
        [
            "all",
            "Lead",
            "PendingAi",
            "AiFailed",
            "Duplicate",
            "Rejected",
            "NotEvaluated",
            "radar rB + Lead",
            "3 sources",
            "search common 'cau giay'",
            "0 rows: rA + NotEvaluated, rA srcs",
        ]
        .contains(&name.as_str())
    }) {
        println!("\nEXPLAIN QUERY PLAN — {name}");
        for line in store.post_browse_explain(filter, deep, 31).unwrap() {
            println!("  {line}");
        }
    }
}
