import React, { useCallback, useEffect, useState } from "react";
import { NewsFlowStatus } from "../components/NewsFlowStatus";
import { AccountSafetyLog } from "../components/AccountSafetyLog";
import { operationState } from "../components/OperationStatus";
import { api } from "../lib/api";
import {
  AI_STATE_LABELS,
  FACEBOOK_SESSION_LABELS,
  formatExactTime,
  formatRelativeTime,
} from "../lib/format";
import { formatDuration, journeySteps } from "../lib/newsFlow";
import { openSafeSetupUrl } from "../lib/security";
import type { AiUsageStats, CrawlRun, FirstNewsStatus, FunnelStats, HealthStatus } from "../types/ipc";
import { FunnelChart } from "../components/FunnelChart";
import { Badge, Button, Card, Input } from "../components/ui";
import type { BadgeTone } from "../components/ui/Badge";

interface HealthScreenProps {
  health: HealthStatus | null;
  onRefreshHealth: () => Promise<void>;
}

const AI_PROVIDER_NAMES: Record<string, string> = {
  claude_cli: "Claude",
  codex_cli: "Codex",
  agy_cli: "Antigravity",
};

const RUN_REASON_LABELS: Record<CrawlRun["reason"], string> = {
  scheduled: "Theo lịch",
  manual: "Bấm quét",
  preview: "Xem trước radar",
  passive: "Khi lướt Facebook",
};

const RUN_STATUS: Record<CrawlRun["status"], { label: string; tone: BadgeTone }> = {
  ok: { label: "Thành công", tone: "success" },
  empty: { label: "Không có bài mới", tone: "neutral" },
  blocked: { label: "Bị chặn", tone: "danger" },
  error: { label: "Lỗi", tone: "danger" },
};

type StageKind = "ok" | "warn" | "fail" | "idle";

interface Stage {
  n: string;
  name: string;
  kind: StageKind;
  state: string;
  evidence: string;
  fix?: { label: string; run: () => void };
}

const STAGE_TONE: Record<StageKind, BadgeTone> = { ok: "success", warn: "warning", fail: "danger", idle: "neutral" };

const n = (value: number) => value.toLocaleString("vi-VN");

function clock(ts: number): string {
  return new Date(ts).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
}

/** When today's AI allowance runs out at today's pace; null when it lasts the day. */
function quotaRunsOutAt(usage: AiUsageStats, now: number): number | null {
  if (usage.daily_cap <= 0 || usage.today_items <= 0) return null;
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  const elapsed = now - midnight.getTime();
  if (elapsed < 15 * 60_000) return null;
  const remaining = Math.max(0, usage.daily_cap - usage.today_items);
  const at = now + remaining / (usage.today_items / elapsed);
  return at < midnight.getTime() + 24 * 3_600_000 ? at : null;
}

export const HealthScreen: React.FC<HealthScreenProps> = ({
  health,
  onRefreshHealth,
}) => {
  const [crawlRuns, setCrawlRuns] = useState<CrawlRun[]>([]);
  const [aiUsage, setAiUsage] = useState<AiUsageStats | null>(null);
  const [funnel, setFunnel] = useState<FunnelStats | null>(null);
  const [firstNews, setFirstNews] = useState<FirstNewsStatus | null>(null);
  const [checkResult, setCheckResult] = useState<{ok: boolean; text: string} | null>(null);
  const [checking, setChecking] = useState(false);
  const [diagMsg, setDiagMsg] = useState<string | null>(null);
  const [customExtId, setCustomExtId] = useState("");
  const [pairingMsg, setPairingMsg] = useState<string | null>(null);
  const [enablingAutoScan, setEnablingAutoScan] = useState(false);

  const loadAll = useCallback(async () => {
    const [runs, usage, fn] = await Promise.all([
      api.crawlRunList(null, 30),
      api.aiUsageGet(7),
      api.radarStats(null, 7),
    ]);
    setCrawlRuns(runs);
    setAiUsage(usage);
    setFunnel(fn);
  }, []);

  useEffect(() => {
    void loadAll().catch(error => setCheckResult({ok: false, text: String(error)}));
  }, [loadAll]);

  useEffect(() => {
    void api.firstNewsStatus().then(setFirstNews).catch(() => setFirstNews(null));
  }, [health?.checked_at]);

  const handleRecheck = async () => {
    setChecking(true);
    setCheckResult(null);
    try {
      const chrome = await api.chromeConnect(
        customExtId.trim() ? { extension_id: customExtId.trim() } : undefined
      );
      const probes = await api.aiProbe();
      await onRefreshHealth();
      await loadAll();
      const ready = Object.values(probes).some(p => p.installed && p.authenticated);
      setCheckResult({ok: true, text: `Chrome: ${chrome.extension_connected ? "đã kết nối" : "chưa kết nối"} · Facebook: ${chrome.facebook_session === "ok" ? "sẵn sàng" : "cần kiểm tra"} · AI: ${ready ? "có CLI sẵn sàng" : "chưa có CLI sẵn sàng"}.`});
    } catch (error) {
      const message = error && typeof error === "object" && "message" in error ? String(error.message) : String(error);
      setCheckResult({ok: false, text: `Kiểm tra chưa hoàn tất. ${message}`});
    } finally {
      setChecking(false);
    }
  };

  const handlePairExtensionId = async () => {
    setChecking(true);
    setPairingMsg(null);
    try {
      const res = await api.chromeConnect(
        customExtId.trim() ? { extension_id: customExtId.trim() } : undefined
      );
      setPairingMsg(`${res.message} (${res.manifest_path})`);
      await onRefreshHealth();
    } catch (err) {
      setPairingMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setChecking(false);
    }
  };

  const handleCreateBundle = async () => {
    const res = await api.diagnosticBundleCreate();
    setDiagMsg(
      `Đã tạo gói chẩn đoán (đã xoá token & nội dung bài): ${res.path} (${Math.round(
        res.size_bytes / 1024
      )} KB)`
    );
  };

  const handleEnableAutoScan = async () => {
    setEnablingAutoScan(true);
    setCheckResult(null);
    try {
      await api.chromeSetAutomaticScanning(true);
      await onRefreshHealth();
      setCheckResult({ ok: true, text: "Đã bật quét tự động." });
    } catch (error) {
      const message =
        error && typeof error === "object" && "message" in error
          ? String(error.message)
          : String(error);
      setCheckResult({ ok: false, text: `Không thể bật quét tự động. ${message}` });
    } finally {
      setEnablingAutoScan(false);
    }
  };

  const openFacebook = () => openSafeSetupUrl("https://www.facebook.com/");
  const scrollToQuota = () => document.getElementById("health-ai-quota")?.scrollIntoView?.({ block: "nearest" });

  const maxDailyItems = Math.max(
    1,
    ...(aiUsage?.daily.map((d) => d.items) ?? [1])
  );
  const droppedTotal = crawlRuns.reduce((sum, run) => sum + (run.posts_dropped ?? 0), 0);
  const failedRuns = crawlRuns.filter((run) => run.status === "blocked" || run.status === "error").length;

  const fbSessionState = health?.facebook_session ?? "unknown";
  const aiState = health?.ai_state ?? "not_configured";
  const providerLabel = health?.ai_provider
    ? (AI_PROVIDER_NAMES[health.ai_provider] ?? health.ai_provider)
    : "chưa chọn";

  // ---- Root cause: the one thing that explains the most warnings ----
  const root = operationState(health);
  const rootTone = root.tone === "info" ? "ok" : root.tone;
  const rootFix: { label: string; run: () => void } | null = !health
    ? null
    : health.extension_compat || !health.extension_connected
      ? { label: "Kiểm tra lại kết nối Chrome", run: () => void handleRecheck() }
      : health.facebook_session !== "ok"
        ? { label: "Mở Chrome để đăng nhập lại", run: openFacebook }
        : health.crawl_paused || health.automatic_scanning == null
          ? { label: "Kiểm tra lại kết nối Chrome", run: () => void handleRecheck() }
          : null;

  // ---- The six stages a post goes through before it reaches the user ----
  const connected = Boolean(health?.extension_connected);
  const sessionOk = health?.facebook_session === "ok";
  const stages: Stage[] = [
    {
      n: "01",
      name: "Nguồn",
      kind: health?.extension_compat ? "warn" : connected ? "ok" : "fail",
      state: health?.extension_compat ? "Cần cập nhật" : connected ? "Ổn" : "Lỗi",
      evidence: connected
        ? `Tiện ích Chrome đang chạy${health?.extension_version ? ` (v${health.extension_version})` : ""}${health?.runtime_checked_at ? `, báo lúc ${clock(health.runtime_checked_at)}` : ""}`
        : "Tiện ích Chrome không trả lời. Mở Chrome có tiện ích DealSonar.",
    },
    {
      n: "02",
      name: "Thu thập",
      kind: !sessionOk ? "fail" : health?.crawl_paused ? "warn" : health?.automatic_scanning === false ? "warn" : "ok",
      state: !sessionOk ? "Lỗi" : health?.crawl_paused ? "Tạm dừng" : health?.automatic_scanning === false ? "Thủ công" : "Ổn",
      evidence: !sessionOk
        ? "Phiên Facebook trên Chrome cần đăng nhập hoặc xác minh lại"
        : [
            health?.last_crawl_at ? `Quét thành công ${formatRelativeTime(health.last_crawl_at)}` : "Chưa có lần quét thành công",
            crawlRuns.length > 0 ? `${failedRuns}/${crawlRuns.length} lượt gần nhất bị lỗi` : null,
          ].filter(Boolean).join(" · "),
      fix: !sessionOk ? { label: "Đăng nhập lại Facebook", run: openFacebook } : undefined,
    },
    {
      n: "03",
      name: "Lọc",
      kind: funnel && funnel.posts_captured === 0 ? "idle" : "ok",
      state: funnel && funnel.posts_captured === 0 ? "Chưa có bài" : "Ổn",
      evidence: funnel
        ? `7 ngày: ${n(funnel.posts_captured)} bài · ${n(funnel.dedup_dropped)} trùng · ${n(funnel.prefilter_dropped)} bị luật loại`
        : "Đang đọc số liệu…",
    },
    {
      n: "04",
      name: "Đánh giá",
      kind: aiState === "ok" ? "ok" : aiState === "error" ? "fail" : aiState === "not_configured" ? "idle" : "warn",
      state: aiState === "ok" ? "Ổn" : aiState === "error" ? "Lỗi" : aiState === "not_configured" ? "Chưa bật" : "Chậm",
      evidence: `${n(health?.pending_ai_posts ?? 0)} bài chờ AI${aiUsage ? ` · hôm nay đã chấm ${n(aiUsage.today_items)} bài` : ""}`,
      fix:
        aiState === "rate_limited" || aiState === "daily_cap_reached"
          ? { label: "Xem hạn mức", run: scrollToQuota }
          : aiState === "error" || aiState === "not_configured"
            ? { label: "Mở cài đặt AI", run: () => { location.hash = "settings"; } }
            : undefined,
    },
    {
      n: "05",
      name: "Tin",
      kind: funnel && funnel.leads_created === 0 ? "idle" : "ok",
      state: funnel && funnel.leads_created === 0 ? "Chưa có tin" : "Ổn",
      evidence: funnel
        ? `7 ngày: ${n(funnel.leads_created)} tin · ${n(funnel.leads_weak)} khớp yếu${firstNews?.last_lead_at ? ` · tin mới nhất ${clock(firstNews.last_lead_at)}` : ""}`
        : "Đang đọc số liệu…",
    },
    {
      n: "06",
      name: "Giao thông báo",
      kind: health?.telegram_state === "error" || (health?.outbox_failed ?? 0) > 0 ? "fail" : health?.telegram_state === "ok" ? "ok" : "idle",
      state: health?.telegram_state === "error" || (health?.outbox_failed ?? 0) > 0 ? "Lỗi" : health?.telegram_state === "ok" ? "Ổn" : "Chưa bật",
      evidence:
        health?.telegram_state === "ok" || health?.telegram_state === "error"
          ? `Telegram ${health.telegram_channel_count} kênh${funnel ? ` · đã gửi ${n(funnel.leads_notified)} tin trong 7 ngày` : ""} · ${health.outbox_pending} chờ gửi, ${health.outbox_failed} lỗi`
          : "Chưa nối Telegram. Tin vẫn xem được trong ứng dụng.",
      fix:
        health?.telegram_state !== "ok" || (health?.outbox_failed ?? 0) > 0
          ? { label: "Mở cài đặt thông báo", run: () => { location.hash = "settings/notifications"; } }
          : undefined,
    },
  ];

  // ---- AI allowance ----
  const cap = aiUsage?.daily_cap ?? 0;
  const left = aiUsage ? Math.max(0, cap - aiUsage.today_items) : 0;
  const leftShare = cap > 0 ? left / cap : 1;
  const runsOutAt = aiUsage ? quotaRunsOutAt(aiUsage, Date.now()) : null;

  const steps = firstNews ? journeySteps(firstNews) : [];

  return (
    <div className="health-workspace">
      <header className="screen-header health-header">
        <div>
          <div className="health-eyebrow">Vì sao hôm nay ít tin?</div>
          <h1 className="screen-title">Kết nối</h1>
          <p className="screen-subtitle">
            Xem tin đi qua từng chặng, chặng nào đang dừng và cách sửa.
          </p>
        </div>

        <div className="management-header-actions">
          <Button onClick={() => void handleCreateBundle()}>
            Tạo gói chẩn đoán
          </Button>
          <Button
            disabled={checking}
            onClick={() => void handleRecheck()}
          >
            {checking ? "Đang kiểm tra…" : "Chạy lại kiểm tra"}
          </Button>
        </div>
      </header>

      {checkResult && <div role={checkResult.ok ? "status" : "alert"} className={`health-banner ${checkResult.ok ? "info" : "danger"}`}>{checkResult.text}</div>}
      {diagMsg && (
        <div className="health-banner info">
          <span>{diagMsg}</span>
        </div>
      )}

      <section className={`health-root ${rootTone}`} aria-label="Sự cố gốc">
        <div className="health-root-text">
          <strong>{rootTone === "ok" ? root.label : `Sự cố gốc: ${root.label}`}</strong>
          <span>{root.detail}</span>
          <small>
            {health?.last_crawl_at
              ? `Quét thành công ${formatRelativeTime(health.last_crawl_at)}`
              : "Chưa có lần quét thành công được ghi nhận"}
          </small>
        </div>
        {rootFix && (
          <Button variant="primary" disabled={checking} onClick={rootFix.run}>
            {rootFix.label}
          </Button>
        )}
      </section>

      <section aria-labelledby="health-stages-title">
        <h2 id="health-stages-title" className="health-label">Tin đi qua 6 chặng</h2>
        <ol className="health-stages">
          {stages.map((stage) => (
            <li key={stage.n} className={`health-stage ${stage.kind}`}>
              <div className="health-stage-top">
                <span className="health-stage-n">{stage.n}</span>
                <Badge tone={STAGE_TONE[stage.kind]}>{stage.state}</Badge>
              </div>
              <strong className="health-stage-name">{stage.name}</strong>
              <p className="health-stage-ev">{stage.evidence}</p>
              {stage.fix && (
                <Button size="sm" className="health-stage-fix" onClick={stage.fix.run}>
                  {stage.fix.label}
                </Button>
              )}
            </li>
          ))}
        </ol>
      </section>

      <div className="health-split">
        <div className="health-main">
          <NewsFlowStatus health={health} compact />

          <section aria-labelledby="health-connections-title">
            <h2 id="health-connections-title" className="health-label">Bốn kết nối</h2>
            <div className="connection-ledger">
              <div className="connection-entry">
                <div className="connection-entry-head">
                  <strong>1. Chrome Extension</strong>
                  <Badge tone={health?.extension_connected ? "success" : "danger"}>{health?.extension_connected ? "Ổn" : "Lỗi"}</Badge>
                </div>
                <div>
                  {health?.extension_connected
                    ? `Đang kết nối (v${health.extension_version ?? "0.2.0"})`
                    : "Mất kết nối, cần mở Chrome / bấm Thử lại trong popup tiện ích"}
                </div>
                {health?.extension_connected && health.automatic_scanning !== true && (
                  <div>
                    <Button
                      size="sm"
                      variant="primary"
                      disabled={enablingAutoScan}
                      onClick={() => void handleEnableAutoScan()}
                    >
                      {enablingAutoScan ? "Đang bật…" : "Bật quét tự động"}
                    </Button>
                  </div>
                )}
                {health?.extension_compat && (
                  <div className="field-hint" role="status">
                    {health.extension_compat.message} {health.extension_compat.action}
                  </div>
                )}
                {!health?.extension_connected && (
                  <div className="connection-pair">
                    <Input
                      type="text"
                      placeholder="Extension ID tuỳ chỉnh (tuỳ chọn)"
                      value={customExtId}
                      onChange={(e) => setCustomExtId(e.target.value)}
                    />
                    <Button
                      size="sm"
                      disabled={checking}
                      onClick={() => void handlePairExtensionId()}
                    >
                      Ghép nối
                    </Button>
                  </div>
                )}
                {pairingMsg && (
                  <div className="field-hint">
                    {pairingMsg}
                  </div>
                )}
                {droppedTotal > 0 && (
                  <div className="field-hint" role="status">
                    Tiện ích phải bỏ {droppedTotal.toLocaleString("vi-VN")} bài (hàng đợi đầy) trong{" "}
                    {crawlRuns.length} lượt quét gần nhất. Giữ DealSonar mở khi Chrome đang quét để
                    bài được chuyển kịp.
                  </div>
                )}
              </div>

              <div className="connection-entry">
                <div className="connection-entry-head">
                  <strong>2. Phiên Facebook</strong>
                  <Badge tone={sessionOk ? "success" : "danger"}>{sessionOk ? "Ổn" : "Lỗi"}</Badge>
                </div>
                <div>
                  {FACEBOOK_SESSION_LABELS[fbSessionState] ?? "Chưa xác định phiên"}
                </div>
                {health?.facebook_session !== "ok" && (
                  <div>
                    <Button size="sm" onClick={openFacebook}>
                      Mở Facebook trong Chrome
                    </Button>
                  </div>
                )}
                <div className="field-hint">
                  Tải trang: {health?.page_loads_last_hour ?? 0}/90 giờ · {health?.page_loads_today ?? 0}
                  /900 ngày
                </div>
              </div>

              <div className="connection-entry">
                <div className="connection-entry-head">
                  <strong>3. Trợ lý AI ({providerLabel})</strong>
                  <Badge tone={STAGE_TONE[stages[3]!.kind]}>{stages[3]!.state}</Badge>
                </div>
                <div>
                  {AI_STATE_LABELS[aiState] ?? "Chưa kết nối"}
                </div>
                <div className="field-hint">
                  Bài đang chờ AI: {health?.pending_ai_posts ?? 0} bài
                </div>
              </div>

              <div className="connection-entry">
                <div className="connection-entry-head">
                  <strong>4. Kênh Telegram</strong>
                  <Badge tone={STAGE_TONE[stages[5]!.kind]}>{stages[5]!.state}</Badge>
                </div>
                <div>
                  {health?.telegram_state === "ok"
                    ? `Đang hoạt động (${health.telegram_channel_count} kênh)`
                    : health?.telegram_state === "error"
                      ? "Đang gặp lỗi"
                      : "Chưa kết nối"}
                </div>
                <div className="field-hint">
                  Hộp gửi đi chờ: {health?.outbox_pending ?? 0} · Lỗi: {health?.outbox_failed ?? 0}
                </div>
              </div>
            </div>
          </section>
        </div>

        <aside className="health-aside">
          <section id="health-ai-quota" className="health-card" aria-labelledby="health-quota-title">
            <h2 id="health-quota-title" className="health-label">Hạn mức AI hôm nay</h2>
            {!aiUsage ? (
              <p className="field-hint">Đang đọc mức dùng AI…</p>
            ) : cap <= 0 ? (
              <p className="health-quota-note">
                Không đặt giới hạn. Hôm nay đã chấm {n(aiUsage.today_items)} bài.
              </p>
            ) : (
              <>
                <div className="health-quota-figure">
                  <span>{n(left)}</span>
                  <span className="text-muted">/ {n(cap)} bài còn lại</span>
                </div>
                <div
                  className="health-meter"
                  role="meter"
                  aria-label="Hạn mức AI còn lại"
                  aria-valuemin={0}
                  aria-valuemax={cap}
                  aria-valuenow={left}
                >
                  <i className={leftShare < 0.4 ? "low" : undefined} style={{ width: `${Math.round(leftShare * 100)}%` }} />
                </div>
                <p className="health-quota-note">
                  {left === 0 ? (
                    "Đã dùng hết hạn mức hôm nay. Bài mới chờ tới ngày mai hoặc tới khi tăng hạn mức trong Cài đặt."
                  ) : runsOutAt ? (
                    <>
                      Với tốc độ hiện tại, hạn mức cạn khoảng <strong>{clock(runsOutAt)}</strong>. Giảm tải bằng bộ luật
                      trước AI cho radar hoặc bỏ các group ít ra tin.
                    </>
                  ) : (
                    "Với tốc độ hiện tại, hạn mức đủ dùng tới hết ngày."
                  )}
                </p>
              </>
            )}
          </section>

          {steps.length > 0 && (
            <section className="health-card" aria-labelledby="health-journey-title">
              <h2 id="health-journey-title" className="health-label">Từ lúc cài đến tin đầu tiên</h2>
              <ol className="health-journey">
                {steps.map((step) => (
                  <li key={step.id} data-reached={step.at != null}>
                    <span>{step.label}</span>
                    {step.at != null && step.id !== "installed" && step.sinceInstallMs != null && (
                      <small>sau {formatDuration(step.sinceInstallMs)}</small>
                    )}
                  </li>
                ))}
              </ol>
            </section>
          )}
        </aside>
      </div>

      <details className="health-advanced">
        <summary>Chi tiết kỹ thuật, nhật ký & chẩn đoán</summary>

        <NewsFlowStatus health={health} />
        <AccountSafetyLog health={health} />

        {/* AI Daily Usage & Funnel */}
        <div className="health-analytics">
          <Card>
            <div className="health-usage-head">
              <strong>Mức dùng AI theo ngày (7 ngày qua)</strong>
              {aiUsage && (
                <Badge tone="primary">
                  Hôm nay: {aiUsage.today_items.toLocaleString("vi-VN")} /{" "}
                  {aiUsage.daily_cap.toLocaleString("vi-VN")} bài
                </Badge>
              )}
            </div>

            {aiUsage && (
              <>
                <div className="health-usage-bars">
                  {[...aiUsage.daily].reverse().map((d) => (
                    <div key={d.date} className="health-usage-day">
                      <div
                        className="health-usage-bar"
                        style={{ height: `${Math.max(8, Math.round((d.items / maxDailyItems) * 54))}px` }}
                        title={`${d.date}: ${d.items} bài (${d.calls} lời gọi)`}
                      />
                      <span className="text-muted">{d.date.slice(5)}</span>
                    </div>
                  ))}
                </div>

                <table className="crm-table">
                  <thead>
                    <tr>
                      <th>Ngày</th>
                      <th>Lời gọi</th>
                      <th>Bài chấm</th>
                      <th>Token (vào / ra)</th>
                      <th>Tỉ lệ lên AI</th>
                    </tr>
                  </thead>
                  <tbody>
                    {aiUsage.daily.map((d) => (
                      <tr key={d.date}>
                        <td>{d.date}</td>
                        <td>{d.calls}</td>
                        <td>{d.items.toLocaleString("vi-VN")}</td>
                        <td>
                          {d.input_tokens.toLocaleString("vi-VN")} /{" "}
                          {d.output_tokens.toLocaleString("vi-VN")}
                        </td>
                        <td>{d.ai_escalation_pct}%</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </>
            )}
          </Card>

          <FunnelChart stats={funnel} title="Phễu xử lý toàn hệ thống (7 ngày)" />
        </div>

        {/* Crawl Runs Log */}
        <div className="health-log">
          <h3>Lịch sử quét nhóm gần đây</h3>
          <div className="table-wrap">
            <table className="crm-table">
              <thead>
                <tr>
                  <th>Thời điểm</th>
                  <th>Group</th>
                  <th>Lý do</th>
                  <th>Chiến lược trích</th>
                  <th>Bài thấy / Bài mới</th>
                  <th>Trạng thái</th>
                </tr>
              </thead>
              <tbody>
                {crawlRuns.map((run) => (
                  <tr key={run.id}>
                    <td title={formatExactTime(run.started_at)}>
                      {formatRelativeTime(run.started_at)}
                    </td>
                    <td>{run.source_name}</td>
                    <td>{RUN_REASON_LABELS[run.reason] ?? run.reason}</td>
                    <td>
                      <Badge>{run.strategy ?? "—"}</Badge>
                    </td>
                    <td>
                      {run.posts_seen} thấy · <strong>{run.posts_new} mới</strong>
                      {run.posts_dropped > 0 && (
                        <div className="field-hint">
                          Tiện ích phải bỏ {run.posts_dropped.toLocaleString("vi-VN")} bài (hàng đợi đầy)
                        </div>
                      )}
                    </td>
                    <td>
                      <Badge tone={RUN_STATUS[run.status]?.tone ?? "neutral"}>
                        {RUN_STATUS[run.status]?.label ?? run.status}
                      </Badge>
                      {run.error && <div className="field-hint health-run-error">{run.error}</div>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </details>
    </div>
  );
};
