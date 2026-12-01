//! Health, crawl runs, AI usage, rulesets, settings, license, and channels.

use super::*;

// ============================================================================
// Health, Crawl Runs, AI Usage, Rulesets, Settings, License, Channels
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FacebookSessionState {
    Ok,
    LoggedOut,
    Checkpoint,
    RateLimited,
}

impl Default for FacebookSessionState {
    fn default() -> Self {
        Self::Ok
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderId {
    ClaudeCli,
    CodexCli,
    AgyCli,
}

impl AiProviderId {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ClaudeCli => "claude_cli",
            Self::CodexCli => "codex_cli",
            Self::AgyCli => "agy_cli",
        }
    }

    pub fn binary_name(&self) -> &'static str {
        match self {
            Self::ClaudeCli => "claude",
            Self::CodexCli => "codex",
            Self::AgyCli => "agy",
        }
    }

    pub fn install_hint(&self) -> &'static str {
        match self {
            Self::ClaudeCli => "npm install -g @anthropic-ai/claude-code",
            Self::CodexCli => "npm install -g @openai/codex",
            Self::AgyCli => "Cài đặt Google Antigravity IDE / CLI (agy)",
        }
    }

    pub fn login_command(&self) -> &'static str {
        match self {
            Self::ClaudeCli => "claude login",
            Self::CodexCli => "codex login",
            Self::AgyCli => "agy auth login",
        }
    }

    pub fn to_bridge_id(&self) -> dealsonar_ai_bridge::ProviderId {
        match self {
            Self::ClaudeCli => dealsonar_ai_bridge::ProviderId::ClaudeCli,
            Self::CodexCli => dealsonar_ai_bridge::ProviderId::CodexCli,
            Self::AgyCli => dealsonar_ai_bridge::ProviderId::AgyCli,
        }
    }

    pub fn from_bridge_id(id: dealsonar_ai_bridge::ProviderId) -> Option<Self> {
        match id {
            dealsonar_ai_bridge::ProviderId::ClaudeCli => Some(Self::ClaudeCli),
            dealsonar_ai_bridge::ProviderId::CodexCli => Some(Self::CodexCli),
            dealsonar_ai_bridge::ProviderId::AgyCli => Some(Self::AgyCli),
            dealsonar_ai_bridge::ProviderId::Mock => Some(Self::ClaudeCli),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiHealthState {
    Ok,
    NotConfigured,
    Error,
    RateLimited,
    DailyCapReached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrawlPauseReason {
    Manual,
    CheckpointAwaitingResume,
    RateLimited,
    LoggedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelegramHealthState {
    Ok,
    NotConfigured,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloodRadarInfo {
    pub radar_id: String,
    pub radar_name: String,
    pub leads_last_hour: usize,
}

/// Why the extension and the Desktop app cannot be expected to work together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionCompatState {
    /// The extension is older than the oldest release this Desktop supports.
    ExtensionOutdated,
    /// The extension spoke a different wire protocol and was rejected; one side is out of date.
    ProtocolMismatch,
}

/// Guidance shown to the user when Chrome and Desktop were updated out of step. Pairing data and
/// all Desktop data are untouched; the fix is always to update or re-check one side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionCompat {
    pub state: ExtensionCompatState,
    pub extension_version: Option<String>,
    pub desktop_version: String,
    pub min_extension_version: String,
    pub message: String,
    pub action: String,
}

impl ExtensionCompat {
    pub fn outdated_extension(extension_version: &str) -> Self {
        let min = dealsonar_protocol::compat::MIN_EXTENSION_VERSION;
        Self {
            state: ExtensionCompatState::ExtensionOutdated,
            extension_version: Some(extension_version.to_string()),
            desktop_version: crate::DESKTOP_VERSION.to_string(),
            min_extension_version: min.to_string(),
            message: format!(
                "Tiện ích Chrome (v{extension_version}) cũ hơn mức ứng dụng cần (từ v{min}), nên một số tính năng có thể không chạy đúng."
            ),
            action: "Mở chrome://extensions và bấm Cập nhật (hoặc cài lại tiện ích từ liên kết cài đặt), rồi quay lại đây bấm Kiểm tra lại. Radar, tin và cài đặt trên máy được giữ nguyên.".to_string(),
        }
    }

    pub fn protocol_mismatch(detail: &str) -> Self {
        Self {
            state: ExtensionCompatState::ProtocolMismatch,
            extension_version: None,
            desktop_version: crate::DESKTOP_VERSION.to_string(),
            min_extension_version: dealsonar_protocol::compat::MIN_EXTENSION_VERSION.to_string(),
            message: format!(
                "Tiện ích Chrome và ứng dụng DealSonar không khớp phiên bản giao thức ({detail}). Thường do chỉ một bên vừa được cập nhật."
            ),
            action: "Cập nhật cả hai lên cùng bản phát hành: tải bộ cài mới cho ứng dụng và cập nhật tiện ích ở chrome://extensions, rồi bấm Kiểm tra lại. Radar, tin và cài đặt trên máy được giữ nguyên; không cần ghép nối lại từ đầu.".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthStatus {
    pub automatic_scanning: Option<bool>,
    pub next_crawl_at: Option<i64>,
    pub last_crawl_at: Option<i64>,
    pub runtime_checked_at: Option<i64>,
    pub extension_connected: bool,
    pub extension_version: Option<String>,
    /// Present only when the extension and Desktop versions need the user's attention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension_compat: Option<ExtensionCompat>,
    pub facebook_session: FacebookSessionState,
    pub crawl_paused: bool,
    pub crawl_pause_reason: Option<CrawlPauseReason>,
    pub page_loads_last_hour: i64,
    pub page_loads_today: i64,
    pub ai_state: AiHealthState,
    pub ai_provider: Option<AiProviderId>,
    pub ai_error: Option<String>,
    pub ai_rate_limit_reset_at: Option<i64>,
    pub pending_ai_posts: usize,
    pub telegram_state: TelegramHealthState,
    pub telegram_channel_count: usize,
    pub outbox_pending: usize,
    pub outbox_failed: usize,
    pub flood_radars: Vec<FloodRadarInfo>,
    /// The latest stretch inside active hours when the machine or DealSonar was off, until the
    /// user closes it. `None` when nothing was missed or the notice was dismissed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absence: Option<AbsenceNotice>,
    pub checked_at: i64,
}

/// Why DealSonar stopped scanning for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbsenceKind {
    /// The app was not running: the last "still alive" mark was old at startup.
    AppClosed,
    /// The app kept running but its clock jumped: the computer slept.
    Sleep,
}

/// Progress of the catch-up scan that follows an absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbsenceCatchup {
    Scanning,
    Done,
}

/// A missed stretch (`from`..`to`, Unix ms) and how far the catch-up scan has got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbsenceNotice {
    pub id: String,
    pub kind: AbsenceKind,
    pub from: i64,
    pub to: i64,
    /// Milliseconds of the stretch that fell inside active hours (the part that was really missed).
    pub active_ms: i64,
    pub catchup: AbsenceCatchup,
    pub groups_scanned: usize,
    pub groups_total: usize,
}

/// Facts about the path from install to the first real lead, for the first-run guide and the
/// "why no news?" explanation. Install time is the first app launch, not Radar creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstNewsStatus {
    pub installed_at: i64,
    /// True when the database already had data and `installed_at` is the earliest timestamp found.
    pub installed_at_estimated: bool,
    /// First time any Radar was switched on; `None` until then.
    pub first_radar_activated_at: Option<i64>,
    #[serde(flatten)]
    pub facts: dealsonar_store::JourneySnapshot,
    pub checked_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlRun {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub reason: String,
    pub status: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub posts_seen: i64,
    pub posts_new: i64,
    pub page_loads: i64,
    pub strategy: Option<String>,
    pub error: Option<String>,
    /// Posts the extension reported as dropped for this run (never reached the desktop).
    #[serde(default)]
    pub posts_dropped: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiDailyUsageRow {
    pub date: String,
    pub calls: i64,
    pub items: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: Option<f64>,
    pub ai_escalation_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiUsageStats {
    pub today_items: i64,
    pub daily_cap: u32,
    pub total_calls: i64,
    pub total_items: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_usd: f64,
    pub avg_ai_escalation_pct: f64,
    pub daily: Vec<AiDailyUsageRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunnelStats {
    pub days: u32,
    pub posts_captured: i64,
    pub dedup_dropped: i64,
    pub prefilter_dropped: i64,
    pub rule_decided: i64,
    pub rule_matched: i64,
    pub ai_decided: i64,
    pub ai_matched: i64,
    pub leads_created: i64,
    pub leads_notified: i64,
    pub leads_weak: i64,
    pub false_positives: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RulesetExtractorRule {
    pub field: String,
    pub extractor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dict: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefixes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multipliers: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast: Option<dealsonar_rules::RegexCast>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesetClassifyRule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kw_any: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kw_none: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<dealsonar_rules::Condition>,
    pub verdict: String,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<BTreeMap<String, Value>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesetPrefilter {
    #[serde(default)]
    pub any: Vec<String>,
    #[serde(default)]
    pub none: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_len: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesetThresholds {
    pub accept: f64,
    pub reject: f64,
}

impl Default for RulesetThresholds {
    fn default() -> Self {
        Self {
            accept: 0.9,
            reject: 0.9,
        }
    }
}

pub(super) fn default_dsl_one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesetBody {
    #[serde(default = "default_dsl_one")]
    pub dsl: u32,
    #[serde(default)]
    pub prefilter: RulesetPrefilter,
    #[serde(default)]
    pub classify: Vec<RulesetClassifyRule>,
    #[serde(default)]
    pub extract: Vec<RulesetExtractorRule>,
    #[serde(default)]
    pub thresholds: RulesetThresholds,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulesetMetrics {
    pub rule_handled_pct: f64,
    pub ai_handled_pct: f64,
    pub accept_precision: f64,
    pub false_negative_rate: f64,
    pub sample_size: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ruleset {
    pub id: String,
    pub radar_version_id: String,
    pub revision: i32,
    pub state: String,
    pub origin: String,
    pub body: RulesetBody,
    pub metrics: Option<RulesetMetrics>,
    pub created_at: i64,
    pub activated_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTierMap {
    pub fast: String,
    pub smart: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlPolicySettings {
    pub group_interval_minutes: u32,
    pub priority_interval_minutes: u32,
    pub hourly_page_load_budget: u32,
    pub daily_page_load_budget: u32,
    pub active_hours: QuietHours,
    pub max_scroll_steps: u32,
    pub max_posts_per_visit: u32,
    pub only_when_idle: bool,
}

impl Default for CrawlPolicySettings {
    fn default() -> Self {
        Self {
            group_interval_minutes: 15,
            priority_interval_minutes: 5,
            hourly_page_load_budget: 60,
            daily_page_load_budget: 600,
            active_hours: QuietHours {
                from: "07:00".to_string(),
                to: "23:00".to_string(),
            },
            max_scroll_steps: 3,
            max_posts_per_visit: 25,
            only_when_idle: false,
        }
    }
}

/// Default days an unmatched post keeps its text (`04-data-model.md §5`).
pub const DEFAULT_UNMATCHED_RETENTION_DAYS: u32 = 30;
/// Smallest and largest `unmatched_retention_days` the user can choose.
pub const UNMATCHED_RETENTION_DAYS_RANGE: std::ops::RangeInclusive<u32> = 7..=90;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub privacy_consent_accepted: bool,
    pub onboarding_completed: bool,
    pub launch_at_login: bool,
    pub ai_provider: Option<AiProviderId>,
    pub model_tiers: BTreeMap<AiProviderId, ModelTierMap>,
    pub daily_ai_post_cap: u32,
    pub default_notify_mode: NotifyMode,
    pub digest_interval_minutes: u32,
    pub quiet_hours_enabled: bool,
    pub quiet_hours: QuietHours,
    pub os_notifications_enabled: bool,
    pub crawl_policy: CrawlPolicySettings,
    pub unmatched_retention_days: u32,
    pub debug_keep_ai_io: bool,
    /// Send one end-of-day summary to Telegram (`HH:MM` local time in `daily_summary_time`).
    #[serde(default = "default_daily_summary_enabled")]
    pub daily_summary_enabled: bool,
    #[serde(default = "default_daily_summary_time")]
    pub daily_summary_time: String,
}

fn default_daily_summary_enabled() -> bool {
    true
}

fn default_daily_summary_time() -> String {
    "21:00".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        let mut model_tiers = BTreeMap::new();
        model_tiers.insert(
            AiProviderId::ClaudeCli,
            ModelTierMap {
                fast: "haiku".to_string(),
                smart: "sonnet".to_string(),
            },
        );
        model_tiers.insert(
            AiProviderId::CodexCli,
            ModelTierMap {
                fast: "codex-mini-latest".to_string(),
                smart: "gpt-5-codex".to_string(),
            },
        );
        model_tiers.insert(
            AiProviderId::AgyCli,
            ModelTierMap {
                fast: "gemini-2.5-flash".to_string(),
                smart: "gemini-2.5-pro".to_string(),
            },
        );

        Self {
            privacy_consent_accepted: false,
            onboarding_completed: false,
            launch_at_login: true,
            ai_provider: None,
            model_tiers,
            daily_ai_post_cap: 2_000,
            default_notify_mode: NotifyMode::Instant,
            digest_interval_minutes: 30,
            quiet_hours_enabled: false,
            quiet_hours: QuietHours::default(),
            os_notifications_enabled: true,
            crawl_policy: CrawlPolicySettings::default(),
            unmatched_retention_days: DEFAULT_UNMATCHED_RETENTION_DAYS,
            debug_keep_ai_io: false,
            daily_summary_enabled: default_daily_summary_enabled(),
            daily_summary_time: default_daily_summary_time(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlPolicySettingsPatch {
    pub group_interval_minutes: Option<u32>,
    pub priority_interval_minutes: Option<u32>,
    pub hourly_page_load_budget: Option<u32>,
    pub daily_page_load_budget: Option<u32>,
    pub active_hours: Option<QuietHours>,
    pub max_scroll_steps: Option<u32>,
    pub max_posts_per_visit: Option<u32>,
    pub only_when_idle: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsPatch {
    pub privacy_consent_accepted: Option<bool>,
    pub onboarding_completed: Option<bool>,
    pub launch_at_login: Option<bool>,
    /// Outer `Some(None)` clears `ai_provider`; `None` leaves unchanged.
    #[serde(default, with = "double_option")]
    pub ai_provider: Option<Option<AiProviderId>>,
    pub model_tiers: Option<BTreeMap<AiProviderId, ModelTierMap>>,
    pub daily_ai_post_cap: Option<u32>,
    pub default_notify_mode: Option<NotifyMode>,
    pub digest_interval_minutes: Option<u32>,
    pub quiet_hours_enabled: Option<bool>,
    pub quiet_hours: Option<QuietHours>,
    pub os_notifications_enabled: Option<bool>,
    pub crawl_policy: Option<CrawlPolicySettingsPatch>,
    pub unmatched_retention_days: Option<u32>,
    pub debug_keep_ai_io: Option<bool>,
    pub daily_summary_enabled: Option<bool>,
    pub daily_summary_time: Option<String>,
}

pub(super) mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
    where
        T: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        Option::<T>::deserialize(deserializer).map(Some)
    }

    pub fn serialize<T, S>(val: &Option<Option<T>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        T: Serialize,
        S: Serializer,
    {
        match val {
            None => serializer.serialize_none(),
            Some(inner) => inner.serialize(serializer),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanTier {
    Personal,
    Pro,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseLimits {
    pub max_active_radars: Option<usize>,
    pub max_followed_groups: usize,
    pub max_fields_per_radar: usize,
    pub allow_xlsx_export: bool,
    pub allow_webhooks: bool,
    pub allow_auto_rulesets: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseStatus {
    pub plan: PlanTier,
    pub licensee: Option<String>,
    pub issued_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub is_valid: bool,
    pub key_preview: Option<String>,
    pub limits: LicenseLimits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModelOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_tier: Option<String>,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeResult {
    pub provider: AiProviderId,
    pub binary_name: String,
    pub installed: bool,
    pub version: Option<String>,
    pub authenticated: bool,
    pub flags_supported: bool,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
    pub install_hint: String,
    pub login_command: String,
    #[serde(default)]
    pub available_models: Vec<AiModelOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_fast_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_smart_model: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub config: ChannelConfig,
    pub state: String,
    #[serde(default)]
    pub last_error: Option<String>,
    pub created_at: i64,
}
