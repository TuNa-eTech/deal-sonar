//! Counts behind the end-of-day Telegram summary. Every window is `[since_ms, until_ms)` so the
//! caller picks the local day boundaries.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Store, StoreError};

/// What scanning read during a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyReadCounts {
    /// Distinct posts first captured in the window, preview scans excluded.
    pub new_posts: i64,
    /// Distinct groups with at least one finished scan (status `ok` or `empty`, not a preview) in
    /// the window, or with a counted new post. A quiet group still counts.
    pub groups_scanned: i64,
}

/// Leads created for one radar during a window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarLeadCount {
    pub radar_id: String,
    pub radar_name: String,
    pub count: i64,
}

impl Store {
    /// New posts and scanned groups for `[since_ms, until_ms)`.
    ///
    /// Posts do not record which crawl run captured them, so a post is treated as coming from a
    /// preview scan when it was captured during a preview run of its group and during no other run
    /// of that group. Preview runs read for a draft Radar, not for the user's daily feed.
    pub fn daily_read_counts(
        &self,
        since_ms: i64,
        until_ms: i64,
    ) -> Result<DailyReadCounts, StoreError> {
        let conn = self.lock_conn()?;
        let (new_posts, groups_scanned) = conn.query_row(
            "WITH counted AS (
               SELECT p.source_id AS source_id FROM posts p
               WHERE p.captured_at >= ?1 AND p.captured_at < ?2
                 AND NOT (
                   EXISTS (SELECT 1 FROM crawl_runs c
                           WHERE c.source_id = p.source_id AND c.reason = 'preview'
                             AND p.captured_at BETWEEN c.started_at
                                 AND COALESCE(c.ended_at, c.started_at))
                   AND NOT EXISTS (SELECT 1 FROM crawl_runs c
                           WHERE c.source_id = p.source_id AND c.reason != 'preview'
                             AND p.captured_at BETWEEN c.started_at
                                 AND COALESCE(c.ended_at, c.started_at))
                 )
             ),
             scanned AS (
               SELECT source_id FROM crawl_runs
               WHERE started_at >= ?1 AND started_at < ?2
                 AND reason != 'preview' AND status IN ('ok', 'empty')
               UNION
               SELECT source_id FROM counted
             )
             SELECT (SELECT COUNT(*) FROM counted), (SELECT COUNT(*) FROM scanned)",
            params![since_ms, until_ms],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(DailyReadCounts {
            new_posts,
            groups_scanned,
        })
    }

    /// Leads created in `[since_ms, until_ms)` grouped by radar, most leads first, then by name.
    pub fn daily_leads_by_radar(
        &self,
        since_ms: i64,
        until_ms: i64,
    ) -> Result<Vec<RadarLeadCount>, StoreError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT r.id, r.name, COUNT(*) AS n
             FROM leads l JOIN radars r ON r.id = l.radar_id
             WHERE l.created_at >= ?1 AND l.created_at < ?2
             GROUP BY r.id
             ORDER BY n DESC, r.name ASC, r.id ASC",
        )?;
        let rows = stmt
            .query_map(params![since_ms, until_ms], |r| {
                Ok(RadarLeadCount {
                    radar_id: r.get(0)?,
                    radar_name: r.get(1)?,
                    count: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Leads created in `[since_ms, until_ms)` that are still in status `new`.
    pub fn count_new_leads_between(&self, since_ms: i64, until_ms: i64) -> Result<i64, StoreError> {
        let conn = self.lock_conn()?;
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM leads
             WHERE status = 'new' AND created_at >= ?1 AND created_at < ?2",
            params![since_ms, until_ms],
            |r| r.get(0),
        )?)
    }
}
