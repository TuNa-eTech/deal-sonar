//! Raw post browser: filters, page rows and the post detail record.

use super::*;

/// Which posts the browser lists, by their computed [`PostBrowseStatus`].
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

impl PostStatusFilter {
    /// The single status this filter selects, `None` for [`PostStatusFilter::All`].
    pub fn status(self) -> Option<PostBrowseStatus> {
        match self {
            Self::All => None,
            Self::Lead => Some(PostBrowseStatus::Lead),
            Self::PendingAi => Some(PostBrowseStatus::PendingAi),
            Self::AiFailed => Some(PostBrowseStatus::AiFailed),
            Self::Duplicate => Some(PostBrowseStatus::Duplicate),
            Self::Rejected => Some(PostBrowseStatus::Rejected),
            Self::NotEvaluated => Some(PostBrowseStatus::NotEvaluated),
        }
    }
}

/// One status per post, first match wins:
/// `Lead` (a lead exists) > `PendingAi` (a live evaluation waits for AI) > `AiFailed` >
/// `Duplicate` (the post is a cluster copy, or a live evaluation rejected it as `duplicate`) >
/// `Rejected` (evaluated, none of the above) > `NotEvaluated` (no live evaluation at all).
///
/// Only live evaluations (`is_preview = 0`) count. A finished `match` evaluation without a lead
/// (not produced by the pipeline today) falls under `Rejected`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostBrowseStatus {
    Lead,
    PendingAi,
    AiFailed,
    Duplicate,
    Rejected,
    NotEvaluated,
}

impl PostBrowseStatus {
    /// Code produced by the status SQL expression.
    pub(crate) fn code(self) -> i64 {
        match self {
            Self::Lead => 1,
            Self::PendingAi => 2,
            Self::AiFailed => 3,
            Self::Duplicate => 4,
            Self::Rejected => 5,
            Self::NotEvaluated => 6,
        }
    }

    pub(crate) fn from_code(code: i64) -> Self {
        match code {
            1 => Self::Lead,
            2 => Self::PendingAi,
            3 => Self::AiFailed,
            4 => Self::Duplicate,
            5 => Self::Rejected,
            _ => Self::NotEvaluated,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::PendingAi => "pending_ai",
            Self::AiFailed => "ai_failed",
            Self::Duplicate => "duplicate",
            Self::Rejected => "rejected",
            Self::NotEvaluated => "not_evaluated",
        }
    }
}

/// Filter for [`crate::Store::post_browse`]. Purged posts (`text IS NULL`) are never listed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostBrowseFilter {
    /// Empty = every source.
    #[serde(default)]
    pub source_ids: Vec<String>,
    /// Inclusive lower bound on `captured_at` (ms).
    #[serde(default)]
    pub since: Option<i64>,
    /// Inclusive upper bound on `captured_at` (ms).
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default)]
    pub status: PostStatusFilter,
    /// When set, status and the per-row summary only consider this radar's live evaluations
    /// and leads.
    #[serde(default)]
    pub radar_id: Option<String>,
    /// Full-text search (`posts_fts`); a search without any word token is ignored.
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub truncated_only: bool,
}

/// One retained post in the browser, with its evaluation summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostBrowseRow {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub author_name: Option<String>,
    pub permalink: String,
    pub text: String,
    pub text_truncated: bool,
    pub created_at: Option<i64>,
    pub captured_at: i64,
    pub strategy: String,
    pub attachment_count: i64,
    pub is_cluster_head: bool,
    /// `dup_clusters.size`, 1 when the post is in no cluster.
    pub cluster_size: i64,
    /// Leads made from this post (scoped to `radar_id` when the filter sets it), sorted.
    pub lead_ids: Vec<String>,
    /// Distinct radars with a live evaluation of this post (0 or 1 when scoped to a radar).
    pub radars_evaluated: i64,
    /// Distinct `reject_reason`s of finished `no_match` live evaluations, sorted.
    pub reject_reasons: Vec<String>,
    pub status: PostBrowseStatus,
}

/// A live evaluation of a post, for the post detail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostEvaluationRecord {
    pub evaluation_id: String,
    pub radar_id: String,
    pub radar_name: String,
    pub radar_version_id: String,
    pub radar_version: i64,
    /// `pending_ai | done | ai_failed`
    pub state: String,
    pub decided_by: Option<String>,
    pub verdict: Option<String>,
    pub reject_reason: Option<String>,
    pub score: Option<f64>,
    pub reason: Option<String>,
    pub summary: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
    /// The lead this radar holds for the post, if any.
    pub lead_id: Option<String>,
    pub lead_status: Option<String>,
}

/// A lead made from a post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostLeadRecord {
    pub id: String,
    pub radar_id: String,
    pub radar_name: String,
    pub status: String,
    pub created_at: i64,
}

/// Another post in the same duplicate cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostClusterCopy {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub permalink: String,
    pub captured_at: i64,
    pub is_cluster_head: bool,
    /// The copy's text was purged.
    pub purged: bool,
}

/// A radar linked to the post's source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostWatchingRadar {
    pub id: String,
    pub name: String,
    pub status: String,
}

/// Everything the post detail shows. Returned for purged posts too (`post.post.text` is `None`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostDetailRecord {
    pub post: PostDetail,
    /// Status over every radar, same rules as the browser.
    pub status: PostBrowseStatus,
    pub cluster_size: i64,
    /// Live evaluations, by radar name then newest version first.
    pub evaluations: Vec<PostEvaluationRecord>,
    pub leads: Vec<PostLeadRecord>,
    /// Other posts of the same duplicate cluster, oldest capture first.
    pub cluster_copies: Vec<PostClusterCopy>,
    /// Radars currently linked to the post's source, by name.
    pub watching_radars: Vec<PostWatchingRadar>,
}
