// Thông báo: which radar alerts where, how and when (`07-notifications-export.md §2–4, §6`).

import React, { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { openSafeSetupUrl } from "../../lib/security";
import type { Channel, Radar, Settings, TelegramSetupStatus } from "../../types/ipc";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Button, Input, Select } from "../../components/ui";
import { SectionFooter, SettingsBlock } from "./SettingsBlock";

/** Leads per hour above which the desktop switches a radar to digest on its own. */
const FLOOD_LEADS_PER_HOUR = 30;

const STATUS_LABEL: Record<Radar["status"], string> = {
  active: "Đang chạy",
  paused: "Tạm dừng",
  draft: "Bản nháp",
  archived: "Đã lưu trữ",
};

function channelLabel(ch: Channel): string {
  if (ch.kind === "telegram") return ch.config.bot_username ? `Telegram · @${ch.config.bot_username}` : "Telegram";
  return `Webhook · ${ch.name}`;
}

/** Where a radar's alerts go, in the words the radar wizard uses. */
function radarChannels(radar: Radar, channels: Channel[]): string {
  const { inherit_channels, channel_ids } = radar.notify;
  if (inherit_channels ?? channel_ids.length === 0) {
    const ready = channels.filter((c) => c.state === "ok");
    return ready.length ? `Kênh mặc định: ${ready.map((c) => (c.kind === "telegram" ? "Telegram" : c.name)).join(", ")}` : "Kênh mặc định (chưa có kênh)";
  }
  if (channel_ids.length === 0) return "Chỉ trên máy này";
  return channel_ids
    .map((id) => channels.find((c) => c.id === id))
    .map((c) => (c ? (c.kind === "telegram" ? "Telegram" : c.name) : "Kênh đã gỡ"))
    .join(", ");
}

function radarDelivery(radar: Radar, settings: Settings): { label: string; tone: string; why: string } {
  const score = `Từ điểm ${radar.notify.min_score.toLocaleString("vi-VN")}`;
  if (radar.auto_digest_flood) {
    return { label: "Gửi gộp", tone: "is-warn", why: `Tự chuyển vì quá ${FLOOD_LEADS_PER_HOUR} tin/giờ` };
  }
  if (radar.notify.mode === "digest") {
    return { label: "Gửi gộp", tone: "is-warn", why: `Mỗi ${settings.digest_interval_minutes} phút · ${score}` };
  }
  return { label: "Báo ngay", tone: "is-ok", why: score };
}

function radarQuiet(radar: Radar, settings: Settings): string {
  const own = radar.notify.quiet_hours;
  if (own) return `${own.from}–${own.to}`;
  return settings.quiet_hours_enabled ? `Theo chung · ${settings.quiet_hours.from}–${settings.quiet_hours.to}` : "Không";
}

export const NotificationsSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const [tgSetupStatus, setTgSetupStatus] = useState<TelegramSetupStatus | null>(null);
  const [tgError, setTgError] = useState<string | null>(null);
  const [radars, setRadars] = useState<Radar[] | null>(null);
  const [radarError, setRadarError] = useState<string | null>(null);

  const {
    settings,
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
    isSectionDirty,
    revertSection,
  } = s;

  const visible = section === "notifications";
  useEffect(() => {
    if (!visible) return;
    let cancelled = false;
    api
      .radarList()
      .then((list) => {
        if (!cancelled) {
          setRadars(list.filter((r) => r.status !== "archived"));
          setRadarError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) setRadarError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [visible]);

  const reportError = (err: unknown) => {
    const message = err instanceof Error ? err.message : String(err);
    setTgError(message);
    setBanner({ kind: "err", text: message });
  };

  const sendTest = async () => {
    setTgError(null);
    try {
      const res = await api.telegramTest();
      setBanner({ kind: "ok", text: res.message });
    } catch (err) {
      reportError(err);
    }
  };

  const previewRadar = radars?.find((r) => r.status === "active") ?? radars?.[0];

  return (
    <div className="settings-section settings-notifications" hidden={!visible}>
      <header className="notif-head">
        <div>
          <h2>Thông báo</h2>
          <p>Radar nào báo ở đâu, khi nào, vì sao</p>
        </div>
        <div className="settings-inline" aria-label="Kênh nhận tin">
          {channels.length === 0 && <span className="settings-chip is-warn">Chưa có kênh nhận tin</span>}
          {channels.map((ch) => (
            <span key={ch.id} className={`settings-chip ${ch.state === "ok" ? "is-ok" : "is-bad"}`}>
              {channelLabel(ch)}
              {ch.state !== "ok" ? " · cần kết nối lại" : ""}
            </span>
          ))}
        </div>
      </header>

      <div className="notif-layout">
        <div className="notif-main">
          <div className="settings-card notif-rules">
            <table className="notif-table">
              <caption className="visually-hidden">Cách báo của từng radar</caption>
              <thead>
                <tr>
                  <th scope="col">Radar</th>
                  <th scope="col">Kênh</th>
                  <th scope="col">Cách gửi</th>
                  <th scope="col">Giờ yên lặng</th>
                  <th scope="col">Trạng thái</th>
                </tr>
              </thead>
              <tbody>
                {radarError && (
                  <tr>
                    <td colSpan={5} role="alert">Không tải được danh sách radar. {radarError}</td>
                  </tr>
                )}
                {!radarError && radars === null && (
                  <tr>
                    <td colSpan={5}>Đang tải radar…</td>
                  </tr>
                )}
                {radars?.length === 0 && (
                  <tr>
                    <td colSpan={5} className="notif-empty">Chưa có radar nào. Tạo radar để đặt cách báo cho từng radar.</td>
                  </tr>
                )}
                {radars?.map((radar) => {
                  const delivery = radarDelivery(radar, settings);
                  return (
                    <tr key={radar.id}>
                      <td>
                        <div className="notif-radar-name">{radar.name}</div>
                        <div className="notif-sub">{radar.leads_24h != null ? `${radar.leads_24h} tin trong 24 giờ` : "Chưa có số liệu"}</div>
                      </td>
                      <td>{radarChannels(radar, channels)}</td>
                      <td>
                        <span className={`settings-chip ${delivery.tone}`}>{delivery.label}</span>
                        <div className="notif-sub">{delivery.why}</div>
                      </td>
                      <td>{radarQuiet(radar, settings)}</td>
                      <td>
                        <span className={`settings-chip ${radar.status === "active" ? "is-ok" : ""}`}>{STATUS_LABEL[radar.status]}</span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            <p className="notif-table-note">Đổi kênh, cách gửi và giờ yên lặng của từng radar trong màn Radar.</p>
          </div>

          <div className="settings-card">
            <div className="notif-rules-general">
              <div className="settings-label">Quy tắc chung</div>
              <ul>
                <li>Bài trùng ở nhiều group chỉ báo một lần, kèm “cũng xuất hiện ở N group khác”.</li>
                <li>
                  Radar khớp trên <strong>{FLOOD_LEADS_PER_HOUR} tin/giờ</strong> tự chuyển sang gửi gộp.
                </li>
              </ul>
            </div>

            <SettingsBlock title="Cách báo mặc định" description="Áp dụng cho radar tạo mới. Radar đang có giữ cài đặt riêng.">
              <label className="settings-field">
                <span className="field-label">Chế độ báo cho radar tạo mới</span>
                <Select
                  value={draft.default_notify_mode}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      default_notify_mode: e.target.value as "instant" | "digest",
                    }))
                  }
                >
                  <option value="instant">Báo ngay</option>
                  <option value="digest">Gửi gộp định kỳ</option>
                </Select>
              </label>
              <label className="settings-field">
                <span className="field-label">Chu kỳ gửi gộp (phút)</span>
                <Input
                  type="number"
                  min={10}
                  max={180}
                  value={draft.digest_interval_minutes}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, digest_interval_minutes: Number(e.target.value) || 30 }))
                  }
                />
              </label>
            </SettingsBlock>

            <SettingsBlock title="Giờ yên lặng" description="Trong khung giờ này tin được gom vào bản gửi gộp thay vì báo ngay.">
              <label className="settings-check">
                <input
                  type="checkbox"
                  checked={draft.quiet_hours_enabled}
                  onChange={(e) => setDraft((d) => ({ ...d, quiet_hours_enabled: e.target.checked }))}
                />
                <span>Bật giờ yên lặng</span>
              </label>
              <div className="settings-inline">
                <Input
                  type="time"
                  aria-label="Giờ yên lặng từ"
                  value={draft.quiet_hours.from}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, quiet_hours: { ...d.quiet_hours, from: e.target.value } }))
                  }
                />
                <span className="settings-muted">đến</span>
                <Input
                  type="time"
                  aria-label="Giờ yên lặng đến"
                  value={draft.quiet_hours.to}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, quiet_hours: { ...d.quiet_hours, to: e.target.value } }))
                  }
                />
              </div>
            </SettingsBlock>

            <SettingsBlock
              title={<label htmlFor="daily-summary-enabled">Tin tổng kết cuối ngày</label>}
              description="Có cả khi hôm đó không có tin khớp, để bạn biết app vẫn đang chạy."
            >
              <div className="settings-inline">
                <input
                  id="daily-summary-enabled"
                  type="checkbox"
                  checked={draft.daily_summary_enabled}
                  onChange={(e) => setDraft((d) => ({ ...d, daily_summary_enabled: e.target.checked }))}
                />
                <span>Gửi một tin tổng kết mỗi ngày lúc</span>
                <Input
                  type="time"
                  aria-label="Giờ gửi tin tổng kết"
                  disabled={!draft.daily_summary_enabled}
                  value={draft.daily_summary_time}
                  onChange={(e) => setDraft((d) => ({ ...d, daily_summary_time: e.target.value }))}
                />
              </div>
              <div className="settings-inline">
                <Button
                  size="sm"
                  onClick={async () => {
                    setTgError(null);
                    try {
                      const res = await api.dailySummarySendTest();
                      setBanner({ kind: res.ok ? "ok" : "err", text: res.message });
                    } catch (err) {
                      reportError(err);
                    }
                  }}
                >
                  Gửi thử tổng kết
                </Button>
              </div>
            </SettingsBlock>

            <SettingsBlock title="Thông báo hệ điều hành" description="Hiện thông báo trên màn hình máy tính khi có tin mới.">
              <label className="settings-check">
                <input
                  type="checkbox"
                  checked={draft.os_notifications_enabled}
                  onChange={(e) => setDraft((d) => ({ ...d, os_notifications_enabled: e.target.checked }))}
                />
                <span>Bật thông báo màn hình</span>
              </label>
            </SettingsBlock>
          </div>

          <SectionFooter label="Thông báo" dirty={isSectionDirty("notifications")} onCancel={() => revertSection("notifications")}>
            <Button
              variant="primary"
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
          </SectionFooter>

          <div className="settings-card">
            <SettingsBlock title="Telegram" description="Kết nối bot riêng của bạn. Token được lưu trong kho khoá hệ điều hành.">
              <ol className="notif-steps">
                <li>
                  Bấm{" "}
                  <Button size="sm" onClick={() => openSafeSetupUrl("https://t.me/BotFather")}>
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
              <div className="settings-inline">
                <Input
                  type="password"
                  className="notif-token"
                  aria-label="Mã Bot Token"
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
                      reportError(err);
                    }
                  }}
                >
                  Kết nối Bot
                </Button>
              </div>
              {tgError && (
                <div role="alert" className="settings-note is-bad">
                  {tgError}
                </div>
              )}
              {tgSetupStatus?.waiting_for_start && tgSetupStatus.bot_username && (
                <div role="status" className="settings-note is-info">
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
            </SettingsBlock>

            <SettingsBlock title={`Kênh đang nhận tin (${channels.length})`} description="Gỡ một kênh thì radar dùng kênh đó ngừng gửi tới đó.">
              {channels.length === 0 ? (
                <p className="settings-muted">Chưa có kênh nào.</p>
              ) : (
                <ul className="notif-channel-list">
                  {channels.map((ch) => (
                    <li key={ch.id}>
                      <span className={`settings-chip ${ch.state === "ok" ? "is-ok" : "is-bad"}`}>{ch.kind === "telegram" ? "Telegram" : "Webhook"}</span>
                      <span className="notif-channel-name">
                        <strong>{ch.name}</strong>
                        {ch.config.url && <span className="settings-muted">{ch.config.url}</span>}
                        {ch.state !== "ok" && ch.last_error && <span className="settings-muted">{ch.last_error}</span>}
                      </span>
                      <Button
                        size="sm"
                        aria-label={`Gỡ kênh ${ch.name}`}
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
              )}
            </SettingsBlock>

            <SettingsBlock
              title="Webhook"
              description="Gói Chuyên nghiệp. Chỉ nhận https:// hoặc http://localhost."
            >
              <label className="settings-check">
                <input type="checkbox" checked={whPrivacyAck} onChange={(e) => setWhPrivacyAck(e.target.checked)} />
                <span>
                  Tôi hiểu khi bật Webhook, nội dung bài viết và thông tin liên hệ trích được sẽ rời máy tính tới
                  địa chỉ máy chủ tôi cấu hình.
                </span>
              </label>
              <div className="settings-webhook-fields">
                <Input
                  type="text"
                  aria-label="Tên Webhook"
                  placeholder="Tên gợi nhớ Webhook"
                  value={whName}
                  onChange={(e) => setWhName(e.target.value)}
                />
                <Input
                  type="url"
                  aria-label="Địa chỉ Webhook"
                  placeholder="https://crm.example.com/webhooks/dealsonar"
                  value={whUrl}
                  onChange={(e) => setWhUrl(e.target.value)}
                />
                <Input
                  type="password"
                  aria-label="Mã bảo mật Webhook"
                  placeholder="Mã bảo mật xác thực (tùy chọn)"
                  value={whSecret}
                  onChange={(e) => setWhSecret(e.target.value)}
                />
              </div>
              <div className="settings-inline">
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
                      setBanner({ kind: "err", text: err instanceof Error ? err.message : String(err) });
                    }
                  }}
                >
                  Thêm Webhook
                </Button>
              </div>
            </SettingsBlock>
          </div>
        </div>

        <aside className="notif-preview" aria-label="Xem trước tin sẽ gửi">
          <div className="settings-label">Xem trước tin sẽ gửi</div>
          <div className="notif-chat">
            <div className="notif-bubble">
              <div className="notif-bubble-title">{previewRadar?.name ?? "Tên radar"}</div>
              <div>Bán Vios 2019 số tự động, chính chủ</div>
              <div className="notif-bubble-meta">0912 345 488</div>
              <div className="notif-bubble-meta">
                • Giá: 385 triệu
                <br />• Khu vực: Cầu Giấy
              </div>
              <div className="notif-bubble-meta">Xe cũ Hà Nội · Anh Minh · 8 phút trước</div>
              <div className="notif-bubble-meta">Cũng xuất hiện ở 2 group khác</div>
            </div>
            <div className="notif-bubble-actions" aria-hidden="true">
              <span>Mở bài viết</span>
              <span>Zalo</span>
              <span>Đúng</span>
              <span>Sai</span>
            </div>
          </div>
          <p className="settings-muted">Minh hoạ theo mẫu tin Telegram. Trường hiện trong tin do từng radar chọn.</p>
          <div className="settings-inline">
            <Button onClick={() => void sendTest()}>Gửi tin thử</Button>
          </div>
        </aside>
      </div>
    </div>
  );
};
