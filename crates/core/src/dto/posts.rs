//! Raw post browser and post detail (`post_browse`, `post_detail`).

use super::*;

/// Most rows one browser page may return.
pub const POST_BROWSE_MAX_LIMIT: u32 = 100;
/// Rows per page when the query does not say.
pub const POST_BROWSE_DEFAULT_LIMIT: u32 = 30;
/// `PostBrowsePage::total_capped` stops counting here.
pub const POST_BROWSE_COUNT_CAP: u32 = 1000;

/// Status filter of the post browser; `all` lists every retained post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostStatusFilter {
    #[default]
    All,
    Lead,
    PendingAi,
    AiFailed,
    Duplicate,
    Rejected,
    NotEvaluated,
}

/// The one status a post shows, first match wins: `lead` > `pending_ai` > `ai_failed` >
/// `duplicate` (cluster copy or rejected as duplicate) > `rejected` > `not_evaluated`.
/// Only live evaluations count (never preview or comparison runs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostStatus {
    Lead,
    PendingAi,
    AiFailed,
    Duplicate,
    Rejected,
    NotEvaluated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationState {
    PendingAi,
    Done,
    AiFailed,
}

impl EvaluationState {
    pub fn from_db(s: &str) -> Self {
        match s {
            "pending_ai" => Self::PendingAi,
            "ai_failed" => Self::AiFailed,
            _ => Self::Done,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationVerdict {
    Match,
    NoMatch,
}

impl EvaluationVerdict {
    pub fn from_db(s: Option<&str>) -> Option<Self> {
        match s {
            Some("match") => Some(Self::Match),
            Some("no_match") => Some(Self::NoMatch),
            _ => None,
        }
    }
}

/// Keyset cursor of the browser: the `captured_at` and `id` of the last row shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostBrowseCursor {
    pub at: i64,
    pub id: String,
}

/// Every field is optional; `{}` lists the newest retained posts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostBrowseQuery {
    /// Groups to include; missing or empty = all groups.
    #[serde(default)]
    pub source_ids: Option<Vec<String>>,
    /// Inclusive lower bound on `captured_at` (ms).
    #[serde(default)]
    pub since: Option<i64>,
    /// Inclusive upper bound on `captured_at` (ms).
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default)]
    pub status: Option<PostStatusFilter>,
    /// Judge status (and the row summary) by this radar only.
    #[serde(default)]
    pub radar_id: Option<String>,
    /// Diacritic-insensitive full-text search; blank = no search.
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub truncated_only: Option<bool>,
    #[serde(default)]
    pub cursor: Option<PostBrowseCursor>,
    /// 1..=100, default 30.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostBrowseItem {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub author_name: String,
    pub permalink: String,
    pub text: String,
    pub text_truncated: bool,
    pub created_at: Option<i64>,
    pub captured_at: i64,
    pub strategy: String,
    pub attachment_count: u32,
    /// `false` when this post is a copy inside a duplicate cluster.
    pub is_cluster_head: bool,
    /// Posts in its duplicate cluster (1 = no duplicates).
    pub cluster_size: u32,
    /// Leads made from the post (only the filtered radar's when `radar_id` is set).
    pub lead_ids: Vec<String>,
    /// Radars with a live evaluation of the post (0 or 1 when `radar_id` is set).
    pub radars_evaluated: u32,
    /// Why finished evaluations rejected the post.
    pub reject_reasons: Vec<RejectReason>,
    pub status: PostStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostBrowsePage {
    pub items: Vec<PostBrowseItem>,
    pub next_cursor: Option<PostBrowseCursor>,
    /// Matching posts, counted up to `POST_BROWSE_COUNT_CAP` (1000).
    pub total_capped: u32,
    /// More than `total_capped` posts match (show "1.000+").
    pub total_is_capped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostEvaluationView {
    pub evaluation_id: String,
    pub radar_id: String,
    pub radar_name: String,
    pub radar_version_id: String,
    pub radar_version: i32,
    pub state: EvaluationState,
    /// `None` while the evaluation waits for AI or failed.
    pub decided_by: Option<DecidedBy>,
    pub verdict: Option<EvaluationVerdict>,
    pub reject_reason: Option<RejectReason>,
    pub score: Option<f64>,
    pub reason: Option<String>,
    pub summary: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
    /// The lead this radar holds for the post.
    pub lead_id: Option<String>,
    pub lead_status: Option<LeadStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostLeadRef {
    pub lead_id: String,
    pub radar_id: String,
    pub radar_name: String,
    pub status: LeadStatus,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostClusterCopyView {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub permalink: String,
    pub captured_at: i64,
    pub is_cluster_head: bool,
    pub purged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostWatchingRadar {
    pub id: String,
    pub name: String,
    pub status: RadarStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostDetailView {
    /// `text` is `None` and `purged_at` set when the post content was purged.
    pub post: Post,
    /// Status over every radar.
    pub status: PostStatus,
    pub cluster_size: u32,
    /// Live evaluations, by radar name then newest version first.
    pub evaluations: Vec<PostEvaluationView>,
    pub leads: Vec<PostLeadRef>,
    /// Other posts in the same duplicate cluster, oldest first (at most 200).
    pub cluster_copies: Vec<PostClusterCopyView>,
    /// Radars linked to the post's group now: explains why a post was (not) evaluated.
    pub watching_radars: Vec<PostWatchingRadar>,
}
