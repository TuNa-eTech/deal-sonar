//! Retention purge, purge preview, manual content purge and storage stats (`04-data-model.md §5`).
//!
//! Every purge path turns a post into a tombstone the same way ([`tombstone_posts_tx`]): content
//! columns are nulled, `purged_at` is set, and `content_hash` / `simhash` stay for dedup. Posts are
//! never hard-deleted: a deleted row would be re-ingested as new and cascade-delete its leads.

use std::collections::BTreeSet;

use rusqlite::{named_params, params, OptionalExtension, Transaction};

use crate::models::{ManualPurgeReport, PurgeReport, StorageStats};
use crate::{Store, StoreError};

const DAY_MS: i64 = 86_400_000;

/// `p` (a `posts` row) became a lead. Uses `leads_post`.
macro_rules! has_lead_sql {
    () => {
        "EXISTS (SELECT 1 FROM leads l WHERE l.post_id = p.id)"
    };
}

/// A live evaluation of `p` still needs its text: waiting for AI, or AI failed and is retried.
/// Uses the `evaluations (post_id, radar_version_id, is_preview)` unique index.
macro_rules! has_live_pending_ai_sql {
    () => {
        "EXISTS (SELECT 1 FROM evaluations e
                 WHERE e.post_id = p.id AND e.is_preview = 0
                   AND e.state IN ('pending_ai', 'ai_failed'))"
    };
}

/// Posts the daily retention purge removes, for `:cutoff` = now − retention days. Shared by
/// [`Store::purge_expired`] and [`Store::count_expired_posts`] so the preview matches the purge.
/// `text IS NOT NULL` lets the range use `posts_retained_captured`.
macro_rules! retention_eligible_sql {
    () => {
        concat!(
            "p.text IS NOT NULL AND p.purged_at IS NULL AND p.captured_at < :cutoff
             AND NOT ",
            has_lead_sql!(),
            " AND NOT ",
            has_live_pending_ai_sql!()
        )
    };
}

/// Retained post (text still stored) with its purge guards, for manual purges.
const MANUAL_CANDIDATE_COLUMNS: &str = concat!(
    "SELECT p.id, p.author_id, ",
    has_lead_sql!(),
    ", ",
    has_live_pending_ai_sql!(),
    " FROM posts p"
);

struct PurgeCandidate {
    id: String,
    author_id: Option<String>,
    has_lead: bool,
    pending_ai: bool,
}

fn map_candidate(row: &rusqlite::Row<'_>) -> rusqlite::Result<PurgeCandidate> {
    Ok(PurgeCandidate {
        id: row.get(0)?,
        author_id: row.get(1)?,
        has_lead: row.get(2)?,
        pending_ai: row.get(3)?,
    })
}

#[derive(Default)]
struct TombstoneCounts {
    posts: usize,
    evaluations: usize,
    authors: usize,
}

/// Tombstone `posts` (id, author_id) and clean what depended on their content:
/// - null `text`, `text_norm`, `text_fold`, `attachments`, `extracted_phones`, set `purged_at`
///   (`posts_fts_au` drops the FTS entry);
/// - scrub `summary` / `reason` / `fields` of every evaluation of those posts (rows kept);
/// - delete their authors once no post of theirs keeps content (`posts.author_id` is
///   `ON DELETE SET NULL`, which detaches the tombstones).
///
/// Callers must have checked the lead / pending-AI guards.
fn tombstone_posts_tx(
    tx: &Transaction<'_>,
    posts: &[(String, Option<String>)],
    now_ms: i64,
) -> Result<TombstoneCounts, StoreError> {
    let mut counts = TombstoneCounts::default();
    if posts.is_empty() {
        return Ok(counts);
    }
    let mut purge_post = tx.prepare(
        "UPDATE posts
         SET text = NULL,
             text_norm = NULL,
             text_fold = NULL,
             attachments = NULL,
             extracted_phones = NULL,
             purged_at = ?1
         WHERE id = ?2 AND text IS NOT NULL",
    )?;
    let mut scrub_evaluations = tx.prepare(
        "UPDATE evaluations
         SET summary = NULL,
             reason = NULL,
             fields = NULL
         WHERE post_id = ?1
           AND (summary IS NOT NULL OR reason IS NOT NULL OR fields IS NOT NULL)",
    )?;
    let mut authors = BTreeSet::new();
    for (post_id, author_id) in posts {
        if purge_post.execute(params![now_ms, post_id])? == 0 {
            continue;
        }
        counts.posts += 1;
        counts.evaluations += scrub_evaluations.execute(params![post_id])?;
        if let Some(author_id) = author_id {
            authors.insert(author_id.as_str());
        }
    }
    let mut delete_author = tx.prepare(
        "DELETE FROM authors
         WHERE id = ?1
           AND NOT EXISTS (
             SELECT 1 FROM posts p WHERE p.author_id = ?1 AND p.text IS NOT NULL
           )",
    )?;
    for author_id in authors {
        counts.authors += delete_author.execute(params![author_id])?;
    }
    Ok(counts)
}

/// Tombstone the candidates that pass the manual guards, counting the others.
fn manual_purge_tx(
    tx: &Transaction<'_>,
    candidates: Vec<PurgeCandidate>,
    now_ms: i64,
    report: &mut ManualPurgeReport,
) -> Result<(), StoreError> {
    let mut to_purge = Vec::with_capacity(candidates.len());
    for c in candidates {
        if c.has_lead {
            report.skipped_with_lead += 1;
        } else if c.pending_ai {
            report.skipped_pending_ai += 1;
        } else {
            to_purge.push((c.id, c.author_id));
        }
    }
    let counts = tombstone_posts_tx(tx, &to_purge, now_ms)?;
    report.purged += counts.posts;
    report.already_purged_or_missing += to_purge.len() - counts.posts;
    Ok(())
}

fn retention_cutoff(now_ms: i64, unmatched_retention_days: u32) -> i64 {
    now_ms.saturating_sub(i64::from(unmatched_retention_days) * DAY_MS)
}

impl Store {
    /// Daily retention cleanup (`04-data-model.md §5`):
    /// - Unmatched posts captured more than `unmatched_retention_days` ago become tombstones
    ///   (see [`tombstone_posts_tx`]), except posts with a lead and posts whose live evaluation
    ///   is still `pending_ai` / `ai_failed` (the AI must still read their text).
    /// - Evaluations of the posts purged in this run: scrub `summary`, `reason`, `fields`.
    /// - Authors of those posts left without any content-bearing post: delete rows.
    /// - `crawl_runs` & `ai_calls` older than 90 days: delete rows.
    /// - Completed `jobs` & sent/dropped `outbox` older than 14 days: delete rows.
    pub fn purge_expired(
        &self,
        now_ms: i64,
        unmatched_retention_days: u32,
    ) -> Result<PurgeReport, StoreError> {
        let post_cutoff = retention_cutoff(now_ms, unmatched_retention_days);
        let cutoff_90d = now_ms.saturating_sub(90 * DAY_MS);
        let cutoff_14d = now_ms.saturating_sub(14 * DAY_MS);

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let expired: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(concat!(
                "SELECT p.id, p.author_id FROM posts p WHERE ",
                retention_eligible_sql!()
            ))?;
            let rows = stmt.query_map(named_params! { ":cutoff": post_cutoff }, |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let purged = tombstone_posts_tx(&tx, &expired, now_ms)?;

        let crawl_runs_deleted = tx.execute(
            "DELETE FROM crawl_runs WHERE started_at < ?1",
            params![cutoff_90d],
        )?;

        tx.execute(
            "UPDATE evaluations
             SET ai_call_id = NULL
             WHERE ai_call_id IN (SELECT id FROM ai_calls WHERE created_at < ?1)",
            params![cutoff_90d],
        )?;

        let ai_calls_deleted = tx.execute(
            "DELETE FROM ai_calls WHERE created_at < ?1",
            params![cutoff_90d],
        )?;

        let jobs_deleted = tx.execute(
            "DELETE FROM jobs WHERE state IN ('done', 'failed') AND created_at < ?1",
            params![cutoff_14d],
        )?;

        let outbox_deleted = tx.execute(
            "DELETE FROM outbox
             WHERE state IN ('sent', 'dropped')
               AND COALESCE(sent_at, created_at) < ?1",
            params![cutoff_14d],
        )?;

        tx.commit()?;

        Ok(PurgeReport {
            posts_purged: purged.posts,
            evaluations_scrubbed: purged.evaluations,
            crawl_runs_deleted,
            ai_calls_deleted,
            jobs_deleted,
            outbox_deleted,
            authors_deleted: purged.authors,
        })
    }

    /// Number of posts [`Self::purge_expired`] would turn into tombstones for the same
    /// `(now_ms, unmatched_retention_days)`.
    pub fn count_expired_posts(
        &self,
        now_ms: i64,
        unmatched_retention_days: u32,
    ) -> Result<usize, StoreError> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row(
            concat!(
                "SELECT COUNT(*) FROM posts p WHERE ",
                retention_eligible_sql!()
            ),
            named_params! { ":cutoff": retention_cutoff(now_ms, unmatched_retention_days) },
            |r| r.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Manually remove the content of `post_ids` ("xoá nội dung"), in one transaction.
    ///
    /// Posts with a lead and posts with a live `pending_ai` / `ai_failed` evaluation are kept.
    /// Duplicate ids count once.
    pub fn purge_posts_content(
        &self,
        post_ids: &[String],
        now_ms: i64,
    ) -> Result<ManualPurgeReport, StoreError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let mut report = ManualPurgeReport::default();
        let mut candidates = Vec::new();
        {
            let mut stmt = tx.prepare(&format!(
                "{MANUAL_CANDIDATE_COLUMNS} WHERE p.id = ?1 AND p.text IS NOT NULL"
            ))?;
            let unique: BTreeSet<&str> = post_ids.iter().map(String::as_str).collect();
            for id in unique {
                match stmt.query_row(params![id], map_candidate).optional()? {
                    Some(c) => candidates.push(c),
                    None => report.already_purged_or_missing += 1,
                }
            }
        }
        manual_purge_tx(&tx, candidates, now_ms, &mut report)?;
        tx.commit()?;
        Ok(report)
    }

    /// Manually remove the content of every retained post of `source_id`, in one transaction,
    /// with the same guards as [`Self::purge_posts_content`].
    pub fn purge_source_content(
        &self,
        source_id: &str,
        now_ms: i64,
    ) -> Result<ManualPurgeReport, StoreError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let mut report = ManualPurgeReport::default();
        let candidates = {
            let mut stmt = tx.prepare(&format!(
                "{MANUAL_CANDIDATE_COLUMNS} WHERE p.source_id = ?1 AND p.text IS NOT NULL"
            ))?;
            let rows = stmt.query_map(params![source_id], map_candidate)?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        manual_purge_tx(&tx, candidates, now_ms, &mut report)?;
        tx.commit()?;
        Ok(report)
    }

    /// Raw post storage footprint. Counts come from indexes only (`posts_retained_captured`,
    /// `leads_post`, and the smallest `posts` index for the total).
    pub fn storage_stats(&self) -> Result<StorageStats, StoreError> {
        let conn = self.lock_conn()?;
        let (retained_posts, oldest_retained_captured_at): (i64, Option<i64>) = conn.query_row(
            "SELECT COUNT(*), MIN(captured_at) FROM posts WHERE text IS NOT NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let total_posts: i64 = conn.query_row("SELECT COUNT(*) FROM posts", [], |r| r.get(0))?;
        let posts_with_lead: i64 =
            conn.query_row("SELECT COUNT(DISTINCT post_id) FROM leads", [], |r| {
                r.get(0)
            })?;
        let page_count: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let page_size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok(StorageStats {
            retained_posts,
            purged_posts: total_posts - retained_posts,
            posts_with_lead,
            oldest_retained_captured_at,
            db_size_bytes: page_count.saturating_mul(page_size),
        })
    }
}
