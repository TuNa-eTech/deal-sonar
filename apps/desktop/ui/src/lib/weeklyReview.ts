// Weekly review rules: which groups to drop and which radars to fix. Fixed rules, no AI.

import type { FeedbackLabel, Radar, Source } from "../types/ipc";

const DAY_MS = 86_400_000;

/** Reviewed leads needed before a radar gets a fix suggestion. */
export const MIN_FEEDBACK_FOR_HINT = 5;
/** Share of reviewed leads reported wrong (in percent) from which a radar gets a fix suggestion. */
export const MIN_WRONG_PERCENT_FOR_HINT = 30;

export type WrongReason = Extract<
  FeedbackLabel,
  "irrelevant" | "peer" | "duplicate" | "spam" | "wrong_fields"
>;

export const WRONG_REASON_LABELS: Record<WrongReason, string> = {
  irrelevant: "Không liên quan",
  peer: "Cùng nghề",
  duplicate: "Trùng bài",
  spam: "Tin rác",
  wrong_fields: "Trích sai trường",
};

const WRONG_REASON_HINTS: Record<WrongReason, string> = {
  peer: "Nhiều bài là của người cùng nghề. Hãy ghi rõ nghề của bạn ở bước Mô tả để radar lọc họ ra.",
  irrelevant: "Nhiều bài không đúng nhu cầu. Hãy mô tả cụ thể hơn: khu vực, mức giá, loại hàng.",
  duplicate: "Nhiều tin trùng. Kiểm tra xem có đang theo dõi các group đăng lại cùng bài không.",
  spam: "Nhiều tin rác. Cân nhắc bỏ các group nhiều quảng cáo.",
  wrong_fields: "Thông tin trích sai. Xem lại tên và kiểu các trường ở bước Trường.",
};

function isWrongReason(label: FeedbackLabel | undefined): label is WrongReason {
  return label !== undefined && label in WRONG_REASON_LABELS;
}

/**
 * A group followed for at least 7 days that delivered posts but not a single lead the user kept
 * (`leads_7d` already leaves out leads marked irrelevant, peer, duplicate or spam).
 * "Followed for 7 days" is approximated by `first_post_at`: there is no stored follow date.
 * The caller decides what to do about it; nothing is unfollowed automatically.
 */
export function isIdleSource(source: Source, nowMs: number = Date.now()): boolean {
  if (!source.followed) return false;
  if (source.posts_7d === undefined || source.leads_7d === undefined) return false;
  if (source.posts_7d <= 0 || source.leads_7d > 0) return false;
  return source.first_post_at != null && source.first_post_at <= nowMs - 7 * DAY_MS;
}

/** One line for the radar row: "7 ngày: 12 tin · 3 bị báo sai (25%) · lý do chính: Cùng nghề". */
export function radarWeekSummary(radar: Radar): string | null {
  if (radar.leads_7d === undefined) return null;
  const parts = [`7 ngày: ${radar.leads_7d.toLocaleString("vi-VN")} tin`];
  const feedback = radar.feedback_7d ?? 0;
  const wrong = radar.wrong_7d ?? 0;
  if (feedback === 0) {
    parts.push("chưa có phản hồi");
  } else {
    const percent = Math.round((radar.wrong_rate_7d ?? wrong / feedback) * 100);
    parts.push(`${wrong} bị báo sai (${percent}%)`);
    if (wrong > 0 && isWrongReason(radar.top_wrong_reason)) {
      parts.push(`lý do chính: ${WRONG_REASON_LABELS[radar.top_wrong_reason]}`);
    }
  }
  return parts.join(" · ");
}

/** The fix suggestion for a radar, or null when there is too little feedback or few wrong answers. */
export function radarFixHint(radar: Radar): string | null {
  const feedback = radar.feedback_7d ?? 0;
  const wrong = radar.wrong_7d ?? 0;
  if (feedback < MIN_FEEDBACK_FOR_HINT) return null;
  if (wrong * 100 < feedback * MIN_WRONG_PERCENT_FOR_HINT) return null;
  return isWrongReason(radar.top_wrong_reason) ? WRONG_REASON_HINTS[radar.top_wrong_reason] : null;
}
