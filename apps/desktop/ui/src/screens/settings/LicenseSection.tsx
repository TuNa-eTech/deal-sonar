// 4. License (`03-desktop.md §5`, `02-radar-spec.md §8`)

import React from "react";
import { api } from "../../lib/api";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Button, Input } from "../../components/ui";
import { SettingsBlock } from "./SettingsBlock";

function formatDate(ts: number): string {
  return new Intl.DateTimeFormat("vi-VN", { day: "2-digit", month: "2-digit", year: "numeric" }).format(new Date(ts));
}

export const LicenseSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const { license, onLicenseUpdated, section, licenseInput, setLicenseInput, setBanner } = s;
  const planName = license.plan === "pro" ? "Chuyên nghiệp" : "Cá nhân";
  const limits = license.limits;

  return (
    <div className="settings-section" hidden={section!=="license"}>
      <div className="settings-card">
        <SettingsBlock title="Gói hiện tại" description="Giới hạn áp dụng cho toàn bộ dữ liệu trên máy này.">
          <div className="settings-inline">
            <span className={`settings-chip ${license.is_valid ? "is-ok" : "is-warn"}`}>
              {license.is_valid ? "Hợp lệ" : "Chưa kích hoạt"} · Gói {planName}
            </span>
            {license.expires_at != null && (
              <span className="settings-muted">Hết hạn {formatDate(license.expires_at)}</span>
            )}
            {license.licensee && <span className="settings-muted">Cấp cho {license.licensee}</span>}
          </div>
          {license.key_preview && <div className="settings-key">{license.key_preview}</div>}
          <dl className="settings-limits">
            <div>
              <dt>Radar đang chạy</dt>
              <dd>{limits.max_active_radars === null ? "Không giới hạn" : limits.max_active_radars}</dd>
            </div>
            <div>
              <dt>Group theo dõi</dt>
              <dd>{limits.max_followed_groups}</dd>
            </div>
            <div>
              <dt>Trường mỗi radar</dt>
              <dd>{limits.max_fields_per_radar}</dd>
            </div>
            <div>
              <dt>Webhook</dt>
              <dd>{limits.allow_webhooks ? "Có" : "Không"}</dd>
            </div>
            <div>
              <dt>Xuất Excel</dt>
              <dd>{limits.allow_xlsx_export ? "Có" : "Không"}</dd>
            </div>
          </dl>
        </SettingsBlock>

        <SettingsBlock title="Kích hoạt khoá" description="Dán mã kích hoạt gói Chuyên nghiệp bạn nhận được.">
          <div className="settings-inline">
            <Input
              type="text"
              className="settings-key-input"
              aria-label="Mã kích hoạt"
              placeholder="Nhập mã kích hoạt gói Chuyên nghiệp (ví dụ: DS-PRO-2026-XXXX)…"
              value={licenseInput}
              onChange={(e) => setLicenseInput(e.target.value)}
            />
            <Button
              variant="primary"
              disabled={!licenseInput.trim()}
              onClick={async () => {
                try {
                  const updated = await api.licenseSet(licenseInput);
                  onLicenseUpdated(updated);
                  setBanner({
                    kind: "ok",
                    text: `Đã cập nhật bản quyền: Gói ${updated.plan === "pro" ? "Chuyên nghiệp" : "Cá nhân"}.`,
                  });
                } catch (err) {
                  setBanner({ kind: "err", text: err instanceof Error ? err.message : String(err) });
                }
              }}
            >
              Kích hoạt khoá
            </Button>
          </div>
        </SettingsBlock>
      </div>
    </div>
  );
};
