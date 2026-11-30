//! End-of-day Telegram summary (`07-notifications-export.md`): one message per day, even when
//! no lead matched, so a quiet day can be told apart from a broken app.

use super::*;

/// Maximum number of radars listed by name; the rest collapse into "và N radar khác".
pub const DAILY_SUMMARY_MAX_RADARS: usize = 5;

/// Longest radar name (in characters) printed in the summary line.
const MAX_RADAR_NAME_CHARS: usize = 40;

/// Open problem reported on a `⚠️` line, each with the action the user should take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailySummaryIncident {
    ExtensionDisconnected,
    FacebookLoggedOut,
    FacebookCheckpoint,
    FacebookRateLimited,
    AiNotConfigured,
    AiError,
    AiRateLimited,
    AiDailyCapReached,
    ScanningOff,
    ScanningPaused,
}

impl DailySummaryIncident {
    /// Line shown under `⚠️`, in plain Vietnamese with the next step.
    fn warning_text(self) -> &'static str {
        match self {
            Self::ExtensionDisconnected => "Không thấy Chrome: mở Chrome trên máy để tiếp tục quét",
            Self::FacebookLoggedOut => "Facebook cần đăng nhập lại: mở Chrome trên máy và đăng nhập",
            Self::FacebookCheckpoint => {
                "Facebook yêu cầu xác minh: mở Chrome trên máy và làm theo hướng dẫn của Facebook"
            }
            Self::FacebookRateLimited => {
                "Facebook đang hạn chế tạm thời: không cần làm gì, app sẽ tự quét lại"
            }
            Self::AiNotConfigured => "Chưa chọn AI: mở DealSonar trên máy và chọn AI trong Cài đặt",
            Self::AiError => "Không gọi được AI: mở DealSonar trên máy và kiểm tra lại AI",
            Self::AiRateLimited => "AI đang tạm hết lượt dùng: không cần làm gì, app sẽ tự thử lại",
            Self::AiDailyCapReached => {
                "Đã chạm giới hạn AI hôm nay: tin mới chờ sang ngày mai, hoặc tăng giới hạn trong Cài đặt"
            }
            Self::ScanningOff => "Quét tự động đang tắt: mở DealSonar trên máy và bật Quét tự động",
            Self::ScanningPaused => "Quét đang tạm dừng: mở DealSonar trên máy và bấm tiếp tục quét",
        }
    }

    /// Short reason used when nothing was read today; `None` if it would not stop scanning.
    fn no_read_cause(self) -> Option<&'static str> {
        match self {
            Self::ExtensionDisconnected => Some("không thấy Chrome"),
            Self::FacebookLoggedOut => Some("Facebook cần đăng nhập lại"),
            Self::FacebookCheckpoint => Some("Facebook yêu cầu xác minh"),
            Self::FacebookRateLimited => Some("Facebook đang hạn chế tạm thời"),
            Self::ScanningOff => Some("quét tự động đang tắt"),
            Self::ScanningPaused => Some("quét đang tạm dừng"),
            Self::AiNotConfigured
            | Self::AiError
            | Self::AiRateLimited
            | Self::AiDailyCapReached => None,
        }
    }
}

/// Matched leads of one radar during the day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailySummaryRadarCount {
    pub radar_name: String,
    pub count: u64,
}

/// Everything the summary needs; all numbers are for the local day being summarised.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailySummaryInput {
    /// Local date as `dd/mm`.
    pub date_label: String,
    /// Distinct posts first captured today.
    pub new_posts: u64,
    /// Groups with at least one finished scan today, even if it found nothing new.
    pub groups_scanned: u64,
    /// Radars with at least one matched lead today, highest count first.
    pub matched_by_radar: Vec<DailySummaryRadarCount>,
    /// Leads created today that are still in status `new`.
    pub unhandled_new: u64,
    pub active_radars: u64,
    pub followed_groups: u64,
    pub incidents: Vec<DailySummaryIncident>,
}

/// Most likely reason nothing was read today, from the same signals as the warnings.
fn no_read_cause(input: &DailySummaryInput) -> &'static str {
    if input.active_radars == 0 {
        return "chưa có radar nào đang bật";
    }
    if input.followed_groups == 0 {
        return "chưa theo dõi group nào";
    }
    input
        .incidents
        .iter()
        .find_map(|i| i.no_read_cause())
        .unwrap_or("chưa có lượt quét nào trong ngày")
}

fn matched_line(input: &DailySummaryInput) -> String {
    let total: u64 = input.matched_by_radar.iter().map(|r| r.count).sum();
    if input.matched_by_radar.is_empty() {
        return format!("Tin khớp: {total}");
    }
    let mut parts: Vec<String> = input
        .matched_by_radar
        .iter()
        .take(DAILY_SUMMARY_MAX_RADARS)
        .map(|r| {
            format!(
                "{}: {}",
                escape_html(&truncate_chars_raw(&r.radar_name, MAX_RADAR_NAME_CHARS)),
                r.count
            )
        })
        .collect();
    let extra = input
        .matched_by_radar
        .len()
        .saturating_sub(DAILY_SUMMARY_MAX_RADARS);
    if extra > 0 {
        parts.push(format!("và {extra} radar khác"));
    }
    format!("Tin khớp: {total} ({})", parts.join(", "))
}

/// Formats the daily summary into escaped Telegram HTML.
pub fn format_daily_summary_html(input: &DailySummaryInput) -> String {
    let mut lines = vec![format!(
        "📊 <b>Tổng kết hôm nay ({})</b>",
        escape_html(&input.date_label)
    )];

    if input.groups_scanned == 0 && input.new_posts == 0 {
        // Nothing was scanned at all: say why.
        lines.push(format!(
            "Hôm nay chưa đọc được bài nào: {}",
            no_read_cause(input)
        ));
        if !input.matched_by_radar.is_empty() {
            lines.push(matched_line(input));
        }
    } else {
        if input.new_posts == 0 {
            lines.push(format!(
                "Đã quét {} group, hôm nay chưa có bài mới",
                input.groups_scanned
            ));
        } else {
            lines.push(format!(
                "Đã đọc {} bài mới ở {} group",
                input.new_posts, input.groups_scanned
            ));
        }
        lines.push(matched_line(input));
    }
    lines.push(format!("Chưa xử lý: {} tin mới", input.unhandled_new));

    for incident in &input.incidents {
        lines.push(format!("⚠️ {}", incident.warning_text()));
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> DailySummaryInput {
        DailySummaryInput {
            date_label: "30/11".to_string(),
            new_posts: 412,
            groups_scanned: 18,
            matched_by_radar: vec![
                DailySummaryRadarCount {
                    radar_name: "Thuê căn hộ Cầu Giấy".to_string(),
                    count: 3,
                },
                DailySummaryRadarCount {
                    radar_name: "Xe cũ".to_string(),
                    count: 2,
                },
            ],
            unhandled_new: 1,
            active_radars: 2,
            followed_groups: 18,
            incidents: Vec::new(),
        }
    }

    #[test]
    fn day_with_leads_matches_spec_layout() {
        let html = format_daily_summary_html(&base());
        assert_eq!(
            html,
            "📊 <b>Tổng kết hôm nay (30/11)</b>\n\
             Đã đọc 412 bài mới ở 18 group\n\
             Tin khớp: 5 (Thuê căn hộ Cầu Giấy: 3, Xe cũ: 2)\n\
             Chưa xử lý: 1 tin mới"
        );
        assert!(!html.contains('⚠'));
    }

    #[test]
    fn day_without_leads_still_reports_reads() {
        let mut input = base();
        input.matched_by_radar.clear();
        input.unhandled_new = 0;
        let html = format_daily_summary_html(&input);
        assert!(html.contains("Đã đọc 412 bài mới ở 18 group"));
        assert!(html.contains("Tin khớp: 0\n"));
        assert!(html.contains("Chưa xử lý: 0 tin mới"));
        assert!(!html.contains("Tin khớp: 0 ("));
        assert!(!html.contains('⚠'));
    }

    #[test]
    fn zero_posts_replaces_first_two_lines_with_cause() {
        let mut input = base();
        input.new_posts = 0;
        input.groups_scanned = 0;
        input.matched_by_radar.clear();
        input.incidents = vec![DailySummaryIncident::ExtensionDisconnected];
        let html = format_daily_summary_html(&input);
        assert!(html.contains("Hôm nay chưa đọc được bài nào: không thấy Chrome"));
        assert!(!html.contains("Đã đọc"));
        assert!(!html.contains("Tin khớp"));
        assert!(html.contains("⚠️ Không thấy Chrome: mở Chrome trên máy"));
    }

    #[test]
    fn scanned_groups_without_new_posts_is_not_reported_as_unread() {
        let mut input = base();
        input.new_posts = 0;
        input.groups_scanned = 18;
        input.matched_by_radar.clear();
        input.incidents = vec![DailySummaryIncident::ExtensionDisconnected];
        let html = format_daily_summary_html(&input);
        assert!(html.contains("Đã quét 18 group, hôm nay chưa có bài mới\n"));
        assert!(html.contains("Tin khớp: 0\n"));
        assert!(!html.contains("chưa đọc được bài nào"));
        assert!(!html.contains("Đã đọc"));
        // The warning still shows, but it is not given as the reason for an empty day.
        assert!(html.contains("⚠️ Không thấy Chrome"));
    }

    #[test]
    fn zero_posts_cause_priority_and_fallbacks() {
        let mut input = base();
        input.new_posts = 0;
        input.groups_scanned = 0;
        input.matched_by_radar.clear();

        input.active_radars = 0;
        input.incidents = vec![DailySummaryIncident::ExtensionDisconnected];
        assert!(format_daily_summary_html(&input).contains("nào: chưa có radar nào đang bật"));

        input.active_radars = 1;
        input.followed_groups = 0;
        assert!(format_daily_summary_html(&input).contains("nào: chưa theo dõi group nào"));

        input.followed_groups = 3;
        input.incidents = vec![
            DailySummaryIncident::AiError,
            DailySummaryIncident::ScanningPaused,
        ];
        assert!(format_daily_summary_html(&input).contains("nào: quét đang tạm dừng"));

        input.incidents = vec![DailySummaryIncident::AiError];
        assert!(format_daily_summary_html(&input).contains("nào: chưa có lượt quét nào trong ngày"));
    }

    #[test]
    fn open_incidents_each_get_one_warning_line() {
        let mut input = base();
        input.incidents = vec![
            DailySummaryIncident::FacebookLoggedOut,
            DailySummaryIncident::AiError,
            DailySummaryIncident::ScanningOff,
        ];
        let html = format_daily_summary_html(&input);
        assert_eq!(html.matches("⚠️").count(), 3);
        assert!(html.contains("⚠️ Facebook cần đăng nhập lại: mở Chrome trên máy và đăng nhập"));
        assert!(html.contains("⚠️ Không gọi được AI"));
        assert!(html.contains("⚠️ Quét tự động đang tắt"));
        assert!(html.lines().last().unwrap().starts_with("⚠️"));
    }

    #[test]
    fn dynamic_strings_are_escaped() {
        let mut input = base();
        input.date_label = "<&>".to_string();
        input.matched_by_radar = vec![DailySummaryRadarCount {
            radar_name: "A <b>&</b>".to_string(),
            count: 1,
        }];
        let html = format_daily_summary_html(&input);
        assert!(html.contains("(&lt;&amp;&gt;)"));
        assert!(html.contains("A &lt;b&gt;&amp;&lt;/b&gt;: 1"));
        assert!(!html.contains("<b>&</b>"));
    }

    #[test]
    fn more_than_five_radars_collapse_into_remainder() {
        let mut input = base();
        input.matched_by_radar = (1..=8u64)
            .map(|n| DailySummaryRadarCount {
                radar_name: format!("R{n}"),
                count: 9 - n,
            })
            .collect();
        let html = format_daily_summary_html(&input);
        // 8+7+6+5+4+3+2+1 = 36 total; only the first five are named.
        assert!(html.contains("Tin khớp: 36 (R1: 8, R2: 7, R3: 6, R4: 5, R5: 4, và 3 radar khác)"));
        assert!(!html.contains("R6"));
    }

    #[test]
    fn exactly_five_radars_have_no_remainder() {
        let mut input = base();
        input.matched_by_radar = (1..=5u64)
            .map(|n| DailySummaryRadarCount {
                radar_name: format!("R{n}"),
                count: 1,
            })
            .collect();
        assert!(!format_daily_summary_html(&input).contains("radar khác"));
    }

    #[test]
    fn long_radar_names_stay_within_telegram_limit() {
        let mut input = base();
        input.matched_by_radar = (0..5u64)
            .map(|n| DailySummaryRadarCount {
                radar_name: "x".repeat(500) + &n.to_string(),
                count: 1,
            })
            .collect();
        input.incidents = vec![
            DailySummaryIncident::ExtensionDisconnected,
            DailySummaryIncident::FacebookCheckpoint,
            DailySummaryIncident::AiDailyCapReached,
            DailySummaryIncident::ScanningPaused,
        ];
        assert!(telegram_len(&format_daily_summary_html(&input)) <= MAX_TELEGRAM_HTML_LEN);
    }
}
