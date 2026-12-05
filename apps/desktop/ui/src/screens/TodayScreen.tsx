import React, { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useHotkeys } from "../lib/hotkeys";
import { saveWorkspace } from "../lib/workspace";
import { formatLocationValue, formatMoneyValue } from "../lib/format";
import { AgeChip } from "../components/AgeChip";
import { Button } from "../components/ui";
import type { HealthStatus, Lead, LocationValue, MoneyValue, Radar, Settings } from "../types/ipc";
import type { LeadQueue } from "./InboxScreen";

const QUEUE_LIMIT = 6;
const APPOINTMENT_LIMIT = 5;
const DAY = 24 * 60 * 60 * 1000;

function startOfDay(ts: number): number {
  const d = new Date(ts);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

function endOfDay(ts: number): number {
  return startOfDay(ts) + DAY - 1;
}

/** "Thứ Bảy, 5 tháng 12". */
export function formatTodayDate(ts: number): string {
  const d = new Date(ts);
  const weekday = d.getDay() === 0 ? "Chủ Nhật" : `Thứ ${["", "Hai", "Ba", "Tư", "Năm", "Sáu", "Bảy"][d.getDay()]}`;
  return `${weekday}, ${d.getDate()} tháng ${d.getMonth() + 1}`;
}

function isMoney(v: unknown): v is MoneyValue {
  return typeof v === "object" && v !== null && "min" in v && "currency" in v;
}

function isLocation(v: unknown): v is LocationValue {
  return typeof v === "object" && v !== null && "raw" in v && "province" in v;
}

/** The price and place a lead names, whatever the radar called those fields. */
export function leadPriceAndArea(lead: Lead): { price: string | null; area: string | null } {
  let price: string | null = null;
  let area: string | null = null;
  for (const field of Object.values(lead.fields ?? {})) {
    if (!price && isMoney(field.value)) price = formatMoneyValue(field.value);
    if (!area && isLocation(field.value)) area = formatLocationValue(field.value);
  }
  return { price, area };
}

function appointmentLabel(followUpAt: number, now: number): { text: string; tone: "danger" | "warning" | "" } {
  if (followUpAt < now) {
    const days = Math.floor((startOfDay(now) - startOfDay(followUpAt)) / DAY);
    if (days >= 1) return { text: `Quá hạn ${days} ngày`, tone: "danger" };
    const hours = Math.max(1, Math.floor((now - followUpAt) / 3_600_000));
    return { text: `Quá hạn ${hours} giờ`, tone: "danger" };
  }
  const time = new Date(followUpAt).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
  return { text: time, tone: followUpAt - now < 2 * 3_600_000 ? "warning" : "" };
}

function radarState(radar: Radar, health: HealthStatus | null): { label: string; tone: "success" | "warning" | "danger" | "" } {
  if (radar.status === "paused") return { label: "Tạm dừng", tone: "warning" };
  if (radar.status === "draft") return { label: "Bản nháp", tone: "" };
  if (radar.status === "archived") return { label: "Đã lưu trữ", tone: "" };
  const interrupted =
    !health?.extension_connected || health.facebook_session !== "ok" || health.crawl_paused || health.automatic_scanning === false;
  return interrupted ? { label: "Gián đoạn", tone: "danger" } : { label: "Đang chạy", tone: "success" };
}

interface TodayData {
  queue: Lead[];
  newTotal: number;
  appointments: Lead[];
  dueTotal: number;
  todayTotal: number;
  todayHandled: number;
}

interface TodayScreenProps {
  radars: Radar[];
  health: HealthStatus | null;
  settings: Settings;
  refreshToken: number;
  onOpenInbox: () => void;
  onOpenTable: () => void;
  onOpenHealth: () => void;
  onOpenRadars: () => void;
  onCreateRadar: () => void;
  onLeadChanged: () => void;
}

/**
 * The day at a glance: what to call first, which call-backs are due, whether every radar is
 * still collecting. Everything here is one click from the screen that acts on it.
 */
export const TodayScreen: React.FC<TodayScreenProps> = ({
  radars,
  health,
  settings,
  refreshToken,
  onOpenInbox,
  onOpenTable,
  onOpenHealth,
  onOpenRadars,
  onCreateRadar,
  onLeadChanged,
}) => {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  const [data, setData] = useState<TodayData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [focus, setFocus] = useState(0);
  const [message, setMessage] = useState("");
  const request = useRef(0);
  const rowRefs = useRef<Array<HTMLLIElement | null>>([]);

  const load = useCallback(async () => {
    const seq = ++request.current;
    setError(null);
    if (radars.length === 0) {
      setData({ queue: [], newTotal: 0, appointments: [], dueTotal: 0, todayTotal: 0, todayHandled: 0 });
      return;
    }
    const at = Date.now();
    try {
      const [queue, due, today, todayOpen] = await Promise.all([
        api.leadList({ status: ["new", "viewed"], expired: false, sort: { by: "created_at", dir: "desc" }, limit: QUEUE_LIMIT }),
        api.leadList({ follow_up_before: endOfDay(at), sort: { by: "follow_up_at", dir: "asc" }, limit: APPOINTMENT_LIMIT }),
        api.leadList({ since: startOfDay(at), include_weak: true, limit: 1 }),
        api.leadList({ since: startOfDay(at), include_weak: true, status: ["new", "viewed"], limit: 1 }),
      ]);
      if (seq !== request.current) return;
      setData({
        queue: queue.items,
        newTotal: queue.total,
        appointments: due.items.filter((l) => l.follow_up_at != null),
        dueTotal: due.total,
        todayTotal: today.total,
        todayHandled: today.total - todayOpen.total,
      });
    } catch (err) {
      if (seq === request.current) setError(String(err));
    }
  }, [radars.length]);

  useEffect(() => {
    void load();
  }, [load, refreshToken]);

  const queue = data?.queue ?? [];
  useEffect(() => {
    setFocus((f) => Math.min(f, Math.max(0, queue.length - 1)));
  }, [queue.length]);

  const openLead = (lead: Lead, queueKey: LeadQueue = "new") => {
    saveWorkspace("opportunity-queue", queueKey);
    saveWorkspace("opportunity-focus", lead.id);
    onOpenInbox();
  };

  const markContacted = async (lead: Lead) => {
    try {
      await api.leadSetStatus(lead.id, "contacted");
      setMessage(`Đã đánh dấu đã liên hệ: ${lead.summary}`);
      onLeadChanged();
      await load();
    } catch (err) {
      setError(String(err));
    }
  };

  const moveFocus = (delta: number) => {
    if (queue.length === 0) return;
    const next = Math.max(0, Math.min(queue.length - 1, focus + delta));
    setFocus(next);
    rowRefs.current[next]?.scrollIntoView?.({ block: "nearest" });
  };

  useHotkeys(queue.length > 0, {
    j: () => moveFocus(1),
    k: () => moveFocus(-1),
    e: () => {
      const lead = queue[focus];
      if (lead) void markContacted(lead);
    },
    Enter: () => {
      const lead = queue[focus];
      if (lead) openLead(lead);
    },
  });

  const activeRadars = radars.filter((r) => r.status === "active");
  const interrupted = activeRadars.filter((r) => radarState(r, health).tone === "danger").length;
  const overdue = (data?.appointments ?? []).filter((l) => (l.follow_up_at ?? 0) < now).length;
  const topRadar = [...activeRadars].sort((a, b) => (b.leads_24h ?? 0) - (a.leads_24h ?? 0))[0];

  const summaryParts = [
    `${data?.newTotal ?? 0} tin chưa xử lý`,
    `${data?.dueTotal ?? 0} lịch hẹn đến hạn`,
    interrupted > 0 ? `${interrupted} radar đang gián đoạn` : null,
  ].filter(Boolean);

  return (
    <div className="today-screen">
      <header className="screen-header today-header">
        <div>
          <div className="today-date">{formatTodayDate(now)}</div>
          <h1 className="screen-title">Hôm nay</h1>
          <p className="screen-subtitle">{data ? summaryParts.join(" · ") : "Đang tải…"}</p>
        </div>
        <div className="screen-actions">
          <Button onClick={onOpenTable}>Mở Bảng tin</Button>
          <Button
            variant="primary"
            onClick={() => {
              saveWorkspace("opportunity-queue", "new");
              onOpenInbox();
            }}
          >
            Xử lý liên tục
          </Button>
        </div>
      </header>

      {error && (
        <div role="alert" className="health-banner danger">
          <span>{error}</span>
          <Button size="sm" onClick={() => void load()}>
            Thử lại
          </Button>
        </div>
      )}
      {message && (
        <p role="status" className="field-hint today-message">
          {message}
        </p>
      )}

      {radars.length === 0 ? (
        <section className="today-card today-empty">
          <h2>Chưa có radar nào</h2>
          <p className="text-muted">Tạo radar đầu tiên để DealSonar bắt đầu đọc group và gom tin cho bạn.</p>
          <Button variant="primary" onClick={onCreateRadar}>
            Tạo radar
          </Button>
        </section>
      ) : (
        <div className="today-grid">
          <section className="today-card today-queue" aria-labelledby="today-queue-title">
            <div className="today-card-head">
              <div>
                <h2 id="today-queue-title">Tin cần xử lý</h2>
                <p className="field-hint">Mới nhất ở trên: gọi sớm thường thắng.</p>
              </div>
              <p className="today-keys" aria-hidden="true">
                <kbd className="kbd">J</kbd>
                <kbd className="kbd">K</kbd> di chuyển <kbd className="kbd">E</kbd> đã liên hệ <kbd className="kbd">↵</kbd> mở
              </p>
            </div>
            {data && queue.length === 0 ? (
              <div className="today-none">Không còn tin cần xử lý.</div>
            ) : (
              <ul className="today-list">
                {queue.map((lead, index) => {
                  const { price, area } = leadPriceAndArea(lead);
                  return (
                    <li
                      key={lead.id}
                      ref={(el) => {
                        rowRefs.current[index] = el;
                      }}
                      className={`today-row ${index === focus ? "focus" : ""}`}
                      onMouseEnter={() => setFocus(index)}
                    >
                      <AgeChip postedAt={lead.post_created_at ?? lead.created_at} expiresAt={lead.expires_at} />
                      <div className="today-row-main">
                        <div className="today-row-title">{lead.summary}</div>
                        <div className="today-row-meta">
                          <span className="badge">{lead.radar_name}</span>
                          <span>{lead.source_name}</span>
                          {lead.is_weak_match && <span>khớp yếu</span>}
                        </div>
                        {lead.reason && <div className="today-row-reason">{lead.reason}</div>}
                      </div>
                      {(price || area) && (
                        <div className="today-row-value">
                          {price && <strong>{price}</strong>}
                          {area && <span>{area}</span>}
                        </div>
                      )}
                      <Button size="sm" onClick={() => openLead(lead)} aria-label={`Mở tin: ${lead.summary}`}>
                        Mở
                      </Button>
                    </li>
                  );
                })}
              </ul>
            )}
            {(data?.newTotal ?? 0) > queue.length && (
              <button
                type="button"
                className="today-more"
                onClick={() => {
                  saveWorkspace("opportunity-queue", "new");
                  onOpenInbox();
                }}
              >
                Xem cả {data?.newTotal} tin trong Hộp tin
              </button>
            )}
          </section>

          <aside className="today-side">
            <section className="today-card" aria-labelledby="today-appointments-title">
              <h2 id="today-appointments-title">Lịch hẹn</h2>
              {data && data.appointments.length === 0 ? (
                <div className="today-none">Không có lịch gọi lại đến hạn hôm nay.</div>
              ) : (
                <ul className="today-list compact">
                  {data?.appointments.map((lead) => {
                    const label = appointmentLabel(lead.follow_up_at!, now);
                    return (
                      <li key={lead.id}>
                        <button
                          type="button"
                          className="today-appointment"
                          onClick={() => openLead(lead, (lead.follow_up_at ?? 0) < now ? "overdue" : "due")}
                        >
                          <span className={`badge ${label.tone ? `badge-${label.tone}` : ""}`}>{label.text}</span>
                          <span className="today-appointment-body">
                            <strong>{lead.note?.trim() || lead.summary}</strong>
                            <span>
                              {lead.author_name} · {lead.radar_name}
                            </span>
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
              {overdue > 0 && <p className="field-hint">{overdue} lịch đã quá hạn, gọi những người này trước.</p>}
            </section>

            <section className="today-card" aria-labelledby="today-radars-title">
              <div className="today-card-head">
                <h2 id="today-radars-title">Radar</h2>
                <button type="button" className="today-link" onClick={onOpenRadars}>
                  Quản lý
                </button>
              </div>
              <ul className="today-list compact">
                {radars
                  .filter((r) => r.status !== "archived")
                  .map((radar) => {
                    const state = radarState(radar, health);
                    return (
                      <li key={radar.id} className="today-radar">
                        <span className="today-radar-body">
                          <strong>{radar.name}</strong>
                          <span>
                            {radar.source_ids.length} group · {radar.leads_24h ?? 0} tin trong 24 giờ
                          </span>
                        </span>
                        {state.tone === "danger" ? (
                          <button type="button" className="badge badge-danger today-radar-fix" onClick={onOpenHealth}>
                            {state.label}
                          </button>
                        ) : (
                          <span className={`badge ${state.tone ? `badge-${state.tone}` : ""}`}>{state.label}</span>
                        )}
                      </li>
                    );
                  })}
              </ul>
            </section>
          </aside>
        </div>
      )}

      {data && radars.length > 0 && (
        <section className="today-summary-line" aria-label="Tổng kết trong ngày">
          <strong>Tổng kết hôm nay</strong>
          <span className="text-muted">
            {data.todayTotal} tin mới · đã xử lý {data.todayHandled}/{data.todayTotal}
            {topRadar && (topRadar.leads_24h ?? 0) > 0 ? ` · radar “${topRadar.name}” đóng góp nhiều tin nhất` : ""}
          </span>
          <span className="text-muted">
            {settings.daily_summary_enabled ? `Cũng gửi qua Telegram lúc ${settings.daily_summary_time}` : "Tổng kết cuối ngày qua Telegram đang tắt"}
          </span>
        </section>
      )}
    </div>
  );
};
