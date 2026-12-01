use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{params, OptionalExtension, Row};

use crate::models::{
    new_ulid, AlsoSeenInEntry, CrawlRunInput, CrawlRunRecord, DiscoveredSourceInput,
    SourceListItem, SourceRecord, SourceWeekStats, UpsertSourcesResult,
};
use crate::{Store, StoreError};

pub(crate) fn map_source_row(row: &Row<'_>) -> rusqlite::Result<SourceRecord> {
    Ok(SourceRecord {
        id: row.get("id")?,
        platform: row.get("platform")?,
        kind: row.get("kind")?,
        external_id: row.get("external_id")?,
        name: row.get("name")?,
        url: row.get("url")?,
        privacy: row.get("privacy")?,
        member_count: row.get("member_count")?,
        profile_id: row.get("profile_id")?,
        followed: row.get::<_, i64>("followed")? != 0,
        priority: row.get("priority")?,
        state: row.get("state")?,
        last_crawl_at: row.get("last_crawl_at")?,
        avg_new_posts: row.get("avg_new_posts")?,
        created_at: row.get("created_at")?,
    })
}

impl Store {
    /// Upsert sources reported by `sources.discovered`, respecting optional `follow` flag
    /// (preserving existing `followed` when `follow` is `None`) and `profile_id`.
    pub fn upsert_discovered_sources(
        &self,
        sources: &[DiscoveredSourceInput],
        follow: Option<bool>,
        profile_id: Option<&str>,
        now_ms: i64,
    ) -> Result<UpsertSourcesResult, StoreError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        let mut inserted = 0usize;
        let mut updated = 0usize;
        let mut source_ids = Vec::with_capacity(sources.len());

        for item in sources {
            let existing: Option<(String, i64)> = tx
                .query_row(
                    "SELECT id, followed FROM sources WHERE platform = ?1 AND external_id = ?2",
                    params![item.platform, item.external_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((existing_id, existing_followed)) = existing {
                let next_followed = match follow {
                    Some(true) => 1i64,
                    Some(false) => 0i64,
                    None => existing_followed,
                };
                tx.execute(
                    "UPDATE sources
                     SET kind = ?1,
                         name = ?2,
                         url = ?3,
                         privacy = COALESCE(?4, privacy),
                         member_count = COALESCE(?5, member_count),
                         profile_id = COALESCE(?6, profile_id),
                         followed = ?7
                     WHERE id = ?8",
                    params![
                        item.kind,
                        item.name,
                        item.url,
                        item.privacy,
                        item.member_count,
                        profile_id,
                        next_followed,
                        existing_id,
                    ],
                )?;
                updated += 1;
                source_ids.push(existing_id);
            } else {
                let id = new_ulid();
                let followed_int = i64::from(follow.unwrap_or(false));
                tx.execute(
                    "INSERT INTO sources (
                       id, platform, kind, external_id, name, url, privacy, member_count,
                       profile_id, followed, priority, state, last_crawl_at, avg_new_posts, created_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 'ok', NULL, 0.0, ?11)",
                    params![
                        id,
                        item.platform,
                        item.kind,
                        item.external_id,
                        item.name,
                        item.url,
                        item.privacy,
                        item.member_count,
                        profile_id,
                        followed_int,
                        now_ms,
                    ],
                )?;
                inserted += 1;
                source_ids.push(id);
            }
        }

        tx.commit()?;
        Ok(UpsertSourcesResult {
            inserted,
            updated,
            source_ids,
        })
    }

    /// Fetch a source by its internal ULID.
    pub fn source_get(&self, source_id: &str) -> Result<Option<SourceRecord>, StoreError> {
        let conn = self.lock_conn()?;
        let rec = conn
            .query_row(
                "SELECT * FROM sources WHERE id = ?1",
                params![source_id],
                map_source_row,
            )
            .optional()?;
        Ok(rec)
    }

    /// Fetch a source by `(platform, external_id)`.
    pub fn get_source_by_external_id(
        &self,
        platform: &str,
        external_id: &str,
    ) -> Result<Option<SourceRecord>, StoreError> {
        let conn = self.lock_conn()?;
        let rec = conn
            .query_row(
                "SELECT * FROM sources WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                map_source_row,
            )
            .optional()?;
        Ok(rec)
    }

    /// List all discovered sources with stored post count (`text IS NOT NULL`) and 24h post rate.
    ///
    /// Both counts are per-source correlated subqueries answered from indexes only
    /// (`posts_retained_source` and `posts_source_time`), never a join over every post.
    pub fn source_list(&self, now_ms: i64) -> Result<Vec<SourceListItem>, StoreError> {
        let since_24h = now_ms.saturating_sub(86_400_000);
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT
               s.*,
               (SELECT COUNT(*) FROM posts p
                 WHERE p.source_id = s.id AND p.text IS NOT NULL) AS stored_post_count,
               (SELECT COUNT(*) FROM posts p
                 WHERE p.source_id = s.id AND p.captured_at >= ?1) AS posts_last_24h
             FROM sources s
             ORDER BY s.followed DESC, s.priority DESC, s.name ASC",
        )?;

        let items = stmt
            .query_map(params![since_24h], |row| {
                let source = map_source_row(row)?;
                let stored_post_count: i64 = row.get("stored_post_count")?;
                let posts_last_24h: i64 = row.get("posts_last_24h")?;
                Ok(SourceListItem {
                    source,
                    stored_post_count,
                    posts_last_24h,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(items)
    }

    /// Last-7-days activity per source id (sources with no activity still get an entry).
    ///
    /// Posts use `posts_source_time(source_id, captured_at)` per source. Leads have no source
    /// column, so they are read once for the whole window through `leads_radar_time`
    /// (radar, created_at) joined to their post, never once per source. A lead counts for its
    /// original post's source and for every source in its `also_seen_in` list (duplicates merged
    /// into it), once per source.
    ///
    /// Leads the user rejected do not count as value: a lead whose latest feedback is
    /// `irrelevant`, `peer`, `duplicate` or `spam` is skipped in `leads_7d` and `last_lead_at`.
    /// `wrong_fields` still counts (right need, only the extracted fields were wrong).
    pub fn source_week_stats(
        &self,
        now_ms: i64,
    ) -> Result<HashMap<String, SourceWeekStats>, StoreError> {
        let since_7d = now_ms.saturating_sub(7 * 86_400_000);
        let conn = self.lock_conn()?;
        let mut stats: HashMap<String, SourceWeekStats> = HashMap::new();

        {
            let mut stmt = conn.prepare(
                "SELECT s.id,
                   (SELECT COUNT(*) FROM posts p
                     WHERE p.source_id = s.id AND p.captured_at >= ?1),
                   (SELECT MIN(p.captured_at) FROM posts p WHERE p.source_id = s.id)
                 FROM sources s",
            )?;
            let rows = stmt.query_map(params![since_7d], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, posts_7d, first_post_at) = row?;
                stats.insert(
                    id,
                    SourceWeekStats {
                        posts_7d,
                        first_post_at,
                        ..Default::default()
                    },
                );
            }
        }

        // Evaluations whose latest answer rejects the lead. Feedback is a small table written by
        // hand, so it is read once instead of being looked up per lead (it has no evaluation index).
        let mut latest_label: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT evaluation_id, label FROM feedback
                 WHERE origin != 'preview' AND label != 'missed'
                 ORDER BY created_at ASC, id ASC",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (evaluation_id, label) = row?;
                latest_label.insert(evaluation_id, label);
            }
        }
        let rejected: HashSet<String> = latest_label
            .into_iter()
            .filter(|(_, label)| {
                matches!(label.as_str(), "irrelevant" | "peer" | "duplicate" | "spam")
            })
            .map(|(evaluation_id, _)| evaluation_id)
            .collect();

        // Newest kept lead per source over all time, by the lead's original post.
        {
            let mut stmt = conn.prepare(
                "SELECT p.source_id, l.evaluation_id, l.created_at
                 FROM leads l JOIN posts p ON p.id = l.post_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (source_id, evaluation_id, created_at) = row?;
                if rejected.contains(&evaluation_id) {
                    continue;
                }
                if let Some(entry) = stats.get_mut(&source_id) {
                    entry.last_lead_at = entry.last_lead_at.max(Some(created_at));
                }
            }
        }

        // Leads of the window, including duplicates merged into them.
        {
            let mut stmt = conn.prepare(
                "SELECT p.source_id, l.also_seen_in, l.created_at, l.evaluation_id
                 FROM radars r
                 JOIN leads l ON l.radar_id = r.id AND l.created_at >= ?1
                 JOIN posts p ON p.id = l.post_id",
            )?;
            let rows = stmt.query_map(params![since_7d], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                let (origin, also_raw, created_at, evaluation_id) = row?;
                if rejected.contains(&evaluation_id) {
                    continue;
                }
                let mut source_ids = BTreeSet::from([origin]);
                if let Some(raw) = also_raw {
                    if let Ok(entries) = serde_json::from_str::<Vec<AlsoSeenInEntry>>(&raw) {
                        source_ids.extend(entries.into_iter().map(|e| e.source_id));
                    }
                }
                for source_id in source_ids {
                    if let Some(entry) = stats.get_mut(&source_id) {
                        entry.leads_7d += 1;
                        entry.last_lead_at = entry.last_lead_at.max(Some(created_at));
                    }
                }
            }
        }

        Ok(stats)
    }

    /// Mark a source as followed (`followed = 1`).
    pub fn source_follow(&self, source_id: &str) -> Result<bool, StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE sources SET followed = 1 WHERE id = ?1",
            params![source_id],
        )?;
        Ok(changed > 0)
    }

    /// Mark a source as unfollowed (`followed = 0`).
    pub fn source_unfollow(&self, source_id: &str) -> Result<bool, StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE sources SET followed = 0 WHERE id = ?1",
            params![source_id],
        )?;
        Ok(changed > 0)
    }

    /// Set priority flag/level for a source (`0` = normal, `1` = priority).
    pub fn source_set_priority(&self, source_id: &str, priority: i32) -> Result<bool, StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE sources SET priority = ?1 WHERE id = ?2",
            params![priority, source_id],
        )?;
        Ok(changed > 0)
    }

    /// Update operational state of a source (`"ok" | "error" | "inaccessible"`).
    pub fn source_set_state(&self, source_id: &str, state: &str) -> Result<bool, StoreError> {
        if !matches!(state, "ok" | "error" | "inaccessible") {
            return Err(StoreError::InvalidArgument(format!(
                "invalid source state '{state}'"
            )));
        }
        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE sources SET state = ?1 WHERE id = ?2",
            params![state, source_id],
        )?;
        Ok(changed > 0)
    }

    /// Record a crawl run (`crawl.report`), updating `sources.last_crawl_at` and recalculating
    /// 24-hour `avg_new_posts`.
    pub fn record_crawl_run(&self, run: &CrawlRunInput) -> Result<CrawlRunRecord, StoreError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;

        tx.execute(
            "INSERT INTO crawl_runs (
               id, source_id, reason, status, started_at, ended_at,
               posts_seen, posts_new, page_loads, strategy, error, posts_dropped
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
               status = excluded.status,
               ended_at = excluded.ended_at,
               posts_seen = excluded.posts_seen,
               posts_new = excluded.posts_new,
               page_loads = excluded.page_loads,
               strategy = excluded.strategy,
               error = excluded.error,
               posts_dropped = excluded.posts_dropped",
            params![
                run.id,
                run.source_id,
                run.reason,
                run.status,
                run.started_at,
                run.ended_at,
                run.posts_seen,
                run.posts_new,
                run.page_loads,
                run.strategy,
                run.error,
                run.posts_dropped,
            ],
        )?;

        let ref_ts = run.ended_at.unwrap_or(run.started_at);
        let since_24h = ref_ts.saturating_sub(86_400_000);
        let avg_new_posts: f64 = tx.query_row(
            "SELECT COALESCE(AVG(CAST(posts_new AS REAL)), 0.0)
             FROM crawl_runs
             WHERE source_id = ?1 AND started_at >= ?2",
            params![run.source_id, since_24h],
            |r| r.get(0),
        )?;

        tx.execute(
            "UPDATE sources
             SET last_crawl_at = MAX(COALESCE(last_crawl_at, 0), ?1),
                 avg_new_posts = ?2
             WHERE id = ?3",
            params![ref_ts, avg_new_posts, run.source_id],
        )?;

        let source_name: Option<String> = tx
            .query_row(
                "SELECT name FROM sources WHERE id = ?1",
                params![run.source_id],
                |r| r.get(0),
            )
            .optional()?;

        tx.commit()?;

        Ok(CrawlRunRecord {
            id: run.id.clone(),
            source_id: run.source_id.clone(),
            source_name,
            reason: run.reason.clone(),
            status: run.status.clone(),
            started_at: run.started_at,
            ended_at: run.ended_at,
            posts_seen: run.posts_seen,
            posts_new: run.posts_new,
            page_loads: run.page_loads,
            strategy: run.strategy.clone(),
            error: run.error.clone(),
            posts_dropped: run.posts_dropped,
        })
    }

    /// List recent crawl runs ordered by `started_at DESC`, optionally filtered by `source_id`.
    pub fn crawl_run_list(
        &self,
        source_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CrawlRunRecord>, StoreError> {
        let limit = limit.clamp(1, 1000) as i64;
        let conn = self.lock_conn()?;
        let map_row = |row: &Row<'_>| -> rusqlite::Result<CrawlRunRecord> {
            Ok(CrawlRunRecord {
                id: row.get("id")?,
                source_id: row.get("source_id")?,
                source_name: row.get("source_name")?,
                reason: row.get("reason")?,
                status: row.get("status")?,
                started_at: row.get("started_at")?,
                ended_at: row.get("ended_at")?,
                posts_seen: row.get("posts_seen")?,
                posts_new: row.get("posts_new")?,
                page_loads: row.get("page_loads")?,
                strategy: row.get("strategy")?,
                error: row.get("error")?,
                posts_dropped: row.get("posts_dropped")?,
            })
        };

        if let Some(sid) = source_id {
            let mut stmt = conn.prepare(
                "SELECT cr.*, s.name AS source_name
                 FROM crawl_runs cr
                 LEFT JOIN sources s ON s.id = cr.source_id
                 WHERE cr.source_id = ?1
                 ORDER BY cr.started_at DESC
                 LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![sid, limit], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        } else {
            let mut stmt = conn.prepare(
                "SELECT cr.*, s.name AS source_name
                 FROM crawl_runs cr
                 LEFT JOIN sources s ON s.id = cr.source_id
                 ORDER BY cr.started_at DESC
                 LIMIT ?1",
            )?;
            let rows = stmt
                .query_map(params![limit], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        }
    }

    /// List followed sources that are currently operational (`followed = 1 AND state = 'ok'`).
    pub fn list_active_followed_sources(&self) -> Result<Vec<SourceRecord>, StoreError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT * FROM sources
             WHERE followed = 1 AND state = 'ok'
             ORDER BY priority DESC, name ASC",
        )?;
        let rows = stmt
            .query_map([], map_source_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// List operational sources referenced by at least one `active` radar (`03-desktop.md §3.2`).
    pub fn list_sources_for_active_radars(&self) -> Result<Vec<SourceRecord>, StoreError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT s.* FROM sources s
             WHERE s.state != 'inaccessible'
               AND EXISTS (
                 SELECT 1 FROM radar_sources rs
                 JOIN radars r ON r.id = rs.radar_id
                 WHERE rs.source_id = s.id AND r.status = 'active'
               )
             ORDER BY s.priority DESC, s.name ASC",
        )?;
        let rows = stmt
            .query_map([], map_source_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Count total followed sources (used to enforce plan limits: 10 Cá nhân / 50 Chuyên nghiệp).
    pub fn count_followed_sources(&self) -> Result<i64, StoreError> {
        let conn = self.lock_conn()?;
        let count = conn.query_row("SELECT COUNT(*) FROM sources WHERE followed = 1", [], |r| {
            r.get(0)
        })?;
        Ok(count)
    }
}
