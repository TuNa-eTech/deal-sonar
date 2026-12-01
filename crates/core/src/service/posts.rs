//! Post and rejected-evaluation commands.

use dealsonar_store::models::{
    PostBrowseFilter, PostBrowseRow, PostBrowseStatus as StorePostStatus, PostDetailRecord,
    PostStatusFilter as StorePostStatusFilter,
};

use crate::dto::{
    EvaluationState, EvaluationVerdict, PostBrowseCursor, PostBrowseItem, PostBrowsePage,
    PostBrowseQuery, PostClusterCopyView, PostDetailView, PostEvaluationView, PostLeadRef,
    PostStatus, PostStatusFilter, PostWatchingRadar, SourcePostCursor, SourcePostPage,
    POST_BROWSE_COUNT_CAP, POST_BROWSE_DEFAULT_LIMIT, POST_BROWSE_MAX_LIMIT,
};

use super::*;

impl CoreService {
    // ========================================================================
    // 5. Posts & Rejected Evaluations (`post_*`, `evaluation_list_rejected`)
    // ========================================================================

    pub fn post_get(&self, id: &str) -> CoreResult<Post> {
        let detail = self
            .rt
            .store
            .post_get(id)?
            .ok_or_else(|| CoreError::NotFound {
                entity: "post",
                id: id.to_string(),
            })?;
        Ok(post_detail_to_dto(&detail))
    }

    pub fn post_list_by_source(
        &self,
        source_id: &str,
        before: Option<&SourcePostCursor>,
    ) -> CoreResult<SourcePostPage> {
        const PAGE_SIZE: usize = 30;
        let before = before.map(|cursor| (cursor.at, cursor.id.as_str()));
        let mut rows = self
            .rt
            .store
            .post_list_by_source(source_id, before, PAGE_SIZE + 1)?;
        let has_more = rows.len() > PAGE_SIZE;
        rows.truncate(PAGE_SIZE);
        let next_cursor = rows
            .last()
            .filter(|_| has_more)
            .map(|row| SourcePostCursor {
                at: row.post.created_at.unwrap_or(row.post.captured_at),
                id: row.post.id.clone(),
            });
        Ok(SourcePostPage {
            items: rows.iter().map(post_detail_to_dto).collect(),
            next_cursor,
        })
    }

    /// Browse retained posts with filters, newest capture first, with a capped total.
    pub fn post_browse(&self, query: PostBrowseQuery) -> CoreResult<PostBrowsePage> {
        let limit = query.limit.unwrap_or(POST_BROWSE_DEFAULT_LIMIT);
        if !(1..=POST_BROWSE_MAX_LIMIT).contains(&limit) {
            return Err(CoreError::Validation(format!(
                "Số bài mỗi trang phải từ 1 đến {POST_BROWSE_MAX_LIMIT}."
            )));
        }
        if let (Some(since), Some(until)) = (query.since, query.until) {
            if since > until {
                return Err(CoreError::Validation(
                    "Khoảng thời gian không hợp lệ: thời điểm bắt đầu phải trước thời điểm kết thúc."
                        .into(),
                ));
            }
        }
        let radar_id = query
            .radar_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        if let Some(id) = radar_id {
            if self.rt.store.radar_get(id)?.is_none() {
                return Err(CoreError::NotFound {
                    entity: "radar",
                    id: id.to_string(),
                });
            }
        }
        let filter = PostBrowseFilter {
            source_ids: query
                .source_ids
                .unwrap_or_default()
                .into_iter()
                .filter(|id| !id.trim().is_empty())
                .collect(),
            since: query.since,
            until: query.until,
            status: status_filter_to_store(query.status.unwrap_or_default()),
            radar_id: radar_id.map(str::to_string),
            search: query.search,
            truncated_only: query.truncated_only.unwrap_or(false),
        };

        let page_size = limit as usize;
        let cursor = query.cursor.as_ref().map(|c| (c.at, c.id.as_str()));
        let mut rows = self.rt.store.post_browse(&filter, cursor, page_size + 1)?;
        let has_more = rows.len() > page_size;
        rows.truncate(page_size);
        let next_cursor = rows
            .last()
            .filter(|_| has_more)
            .map(|row| PostBrowseCursor {
                at: row.captured_at,
                id: row.id.clone(),
            });
        let total = self
            .rt
            .store
            .post_browse_count(&filter, POST_BROWSE_COUNT_CAP as usize)?;
        Ok(PostBrowsePage {
            items: rows.into_iter().map(browse_row_to_dto).collect(),
            next_cursor,
            total_capped: total.min(POST_BROWSE_COUNT_CAP as usize) as u32,
            total_is_capped: total > POST_BROWSE_COUNT_CAP as usize,
        })
    }

    /// A post (also when purged) with its live evaluations, leads, duplicate copies and the
    /// radars watching its group.
    pub fn post_detail(&self, id: &str) -> CoreResult<PostDetailView> {
        let detail = self
            .rt
            .store
            .post_detail(id)?
            .ok_or_else(|| CoreError::NotFound {
                entity: "post",
                id: id.to_string(),
            })?;
        Ok(post_detail_record_to_dto(detail))
    }

    pub fn post_search(
        &self,
        query: &str,
        source_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<Post>> {
        let items = self.rt.store.post_search(query, source_id, limit)?;
        Ok(items.iter().map(post_detail_to_dto).collect())
    }

    pub fn evaluation_list_rejected(
        &self,
        radar_id: &str,
        limit: usize,
    ) -> CoreResult<Vec<RejectedEvaluation>> {
        let items = self.rt.store.evaluation_list_rejected(radar_id, limit)?;
        let fb_map = self.rt.get_eval_feedback_labels()?;

        Ok(items
            .into_iter()
            .map(|it| {
                let marked_missed = fb_map
                    .get(&it.evaluation_id)
                    .is_some_and(|l| l == "missed")
                    .then_some(true);
                RejectedEvaluation {
                    evaluation_id: it.evaluation_id,
                    post_id: it.post_id,
                    radar_id: radar_id.to_string(),
                    radar_version_id: it.radar_version_id,
                    decided_by: DecidedBy::from_db(it.decided_by.as_deref()),
                    reject_reason: RejectReason::from_db(it.reject_reason.as_deref()),
                    score: it.score,
                    reason: it.reason,
                    source_name: it.source_name,
                    author_name: it.author_name.unwrap_or_else(|| "Ẩn danh".to_string()),
                    permalink: it.permalink,
                    post_text: it.post_text.unwrap_or_default(),
                    captured_at: it.created_at,
                    marked_missed,
                }
            })
            .collect())
    }
}

pub(super) fn post_detail_to_dto(detail: &dealsonar_store::models::PostDetail) -> Post {
    Post {
        id: detail.post.id.clone(),
        platform: detail.post.platform.clone(),
        external_id: detail.post.external_id.clone(),
        source_id: detail.post.source_id.clone(),
        source_name: detail.source_name.clone(),
        author_id: detail.post.author_id.clone(),
        author_name: detail
            .author_name
            .clone()
            .unwrap_or_else(|| "Ẩn danh".to_string()),
        permalink: detail.post.permalink.clone(),
        text: detail.post.text.clone(),
        text_truncated: detail.post.text_truncated,
        lang: detail.post.lang.clone(),
        created_at: detail.post.created_at,
        captured_at: detail.post.captured_at,
        strategy: detail.post.strategy.clone(),
        purged_at: detail.post.purged_at,
    }
}

fn status_filter_to_store(filter: PostStatusFilter) -> StorePostStatusFilter {
    match filter {
        PostStatusFilter::All => StorePostStatusFilter::All,
        PostStatusFilter::Lead => StorePostStatusFilter::Lead,
        PostStatusFilter::PendingAi => StorePostStatusFilter::PendingAi,
        PostStatusFilter::AiFailed => StorePostStatusFilter::AiFailed,
        PostStatusFilter::Duplicate => StorePostStatusFilter::Duplicate,
        PostStatusFilter::Rejected => StorePostStatusFilter::Rejected,
        PostStatusFilter::NotEvaluated => StorePostStatusFilter::NotEvaluated,
    }
}

fn status_from_store(status: StorePostStatus) -> PostStatus {
    match status {
        StorePostStatus::Lead => PostStatus::Lead,
        StorePostStatus::PendingAi => PostStatus::PendingAi,
        StorePostStatus::AiFailed => PostStatus::AiFailed,
        StorePostStatus::Duplicate => PostStatus::Duplicate,
        StorePostStatus::Rejected => PostStatus::Rejected,
        StorePostStatus::NotEvaluated => PostStatus::NotEvaluated,
    }
}

fn clamp_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

fn browse_row_to_dto(row: PostBrowseRow) -> PostBrowseItem {
    let mut reject_reasons: Vec<RejectReason> = Vec::with_capacity(row.reject_reasons.len());
    for reason in row
        .reject_reasons
        .iter()
        .map(|r| RejectReason::from_db(Some(r)))
    {
        if !reject_reasons.contains(&reason) {
            reject_reasons.push(reason);
        }
    }
    PostBrowseItem {
        id: row.id,
        source_id: row.source_id,
        source_name: row.source_name,
        author_name: row.author_name.unwrap_or_else(|| "Ẩn danh".to_string()),
        permalink: row.permalink,
        text: row.text,
        text_truncated: row.text_truncated,
        created_at: row.created_at,
        captured_at: row.captured_at,
        strategy: row.strategy,
        attachment_count: clamp_u32(row.attachment_count),
        is_cluster_head: row.is_cluster_head,
        cluster_size: clamp_u32(row.cluster_size),
        lead_ids: row.lead_ids,
        radars_evaluated: clamp_u32(row.radars_evaluated),
        reject_reasons,
        status: status_from_store(row.status),
    }
}

fn post_detail_record_to_dto(detail: PostDetailRecord) -> PostDetailView {
    PostDetailView {
        post: post_detail_to_dto(&detail.post),
        status: status_from_store(detail.status),
        cluster_size: clamp_u32(detail.cluster_size),
        evaluations: detail
            .evaluations
            .into_iter()
            .map(|e| PostEvaluationView {
                evaluation_id: e.evaluation_id,
                radar_id: e.radar_id,
                radar_name: e.radar_name,
                radar_version_id: e.radar_version_id,
                radar_version: i32::try_from(e.radar_version).unwrap_or(i32::MAX),
                state: EvaluationState::from_db(&e.state),
                decided_by: e.decided_by.as_deref().map(|d| DecidedBy::from_db(Some(d))),
                verdict: EvaluationVerdict::from_db(e.verdict.as_deref()),
                reject_reason: e
                    .reject_reason
                    .as_deref()
                    .map(|r| RejectReason::from_db(Some(r))),
                score: e.score,
                reason: e.reason,
                summary: e.summary,
                created_at: e.created_at,
                decided_at: e.decided_at,
                lead_id: e.lead_id,
                lead_status: e.lead_status.as_deref().map(LeadStatus::from_db),
            })
            .collect(),
        leads: detail
            .leads
            .into_iter()
            .map(|l| PostLeadRef {
                lead_id: l.id,
                radar_id: l.radar_id,
                radar_name: l.radar_name,
                status: LeadStatus::from_db(&l.status),
                created_at: l.created_at,
            })
            .collect(),
        cluster_copies: detail
            .cluster_copies
            .into_iter()
            .map(|c| PostClusterCopyView {
                id: c.id,
                source_id: c.source_id,
                source_name: c.source_name,
                permalink: c.permalink,
                captured_at: c.captured_at,
                is_cluster_head: c.is_cluster_head,
                purged: c.purged,
            })
            .collect(),
        watching_radars: detail
            .watching_radars
            .into_iter()
            .map(|r| PostWatchingRadar {
                id: r.id,
                name: r.name,
                status: RadarStatus::from_db(&r.status),
            })
            .collect(),
    }
}
