//! Raw post storage benchmark (ignored by default).
//!
//! Builds an on-disk database through the real migrations, bulk-loads `DEALSONAR_PERF_POSTS`
//! posts (default 300 000) over 50 sources, then times the post/source read paths and the daily
//! purge, once without and once with the indexes added by migration 0005.
//!
//! ```text
//! cargo test -p dealsonar-store --test perf_posts --release -- --ignored --nocapture
//! ```

use std::path::Path;
use std::time::{Duration, Instant};

use dealsonar_store::Store;
use rusqlite::{params, Connection};

const DAY_MS: i64 = 86_400_000;
const SOURCES: usize = 50;
const OLD_AI_CALLS: usize = 200;
const NEW_INDEXES: &[&str] = &[
    "posts_retained_captured",
    "posts_retained_source",
    "leads_post",
    "evaluations_ai_call",
];

const OLD_SOURCE_LIST_SQL: &str = "SELECT
       s.*,
       COALESCE(SUM(CASE WHEN p.text IS NOT NULL THEN 1 ELSE 0 END), 0) AS stored_post_count,
       COALESCE(SUM(CASE WHEN p.captured_at >= ?1 THEN 1 ELSE 0 END), 0) AS posts_last_24h
     FROM sources s
     LEFT JOIN posts p ON p.source_id = s.id
     GROUP BY s.id
     ORDER BY s.followed DESC, s.priority DESC, s.name ASC";

/// Same SQL as `Store::source_list`.
const SOURCE_LIST_SQL: &str = "SELECT
       s.*,
       (SELECT COUNT(*) FROM posts p
         WHERE p.source_id = s.id AND p.text IS NOT NULL) AS stored_post_count,
       (SELECT COUNT(*) FROM posts p
         WHERE p.source_id = s.id AND p.captured_at >= ?1) AS posts_last_24h
     FROM sources s
     ORDER BY s.followed DESC, s.priority DESC, s.name ASC";

/// Same SQL as `Store::post_list_by_source`.
const POST_LIST_BY_SOURCE_SQL: &str = "SELECT p.*, s.name AS source_name, a.name AS author_name
     FROM posts p
     JOIN sources s ON s.id = p.source_id
     LEFT JOIN authors a ON a.id = p.author_id
     WHERE p.source_id = ?1 AND p.text IS NOT NULL
       AND (?2 IS NULL OR (COALESCE(p.created_at, p.captured_at), p.id) < (?2, ?3))
     ORDER BY COALESCE(p.created_at, p.captured_at) DESC, p.id DESC
     LIMIT ?4";

const WORDS: &[&str] = &[
    "cần",
    "thuê",
    "bán",
    "căn",
    "hộ",
    "chung",
    "cư",
    "nhà",
    "phố",
    "đất",
    "nền",
    "mặt",
    "tiền",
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
    "Long",
    "Biên",
    "Mỹ",
    "Đình",
    "Tây",
    "Hồ",
    "Hà",
    "Đông",
    "quận",
    "huyện",
    "phòng",
    "ngủ",
    "vệ",
    "sinh",
    "ban",
    "công",
    "full",
    "đồ",
    "nội",
    "thất",
    "giá",
    "triệu",
    "tỷ",
    "tháng",
    "chính",
    "chủ",
    "môi",
    "giới",
    "miễn",
    "trung",
    "gian",
    "liên",
    "hệ",
    "gấp",
    "rẻ",
    "đẹp",
    "mới",
    "cũ",
    "xe",
    "máy",
    "ô",
    "tô",
    "gửi",
    "chỗ",
    "để",
    "gần",
    "trường",
    "chợ",
    "bệnh",
    "viện",
    "siêu",
    "thị",
    "an",
    "ninh",
    "tốt",
    "yên",
    "tĩnh",
    "thoáng",
    "mát",
    "view",
    "hồ",
    "sông",
    "công",
    "viên",
    "sinh",
    "viên",
    "gia",
    "đình",
    "trẻ",
    "nhân",
    "viên",
    "văn",
    "phòng",
    "ở",
    "ghép",
    "nữ",
    "nam",
    "dọn",
    "vào",
    "ngay",
    "cọc",
    "hợp",
    "đồng",
    "năm",
    "dài",
    "hạn",
    "ngắn",
];

/// Deterministic xorshift64* so runs are comparable.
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

struct Dataset {
    now: i64,
    radar_ids: [String; 2],
}

fn build(db: &Path, backups: &Path, posts: usize) -> Dataset {
    // Real migrations, then a raw connection for a fast bulk load.
    drop(Store::open(db, backups).expect("migrate"));
    let mut conn = Connection::open(db).unwrap();
    conn.execute_batch("PRAGMA synchronous = OFF; PRAGMA foreign_keys = OFF;")
        .unwrap();
    let now = 1_794_384_000_000_i64;
    let span = 60 * DAY_MS;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let radar_ids = ["radar_a".to_string(), "radar_b".to_string()];
    let tx = conn.transaction().unwrap();
    {
        let mut src = tx
            .prepare(
                "INSERT INTO sources (id, external_id, name, url, followed, priority, created_at)
                 VALUES (?1, ?1, ?2, ?3, 1, ?4, ?5)",
            )
            .unwrap();
        for s in 0..SOURCES {
            src.execute(params![
                format!("src{s:02}"),
                format!("Nhóm {s:02}"),
                format!("https://www.facebook.com/groups/src{s:02}"),
                i64::from(s % 5 == 0),
                now - span
            ])
            .unwrap();
        }

        for (i, rid) in radar_ids.iter().enumerate() {
            tx.execute(
                "INSERT INTO radars (id, name, status, current_version, notify, created_at, updated_at)
                 VALUES (?1, ?1, 'active', 1, '{}', ?2, ?2)",
                params![rid, now - span],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO radar_versions (id, radar_id, version, description, fields, match_policy, created_at)
                 VALUES (?1, ?2, 1, 'Radar', '[]', '{}', ?3)",
                params![format!("{rid}_v1"), rid, now - span],
            )
            .unwrap();
            for s in 0..SOURCES {
                if i == 0 || s % 2 == 0 {
                    tx.execute(
                        "INSERT INTO radar_sources (radar_id, source_id) VALUES (?1, ?2)",
                        params![rid, format!("src{s:02}")],
                    )
                    .unwrap();
                }
            }
        }

        let ai_calls = posts / 100 + OLD_AI_CALLS;
        let mut ai = tx
            .prepare(
                "INSERT INTO ai_calls (id, provider, task, item_count, duration_ms, status, created_at)
                 VALUES (?1, 'mock', 'judge_extract', 20, 1000, 'ok', ?2)",
            )
            .unwrap();
        for c in 0..ai_calls {
            let created = if c < OLD_AI_CALLS {
                now - 100 * DAY_MS - c as i64 * 60_000
            } else {
                now - rng.below(span as u64) as i64
            };
            ai.execute(params![format!("ai{c:07}"), created]).unwrap();
        }

        let authors = posts / 5 + 1;
        let mut author = tx
            .prepare(
                "INSERT INTO authors (id, platform, external_id, name, first_seen_at, last_seen_at)
                 VALUES (?1, 'facebook', ?1, ?2, ?3, ?3)",
            )
            .unwrap();
        for a in 0..authors {
            author
                .execute(params![
                    format!("au{a:07}"),
                    format!("Người {a}"),
                    now - span
                ])
                .unwrap();
        }

        let mut post = tx
            .prepare(
                "INSERT INTO posts (
                   id, platform, external_id, source_id, author_id, permalink, text, text_norm,
                   text_fold, lang, content_hash, simhash, simhash_b0, simhash_b1, simhash_b2,
                   simhash_b3, created_at, captured_at, strategy, purged_at, first_run_id
                 ) VALUES (?1, 'facebook', ?1, ?2, ?3, ?4, ?5, ?5, ?5, 'vi', ?6, ?7, ?8, ?9, ?10,
                           ?11, ?12, ?13, 'network', ?14, ?15)",
            )
            .unwrap();
        let mut eval = tx
            .prepare(
                "INSERT INTO evaluations (
                   id, post_id, radar_version_id, state, decided_by, verdict, reject_reason,
                   score, summary, reason, ai_call_id, is_preview, created_at, decided_at
                 ) VALUES (?1, ?2, ?3, ?4, 'ai', ?5, ?6, 0.1, ?7, ?8, ?9, 0, ?10, ?10)",
            )
            .unwrap();
        let mut lead = tx
            .prepare(
                "INSERT INTO leads (
                   id, radar_id, radar_version_id, post_id, evaluation_id, score, summary, fields,
                   created_at, updated_at
                 ) VALUES (?1, 'radar_a', 'radar_a_v1', ?2, ?3, 0.9, 'Lead', '{}', ?4, ?4)",
            )
            .unwrap();

        for i in 0..posts {
            let id = format!("p{i:08}");
            let source = rng.below(SOURCES as u64) as usize;
            let captured = now - rng.below(span as u64) as i64;
            let created = (rng.below(10) != 0).then(|| captured - rng.below(3_600_000) as i64);
            let age_days = (now - captured) / DAY_MS;
            let is_lead = rng.below(100) == 0;
            // Older than 40 days and not a lead: already a tombstone (≈30% of posts).
            let purged = age_days >= 40 && !is_lead;
            let text = (!purged).then(|| {
                let n = 15 + rng.below(25) as usize;
                (0..n)
                    .map(|_| WORDS[rng.below(WORDS.len() as u64) as usize])
                    .collect::<Vec<_>>()
                    .join(" ")
            });
            let simhash = rng.next() as i64;
            post.execute(params![
                id,
                format!("src{source:02}"),
                format!("au{:07}", rng.below(authors as u64)),
                format!("https://www.facebook.com/groups/src{source:02}/posts/{i}"),
                text,
                format!("h{i:08}"),
                simhash,
                simhash & 0xFFFF,
                (simhash >> 16) & 0xFFFF,
                (simhash >> 32) & 0xFFFF,
                (simhash >> 48) & 0xFFFF,
                created,
                captured,
                purged.then_some(captured + 40 * DAY_MS),
                format!("run{}", i / 25),
            ])
            .unwrap();

            for (r, rid) in ["radar_a", "radar_b"].iter().enumerate() {
                if r == 1 && source % 2 != 0 {
                    continue;
                }
                let roll = rng.below(1000);
                let (state, verdict) = if is_lead && r == 0 {
                    ("done", Some("match"))
                } else if roll < 10 {
                    ("pending_ai", None)
                } else if roll < 13 {
                    ("ai_failed", None)
                } else {
                    ("done", Some("no_match"))
                };
                let eval_id = format!("e{r}{i:08}");
                let ai_call = (rng.below(3) == 0).then(|| {
                    if rng.below(50) == 0 {
                        format!("ai{:07}", rng.below(OLD_AI_CALLS as u64))
                    } else {
                        format!(
                            "ai{:07}",
                            OLD_AI_CALLS as u64 + rng.below((ai_calls - OLD_AI_CALLS) as u64)
                        )
                    }
                });
                let content = (!purged && verdict.is_some()).then_some("Không phải nhu cầu thuê");
                eval.execute(params![
                    eval_id,
                    id,
                    format!("{rid}_v1"),
                    state,
                    verdict,
                    (verdict == Some("no_match")).then_some("irrelevant"),
                    content,
                    content,
                    ai_call,
                    captured + 5_000,
                ])
                .unwrap();
                if is_lead && r == 0 {
                    lead.execute(params![format!("l{i:08}"), id, eval_id, captured + 5_000])
                        .unwrap();
                }
            }
        }
    }
    tx.commit().unwrap();
    Dataset { now, radar_ids }
}

fn time<T>(label: &str, runs: usize, mut f: impl FnMut() -> T) -> T {
    let mut samples = Vec::with_capacity(runs);
    let mut out = None;
    for _ in 0..runs {
        let started = Instant::now();
        out = Some(f());
        samples.push(started.elapsed());
    }
    let first = samples[0];
    samples.sort();
    let median = samples[samples.len() / 2];
    println!(
        "  {label:<44} first {:>9.2} ms   median {:>9.2} ms",
        ms(first),
        ms(median)
    );
    out.unwrap()
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn explain(conn: &Connection, label: &str, sql: &str, params: impl rusqlite::Params) {
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let rows: Vec<String> = stmt
        .query_map(params, |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    println!("  EXPLAIN {label}:");
    for row in rows {
        println!("    {row}");
    }
}

fn run(posts: usize, with_new_indexes: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("perf.db");
    let backups = tmp.path().join("backups");
    let started = Instant::now();
    let data = build(&db, &backups, posts);
    if !with_new_indexes {
        let conn = Connection::open(&db).unwrap();
        for index in NEW_INDEXES {
            conn.execute_batch(&format!("DROP INDEX {index}")).unwrap();
        }
    }
    println!(
        "\n== {posts} posts, {} migration 0005 indexes (load {:.1} s, db {:.0} MB) ==",
        if with_new_indexes { "WITH" } else { "WITHOUT" },
        started.elapsed().as_secs_f64(),
        std::fs::metadata(&db).unwrap().len() as f64 / 1e6
    );

    let store = Store::open(&db, &backups).unwrap();
    let probe = Connection::open(&db).unwrap();
    let since_24h = data.now - DAY_MS;
    let counts: (i64, i64, i64, i64) = probe
        .query_row(
            "SELECT (SELECT COUNT(*) FROM posts), (SELECT COUNT(*) FROM posts WHERE text IS NULL),
                    (SELECT COUNT(*) FROM evaluations), (SELECT COUNT(*) FROM leads)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    println!(
        "  rows: posts {} (tombstones {}), evaluations {}, leads {}",
        counts.0, counts.1, counts.2, counts.3
    );

    explain(&probe, "source_list", SOURCE_LIST_SQL, params![since_24h]);
    explain(
        &probe,
        "post_list_by_source (first page)",
        POST_LIST_BY_SOURCE_SQL,
        params!["src07", Option::<i64>::None, Option::<String>::None, 31_i64],
    );

    time("source_list (old LEFT JOIN + SUM query)", 5, || {
        let mut stmt = probe.prepare_cached(OLD_SOURCE_LIST_SQL).unwrap();
        let n = stmt
            .query_map(params![since_24h], |_| Ok(()))
            .unwrap()
            .count();
        assert_eq!(n, SOURCES);
    });
    let sources = time("source_list", 5, || store.source_list(data.now).unwrap());
    assert_eq!(sources.len(), SOURCES);

    let first = time("post_list_by_source first page", 5, || {
        store.post_list_by_source("src07", None, 31).unwrap()
    });
    assert_eq!(first.len(), 31);
    let retained_in_source = sources
        .iter()
        .find(|s| s.source.id == "src07")
        .unwrap()
        .stored_post_count;
    let (deep_at, deep_id): (i64, String) = probe
        .query_row(
            "SELECT COALESCE(created_at, captured_at), id FROM posts
             WHERE source_id = 'src07' AND text IS NOT NULL
             ORDER BY 1 DESC, id DESC LIMIT 1 OFFSET ?1",
            params![retained_in_source * 4 / 5],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    time("post_list_by_source deep cursor (80%)", 5, || {
        store
            .post_list_by_source("src07", Some((deep_at, deep_id.as_str())), 31)
            .unwrap()
    });
    time("post_search 'cau giay'", 5, || {
        store.post_search("cau giay", None, 50).unwrap()
    });
    time("post_search 'ghep nu' in one source", 5, || {
        store.post_search("ghep nu", Some("src07"), 50).unwrap()
    });
    time("evaluation_list_rejected radar_a", 5, || {
        store
            .evaluation_list_rejected(&data.radar_ids[0], 100)
            .unwrap()
    });
    time("storage_stats", 5, || store.storage_stats().unwrap());
    let to_purge = time("count_expired_posts (30 days)", 3, || {
        store.count_expired_posts(data.now, 30).unwrap()
    });
    let report = time("purge_expired (30 days)", 1, || {
        store.purge_expired(data.now, 30).unwrap()
    });
    assert_eq!(report.posts_purged, to_purge);
    println!(
        "  purge: {} posts, {} evaluations scrubbed, {} authors deleted, {} ai_calls deleted",
        report.posts_purged,
        report.evaluations_scrubbed,
        report.authors_deleted,
        report.ai_calls_deleted
    );
    time("purge_expired again (nothing to do)", 1, || {
        store.purge_expired(data.now + 1, 30).unwrap()
    });
}

#[test]
#[ignore = "benchmark: cargo test -p dealsonar-store --test perf_posts --release -- --ignored --nocapture"]
fn perf_posts() {
    let posts = std::env::var("DEALSONAR_PERF_POSTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300_000);
    run(posts, false);
    run(posts, true);
}
