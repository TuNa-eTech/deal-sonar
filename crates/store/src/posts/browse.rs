//! Raw post browser (`post_browse`, `post_browse_count`) and the post detail.
//!
//! Every value is bound as a parameter; only placeholders (`?N`) are generated into the SQL.
//! The page is selected first (driven by the `captured_at DESC, id DESC` indexes), and the
//! per-row summary is computed for that page only.

use rusqlite::Connection;

use crate::models::{
    PostBrowseFilter, PostBrowseRow, PostBrowseStatus, PostClusterCopy, PostDetailRecord,
    PostEvaluationRecord, PostLeadRecord, PostStatusFilter, PostWatchingRadar,
};

use super::*;

/// Most cluster copies returned by `post_detail`.
const MAX_CLUSTER_COPIES: i64 = 200;

/// Bind `value` and return its placeholder.
fn bind(params: &mut Vec<SqlValue>, value: SqlValue) -> String {
    params.push(value);
    format!("?{}", params.len())
}

/// Restrict a `leads l` subquery to the scoped radar.
fn lead_scope(radar: Option<&str>) -> String {
    radar
        .map(|ph| format!(" AND l.radar_id = {ph}"))
        .unwrap_or_default()
}

/// Restrict an `evaluations e` subquery to the scoped radar's versions.
fn eval_scope(radar: Option<&str>) -> String {
    radar
        .map(|ph| {
            format!(
                " AND e.radar_version_id IN (SELECT rv.id FROM radar_versions rv WHERE rv.radar_id = {ph})"
            )
        })
        .unwrap_or_default()
}

/// The status code (see [`PostBrowseStatus::code`]) of post `p`, from its leads and live
/// evaluations (scoped to one radar when `radar` is a placeholder).
fn status_expr(radar: Option<&str>) -> String {
    let ls = lead_scope(radar);
    let es = eval_scope(radar);
    format!(
        "(CASE WHEN EXISTS (SELECT 1 FROM leads l WHERE l.post_id = p.id{ls}) THEN 1
          ELSE (SELECT CASE
                  WHEN MAX(e.state = 'pending_ai') = 1 THEN 2
                  WHEN MAX(e.state = 'ai_failed') = 1 THEN 3
                  WHEN p.is_cluster_head = 0 OR MAX(e.reject_reason = 'duplicate') = 1 THEN 4
                  WHEN COUNT(*) > 0 THEN 5
                  ELSE 6 END
                FROM evaluations e
                WHERE e.post_id = p.id AND e.is_preview = 0{es})
          END)"
    )
}

/// Below this many candidate evaluations, a radar-scoped `Rejected` page is driven from the
/// radar's evaluations instead of scanning posts newest-first (which, for a radar that has judged
/// few posts, would walk the whole table to fill or end a page).
const SCOPED_REJECTED_DRIVE_LIMIT: i64 = 20_000;

/// How the page reaches its rows; picked per request from cheap cardinality checks.
#[derive(Clone, Copy, Default)]
struct Plan {
    /// Restrict a radar-scoped `Rejected` filter to the radar's finished evaluations.
    rejected_from_evaluations: bool,
}

impl Plan {
    fn choose(conn: &Connection, filter: &PostBrowseFilter) -> Result<Self, StoreError> {
        let mut plan = Self::default();
        if let (PostStatusFilter::Rejected, Some(radar)) = (filter.status, &filter.radar_id) {
            // Index-only on `evaluations_version_time`; preview rows only make the bound looser.
            let few: i64 = conn.query_row(
                "SELECT COUNT(*) FROM (
                   SELECT 1 FROM evaluations e
                   WHERE e.radar_version_id IN (SELECT rv.id FROM radar_versions rv WHERE rv.radar_id = ?1)
                   LIMIT ?2)",
                params![radar, SCOPED_REJECTED_DRIVE_LIMIT + 1],
                |row| row.get(0),
            )?;
            plan.rejected_from_evaluations = few <= SCOPED_REJECTED_DRIVE_LIMIT;
        }
        Ok(plan)
    }
}

/// `WHERE` terms on `posts p` for `filter` (and the keyset `cursor`), plus the radar placeholder.
fn browse_conditions(
    filter: &PostBrowseFilter,
    cursor: Option<(i64, &str)>,
    plan: Plan,
    params: &mut Vec<SqlValue>,
) -> (Vec<String>, Option<String>) {
    let mut conds = vec!["p.text IS NOT NULL".to_string()];
    let radar = filter
        .radar_id
        .as_ref()
        .map(|id| bind(params, SqlValue::Text(id.clone())));

    if !filter.source_ids.is_empty() {
        let mut ids: Vec<&String> = filter.source_ids.iter().collect();
        ids.sort();
        ids.dedup();
        if let [only] = ids.as_slice() {
            let ph = bind(params, SqlValue::Text((*only).clone()));
            conds.push(format!("p.source_id = {ph}"));
        } else {
            let phs: Vec<String> = ids
                .into_iter()
                .map(|id| bind(params, SqlValue::Text(id.clone())))
                .collect();
            conds.push(format!("p.source_id IN ({})", phs.join(", ")));
        }
    }
    if let Some(since) = filter.since {
        let ph = bind(params, SqlValue::Integer(since));
        conds.push(format!("p.captured_at >= {ph}"));
    }
    if let Some(until) = filter.until {
        let ph = bind(params, SqlValue::Integer(until));
        conds.push(format!("p.captured_at <= {ph}"));
    }
    if filter.truncated_only {
        conds.push("p.text_truncated = 1".to_string());
    }
    if let Some(fts) = filter.search.as_deref().and_then(build_fts5_query) {
        let ph = bind(params, SqlValue::Text(fts));
        conds.push(format!(
            "p.rowid IN (SELECT f.rowid FROM posts_fts f WHERE posts_fts MATCH {ph})"
        ));
    }
    if let Some((at, id)) = cursor {
        let at_ph = bind(params, SqlValue::Integer(at));
        let id_ph = bind(params, SqlValue::Text(id.to_string()));
        conds.push(format!("(p.captured_at, p.id) < ({at_ph}, {id_ph})"));
    }

    let r = radar.as_deref();
    match filter.status {
        PostStatusFilter::All => {}
        // Exactly "a lead exists": drive from the (small) set of lead posts.
        PostStatusFilter::Lead => {
            let scope = r
                .map(|ph| format!(" WHERE l.radar_id = {ph}"))
                .unwrap_or_default();
            conds.push(format!("p.id IN (SELECT l.post_id FROM leads l{scope})"));
        }
        // Drive from the (small) set of unsettled evaluations, then apply the precedence.
        PostStatusFilter::PendingAi | PostStatusFilter::AiFailed => {
            let (state, code) = if filter.status == PostStatusFilter::PendingAi {
                ("pending_ai", PostBrowseStatus::PendingAi.code())
            } else {
                ("ai_failed", PostBrowseStatus::AiFailed.code())
            };
            let es = eval_scope(r);
            conds.push(format!(
                "p.id IN (SELECT e.post_id FROM evaluations e
                          WHERE e.state = '{state}' AND e.is_preview = 0{es})"
            ));
            conds.push(format!("{} = {code}", status_expr(r)));
        }
        // Exactly "no lead, no live evaluation, not a copy". The index-only evaluation probe goes
        // first so evaluated posts are skipped without reading their row.
        PostStatusFilter::NotEvaluated => {
            let ls = lead_scope(r);
            let es = eval_scope(r);
            conds.push(format!(
                "NOT EXISTS (SELECT 1 FROM evaluations e
                             WHERE e.post_id = p.id AND e.is_preview = 0{es})"
            ));
            conds.push(format!(
                "NOT EXISTS (SELECT 1 FROM leads l WHERE l.post_id = p.id{ls})"
            ));
            conds.push("p.is_cluster_head = 1".to_string());
        }
        PostStatusFilter::Duplicate | PostStatusFilter::Rejected => {
            if plan.rejected_from_evaluations {
                let es = eval_scope(r);
                conds.push(format!(
                    "p.id IN (SELECT e.post_id FROM evaluations e
                              WHERE e.is_preview = 0 AND e.state = 'done'{es})"
                ));
            }
            let code = filter.status.status().map(PostBrowseStatus::code);
            conds.push(format!("{} = {}", status_expr(r), code.unwrap_or_default()));
        }
    }
    (conds, radar)
}

/// SQL and parameters of one browse page.
fn browse_page_sql(
    filter: &PostBrowseFilter,
    cursor: Option<(i64, &str)>,
    plan: Plan,
    limit: usize,
) -> (String, Vec<SqlValue>) {
    let mut params = Vec::new();
    let (conds, radar) = browse_conditions(filter, cursor, plan, &mut params);
    let limit_ph = bind(&mut params, SqlValue::Integer(limit as i64));
    let r = radar.as_deref();
    let status = status_expr(r);
    let ls = lead_scope(r);
    let es = eval_scope(r);
    let sql = format!(
        "WITH page AS MATERIALIZED (
           SELECT p.rowid AS rid
           FROM posts p
           WHERE {conds}
           ORDER BY p.captured_at DESC, p.id DESC
           LIMIT {limit_ph}
         )
         SELECT
           {status} AS status_code,
           p.id, p.source_id, s.name AS source_name, a.name AS author_name, p.permalink,
           p.text, p.text_truncated, p.created_at, p.captured_at, p.strategy,
           COALESCE(json_array_length(p.attachments), 0) AS attachment_count,
           p.is_cluster_head,
           COALESCE(dc.size, 1) AS cluster_size,
           (SELECT json_group_array(l.id) FROM leads l WHERE l.post_id = p.id{ls}) AS lead_ids,
           (SELECT COUNT(DISTINCT rv2.radar_id)
              FROM evaluations e JOIN radar_versions rv2 ON rv2.id = e.radar_version_id
              WHERE e.post_id = p.id AND e.is_preview = 0{es}) AS radars_evaluated,
           (SELECT json_group_array(DISTINCT e.reject_reason)
              FROM evaluations e
              WHERE e.post_id = p.id AND e.is_preview = 0 AND e.state = 'done'
                AND e.verdict = 'no_match' AND e.reject_reason IS NOT NULL{es}) AS reject_reasons
         FROM page
         JOIN posts p ON p.rowid = page.rid
         JOIN sources s ON s.id = p.source_id
         LEFT JOIN authors a ON a.id = p.author_id
         LEFT JOIN dup_clusters dc ON dc.id = p.dup_cluster_id
         ORDER BY p.captured_at DESC, p.id DESC",
        conds = conds.join("\n             AND "),
    );
    (sql, params)
}

fn json_string_list(raw: Option<String>) -> Vec<String> {
    let mut items: Vec<String> = raw
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    items.sort();
    items.dedup();
    items
}

fn map_browse_row(row: &Row<'_>) -> rusqlite::Result<PostBrowseRow> {
    Ok(PostBrowseRow {
        status: PostBrowseStatus::from_code(row.get("status_code")?),
        id: row.get("id")?,
        source_id: row.get("source_id")?,
        source_name: row.get("source_name")?,
        author_name: row.get("author_name")?,
        permalink: row.get("permalink")?,
        text: row.get::<_, Option<String>>("text")?.unwrap_or_default(),
        text_truncated: row.get::<_, i64>("text_truncated")? != 0,
        created_at: row.get("created_at")?,
        captured_at: row.get("captured_at")?,
        strategy: row.get("strategy")?,
        attachment_count: row.get("attachment_count")?,
        is_cluster_head: row.get::<_, i64>("is_cluster_head")? != 0,
        cluster_size: row.get("cluster_size")?,
        lead_ids: json_string_list(row.get("lead_ids")?),
        radars_evaluated: row.get("radars_evaluated")?,
        reject_reasons: json_string_list(row.get("reject_reasons")?),
    })
}

impl Store {
    /// Browse retained posts (newest capture first) with filters and a computed status.
    ///
    /// `cursor` is the `(captured_at, id)` of the last row of the previous page.
    pub fn post_browse(
        &self,
        filter: &PostBrowseFilter,
        cursor: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<Vec<PostBrowseRow>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.lock_conn()?;
        let plan = Plan::choose(&conn, filter)?;
        let (sql, params) = browse_page_sql(filter, cursor, plan, limit.min(500));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(params), map_browse_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Count posts matching `filter`, stopping at `cap + 1` so callers can show "cap+".
    pub fn post_browse_count(
        &self,
        filter: &PostBrowseFilter,
        cap: usize,
    ) -> Result<usize, StoreError> {
        let conn = self.lock_conn()?;
        let plan = Plan::choose(&conn, filter)?;
        let mut params = Vec::new();
        let (conds, _) = browse_conditions(filter, None, plan, &mut params);
        let limit_ph = bind(&mut params, SqlValue::Integer(cap.saturating_add(1) as i64));
        // Same order as the page query so the planner walks the same index and stops early.
        let sql = format!(
            "SELECT COUNT(*) FROM (
               SELECT 1 FROM posts p WHERE {}
               ORDER BY p.captured_at DESC, p.id DESC
               LIMIT {limit_ph})",
            conds.join(" AND ")
        );
        let count: i64 = conn.query_row(&sql, params_from_iter(params), |row| row.get(0))?;
        Ok(count as usize)
    }

    /// `EXPLAIN QUERY PLAN` of the [`Store::post_browse`] page query, one indented line per step
    /// (for benchmarks and diagnostics).
    #[doc(hidden)]
    pub fn post_browse_explain(
        &self,
        filter: &PostBrowseFilter,
        cursor: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<Vec<String>, StoreError> {
        let conn = self.lock_conn()?;
        let plan = Plan::choose(&conn, filter)?;
        let (sql, params) = browse_page_sql(filter, cursor, plan, limit.max(1));
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
        let steps = stmt
            .query_map(params_from_iter(params), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut depth: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        let mut lines = Vec::with_capacity(steps.len());
        for (id, parent, detail) in steps {
            let d = depth.get(&parent).map_or(0, |d| d + 1);
            depth.insert(id, d);
            lines.push(format!("{}{detail}", "  ".repeat(d)));
        }
        Ok(lines)
    }

    /// The post (purged or not) with its live evaluations, leads, cluster copies and the radars
    /// watching its source.
    pub fn post_detail(&self, post_id: &str) -> Result<Option<PostDetailRecord>, StoreError> {
        let Some(post) = self.post_get(post_id)? else {
            return Ok(None);
        };
        let conn = self.lock_conn()?;

        let status_code: i64 = conn.query_row(
            &format!("SELECT {} FROM posts p WHERE p.id = ?1", status_expr(None)),
            params![post_id],
            |row| row.get(0),
        )?;

        let cluster_size: i64 = match post.post.dup_cluster_id.as_deref() {
            Some(cluster_id) => conn
                .query_row(
                    "SELECT size FROM dup_clusters WHERE id = ?1",
                    params![cluster_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(1),
            None => 1,
        };

        let evaluations = conn
            .prepare(
                "SELECT e.id, rv.radar_id, r.name AS radar_name, e.radar_version_id,
                        rv.version, e.state, e.decided_by, e.verdict, e.reject_reason, e.score,
                        e.reason, e.summary, e.created_at, e.decided_at,
                        l.id AS lead_id, l.status AS lead_status
                 FROM evaluations e
                 JOIN radar_versions rv ON rv.id = e.radar_version_id
                 JOIN radars r ON r.id = rv.radar_id
                 LEFT JOIN leads l ON l.radar_id = rv.radar_id AND l.post_id = e.post_id
                 WHERE e.post_id = ?1 AND e.is_preview = 0
                 ORDER BY r.name COLLATE NOCASE, r.id, rv.version DESC",
            )?
            .query_map(params![post_id], |row| {
                Ok(PostEvaluationRecord {
                    evaluation_id: row.get("id")?,
                    radar_id: row.get("radar_id")?,
                    radar_name: row.get("radar_name")?,
                    radar_version_id: row.get("radar_version_id")?,
                    radar_version: row.get("version")?,
                    state: row.get("state")?,
                    decided_by: row.get("decided_by")?,
                    verdict: row.get("verdict")?,
                    reject_reason: row.get("reject_reason")?,
                    score: row.get("score")?,
                    reason: row.get("reason")?,
                    summary: row.get("summary")?,
                    created_at: row.get("created_at")?,
                    decided_at: row.get("decided_at")?,
                    lead_id: row.get("lead_id")?,
                    lead_status: row.get("lead_status")?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let leads = conn
            .prepare(
                "SELECT l.id, l.radar_id, r.name AS radar_name, l.status, l.created_at
                 FROM leads l
                 JOIN radars r ON r.id = l.radar_id
                 WHERE l.post_id = ?1
                 ORDER BY l.created_at, l.id",
            )?
            .query_map(params![post_id], |row| {
                Ok(PostLeadRecord {
                    id: row.get("id")?,
                    radar_id: row.get("radar_id")?,
                    radar_name: row.get("radar_name")?,
                    status: row.get("status")?,
                    created_at: row.get("created_at")?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let cluster_copies = match post.post.dup_cluster_id.as_deref() {
            Some(cluster_id) => conn
                .prepare(
                    "SELECT p.id, p.source_id, s.name AS source_name, p.permalink, p.captured_at,
                            p.is_cluster_head, p.text IS NULL AS purged
                     FROM posts p
                     JOIN sources s ON s.id = p.source_id
                     WHERE p.dup_cluster_id = ?1 AND p.id <> ?2
                     ORDER BY p.captured_at, p.id
                     LIMIT ?3",
                )?
                .query_map(params![cluster_id, post_id, MAX_CLUSTER_COPIES], |row| {
                    Ok(PostClusterCopy {
                        id: row.get("id")?,
                        source_id: row.get("source_id")?,
                        source_name: row.get("source_name")?,
                        permalink: row.get("permalink")?,
                        captured_at: row.get("captured_at")?,
                        is_cluster_head: row.get::<_, i64>("is_cluster_head")? != 0,
                        purged: row.get::<_, i64>("purged")? != 0,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };

        let watching_radars = conn
            .prepare(
                "SELECT r.id, r.name, r.status
                 FROM radar_sources rs
                 JOIN radars r ON r.id = rs.radar_id
                 WHERE rs.source_id = ?1
                 ORDER BY r.name COLLATE NOCASE, r.id",
            )?
            .query_map(params![post.post.source_id], |row| {
                Ok(PostWatchingRadar {
                    id: row.get("id")?,
                    name: row.get("name")?,
                    status: row.get("status")?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Some(PostDetailRecord {
            post,
            status: PostBrowseStatus::from_code(status_code),
            cluster_size,
            evaluations,
            leads,
            cluster_copies,
            watching_radars,
        }))
    }
}
