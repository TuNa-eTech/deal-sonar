// 2. Telegram & Quiet Hours / Digest (`07-notifications-export.md §2–4`)

import React, { useState } from "react";
import { api } from "../../lib/api";
import { openSafeSetupUrl } from "../../lib/security";
import type { TelegramSetupStatus } from "../../types/ipc";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Badge, Button, Input, Select } from "../../components/ui";

export const NotificationsSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const [tgSetupStatus, setTgSetupStatus] = useState<TelegramSetupStatus | null>(null);
  const [tgError, setTgError] = useState<string | null>(null);

  const {
    draft,
    setDraft,
    section,
    channels,
    tgToken,
    setTgToken,
    whName,
    setWhName,
    whUrl,
    setWhUrl,
    whSecret,
    setWhSecret,
    whPrivacyAck,
    setWhPrivacyAck,
    setBanner,
    loadAux,
    savePatch,
  } = s;

  return (
    <div className="settings-section" hidden={section!=="notifications"}>
      <h3 style={{ marginTop: 0 }}>2. Kênh Telegram, Chế độ gửi gộp & Giờ yên lặng</h3>

      <div
        style={{
          marginBottom: 12,
          padding: "10px 12px",
          borderRadius: 6,
          background: "var(--bg-subtle)",
          border: "1px solid var(--border)",
          fontSize: 13,
        }}
      >
        <div style={{ fontWeight: 600, marginBottom: 6 }}>Hướng dẫn kết nối Telegram nhanh (3 bước):</div>
        <ol style={{ margin: 0, paddingLeft: 18, display: "grid", gap: 6 }}>
          <li>
            Bấm{" "}
            <Button
              size="sm"
              onClick={() => openSafeSetupUrl("https://t.me/BotFather")}
            >
              Mở @BotFather trên Telegram
            </Button>
          </li>
          <li>
            Nhắn <code>/newbot</code>, đặt tên bot rồi sao chép mã Token.
          </li>
          <li>
            Dán Token vào ô bên dưới và bấm <strong>Kết nối Bot</strong>.
          </li>
        </ol>
      </div>

      <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
        <Input
          type="password"
          style={{ maxWidth: 360 }}
          placeholder="Dán mã Bot Token từ @BotFather…"
          value={tgToken}
          onChange={(e) => setTgToken(e.target.value)}
        />
        <Button
          variant="primary"
          onClick={async () => {
            setTgError(null);
            try {
              const status = await api.telegramSetToken(tgToken);
              setTgSetupStatus(status);
              setTgToken("");
              await loadAux();
              setBanner({
                kind: "ok",
                text: status.waiting_for_start
                  ? `Đã lưu bot @${status.bot_username}. Hãy mở bot và gửi /start để hoàn tất kích hoạt.`
                  : "Đã kết nối Bot Telegram và lưu Token vào Kho khoá hệ điều hành.",
              });
            } catch (err) {
              const message = err instanceof Error ? err.message : String(err);
              setTgError(message);
              setBanner({ kind: "err", text: message });
            }
          }}
        >
          Kết nối Bot
        </Button>
        <Button
          onClick={async () => {
            setTgError(null);
            try {
              const res = await api.telegramTest();
              setBanner({ kind: "ok", text: res.message });
            } catch (err) {
              const message = err instanceof Error ? err.message : String(err);
              setTgError(message);
              setBanner({ kind: "err", text: message });
            }
          }}
        >
          Gửi tin thử
        </Button>
      </div>

      {tgError && (
        <div role="alert" className="health-banner danger" style={{ borderRadius: 6, marginBottom: 12 }}>
          <span>{tgError}</span>
        </div>
      )}

      {tgSetupStatus?.waiting_for_start && tgSetupStatus.bot_username && (
        <div
          role="status"
          className="health-banner info"
          style={{
            borderRadius: 6,
            marginBottom: 12,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 8,
            flexWrap: "wrap",
          }}
        >
          <span>
            Bot <strong>@{tgSetupStatus.bot_username}</strong> đang chờ kích hoạt: hãy mở Telegram và gửi{" "}
            <code>/start</code> để nhận tin báo.
          </span>
          <Button
            size="sm"
            variant="primary"
            onClick={() => openSafeSetupUrl(`https://t.me/${tgSetupStatus.bot_username}`)}
          >
            {`Mở bot @${tgSetupStatus.bot_username} & gửi /start`}
          </Button>
        </div>
      )}

      <div className="settings-fields">
        <div>
          <label className="field-label">Chế độ báo cho radar tạo mới</label>
          <Select
            value={draft.default_notify_mode}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                default_notify_mode: e.target.value as "instant" | "digest",
              }))
            }
          >
            <option value="instant">Tức thời (instant)</option>
            <option value="digest">Gửi gộp định kỳ (digest)</option>
          </Select>
        </div>
        <div>
          <label className="field-label">Chu kỳ gửi gộp (phút)</label>
          <Input
            type="number"
            min={10}
            max={180}
            value={draft.digest_interval_minutes}
            onChange={(e) =>
              setDraft((d) => ({ ...d, digest_interval_minutes: Number(e.target.value) || 30 }))
            }
          />
        </div>
        <div>
          <label className="field-label">Giờ yên lặng (Từ – Đến)</label>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            <input
              type="checkbox"
              checked={draft.quiet_hours_enabled}
              onChange={(e) =>
                setDraft((d) => ({ ...d, quiet_hours_enabled: e.target.checked }))
              }
            />
            <Input
              type="time"
              value={draft.quiet_hours.from}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  quiet_hours: { ...d.quiet_hours, from: e.target.value },
                }))
              }
            />
            <Input
              type="time"
              value={draft.quiet_hours.to}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  quiet_hours: { ...d.quiet_hours, to: e.target.value },
                }))
              }
            />
          </div>
        </div>
        <div>
          <label className="field-label" htmlFor="daily-summary-enabled">
            Tin tổng kết cuối ngày
          </label>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
            <input
              id="daily-summary-enabled"
              type="checkbox"
              checked={draft.daily_summary_enabled}
              onChange={(e) =>
                setDraft((d) => ({ ...d, daily_summary_enabled: e.target.checked }))
              }
            />
            <span>Gửi một tin tổng kết mỗi ngày lúc</span>
            <Input
              type="time"
              aria-label="Giờ gửi tin tổng kết"
              disabled={!draft.daily_summary_enabled}
              value={draft.daily_summary_time}
              onChange={(e) =>
                setDraft((d) => ({ ...d, daily_summary_time: e.target.value }))
              }
            />
            <Button
              size="sm"
              onClick={async () => {
                setTgError(null);
                try {
                  const res = await api.dailySummarySendTest();
                  setBanner({ kind: res.ok ? "ok" : "err", text: res.message });
                } catch (err) {
                  const message = err instanceof Error ? err.message : String(err);
                  setTgError(message);
                  setBanner({ kind: "err", text: message });
                }
              }}
            >
              Gửi thử tổng kết
            </Button>
          </div>
          <div className="field-hint">
            Có cả khi hôm đó không có tin khớp, để bạn biết app vẫn đang chạy.
          </div>
        </div>
        <div>
          <label className="field-label">Thông báo hệ điều hành</label>
          <label style={{ display: "flex", gap: 6, alignItems: "center", marginTop: 8 }}>
            <input
              type="checkbox"
              checked={draft.os_notifications_enabled}
              onChange={(e) =>
                setDraft((d) => ({ ...d, os_notifications_enabled: e.target.checked }))
              }
            />
            <span>Bật thông báo màn hình</span>
          </label>
        </div>
      </div>

      <Button
        variant="primary" size="sm"
        onClick={() =>
          void savePatch({
            default_notify_mode: draft.default_notify_mode,
            digest_interval_minutes: draft.digest_interval_minutes,
            quiet_hours_enabled: draft.quiet_hours_enabled,
            quiet_hours: draft.quiet_hours,
            os_notifications_enabled: draft.os_notifications_enabled,
            daily_summary_enabled: draft.daily_summary_enabled,
            daily_summary_time: draft.daily_summary_time,
          })
        }
      >
        Lưu tuỳ chọn thông báo
      </Button>

      {/* Connected Channels List + Webhook (`07-notifications-export.md §6`) */}
      <div style={{ marginTop: 14, paddingTop: 12, borderTop: "1px solid var(--border)" }}>
        <strong>Các kênh nhận tin đang hoạt động ({channels.length}) & Webhook:</strong>
        <ul style={{ paddingLeft: 18, margin: "8px 0" }}>
          {channels.map((ch) => (
            <li key={ch.id} style={{ marginBottom: 4 }}>
              <Badge >{ch.kind}</Badge> <strong>{ch.name}</strong>{" "}
              {ch.config.url ? `(${ch.config.url})` : ""} ·{" "}
              <Button
                size="sm"
                onClick={async () => {
                  await api.channelRemove(ch.id);
                  await loadAux();
                }}
              >
                Gỡ
              </Button>
            </li>
          ))}
        </ul>

        <div className="webhook-setup">
          <div style={{ fontWeight: 600, marginBottom: 6 }}>
            Thêm kênh Webhook (Gói Chuyên nghiệp · Chỉ nhận https:// hoặc http://localhost)
          </div>
          <label style={{ display: "flex", gap: 6, alignItems: "center", marginBottom: 8, fontSize: 12.5 }}>
            <input
              type="checkbox"
              checked={whPrivacyAck}
              onChange={(e) => setWhPrivacyAck(e.target.checked)}
            />
            <span>
              Tôi hiểu khi bật Webhook, nội dung bài viết và thông tin liên hệ trích được sẽ rời
              máy tính tới địa chỉ máy chủ tôi cấu hình.
            </span>
          </label>
          <div className="settings-webhook-fields">
            <Input
              type="text"
              placeholder="Tên gợi nhớ Webhook"
              value={whName}
              onChange={(e) => setWhName(e.target.value)}
            />
            <Input
              type="url"
              placeholder="https://crm.example.com/webhooks/dealsonar"
              value={whUrl}
              onChange={(e) => setWhUrl(e.target.value)}
            />
            <Input
              type="password"
              placeholder="Mã bảo mật xác thực (tùy chọn)"
              value={whSecret}
              onChange={(e) => setWhSecret(e.target.value)}
            />
            <Button
              variant="primary"
              disabled={!whPrivacyAck}
              onClick={async () => {
                try {
                  await api.webhookAdd(whName || "Webhook CRM", whUrl, whSecret || null);
                  setWhName("");
                  setWhUrl("");
                  setWhSecret("");
                  await loadAux();
                  setBanner({ kind: "ok", text: "Đã thêm kênh Webhook." });
                } catch (err) {
                  setBanner({
                    kind: "err",
                    text: err instanceof Error ? err.message : String(err),
                  });
                }
              }}
            >
              + Thêm Webhook
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
};
