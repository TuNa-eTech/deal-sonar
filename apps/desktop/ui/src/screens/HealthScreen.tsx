import React, { useCallback, useEffect, useState } from "react";
import { NewsFlowStatus } from "../components/NewsFlowStatus";
import { AccountSafetyLog } from "../components/AccountSafetyLog";
import { OperationStatus } from "../components/OperationStatus";
import { api } from "../lib/api";
import {
  AI_STATE_LABELS,
  FACEBOOK_SESSION_LABELS,
  formatExactTime,
  formatRelativeTime,
} from "../lib/format";
import { openSafeSetupUrl } from "../lib/security";
import type { AiUsageStats, CrawlRun, FunnelStats, HealthStatus } from "../types/ipc";
import { FunnelChart } from "../components/FunnelChart";
import { Badge, Button, Card, Input } from "../components/ui";

interface HealthScreenProps {
  health: HealthStatus | null;
  onRefreshHealth: () => Promise<void>;
}

export const HealthScreen: React.FC<HealthScreenProps> = ({
  health,
  onRefreshHealth,
}) => {
  const [crawlRuns, setCrawlRuns] = useState<CrawlRun[]>([]);
  const [aiUsage, setAiUsage] = useState<AiUsageStats | null>(null);
  const [funnel, setFunnel] = useState<FunnelStats | null>(null);
  const [checkResult, setCheckResult] = useState<{ok: boolean; text: string} | null>(null);
  const [checking, setChecking] = useState(false);
  const [diagMsg, setDiagMsg] = useState<string | null>(null);
  const [customExtId, setCustomExtId] = useState("");
  const [pairingMsg, setPairingMsg] = useState<string | null>(null);
  const [enablingAutoScan, setEnablingAutoScan] = useState(false);

  const AI_PROVIDER_NAMES: Record<string, string> = {
    claude_cli: "Claude",
    codex_cli: "Codex",
    agy_cli: "Antigravity",
  };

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

  const maxDailyItems = Math.max(
    1,
    ...(aiUsage?.daily.map((d) => d.items) ?? [1])
  );
  const droppedTotal = crawlRuns.reduce((sum, run) => sum + (run.posts_dropped ?? 0), 0);

  const fbSessionState = health?.facebook_session ?? "unknown";
  const aiState = health?.ai_state ?? "not_configured";
  const providerLabel = health?.ai_provider
    ? (AI_PROVIDER_NAMES[health.ai_provider] ?? health.ai_provider)
    : "chưa chọn";

  return (
    <div className="health-workspace">
      <div className="screen-header">
        <div>
          <h1 className="screen-title">Kết nối & Chẩn đoán</h1>
          <p className="screen-subtitle">
            Giám sát 4 thành phần cốt lõi, trạng thái thu thập và kênh nhận tin
          </p>
        </div>

        <div className="management-header-actions">
          <Button
            disabled={checking}
            onClick={() => void handleRecheck()}
          >
            {checking ? "Đang kiểm tra…" : "Chạy lại kiểm tra"}
          </Button>
          <Button variant="primary" onClick={() => void handleCreateBundle()}>
            Tạo gói chẩn đoán
          </Button>
        </div>
      </div>

      {checkResult && <div role={checkResult.ok ? "status" : "alert"} className={`health-banner ${checkResult.ok ? "info" : "danger"}`}>{checkResult.text}</div>}
      {diagMsg && (
        <div className="health-banner info" style={{ borderRadius: 6, marginBottom: 14 }}>
          <span>{diagMsg}</span>
        </div>
      )}

      {/* Tier 1: Core operational status & 4 connection lamps */}
      <OperationStatus health={health} onDiagnose={handleRecheck} />
      <div className="connection-ledger">
        <div className="connection-entry">
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 4 }}>
            <strong>1. Chrome Extension</strong>
          </div>
          <div>
            {health?.extension_connected
              ? `Đang kết nối (v${health.extension_version ?? "0.2.0"})`
              : "Mất kết nối, cần mở Chrome / bấm Thử lại trong popup tiện ích"}
          </div>
          {health?.extension_connected && health.automatic_scanning !== true && (
            <div style={{ marginTop: 8 }}>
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
            <div className="field-hint" role="status" style={{ marginTop: 6 }}>
              {health.extension_compat.message} {health.extension_compat.action}
            </div>
          )}
          {!health?.extension_connected && (
            <div style={{ marginTop: 8, display: "flex", gap: 6 }}>
              <Input
                type="text"
                style={{ fontSize: 12, padding: "4px 8px" }}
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
            <div className="field-hint" style={{ marginTop: 6 }}>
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
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 4 }}>
            <strong>2. Phiên Facebook</strong>
          </div>
          <div>
            {FACEBOOK_SESSION_LABELS[fbSessionState] ?? "Chưa xác định phiên"}
          </div>
          {health?.facebook_session !== "ok" && (
            <div style={{ marginTop: 8 }}>
              <Button
                size="sm"
                onClick={() => openSafeSetupUrl("https://www.facebook.com/")}
              >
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
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 4 }}>
            <strong>3. Trợ lý AI ({providerLabel})</strong>
          </div>
          <div>
            {AI_STATE_LABELS[aiState] ?? "Chưa kết nối"}
          </div>
          <div className="field-hint">
            Bài đang chờ AI: {health?.pending_ai_posts ?? 0} bài
          </div>
        </div>

        <div className="connection-entry">
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 4 }}>
            <strong>4. Kênh Telegram</strong>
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

      <NewsFlowStatus health={health} compact />

      {/* Tier 2: Collapsed technical details, logs & diagnostics */}
      <details className="health-advanced" style={{ marginTop: 18 }}>
        <summary style={{ cursor: "pointer", fontWeight: 600, fontSize: 14, marginBottom: 12 }}>
          Chi tiết kỹ thuật, nhật ký & chẩn đoán
        </summary>

        <NewsFlowStatus health={health} />
        <AccountSafetyLog health={health} />

        {/* AI Daily Usage & Funnel */}
        <div className="health-analytics">
          <Card >
            <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 10 }}>
              <strong style={{ fontSize: 14 }}>Mức dùng AI theo ngày (7 ngày qua)</strong>
              {aiUsage && (
                <Badge tone="primary">
                  Hôm nay: {aiUsage.today_items.toLocaleString("vi-VN")} /{" "}
                  {aiUsage.daily_cap.toLocaleString("vi-VN")} bài
                </Badge>
              )}
            </div>

            {aiUsage && (
              <>
                <div
                  style={{
                    display: "flex",
                    gap: 10,
                    alignItems: "flex-end",
                    height: 84,
                    marginBottom: 12,
                    padding: "6px 8px",
                    background: "var(--bg-subtle)",
                    borderRadius: 6,
                  }}
                >
                  {[...aiUsage.daily].reverse().map((d) => (
                    <div
                      key={d.date}
                      style={{
                        flex: 1,
                        display: "flex",
                        flexDirection: "column",
                        alignItems: "center",
                        gap: 4,
                      }}
                    >
                      <div
                        style={{
                          width: "100%",
                          maxWidth: 38,
                          height: `${Math.max(8, Math.round((d.items / maxDailyItems) * 54))}px`,
                          background: "var(--primary)",
                          borderRadius: "4px 4px 0 0",
                        }}
                        title={`${d.date}: ${d.items} bài (${d.calls} lời gọi)`}
                      />
                      <span style={{ fontSize: 12 }} className="text-muted">
                        {d.date.slice(5)}
                      </span>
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
          <strong style={{ display: "block", marginBottom: 10, fontSize: 14 }}>
            Lịch sử quét nhóm gần đây
          </strong>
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
                    <td>{run.reason}</td>
                    <td>
                      <Badge >{run.strategy ?? "—"}</Badge>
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
                      <Badge
                      >
                        {run.status}
                      </Badge>
                      {run.error && <div className="field-hint">{run.error}</div>}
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
