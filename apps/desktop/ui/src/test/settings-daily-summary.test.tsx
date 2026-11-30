import React from "react";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SettingsScreen } from "../screens/settings/SettingsScreen";
import { api } from "../lib/api";

afterEach(() => vi.restoreAllMocks());

async function renderNotifications() {
  const settings = await api.settingsGet();
  const license = await api.licenseGet();
  const onSettingsUpdated = vi.fn();
  await act(async () => {
    render(
    <SettingsScreen
      initialSection="notifications"
      settings={settings}
      license={license}
      onSettingsUpdated={onSettingsUpdated}
      onLicenseUpdated={vi.fn()}
      onReopenOnboarding={vi.fn()}
      onAllDataDeleted={vi.fn()}
    />,
    );
  });
  return { settings, onSettingsUpdated };
}

describe("Daily summary settings", () => {
  it("shows the switch on with 21:00 by default", async () => {
    await renderNotifications();
    expect(screen.getByRole("checkbox", { name: /Tin tổng kết cuối ngày/ })).toBeChecked();
    expect(screen.getByLabelText("Giờ gửi tin tổng kết")).toHaveValue("21:00");
  });

  it("saves the switch and the time with the other notification options", async () => {
    const user = userEvent.setup();
    const set = vi.spyOn(api, "settingsSet");
    await renderNotifications();

    await user.click(screen.getByRole("checkbox", { name: /Tin tổng kết cuối ngày/ }));
    expect(screen.getByLabelText("Giờ gửi tin tổng kết")).toBeDisabled();
    await user.click(screen.getByRole("checkbox", { name: /Tin tổng kết cuối ngày/ }));
    const time = screen.getByLabelText("Giờ gửi tin tổng kết");
    await user.clear(time);
    await user.type(time, "08:30");
    await user.click(screen.getByRole("button", { name: "Lưu tuỳ chọn thông báo" }));

    await waitFor(() => expect(set).toHaveBeenCalled());
    expect(set.mock.calls[0]![0]).toMatchObject({
      daily_summary_enabled: true,
      daily_summary_time: "08:30",
    });
  });

  it("sends a test summary and reports the result", async () => {
    const user = userEvent.setup();
    const send = vi.spyOn(api, "dailySummarySendTest");
    await renderNotifications();

    await user.click(screen.getByRole("button", { name: "Gửi thử tổng kết" }));
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("Đã gửi thử tổng kết hôm nay tới Telegram.")).toBeInTheDocument();
  });

  it("shows the reason when no Telegram channel is ready", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "dailySummarySendTest").mockResolvedValue({
      ok: false,
      message: "Chưa có kênh Telegram nào sẵn sàng. Hãy kết nối Telegram trước.",
    });
    await renderNotifications();

    await user.click(screen.getByRole("button", { name: "Gửi thử tổng kết" }));
    expect(await screen.findByText(/Chưa có kênh Telegram nào sẵn sàng/)).toBeInTheDocument();
  });
});
