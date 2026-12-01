//! Jobs, outbox, channels, AI calls, and lifecycle records.

use super::*;

// ============================================================================
// Jobs, Outbox, Channels, AI Calls, Lifecycle
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub kind: String,
    pub dedup_key: Option<String>,
    pub payload: serde_json::Value,
    pub state: String,
    pub attempts: i64,
    pub run_at: i64,
    pub locked_at: Option<i64>,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelRecord {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub config: serde_json::Value,
    pub state: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnqueueOutboxInput {
    pub id: Option<String>,
    pub channel_id: String,
    pub lead_id: Option<String>,
    pub kind: String,
    pub payload: serde_json::Value,
    pub next_try_at: i64,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutboxRecord {
    pub id: String,
    pub channel_id: String,
    pub lead_id: Option<String>,
    pub kind: String,
    pub payload: serde_json::Value,
    pub state: String,
    pub attempts: i64,
    pub next_try_at: i64,
    pub sent_at: Option<i64>,
    pub remote_id: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordAiCallInput {
    pub id: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub task: String,
    pub radar_version_id: Option<String>,
    pub item_count: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub duration_ms: i64,
    pub status: String,
    pub error: Option<String>,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiCallRecord {
    pub id: String,
    pub provider: String,
    pub model: Option<String>,
    pub task: String,
    pub radar_version_id: Option<String>,
    pub item_count: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub duration_ms: i64,
    pub status: String,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyAiUsage {
    pub day_start_ms: i64,
    pub date: String,
    pub calls: i64,
    pub items: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: f64,
    pub evaluated_posts: i64,
    pub ai_escalated_posts: i64,
    pub ai_escalation_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiUsageReport {
    pub days: Vec<DailyAiUsage>,
    pub total_calls: i64,
    pub total_items: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_usd: f64,
    pub overall_ai_escalation_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PurgeReport {
    pub posts_purged: usize,
    pub evaluations_scrubbed: usize,
    pub crawl_runs_deleted: usize,
    pub ai_calls_deleted: usize,
    pub jobs_deleted: usize,
    pub outbox_deleted: usize,
    pub authors_deleted: usize,
}

/// Outcome of a manual "xoá nội dung" request (`purge_posts_content` / `purge_source_content`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualPurgeReport {
    /// Posts whose content was removed (tombstone kept).
    pub purged: usize,
    /// Posts kept because they became a lead.
    pub skipped_with_lead: usize,
    /// Posts kept because a live evaluation still waits for (or failed) AI.
    pub skipped_pending_ai: usize,
    /// Requested ids that do not exist or whose content was already removed.
    pub already_purged_or_missing: usize,
}

/// Raw post storage footprint (`04-data-model.md §5`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageStats {
    /// Posts that still store their text.
    pub retained_posts: i64,
    /// Tombstones: posts whose content was removed (only hashes/metadata kept).
    pub purged_posts: i64,
    /// Distinct posts referenced by at least one lead.
    pub posts_with_lead: i64,
    /// Capture time of the oldest post that still stores its text.
    pub oldest_retained_captured_at: Option<i64>,
    /// Size of the main database file (`page_count * page_size`, excludes the WAL).
    pub db_size_bytes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaMigrationRecord {
    pub version: i32,
    pub name: String,
    pub applied_at: i64,
}
