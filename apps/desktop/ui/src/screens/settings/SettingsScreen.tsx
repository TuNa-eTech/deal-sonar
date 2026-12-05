// Settings screen: section list on the left, the chosen group's card and save bar on the right.

import React from "react";
import { AiSection } from "./AiSection";
import { NotificationsSection } from "./NotificationsSection";
import { ScheduleSection } from "./ScheduleSection";
import { LicenseSection } from "./LicenseSection";
import { DataSection } from "./DataSection";
import { DeleteAllModal } from "./DeleteAllModal";
import { SETTINGS_SECTIONS } from "./constants";
import { type SettingsScreenProps, useSettingsScreen } from "./useSettingsScreen";
import { Button } from "../../components/ui";

export const SettingsScreen: React.FC<SettingsScreenProps> = (props) => {
  const s = useSettingsScreen(props);
  const { settings, onReopenOnboarding, setDraft, saving, section, setSection, dirtyKeys, isSectionDirty, deleteStep, banner } = s;

  return (
    <div className="settings-workspace">
      <div className="screen-header">
        <div>
          <h1 className="screen-title">Cài đặt</h1>
          <p className="screen-subtitle">AI, kênh nhận tin, lịch quét, gói sử dụng và dữ liệu trên máy</p>
        </div>
        <Button onClick={onReopenOnboarding}>Mở lại trình hướng dẫn cài đặt ban đầu</Button>
      </div>

      <div className="settings-layout">
        <nav className="settings-navigation" aria-label="Nhóm cài đặt">
          {SETTINGS_SECTIONS.map(({ id, label }) => (
            <Button key={id} variant={section === id ? "primary" : "default"} onClick={() => setSection(id)} aria-pressed={section === id}>
              {label}
              {isSectionDirty(id) && <span className="settings-nav-dot" aria-hidden="true" title="Có thay đổi chưa lưu" />}
            </Button>
          ))}
        </nav>

        <div className="settings-content">
          <div className="draft-status" role="status">
            {saving
              ? "Đang lưu…"
              : dirtyKeys.length
                ? "Có thay đổi chưa lưu. Bản nhập được giữ trên máy khi chuyển nhóm."
                : "Tất cả thay đổi đã được lưu."}
            {dirtyKeys.length > 0 && (
              <Button size="sm" onClick={() => setDraft(settings)}>
                Bỏ mọi thay đổi chưa lưu
              </Button>
            )}
          </div>
          {banner && (
            <div className={`settings-banner ${banner.kind === "err" ? "is-error" : "is-ok"}`}>
              <span>{banner.text}</span>
            </div>
          )}

          <div className="settings-panels">
            <AiSection s={s} />
            <NotificationsSection s={s} />
            <ScheduleSection s={s} />
            <LicenseSection s={s} />
            <DataSection s={s} />
          </div>
        </div>
      </div>

      {deleteStep > 0 && <DeleteAllModal s={s} />}
    </div>
  );
};
