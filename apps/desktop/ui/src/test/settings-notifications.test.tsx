import React from "react";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SettingsScreen } from "../screens/settings/SettingsScreen";
import { api } from "../lib/api";
import type { Radar } from "../types/ipc";

afterEach(() => vi.restoreAllMocks());

async function renderSection(initialSection: string) {
  const settings = await api.settingsGet();
  const license = await api.licenseGet();
  await act(async () => {
    render(
      <SettingsScreen
        initialSection={initialSection}
        settings={settings}
        license={license}
        onSettingsUpdated={vi.fn()}
        onLicenseUpdated={vi.fn()}
        onReopenOnboarding={vi.fn()}
        onAllDataDeleted={vi.fn()}
      />,
    );
  });
}

const radar = (over: Partial<Radar>): Radar => ({
  id: "r1",
  name: "Radar",
  status: "active",
  template_id: null,
  current_version: 1,
  source_ids: [],
  notify: { channel_ids: [], mode: "instant", min_score: 0.6, quiet_hours: null },
  created_at: 0,
  updated_at: 0,
  ...over,
});

describe("Settings › Thông báo", () => {
  it("lists how each radar alerts, and leaves archived radars out", async () => {
    vi.spyOn(api, "radarList").mockResolvedValue([
      radar({ id: "a", name: "Căn hộ Cầu Giấy", leads_24h: 4 }),
      radar({
        id: "b",
        name: "Xe cũ",
        status: "paused",
        notify: { channel_ids: [], mode: "digest", min_score: 0.7, quiet_hours: { from: "22:00", to: "07:00" } },
      }),
      radar({ id: "c", name: "Tràn tin", auto_digest_flood: true }),
      radar({ id: "d", name: "Cũ", status: "archived" }),
    ]);
    await renderSection("notifications");

    const table = await screen.findByRole("table", { name: "Cách báo của từng radar" });
    const rows = await within(table).findAllByRole("row");
    expect(rows).toHaveLength(4); // header + 3 radars
    const [, first, second, third] = rows;
    expect(first).toHaveTextContent("Căn hộ Cầu Giấy");
    expect(first).toHaveTextContent("Báo ngay");
    expect(first).toHaveTextContent("4 tin trong 24 giờ");
    expect(second).toHaveTextContent("Gửi gộp");
    expect(second).toHaveTextContent("22:00–07:00");
    expect(second).toHaveTextContent("Tạm dừng");
    expect(third).toHaveTextContent("Tự chuyển vì quá 30 tin/giờ");
    expect(table).not.toHaveTextContent("Cũ ");
  });

  it("shows the connected channels in the header", async () => {
    await renderSection("notifications");
    expect(await screen.findByText(/^Telegram · @/)).toBeInTheDocument();
  });

  it("marks a group with unsaved edits and cancels only that group", async () => {
    const user = userEvent.setup();
    await renderSection("notifications");
    const nav = screen.getByRole("navigation", { name: "Nhóm cài đặt" });
    const navButton = within(nav).getByRole("button", { name: "Thông báo" });
    expect(navButton.querySelector(".settings-nav-dot")).toBeNull();

    await user.click(screen.getByRole("checkbox", { name: "Bật thông báo màn hình" }));
    expect(navButton.querySelector(".settings-nav-dot")).not.toBeNull();

    await user.click(screen.getByRole("button", { name: "Huỷ" }));
    expect(navButton.querySelector(".settings-nav-dot")).toBeNull();
    expect(screen.getByText("Tất cả thay đổi đã được lưu.")).toBeInTheDocument();
  });
});
