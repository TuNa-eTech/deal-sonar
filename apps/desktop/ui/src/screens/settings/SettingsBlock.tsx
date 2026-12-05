// Layout pieces shared by the settings groups: a titled row inside a card, and the save bar.

import React, { type ReactNode } from "react";
import { Button } from "../../components/ui";
import { cx } from "../../components/ui/cx";

/** One row of a settings card: what it is on the left, the controls on the right. */
export const SettingsBlock: React.FC<{
  title: ReactNode;
  description?: ReactNode;
  /** Render as a labelled region named by the title. */
  regionId?: string;
  tone?: "danger";
  className?: string;
  children: ReactNode;
}> = ({ title, description, regionId, tone, className, children }) => {
  const body = (
    <>
      <div className="settings-block-about">
        <h3 id={regionId}>{title}</h3>
        {description && <p>{description}</p>}
      </div>
      <div className="settings-block-controls">{children}</div>
    </>
  );
  const cls = cx("settings-block", tone === "danger" && "settings-block-danger", className);
  return regionId ? (
    <section className={cls} aria-labelledby={regionId}>
      {body}
    </section>
  ) : (
    <div className={cls}>{body}</div>
  );
};

/** Save bar under a group: saving one group never touches the others. */
export const SectionFooter: React.FC<{
  label: string;
  dirty: boolean;
  onCancel: () => void;
  children: ReactNode;
}> = ({ label, dirty, onCancel, children }) => (
  <div className="settings-footer">
    <span className="settings-footer-note">
      {dirty ? `Nhóm ${label} có thay đổi chưa lưu. ` : ""}Chỉ lưu nhóm {label}, các nhóm khác không bị ảnh hưởng.
    </span>
    <Button disabled={!dirty} onClick={onCancel}>
      Huỷ
    </Button>
    {children}
  </div>
);
