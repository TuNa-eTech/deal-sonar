/**
 * Typed Tauri IPC contracts for DealSonar Desktop UI (`03-desktop.md §4`,
 * `04-data-model.md`, `02-radar-spec.md`, `05-pipeline-rules.md`,
 * `06-ai-bridge.md`, `07-notifications-export.md`).
 *
 * All DTO properties use `snake_case` to match Rust `serde` structs directly.
 * All IDs are ULID strings; all timestamps are Unix milliseconds (`number`).
 */

export type RadarStatus = "draft" | "active" | "paused" | "archived";

export type FieldType =
  | "text"
  | "number"
  | "money"
  | "phone"
  | "location"
  | "enum"
  | "multi_enum"
  | "boolean"
  | "date"
  | "range"
  | "url";

export type WantIntent = "demand" | "supply" | "any";
export type PostIntent = "demand" | "supply" | "other";
export type AuthorRole = "end_user" | "peer" | "unknown";
export type FieldSource = "ai" | "rule" | "user";

export type FilterOperator =
  | "eq"
  | "ne"
  | "in"
  | "lt"
  | "lte"
  | "gt"
  | "gte"
  | "between"
  | "contains"
  | "is_empty";

export interface FieldDef {
  key: string;
  label: string;
  type: FieldType;
  description: string;
  required: boolean;
  options: string[] | null;
  show_in_alert: boolean;
  order: number;
}

export interface HardFilter {
  field: string;
  op: FilterOperator;
  value?: unknown;
  when_missing: "pass" | "fail";
}

/**
 * Điều kiện nhóm: `all` (tất cả), `any` (ít nhất một), `not` (ngoại lệ) hoặc một điều kiện đơn.
 * `when_missing` của từng điều kiện đơn quyết định kết quả của nó khi bài thiếu trường,
 * trước khi `not` đảo ngược.
 */
export type FilterExpr =
  | HardFilter
  | { all: FilterExpr[] }
  | { any: FilterExpr[] }
  | { not: FilterExpr };

/** Giải thích vì sao bộ lọc chọn hoặc loại một bài (khớp với quyết định thật của backend). */
export interface FilterTrace {
  kind: "all" | "any" | "not" | "filter";
  /** Với điều kiện đơn: điều kiện đúng với bài. Với `not`: bài không vướng ngoại lệ. */
  passed: boolean;
  children?: FilterTrace[];
  field?: string;
  op?: FilterOperator;
  value?: unknown;
  when_missing?: "pass" | "fail";
  /** Bài không có giá trị cho `field`, nên `when_missing` quyết định kết quả. */
  missing?: boolean;
}

export interface MatchPolicy {
  want_intent: WantIntent;
  exclude_roles: AuthorRole[];
  /** Danh sách điều kiện luôn ghép bằng AND. */
  hard_filters: HardFilter[];
  /** Interpretation choices the user can review and edit. */
  assumptions?: string[];
  /** Biểu thức nhóm tùy chọn, ghép AND với `hard_filters`. Bản cũ không có khóa này. */
  condition?: FilterExpr | null;
}

export interface QuietHours {
  from: string;
  to: string;
}

export interface RadarNotifyConfig {
  inherit_channels?: boolean;
  channel_ids: string[];
  mode: "instant" | "digest";
  min_score: number;
  quiet_hours: QuietHours | null;
  /** Hours a lead stays worth acting on after the post time; null never expires. */
  lead_ttl_hours?: number | null;
}

export interface Radar {
  id: string;
  name: string;
  status: RadarStatus;
  template_id: string | null;
  current_version: number;
  source_ids: string[];
  notify: RadarNotifyConfig;
  /** Radar this one was copied from. Provenance only; the two radars are independent. */
  variant_of?: string | null;
  created_at: number;
  updated_at: number;
  // Operational summary fields for Radar list & Inbox
  leads_24h?: number;
  /** Weekly review, last 7 days. */
  leads_7d?: number;
  /** Leads that got a "correct / wrong" answer from the user. */
  feedback_7d?: number;
  /** Of `feedback_7d`, how many were reported wrong. */
  wrong_7d?: number;
  /** `wrong_7d / feedback_7d`; absent while there is no feedback. */
  wrong_rate_7d?: number;
  /** Most common wrong reason; `wrong_fields` means the extracted fields were wrong. */
  top_wrong_reason?: FeedbackLabel;
  false_positive_rate?: number;
  evaluated_posts_total?: number;
  rule_handled_pct?: number;
  auto_digest_flood?: boolean;
}

export interface RadarVersion {
  id: string;
  radar_id: string;
  version: number;
  description: string;
  language_hint: string | null;
  user_profession: string | null;
  fields: FieldDef[];
  match_policy: MatchPolicy;
  created_at: number;
}

export interface RadarDetail {
  radar: Radar;
  current_version_data: RadarVersion;
  pending_version_data: RadarVersion | null;
  versions: RadarVersion[];
}

export interface TemplatePlaceholder {
  key: string;
  hint: string;
}

export interface RadarTemplate {
  id: string;
  industry: string;
  name: string;
  description_template: string;
  placeholders: TemplatePlaceholder[];
  user_profession: string;
  fields: FieldDef[];
  match_policy: MatchPolicy;
  seed_ruleset: string | null;
  /** Recommended lead lifetime for this trade. */
  lead_ttl_hours?: number | null;
  /** Recommended delivery for this trade. */
  notify_mode?: "instant" | "digest" | null;
}

export type SourceState = "ok" | "error" | "inaccessible";

export interface Source {
  id: string;
  platform: "facebook";
  kind: "group";
  external_id: string;
  name: string;
  url: string;
  privacy: "public" | "private" | null;
  member_count: number | null;
  profile_id: string | null;
  followed: boolean;
  priority: boolean;
  state: SourceState;
  last_crawl_at: number | null;
  avg_new_posts: number;
  posts_per_day: number;
  stored_post_count: number;
  last_error: string | null;
  created_at: number;
  /** Weekly review. Absent from an older backend. */
  posts_7d?: number;
  /** Leads in the last 7 days from posts of this group, including duplicates merged into them,
   *  without the ones the user rejected (irrelevant, peer, duplicate, spam). */
  leads_7d?: number;
  /** When the newest lead from this group was created. */
  last_lead_at?: number | null;
  /** Capture time of the oldest stored post: how long the app has been reading this group.
   *  Approximates "followed since"; there is no follow date. */
  first_post_at?: number | null;
}

export interface MoneyValue {
  min: number;
  max: number;
  currency: string;
  period: "month" | "year" | "day" | null;
}

export interface LocationValue {
  raw: string;
  province: string | null;
  district: string | null;
  ward: string | null;
}

export interface RangeValue {
  min: number;
  max: number;
  unit: string;
}

export interface ExtractedField {
  value: unknown;
  raw: string | null;
  confidence: number;
  source: FieldSource;
}

export type LeadStatus =
  | "new"
  | "viewed"
  | "contacted"
  | "negotiating"
  | "won"
  | "lost"
  | "ignored";

export type DecidedBy = "dedup" | "prefilter" | "rule" | "ai" | "postfilter";

export type RejectReason =
  | "duplicate"
  | "prefilter"
  | "irrelevant"
  | "peer"
  | "spam"
  | "blocked"
  | "hard_filter";

export type FeedbackLabel =
  | "correct"
  | "irrelevant"
  | "wrong_fields"
  | "peer"
  | "duplicate"
  | "spam"
  | "missed";

export interface AlsoSeenSource {
  source_id: string;
  source_name: string;
  permalink: string;
  captured_at: number;
}

export interface Lead {
  id: string;
  radar_id: string;
  radar_name: string;
  radar_version_id: string;
  radar_version: number;
  post_id: string;
  evaluation_id: string;
  contact_id: string | null;
  status: LeadStatus;
  read_at?: number | null;
  score: number;
  is_weak_match: boolean;
  summary: string;
  reason: string | null;
  decided_by: DecidedBy;
  fields: Record<string, ExtractedField>;
  source_id: string;
  source_name: string;
  author_id: string | null;
  author_name: string;
  permalink: string;
  post_created_at: number | null;
  /** Post time + radar lifetime; null when the radar's leads never expire. */
  expires_at?: number | null;
  also_seen_in: AlsoSeenSource[];
  notified_at: number | null;
  follow_up_at: number | null;
  note: string | null;
  tags: string[];
  feedback_label: FeedbackLabel | null;
  created_at: number;
  updated_at: number;
}

export interface LeadEvent {
  id: string;
  lead_id: string;
  kind: "created" | "status_changed" | "field_edited" | "notified" | "noted" | "feedback" | "follow_up_due";
  data: Record<string, unknown> | null;
  created_at: number;
}

export interface Post {
  id: string;
  platform: string;
  external_id: string;
  source_id: string;
  source_name: string;
  author_id: string | null;
  author_name: string;
  permalink: string;
  text: string | null;
  text_truncated: boolean;
  lang: string | null;
  created_at: number | null;
  captured_at: number;
  strategy: "network" | "embedded" | "dom";
  purged_at: number | null;
}

export interface SourcePostCursor {
  at: number;
  id: string;
}

export interface SourcePostPage {
  items: Post[];
  next_cursor: SourcePostCursor | null;
}

/** Status filter of the raw post browser (`post_browse`); `all` lists every retained post. */
export type PostStatusFilter =
  | "all"
  | "lead"
  | "pending_ai"
  | "ai_failed"
  | "duplicate"
  | "rejected"
  | "not_evaluated";

/** One status per post, first match wins: lead > pending_ai > ai_failed > duplicate > rejected > not_evaluated. */
export type PostStatus = Exclude<PostStatusFilter, "all">;

export type EvaluationState = "pending_ai" | "done" | "ai_failed";
export type EvaluationVerdict = "match" | "no_match";

/** Keyset cursor: `captured_at` and `id` of the last row shown. */
export interface PostBrowseCursor {
  at: number;
  id: string;
}

/** Every field is optional; `{}` lists the newest retained posts. */
export interface PostBrowseQuery {
  source_ids?: string[] | null;
  /** Inclusive lower bound on `captured_at` (ms). */
  since?: number | null;
  /** Inclusive upper bound on `captured_at` (ms). */
  until?: number | null;
  status?: PostStatusFilter | null;
  /** Judge status (and the row summary) by this radar only. */
  radar_id?: string | null;
  /** Diacritic-insensitive full-text search; blank = no search. */
  search?: string | null;
  truncated_only?: boolean | null;
  cursor?: PostBrowseCursor | null;
  /** 1..=100, default 30. */
  limit?: number | null;
}

export interface PostBrowseItem {
  id: string;
  source_id: string;
  source_name: string;
  author_name: string;
  permalink: string;
  text: string;
  text_truncated: boolean;
  created_at: number | null;
  captured_at: number;
  strategy: Post["strategy"];
  attachment_count: number;
  /** `false` when this post is a copy inside a duplicate cluster. */
  is_cluster_head: boolean;
  /** Posts in its duplicate cluster (1 = no duplicates). */
  cluster_size: number;
  lead_ids: string[];
  radars_evaluated: number;
  reject_reasons: RejectReason[];
  status: PostStatus;
}

export interface PostBrowsePage {
  items: PostBrowseItem[];
  next_cursor: PostBrowseCursor | null;
  /** Matching posts, counted up to 1000. */
  total_capped: number;
  /** More than `total_capped` posts match (show "1.000+"). */
  total_is_capped: boolean;
}

export interface PostEvaluationView {
  evaluation_id: string;
  radar_id: string;
  radar_name: string;
  radar_version_id: string;
  radar_version: number;
  state: EvaluationState;
  /** `null` while the evaluation waits for AI or failed. */
  decided_by: DecidedBy | null;
  verdict: EvaluationVerdict | null;
  reject_reason: RejectReason | null;
  score: number | null;
  reason: string | null;
  summary: string | null;
  created_at: number;
  decided_at: number | null;
  lead_id: string | null;
  lead_status: LeadStatus | null;
}

export interface PostLeadRef {
  lead_id: string;
  radar_id: string;
  radar_name: string;
  status: LeadStatus;
  created_at: number;
}

export interface PostClusterCopyView {
  id: string;
  source_id: string;
  source_name: string;
  permalink: string;
  captured_at: number;
  is_cluster_head: boolean;
  purged: boolean;
}

export interface PostWatchingRadar {
  id: string;
  name: string;
  status: RadarStatus;
}

export interface PostDetailView {
  /** `text` is `null` and `purged_at` set when the post content was purged. */
  post: Post;
  status: PostStatus;
  cluster_size: number;
  evaluations: PostEvaluationView[];
  leads: PostLeadRef[];
  /** Other posts in the same duplicate cluster, oldest first. */
  cluster_copies: PostClusterCopyView[];
  /** Radars linked to the post's group now. */
  watching_radars: PostWatchingRadar[];
}

/** Outcome of `post_purge_content` / `source_purge_content`. */
export interface ManualPurgeResult {
  purged: number;
  skipped_with_lead: number;
  skipped_pending_ai: number;
  already_purged_or_missing: number;
}

export interface LeadDetail {
  lead: Lead;
  post: Post;
  radar_fields: FieldDef[];
  events: LeadEvent[];
  /** What the poster has been doing lately; absent when the post has no known author. */
  poster?: PosterActivity | null;
}

export interface PosterActivity {
  posts_7d: number;
  groups_7d: number;
  same_post_groups: number;
  phone_shared_by_authors: number;
  looks_like_peer: boolean;
}

export interface DynamicFieldFilter {
  field: string;
  op: FilterOperator;
  value?: unknown;
}

export interface LeadFilterQuery {
  unread_only?: boolean;
  follow_up_before?: number;
  follow_up_after?: number;
  radar_id?: string | null;
  status?: LeadStatus[];
  include_weak?: boolean;
  since?: number | null;
  filters?: DynamicFieldFilter[];
  search?: string | null;
  sort?: {
    by: string;
    dir: "asc" | "desc";
  };
  limit?: number;
  cursor?: string | null;
  /** false: only leads still within their lifetime; true: only expired; omitted: both. */
  expired?: boolean;
}

export interface LeadListResponse {
  items: Lead[];
  total: number;
  next_cursor: string | null;
}

export interface RejectedEvaluation {
  evaluation_id: string;
  post_id: string;
  radar_id: string;
  radar_version_id: string;
  decided_by: DecidedBy;
  reject_reason: RejectReason;
  score: number | null;
  reason: string | null;
  source_name: string;
  author_name: string;
  permalink: string;
  post_text: string;
  captured_at: number;
  marked_missed?: boolean;
}

export interface Contact {
  id: string;
  display_name: string;
  phones: string[];
  author_ids: string[];
  note: string | null;
  lead_count: number;
  is_blocked: boolean;
  created_at: number;
  updated_at: number;
}

export interface ContactDetail {
  contact: Contact;
  leads: Lead[];
}

export type BlocklistKind = "author" | "phone" | "keyword";

export interface BlocklistEntry {
  id: string;
  kind: BlocklistKind;
  value: string;
  display_label?: string | null;
  radar_id: string | null;
  reason: string | null;
  created_at: number;
}

export type FacebookSessionState = "ok" | "logged_out" | "checkpoint" | "rate_limited";
export type AiProviderId = "claude_cli" | "codex_cli" | "agy_cli";
export type AiHealthState = "ok" | "not_configured" | "error" | "rate_limited" | "daily_cap_reached";

export interface ExtensionCompat {
  state: "extension_outdated" | "protocol_mismatch";
  extension_version: string | null;
  desktop_version: string;
  min_extension_version: string;
  message: string;
  action: string;
}

/** Why DealSonar stopped scanning for a while: the app was closed, or the computer slept. */
export type AbsenceKind = "app_closed" | "sleep";

/** A missed stretch inside active hours (Unix ms) and the progress of the catch-up scan after it. */
export interface AbsenceNotice {
  id: string;
  kind: AbsenceKind;
  from: number;
  to: number;
  /** Milliseconds of the stretch that fell inside active hours. */
  active_ms: number;
  catchup: "scanning" | "done";
  groups_scanned: number;
  groups_total: number;
}

export interface HealthStatus {
  automatic_scanning?: boolean | null;
  next_crawl_at?: number | null;
  last_crawl_at?: number | null;
  runtime_checked_at?: number | null;
  extension_connected: boolean;
  extension_version: string | null;
  /** Present only when Chrome and Desktop were updated out of step (guidance is Vietnamese). */
  extension_compat?: ExtensionCompat | null;
  facebook_session: FacebookSessionState;
  crawl_paused: boolean;
  crawl_pause_reason: "manual" | "checkpoint_awaiting_resume" | "rate_limited" | "logged_out" | null;
  page_loads_last_hour: number;
  page_loads_today: number;
  ai_state: AiHealthState;
  ai_provider: AiProviderId | null;
  ai_error: string | null;
  ai_rate_limit_reset_at: number | null;
  pending_ai_posts: number;
  telegram_state: "ok" | "not_configured" | "error";
  telegram_channel_count: number;
  outbox_pending: number;
  outbox_failed: number;
  flood_radars: Array<{ radar_id: string; radar_name: string; leads_last_hour: number }>;
  /** Latest missed stretch until the user closes it; absent when nothing was missed. */
  absence?: AbsenceNotice | null;
  checked_at: number;
}

export type AccountIncidentKind = "checkpoint" | "logged_out" | "rate_limited" | "unknown";

/** A Facebook session problem; scanning was paused when it was recorded. */
export interface AccountIncident {
  id: string;
  kind: AccountIncidentKind;
  occurred_at: number;
  detail: string;
  page_loads_24h: number;
  page_loads_1h: number;
  scanning_paused: boolean;
  resolved_at: number | null;
}

export interface CrawlDayActivity {
  date: string;
  runs: number;
  page_loads: number;
  blocked_runs: number;
}

/** Session incidents and scan activity for the long account-safety observation. */
export interface AccountSafetyReport {
  generated_at: number;
  app_version: string;
  window_days: number;
  crawl_policy: {
    group_interval_minutes: number;
    priority_interval_minutes: number;
    hourly_page_load_budget: number;
    daily_page_load_budget: number;
    active_hours: { from: string; to: string };
    max_scroll_steps: number;
    max_posts_per_visit: number;
    only_when_idle: boolean;
  };
  followed_groups: number;
  active_days: CrawlDayActivity[];
  incidents: AccountIncident[];
}

/** Facts about the path from first launch to the first real lead. */
export interface FirstNewsStatus {
  /** First app launch, not Radar creation. */
  installed_at: number;
  /** The database already had data, so `installed_at` is the earliest timestamp found. */
  installed_at_estimated: boolean;
  /** First time any Radar was switched on. */
  first_radar_activated_at: number | null;
  first_followed_source_at: number | null;
  first_radar_created_at: number | null;
  first_post_captured_at: number | null;
  first_lead_at: number | null;
  first_delivery_at: number | null;
  active_radars: number;
  active_sources: number;
  posts_captured: number;
  last_post_captured_at: number | null;
  evaluated_match: number;
  evaluated_no_match: number;
  waiting_ai: number;
  last_evaluated_at: number | null;
  leads_total: number;
  last_lead_at: number | null;
  leads_notified: number;
  leads_flagged_wrong: number;
  delivery_pending: number;
  delivery_failed: number;
  last_delivery_at: number | null;
  last_delivery_error: string | null;
  checked_at: number;
}

export interface CrawlRun {
  id: string;
  source_id: string;
  source_name: string;
  reason: "scheduled" | "manual" | "preview" | "passive";
  status: "ok" | "empty" | "blocked" | "error";
  started_at: number;
  ended_at: number | null;
  posts_seen: number;
  posts_new: number;
  page_loads: number;
  strategy: "network" | "embedded" | "dom" | null;
  error: string | null;
  /** Posts the Chrome extension had to drop because its queue was full (never reached Desktop). */
  posts_dropped: number;
}

/** How many posts `data_purge` would remove now for `retention_days`. */
export interface DataPurgePreview {
  retention_days: number;
  posts_to_purge: number;
}

/** Raw post storage footprint for Cài đặt › Dữ liệu. */
export interface DataStorageStats {
  /** Posts that still store their text. */
  retained_posts: number;
  /** Posts whose content was removed; hashes kept for dedup. */
  purged_posts: number;
  /** Distinct posts that became a lead (kept until the lead is deleted). */
  posts_with_lead: number;
  oldest_retained_captured_at: number | null;
  /** Main database file size (excludes the WAL). */
  db_size_bytes: number;
  unmatched_retention_days: number;
}

export interface AiDailyUsageRow {
  date: string;
  calls: number;
  items: number;
  input_tokens: number;
  output_tokens: number;
  cost_usd: number | null;
  ai_escalation_pct: number;
}

export interface AiUsageStats {
  today_items: number;
  daily_cap: number;
  total_calls: number;
  total_items: number;
  total_input_tokens: number;
  total_output_tokens: number;
  total_cost_usd: number;
  avg_ai_escalation_pct: number;
  daily: AiDailyUsageRow[];
}

export interface FunnelStats {
  days: number;
  posts_captured: number;
  dedup_dropped: number;
  prefilter_dropped: number;
  rule_decided: number;
  rule_matched: number;
  ai_decided: number;
  ai_matched: number;
  leads_created: number;
  leads_notified: number;
  leads_weak: number;
  false_positives: number;
}

export interface RulesetExtractorRule {
  field: string;
  extractor: string;
  near?: string[];
  window?: number;
  scope?: string;
  pattern?: string;
  map?: Record<string, string[]>;
}

export interface RulesetClassifyRule {
  id: string;
  description?: string;
  kw_any?: string[];
  kw_none?: string[];
  has_field?: string;
  verdict: "match" | "no_match";
  confidence: number;
  set?: Record<string, string>;
}

export interface RulesetBody {
  dsl: 1;
  prefilter: {
    any: string[];
    none: string[];
    min_len?: number;
  };
  classify: RulesetClassifyRule[];
  extract: RulesetExtractorRule[];
  thresholds: {
    accept: number;
    reject: number;
  };
}

export interface RulesetMetrics {
  rule_handled_pct: number;
  ai_handled_pct: number;
  accept_precision: number;
  false_negative_rate: number;
  sample_size: number;
}

export interface Ruleset {
  id: string;
  radar_version_id: string;
  revision: number;
  state: "candidate" | "shadow" | "active" | "retired";
  origin: "seed" | "compiled" | "user";
  body: RulesetBody;
  metrics: RulesetMetrics | null;
  created_at: number;
  activated_at: number | null;
}

export interface ModelTierMap {
  fast: string;
  smart: string;
}

export interface CrawlPolicySettings {
  group_interval_minutes: number;
  priority_interval_minutes: number;
  hourly_page_load_budget: number;
  daily_page_load_budget: number;
  active_hours: {
    from: string;
    to: string;
  };
  max_scroll_steps: number;
  max_posts_per_visit: number;
  only_when_idle: boolean;
}

export interface Settings {
  privacy_consent_accepted: boolean;
  onboarding_completed: boolean;
  launch_at_login: boolean;
  ai_provider: AiProviderId | null;
  model_tiers: Record<AiProviderId, ModelTierMap>;
  daily_ai_post_cap: number;
  default_notify_mode: "instant" | "digest";
  digest_interval_minutes: number;
  quiet_hours_enabled: boolean;
  quiet_hours: QuietHours;
  os_notifications_enabled: boolean;
  crawl_policy: CrawlPolicySettings;
  unmatched_retention_days: number;
  debug_keep_ai_io: boolean;
  daily_summary_enabled: boolean;
  /** `HH:MM`, local time. */
  daily_summary_time: string;
}

export type PlanTier = "personal" | "pro";

export interface LicenseStatus {
  plan: PlanTier;
  licensee: string | null;
  issued_at: number | null;
  expires_at: number | null;
  is_valid: boolean;
  key_preview: string | null;
  limits: {
    max_active_radars: number | null; // 2 for personal, null (unlimited) for pro
    max_followed_groups: number;      // 10 for personal, 50 for pro
    max_fields_per_radar: number;     // 12 for personal, 20 for pro
    allow_xlsx_export: boolean;
    allow_webhooks: boolean;
    allow_auto_rulesets: boolean;
  };
}

export interface AiModelOption {
  id: string;
  label: string;
  recommended_tier?: "fast" | "smart" | null;
  source: string;
}

export interface ProbeResult {
  provider: AiProviderId;
  binary_name: "claude" | "codex" | "agy";
  installed: boolean;
  version: string | null;
  authenticated: boolean;
  flags_supported: boolean;
  latency_ms: number | null;
  error: string | null;
  install_hint: string;
  login_command: string;
  available_models?: AiModelOption[];
  recommended_fast_model?: string | null;
  recommended_smart_model?: string | null;
}

export interface Channel {
  id: string;
  kind: "telegram" | "webhook";
  name: string;
  config: {
    chat_id?: string;
    bot_username?: string;
    chat_type?: "private" | "group";
    url?: string;
  };
  state: "ok" | "error";
  last_error?: string | null;
  created_at: number;
}

// --- Command Input & Output Contracts ---

export interface CreateRadarDraftInput {
  name: string;
  template_id: string | null;
  description: string;
  user_profession: string | null;
  language_hint?: string | null;
  fields: FieldDef[];
  match_policy: MatchPolicy;
  source_ids: string[];
  notify?: Partial<RadarNotifyConfig>;
}

/** Editable copy of an existing radar, proposed before it is saved as a variant. */
export interface RadarVariantDraft {
  source_radar_id: string;
  source_radar_name: string;
  input: CreateRadarDraftInput;
}

export interface CreateRadarVariantInput {
  source_radar_id: string;
  input: CreateRadarDraftInput;
}

export interface UpdateRadarInput {
  id: string;
  name?: string;
  description?: string;
  user_profession?: string | null;
  fields?: FieldDef[];
  match_policy?: MatchPolicy;
  source_ids?: string[];
  notify?: Partial<RadarNotifyConfig>;
  confirm_version_upgrade?: boolean;
}

export interface RadarUpdateResult {
  detail: RadarDetail;
  created_new_version: boolean;
  requires_confirmation: boolean;
}

export interface SuggestFieldsInput {
  description: string;
  user_profession?: string | null;
  template_id?: string | null;
  language_hint?: string | null;
  suggest_sources?: boolean;
}

export interface SuggestFieldsResult {
  suggested_name: string;
  want_intent: WantIntent;
  fields: FieldDef[];
  hard_filters: HardFilter[];
  clarifying_questions: string[];
  suggested_source_ids?: string[];
  /** Authors the interpretation excludes; shown so the user can change it. */
  exclude_roles?: AuthorRole[];
  /** Choices the brief did not state, for the user to review and edit. */
  assumptions?: string[];
  /** The brief did not say which side to follow; `want_intent` stays "any". */
  side_ambiguous?: boolean;
  /** Inferred user profession when not specified explicitly. */
  suggested_user_profession?: string | null;
  /** Inferred lead lifetime in hours (1..=720). */
  suggested_lead_ttl_hours?: number | null;
  /** Inferred notification mode ("instant" | "digest"). */
  suggested_notify_mode?: "instant" | "digest" | null;
  prefilter_hint: {
    any: string[];
    none: string[];
  } | null;
}

export interface PreviewItem {
  evaluation_id: string;
  post_id: string;
  verdict: "match" | "no_match";
  score: number;
  intent: PostIntent;
  author_role: AuthorRole;
  summary: string;
  reason: string;
  decided_by: DecidedBy;
  fields: Record<string, ExtractedField>;
  source_name: string;
  author_name: string;
  permalink: string;
  post_text: string;
  post_created_at: number | null;
  feedback_label: FeedbackLabel | null;
  /** Có khi Radar có điều kiện lọc. */
  filter_trace?: FilterTrace | null;
}

export interface PreviewWarning {
  code: "zero_matches" | "too_broad" | "missing_required_field";
  field_key?: string;
  field_label?: string;
  message: string;
}

export interface PreviewRunState {
  preview_id: string;
  radar_id: string;
  radar_version: number;
  source_ids?: string[];
  status: "crawling" | "evaluating" | "done" | "error";
  total_posts: number;
  evaluated_posts: number;
  failed_posts?: number;
  items: PreviewItem[];
  warnings: PreviewWarning[];
  error: string | null;
  /** Requested `post_ids` that were not previewed (unknown, purged, or over the cap); omitted when empty. */
  skipped_post_ids?: string[];
}

export interface PreviewStartInput {
  radar_id: string;
  description?: string;
  user_profession?: string | null;
  fields?: FieldDef[];
  match_policy?: MatchPolicy;
  source_ids?: string[];
  /** Preview exactly these stored posts instead of the newest posts of `source_ids` (side-effect free). */
  post_ids?: string[];
}

export interface LeadFeedbackInput {
  evaluation_id: string;
  lead_id?: string | null;
  post_id?: string | null;
  radar_version_id?: string | null;
  label: FeedbackLabel;
  corrected_fields?: Record<string, unknown> | null;
  duplicate_of_lead_id?: string | null;
  block_author?: boolean;
  origin: "app" | "preview";
}

export interface LeadFeedbackResult {
  feedback_id: string;
  updated_lead: Lead | null;
  blocked_entry: BlocklistEntry | null;
}

export interface LeadExportInput {
  lead_ids?: string[];
  query: LeadFilterQuery;
  format: "csv" | "xlsx";
  include_post_text: boolean;
  dest_path?: string | null;
}

export interface LeadExportResult {
  path: string;
  format: "csv" | "xlsx";
  row_count: number;
  content_preview?: string;
}

export interface TelegramSetupStatus {
  bot_username: string;
  bot_link: string;
  waiting_for_start: boolean;
  channels: Channel[];
}

export interface ChromeConnectResult {
  native_host_installed: boolean;
  manifest_path: string;
  extension_connected: boolean;
  facebook_session: FacebookSessionState;
  message: string;
}

// --- Real-time Tauri Event Payloads (`03-desktop.md §4`) ---

export interface PreviewProgressEvent {
  preview_id: string;
  radar_id: string;
  status: PreviewRunState["status"];
  evaluated_posts: number;
  failed_posts?: number;
  total_posts: number;
  new_items: PreviewItem[];
  warnings: PreviewWarning[];
  error?: string | null;
}

export interface JobFailedEvent {
  job_id: string;
  kind: string;
  error: string;
  failed_at: number;
}

export interface TauriEventMap {
  "lead:new": Lead;
  "lead:reminder": Lead;
  "lead:updated": Lead;
  "preview:progress": PreviewProgressEvent;
  "radar:draft-created": string;
  "health:changed": HealthStatus;
  "crawl:finished": CrawlRun;
  "job:failed": JobFailedEvent;
}

// --- Radar variant comparison ---

/** One side of a comparison: a saved radar version (`version` omitted = current version). */
export interface RadarCompareSide {
  radar_id: string;
  version?: number | null;
}

/** Two definitions plus one shared set of posts: explicit `post_ids` or the recent posts of `source_ids`. */
export interface RadarCompareInput {
  left: RadarCompareSide;
  right: RadarCompareSide;
  source_ids?: string[] | null;
  post_ids?: string[] | null;
  max_posts?: number | null;
}

/** The exact definition a side was evaluated with. */
export interface CompareDefinition {
  radar_id: string;
  radar_name: string;
  version_id: string;
  version: number;
  description: string;
  user_profession: string | null;
  fields: FieldDef[];
  match_policy: MatchPolicy;
}

export type CompareChange =
  | "newly_matched"
  | "no_longer_matched"
  | "fields_changed"
  | "still_matched"
  | "still_unmatched"
  | "not_compared";

export interface CompareVerdict {
  state: string;
  verdict: "match" | "no_match" | null;
  score: number | null;
  decided_by: string | null;
  reject_reason: string | null;
  reason: string | null;
  summary: string | null;
  intent: string | null;
  author_role: string | null;
  fields: Record<string, ExtractedField>;
}

export interface CompareFieldChange {
  key: string;
  label: string;
  before: ExtractedField | null;
  after: ExtractedField | null;
}

export interface CompareItem {
  post_id: string;
  change: CompareChange;
  /** Why the post moved (or stayed), from both sides' own reasons. */
  reason: string;
  left: CompareVerdict;
  right: CompareVerdict;
  field_changes: CompareFieldChange[];
  source_name: string;
  author_name: string;
  permalink: string;
  post_text: string | null;
  post_created_at: number | null;
}

export interface CompareCounts {
  total: number;
  newly_matched: number;
  no_longer_matched: number;
  fields_changed: number;
  still_matched: number;
  still_unmatched: number;
  not_compared: number;
  left_matches: number;
  right_matches: number;
}

export interface DefinitionDiff {
  same_version: boolean;
  description_changed: boolean;
  user_profession_changed: boolean;
  want_intent_changed: boolean;
  exclude_roles_changed: boolean;
  hard_filters_changed: boolean;
  fields_only_left: string[];
  fields_only_right: string[];
  fields_changed: string[];
}

export interface RadarComparison {
  id: string;
  created_at: number;
  left: CompareDefinition;
  right: CompareDefinition;
  source_ids: string[];
  post_ids: string[];
  skipped_post_ids: string[];
  counts: CompareCounts;
  definition_diff: DefinitionDiff;
  items: CompareItem[];
}

export interface RadarComparisonSummary {
  id: string;
  created_at: number;
  left_radar_name: string;
  left_version: number;
  right_radar_name: string;
  right_version: number;
  post_count: number;
}
