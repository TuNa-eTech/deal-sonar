// 3. Crawl Policy & Active Hours (`02-extension.md §6.1`)

import React, { useEffect, useState } from "react";
import { api } from "../../lib/api";
import type { HealthStatus } from "../../types/ipc";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Button, Input } from "../../components/ui";
import { SectionFooter, SettingsBlock } from "./SettingsBlock";

export const ScheduleSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const {
    draft,
    setDraft,
    section,
    setBanner,
    savePatch,
    isSectionDirty,
    revertSection,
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

  const policy = draft.crawl_policy;
  const setPolicy = (patch: Partial<typeof policy>) =>
    setDraft((d) => ({ ...d, crawl_policy: { ...d.crawl_policy, ...patch } }));

  return (
    <div className="settings-section" hidden={section!=="schedule"}>
      <div className="settings-card">
        <SettingsBlock
          title="Nhịp quét"
          description="Tiện ích Chrome luôn chặn cứng: tối đa 90 lần tải/giờ, 900 lần/ngày, mỗi group cách nhau ít nhất 4 phút, tự dừng ngay khi phiên Facebook bất thường."
        >
          <div className="settings-grid">
            <label className="settings-field">
              <span className="field-label">Chu kỳ mỗi group (10–120 phút)</span>
              <Input
                type="number"
                min={10}
                max={120}
                value={policy.group_interval_minutes}
                onChange={(e) => setPolicy({ group_interval_minutes: Math.min(120, Math.max(10, Number(e.target.value) || 15)) })}
              />
            </label>
            <label className="settings-field">
              <span className="field-label">Ngân sách tải/giờ (20–90)</span>
              <Input
                type="number"
                min={20}
                max={90}
                value={policy.hourly_page_load_budget}
                onChange={(e) => setPolicy({ hourly_page_load_budget: Math.min(90, Math.max(20, Number(e.target.value) || 60)) })}
              />
            </label>
            <label className="settings-field">
              <span className="field-label">Ngân sách tải/ngày (100–900)</span>
              <Input
                type="number"
                min={100}
                max={900}
                value={policy.daily_page_load_budget}
                onChange={(e) => setPolicy({ daily_page_load_budget: Math.min(900, Math.max(100, Number(e.target.value) || 600)) })}
              />
            </label>
          </div>
        </SettingsBlock>

        <SettingsBlock title="Giờ hoạt động" description="Ngoài khung giờ này tiện ích không mở group nào.">
          <div className="settings-inline">
            <label className="settings-field">
              <span className="field-label">Từ</span>
              <Input
                type="time"
                aria-label="Giờ hoạt động từ"
                value={policy.active_hours.from}
                onChange={(e) => setPolicy({ active_hours: { ...policy.active_hours, from: e.target.value } })}
              />
            </label>
            <label className="settings-field">
              <span className="field-label">Đến</span>
              <Input
                type="time"
                aria-label="Giờ hoạt động đến"
                value={policy.active_hours.to}
                onChange={(e) => setPolicy({ active_hours: { ...policy.active_hours, to: e.target.value } })}
              />
            </label>
          </div>
        </SettingsBlock>

        <SettingsBlock
          title="Chạy tự động"
          description={
            health?.extension_connected
              ? "Quét theo lịch bật ngay khi bấm, không cần lưu."
              : "Chưa kết nối tiện ích Chrome. Mở Chrome và kết nối tiện ích trước khi bật quét tự động theo lịch."
          }
        >
          <label className="settings-check">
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
          <label className="settings-check">
            <input
              type="checkbox"
              checked={draft.launch_at_login}
              onChange={(e) => setDraft((d) => ({ ...d, launch_at_login: e.target.checked }))}
            />
            <span>Mở DealSonar cùng máy tính</span>
          </label>
          <label className="settings-check">
            <input
              type="checkbox"
              checked={policy.only_when_idle}
              onChange={(e) => setPolicy({ only_when_idle: e.target.checked })}
            />
            <span>Chỉ quét khi máy rảnh (idle)</span>
          </label>
        </SettingsBlock>
      </div>

      <SectionFooter label="Lịch quét" dirty={isSectionDirty("schedule")} onCancel={() => revertSection("schedule")}>
        <Button
          variant="primary"
          onClick={() =>
            void savePatch({
              launch_at_login: draft.launch_at_login,
              crawl_policy: draft.crawl_policy,
            })
          }
        >
          Lưu chính sách quét
        </Button>
      </SectionFooter>
    </div>
  );
};
