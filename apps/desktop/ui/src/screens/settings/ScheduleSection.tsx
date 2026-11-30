// 3. Crawl Policy & Active Hours (`02-extension.md §6.1`)

import React, { useEffect, useState } from "react";
import { api } from "../../lib/api";
import type { HealthStatus } from "../../types/ipc";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Button, Input } from "../../components/ui";

export const ScheduleSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const {
    draft,
    setDraft,
    section,
    setBanner,
    savePatch,
  } = s;

  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [togglingAutoScan, setTogglingAutoScan] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void api
      .healthGet()
      .then((h) => {
        if (!cancelled) setHealth(h);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [section]);

  return (
    <div className="settings-section" hidden={section!=="schedule"}>
      <h3 style={{ marginTop: 0 }}>3. Chính sách tần suất quét & Giờ hoạt động</h3>
      <p className="field-hint">
        Chặn cứng bất biến trong Extension: tối đa tuyệt đối 90 lần tải/giờ, 900 lần/ngày, tối
        thiểu 4 phút/group, tự dừng ngay khi phiên bất thường.
      </p>

      <div className="settings-fields">
        <div>
          <label className="field-label">Chu kỳ mỗi group (10–120 phút)</label>
          <Input
            type="number"
            min={10}
            max={120}
            value={draft.crawl_policy.group_interval_minutes}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                crawl_policy: {
                  ...d.crawl_policy,
                  group_interval_minutes: Math.min(120, Math.max(10, Number(e.target.value) || 15)),
                },
              }))
            }
          />
        </div>
        <div>
          <label className="field-label">Ngân sách tải/giờ (20–90)</label>
          <Input
            type="number"
            min={20}
            max={90}
            value={draft.crawl_policy.hourly_page_load_budget}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                crawl_policy: {
                  ...d.crawl_policy,
                  hourly_page_load_budget: Math.min(90, Math.max(20, Number(e.target.value) || 60)),
                },
              }))
            }
          />
        </div>
        <div>
          <label className="field-label">Ngân sách tải/ngày (100–900)</label>
          <Input
            type="number"
            min={100}
            max={900}
            value={draft.crawl_policy.daily_page_load_budget}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                crawl_policy: {
                  ...d.crawl_policy,
                  daily_page_load_budget: Math.min(900, Math.max(100, Number(e.target.value) || 600)),
                },
              }))
            }
          />
        </div>
        <div>
          <label className="field-label">Giờ hoạt động (Từ – Đến)</label>
          <div style={{ display: "flex", gap: 6 }}>
            <Input
              type="time"
              value={draft.crawl_policy.active_hours.from}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  crawl_policy: {
                    ...d.crawl_policy,
                    active_hours: { ...d.crawl_policy.active_hours, from: e.target.value },
                  },
                }))
              }
            />
            <Input
              type="time"
              value={draft.crawl_policy.active_hours.to}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  crawl_policy: {
                    ...d.crawl_policy,
                    active_hours: { ...d.crawl_policy.active_hours, to: e.target.value },
                  },
                }))
              }
            />
          </div>
        </div>
      </div>

      <div className="settings-toggle-row">
        <label style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="checkbox"
            checked={health?.automatic_scanning === true}
            disabled={!health?.extension_connected || togglingAutoScan}
            onChange={async (e) => {
              const checked = e.target.checked;
              setTogglingAutoScan(true);
              try {
                const updated = await api.chromeSetAutomaticScanning(checked);
                setHealth(updated);
                setBanner({
                  kind: "ok",
                  text: checked
                    ? "Đã bật quét tự động theo lịch."
                    : "Đã tắt quét tự động (chỉ quét khi bấm Quét ngay).",
                });
              } catch (err) {
                setBanner({
                  kind: "err",
                  text: err instanceof Error ? err.message : String(err),
                });
              } finally {
                setTogglingAutoScan(false);
              }
            }}
          />
          <span>Quét tự động theo lịch</span>
        </label>
        <label style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="checkbox"
            checked={draft.launch_at_login}
            onChange={(e) => setDraft((d) => ({ ...d, launch_at_login: e.target.checked }))}
          />
          <span>Mở DealSonar cùng máy tính</span>
        </label>
        <label style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="checkbox"
            checked={draft.crawl_policy.only_when_idle}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                crawl_policy: { ...d.crawl_policy, only_when_idle: e.target.checked },
              }))
            }
          />
          <span>Chỉ quét khi máy rảnh (idle)</span>
        </label>
      </div>
      {!health?.extension_connected && (
        <p className="field-hint" style={{ marginTop: -8, marginBottom: 12 }}>
          Chưa kết nối tiện ích Chrome — hãy mở Chrome và kết nối tiện ích trước khi bật quét tự động theo lịch.
        </p>
      )}

      <Button
        variant="primary" size="sm"
        onClick={() =>
          void savePatch({
            launch_at_login: draft.launch_at_login,
            crawl_policy: draft.crawl_policy,
          })
        }
      >
        Lưu chính sách quét
      </Button>
    </div>
  );
};
