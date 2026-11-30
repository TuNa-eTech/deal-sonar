import React from "react";
import type { HealthStatus } from "../types/ipc";
import { formatAbsenceMessage, formatExactTime } from "../lib/format";
import { openSafeSetupUrl } from "../lib/security";
import { Button } from "./ui";

interface GlobalHealthBannerProps {
  health: HealthStatus | null;
  onRetryConnect: () => void;
  onRetryAi: () => void;
  onResumeCrawl: () => void;
  onEnableAutoScan?: () => void;
  onOpenRadars: () => void;
  onOpenHealth?: () => void;
  /** Closes the "máy đã tắt hoặc ngủ" notice for good (it does not come back for the same absence). */
  onDismissAbsence?: (id: string) => void;
}

export const GlobalHealthBanner: React.FC<GlobalHealthBannerProps> = ({
  health,
  onRetryConnect,
  onRetryAi,
  onResumeCrawl,
  onEnableAutoScan,
  onOpenRadars,
  onOpenHealth,
  onDismissAbsence,
}) => {
  if (!health) return null;

  const banners: React.ReactNode[] = [];

  // 0. Chrome and Desktop updated out of step: say which side to update and that data is safe.
  if (health.extension_compat) {
    const danger = health.extension_compat.state === "protocol_mismatch";
    banners.push(
      <div key="ext-compat" className={`health-banner ${danger ? "danger" : "warning"}`} role="alert">
        <div>
          <strong>Cần cập nhật Chrome hoặc ứng dụng:</strong> {health.extension_compat.message}{" "}
          {health.extension_compat.action}
        </div>
        <Button size="sm" onClick={onRetryConnect}>
          Kiểm tra lại kết nối
        </Button>
      </div>
    );
  }

  // 1. Extension disconnected (`03-ux-flows.md §5`)
  if (!health.extension_connected && !health.extension_compat) {
    banners.push(
      <div key="ext-down" className="health-banner danger" role="alert">
        <div>
          <strong>Mất kết nối Chrome Extension:</strong> Radar đang tạm ngừng đọc bài mới. Hãy mở
          Google Chrome có cài DealSonar Extension.
        </div>
        <Button size="sm" onClick={onRetryConnect}>
          Kiểm tra lại kết nối
        </Button>
      </div>
    );
  }

  // 2. Facebook session issue or checkpoint awaiting resume (`03-ux-flows.md §5`:
  //    "nút 'Tiếp tục' chỉ bật sau khi phiên ổn")
  const hasFbIssue =
    health.facebook_session !== "ok" ||
    health.crawl_pause_reason === "checkpoint_awaiting_resume";

  if (hasFbIssue) {
    const canResume = health.facebook_session === "ok";
    const detailText =
      health.facebook_session === "logged_out"
        ? "Facebook đã đăng xuất. Toàn bộ lịch quét đã dừng — vui lòng đăng nhập lại Facebook trong Chrome."
        : health.facebook_session === "checkpoint"
          ? "Facebook yêu cầu xác minh danh tính (checkpoint). DealSonar đã dừng toàn bộ quét và không tự thử lại để bảo vệ tài khoản."
          : health.facebook_session === "rate_limited"
            ? "Facebook thông báo hạn chế tạm thời. Đã tự động tạm dừng 24 giờ và giảm một nửa tần suất quét trong 7 ngày."
            : "Phiên Facebook đã ổn định trở lại sau sự cố xác minh. Bấm «Tiếp tục» để cho phép quét lại.";

    banners.push(
      <div key="fb-session" className="health-banner danger" role="alert">
        <div>
          <strong>Tạm dừng quét Facebook:</strong> {detailText}
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          <Button
            size="sm"
            onClick={() => openSafeSetupUrl("https://www.facebook.com")}
          >
            Mở Facebook trong Chrome
          </Button>
          <Button
            variant="primary" size="sm"
            disabled={!canResume}
            title={
              canResume
                ? "Phiên Facebook đã ổn, bấm để tiếp tục quét"
                : "Chỉ bật sau khi phiên Facebook trở lại trạng thái ổn định"
            }
            onClick={onResumeCrawl}
          >
            Tiếp tục
          </Button>
        </div>
      </div>
    );
  }

  // 3. AI unavailable / rate limited / daily cap (`03-ux-flows.md §5`)
  if (
    health.ai_state === "error" ||
    health.ai_state === "rate_limited" ||
    health.ai_state === "daily_cap_reached"
  ) {
    const etaText = health.ai_rate_limit_reset_at
      ? ` · Dự kiến hồi phục lúc ${formatExactTime(health.ai_rate_limit_reset_at)}`
      : "";
    const reasonText =
      health.ai_state === "rate_limited"
        ? "Hết hạn mức gói AI tạm thời"
        : health.ai_state === "daily_cap_reached"
          ? "Đã chạm trần số bài gửi AI trong ngày"
          : `Không gọi được CLI AI (${health.ai_error ?? "lỗi tiến trình"})`;

    banners.push(
      <div key="ai-down" className="health-banner warning" role="status">
        <div>
          <strong>{reasonText}:</strong> Hiện có{" "}
          <strong>{health.pending_ai_posts.toLocaleString("vi-VN")} bài</strong> đang xếp hàng chờ
          và sẽ tự động xử lý khi AI sẵn sàng trở lại{etaText}.
        </div>
        <Button size="sm" onClick={onRetryAi}>
          Kiểm tra AI
        </Button>
      </div>
    );
  }

  // 4. Radar flood auto-digest (> 30 leads/hour, `03-ux-flows.md §5`, `07-notifications-export.md §3`)
  if (health.flood_radars.length > 0) {
    const names = health.flood_radars
      .map((r) => `«${r.radar_name}» (${r.leads_last_hour} tin/giờ)`)
      .join(", ");
    banners.push(
      <div key="flood-digest" className="health-banner info" role="status">
        <div>
          <strong>Tự chuyển sang gửi gộp (Digest):</strong> Radar {names} vượt 30 tin/giờ. Hãy xem
          lại mô tả để tránh quá rộng.
        </div>
        <Button size="sm" onClick={onOpenRadars}>
          Xem radar
        </Button>
      </div>
    );
  }

  // 5. The machine or app was off during active hours: say what was missed and how the catch-up goes.
  if (health.absence) {
    const { id, catchup } = health.absence;
    banners.push(
      <div key="absence" className="health-banner info" role="status" data-catchup={catchup}>
        <span>{formatAbsenceMessage(health.absence)}</span>
        {onDismissAbsence && (
          <Button size="sm" onClick={() => onDismissAbsence(id)}>
            Đóng
          </Button>
        )}
      </div>
    );
  }

  if (
    health.extension_connected &&
    health.facebook_session === "ok" &&
    (health.automatic_scanning !== true || health.crawl_paused) &&
    !hasFbIssue
  ) {
    banners.push(
      <div key="operation" className="health-banner info" role="status">
        <span>
          {health.crawl_paused
            ? "Thu thập đang tạm dừng."
            : health.automatic_scanning === false
              ? "Chỉ quét thủ công. Bật Quét tự động để nhận bài theo lịch."
              : "Chưa xác nhận chế độ quét. Mở tiện ích Chrome để đồng bộ trạng thái."}
        </span>
        {!health.crawl_paused && health.automatic_scanning === false && onEnableAutoScan && (
          <Button size="sm" variant="primary" onClick={onEnableAutoScan}>
            Bật quét tự động
          </Button>
        )}
      </div>
    );
  }
  if (banners.length === 0) return null;

  // One problem at a time, most severe first: a stack of alerts teaches people to ignore all of them.
  const others = banners.length - 1;
  return (
    <div className="health-banner-stack">
      {banners[0]}
      {others > 0 && onOpenHealth && (
        <button type="button" className="health-banner-more" onClick={onOpenHealth}>
          Còn {others} vấn đề khác · Xem Kết nối
        </button>
      )}
    </div>
  );
};
