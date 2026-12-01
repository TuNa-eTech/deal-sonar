//! Command input and output contracts (`ipc.ts` & `api.ts`).

use super::*;

// ============================================================================
// Command Input & Output Contracts (`ipc.ts` & `api.ts`)
// ============================================================================

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RadarNotifyPatch {
    pub channel_ids: Option<Vec<String>>,
    pub inherit_channels: Option<bool>,
    pub mode: Option<NotifyMode>,
    pub min_score: Option<f64>,
    #[serde(default, with = "double_option")]
    pub quiet_hours: Option<Option<QuietHours>>,
    #[serde(default, with = "double_option")]
    pub lead_ttl_hours: Option<Option<u32>>,
}

impl RadarNotifyPatch {
    pub fn apply_onto(&self, base: &RadarNotifyConfig) -> RadarNotifyConfig {
        RadarNotifyConfig {
            channel_ids: self
                .channel_ids
                .clone()
                .unwrap_or_else(|| base.channel_ids.clone()),
            inherit_channels: self.inherit_channels.or(base.inherit_channels),
            mode: self.mode.unwrap_or(base.mode),
            min_score: self.min_score.unwrap_or(base.min_score),
            quiet_hours: match &self.quiet_hours {
                Some(qh) => qh.clone(),
                None => base.quiet_hours.clone(),
            },
            lead_ttl_hours: match self.lead_ttl_hours {
                Some(ttl) => ttl.filter(|h| *h > 0),
                None => base.lead_ttl_hours,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRadarDraftInput {
    pub name: String,
    #[serde(default)]
    pub template_id: Option<String>,
    pub description: String,
    #[serde(default)]
    pub user_profession: Option<String>,
    #[serde(default)]
    pub language_hint: Option<String>,
    #[serde(default)]
    pub fields: Vec<FieldDef>,
    #[serde(default)]
    pub match_policy: MatchPolicy,
    #[serde(default)]
    pub source_ids: Vec<String>,
    #[serde(default)]
    pub notify: Option<RadarNotifyPatch>,
}

/// Copy of an existing radar that the user can review and edit before saving it as a variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadarVariantDraft {
    pub source_radar_id: String,
    pub source_radar_name: String,
    pub input: CreateRadarDraftInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRadarVariantInput {
    pub source_radar_id: String,
    pub input: CreateRadarDraftInput,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateRadarInput {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    #[serde(default, with = "double_option")]
    pub user_profession: Option<Option<String>>,
    pub fields: Option<Vec<FieldDef>>,
    pub match_policy: Option<MatchPolicy>,
    pub source_ids: Option<Vec<String>>,
    pub notify: Option<RadarNotifyPatch>,
    #[serde(default)]
    pub confirm_version_upgrade: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadarUpdateResult {
    pub detail: RadarDetail,
    pub created_new_version: bool,
    pub requires_confirmation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestFieldsInput {
    pub description: String,
    #[serde(default)]
    pub user_profession: Option<String>,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub language_hint: Option<String>,
    #[serde(default)]
    pub suggest_sources: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefilterHintDto {
    pub any: Vec<String>,
    pub none: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuggestFieldsResult {
    pub suggested_name: String,
    pub want_intent: WantIntent,
    pub fields: Vec<FieldDef>,
    pub hard_filters: Vec<HardFilter>,
    pub clarifying_questions: Vec<String>,
    pub prefilter_hint: Option<PrefilterHintDto>,
    #[serde(default)]
    pub suggested_source_ids: Vec<String>,
    /// Authors excluded by default for this brief; shown so the user can change it.
    #[serde(default)]
    pub exclude_roles: Vec<AuthorRole>,
    /// Interpretation choices (trade side, excluded audience, area...) the user can edit.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// The brief did not say which side of the trade to follow; `want_intent` stays `any`.
    #[serde(default)]
    pub side_ambiguous: bool,
    /// Inferred profession of the user in Vietnamese when not explicitly provided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_user_profession: Option<String>,
    /// Suggested lead expiry time in hours (`1..=720`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_lead_ttl_hours: Option<u32>,
    /// Suggested notification delivery mode (`"instant"` or `"digest"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_notify_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewItem {
    pub evaluation_id: String,
    pub post_id: String,
    pub verdict: String,
    pub score: f64,
    pub intent: PostIntent,
    pub author_role: AuthorRole,
    pub summary: String,
    pub reason: String,
    pub decided_by: DecidedBy,
    pub fields: BTreeMap<String, ExtractedField>,
    pub source_name: String,
    pub author_name: String,
    pub permalink: String,
    pub post_text: String,
    pub post_created_at: Option<i64>,
    pub feedback_label: Option<FeedbackLabel>,
    /// How the radar's filters judged this post: passed/failed branches and missing fields.
    /// `None` when the radar has no `hard_filters` or `condition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_trace: Option<dealsonar_rules::FilterTrace>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewWarningCode {
    ZeroMatches,
    TooBroad,
    MissingRequiredField,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewWarning {
    pub code: PreviewWarningCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_label: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewStatus {
    Crawling,
    Evaluating,
    Done,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewRunState {
    pub preview_id: String,
    pub radar_id: String,
    pub radar_version: i32,
    /// Sources used by this run, when known. Legacy rows do not track this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ids: Option<Vec<String>>,
    pub status: PreviewStatus,
    pub total_posts: usize,
    pub evaluated_posts: usize,
    #[serde(default)]
    pub failed_posts: usize,
    pub items: Vec<PreviewItem>,
    pub warnings: Vec<PreviewWarning>,
    pub error: Option<String>,
    /// Requested `post_ids` that were not previewed (unknown, purged, or over the cap).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_post_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewStartInput {
    pub radar_id: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, with = "double_option")]
    pub user_profession: Option<Option<String>>,
    #[serde(default)]
    pub fields: Option<Vec<FieldDef>>,
    #[serde(default)]
    pub match_policy: Option<MatchPolicy>,
    #[serde(default)]
    pub source_ids: Option<Vec<String>>,
    /// Preview exactly these stored posts (up to the preview cap) instead of the newest posts
    /// of `source_ids`. Posts whose content was purged are skipped.
    #[serde(default)]
    pub post_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackOrigin {
    App,
    Preview,
}

impl FeedbackOrigin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Preview => "preview",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeadFeedbackInput {
    pub evaluation_id: String,
    #[serde(default)]
    pub lead_id: Option<String>,
    #[serde(default)]
    pub post_id: Option<String>,
    #[serde(default)]
    pub radar_version_id: Option<String>,
    pub label: FeedbackLabel,
    #[serde(default)]
    pub corrected_fields: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    pub duplicate_of_lead_id: Option<String>,
    #[serde(default)]
    pub block_author: Option<bool>,
    pub origin: FeedbackOrigin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeadFeedbackResult {
    pub feedback_id: String,
    pub updated_lead: Option<Lead>,
    pub blocked_entry: Option<BlocklistEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Csv,
    Xlsx,
}

impl ExportFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeadExportInput {
    #[serde(default)]
    pub lead_ids: Option<Vec<String>>,
    pub query: LeadFilterQuery,
    pub format: ExportFormat,
    pub include_post_text: bool,
    #[serde(default)]
    pub dest_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadExportResult {
    pub path: String,
    pub format: ExportFormat,
    pub row_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramSetupStatus {
    pub bot_username: String,
    pub bot_link: String,
    pub waiting_for_start: bool,
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromeConnectOptions {
    #[serde(default)]
    pub extension_id: Option<String>,
    #[serde(default)]
    pub resume_crawl: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromeConnectResult {
    pub native_host_installed: bool,
    pub manifest_path: String,
    pub extension_connected: bool,
    pub facebook_session: FacebookSessionState,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCrawlNowResult {
    pub queued: bool,
    pub run_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadCrmPatch {
    #[serde(default, with = "double_option")]
    pub note: Option<Option<String>>,
    #[serde(default, with = "double_option")]
    pub tags: Option<Option<Vec<String>>>,
    #[serde(default, with = "double_option")]
    pub follow_up_at: Option<Option<i64>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactBlockResult {
    pub blocked_entries: Vec<BlocklistEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlocklistRemoveResult {
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesetCompileResult {
    pub job_id: String,
    pub ruleset: Option<Ruleset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramTestResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelRemoveResult {
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticBundleResult {
    pub path: String,
    pub size_bytes: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataBackupResult {
    pub path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataPurgeResult {
    pub posts_purged: usize,
    pub evaluations_cleaned: usize,
}

/// How many posts `data_purge` would remove now for `retention_days`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataPurgePreview {
    pub retention_days: u32,
    pub posts_to_purge: usize,
}

/// Outcome of a manual "xoá nội dung" (`post_purge_content` / `source_purge_content`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualPurgeResult {
    /// Posts whose content was removed (tombstone kept for dedup).
    pub purged: usize,
    /// Posts kept because they became a lead.
    pub skipped_with_lead: usize,
    /// Posts kept because a live evaluation still waits for (or failed) AI.
    pub skipped_pending_ai: usize,
    /// Ids that do not exist or whose content was already removed.
    pub already_purged_or_missing: usize,
}

/// Raw post storage footprint for the data settings screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataStorageStats {
    /// Posts that still store their text.
    pub retained_posts: i64,
    /// Tombstones: posts whose content was removed.
    pub purged_posts: i64,
    /// Distinct posts that became a lead (kept until the lead is deleted).
    pub posts_with_lead: i64,
    pub oldest_retained_captured_at: Option<i64>,
    /// Main database file size (excludes the WAL).
    pub db_size_bytes: i64,
    /// Effective retention setting.
    pub unmatched_retention_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataDeleteAllResult {
    pub deleted: bool,
}
