import React from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SettingsScreen } from "../screens/settings/SettingsScreen";
import { HealthScreen } from "../screens/HealthScreen";
import { api } from "../lib/api";
import type { CrawlRun, DataStorageStats } from "../types/ipc";

afterEach(() => vi.restoreAllMocks());

const STATS: DataStorageStats = {
  retained_posts: 1234,
  purged_posts: 56,
  posts_with_lead: 7,
  oldest_retained_captured_at: new Date(2026, 9, 1, 12).getTime(),
  db_size_bytes: 12.5 * 1024 * 1024,
  unmatched_retention_days: 30,
};

async function renderData() {
  const settings = await api.settingsGet();
  const license = await api.licenseGet();
  await act(async () => {
    render(
      <SettingsScreen
        initialSection="data"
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

const retentionInput = () => screen.getByLabelText(/7–90 ngày, mặc định 30/);
const purgeButton = () => screen.getByRole("button", { name: "Dọn bài hết hạn ngay" });

async function saveRetention(days: number) {
  fireEvent.change(retentionInput(), { target: { value: String(days) } });
  await userEvent.setup().click(screen.getByRole("button", { name: "Lưu thời hạn giữ" }));
  await screen.findByText("Đã lưu thay đổi cài đặt.");
}

describe("Settings › Dữ liệu", () => {
  it("labels the retention input with the 7–90 range and the 30-day default", async () => {
    await renderData();
    expect(retentionInput()).toHaveValue("30");
  });

  it("disables purge while the retention draft is unsaved", async () => {
    await renderData();
    fireEvent.change(retentionInput(), { target: { value: "45" } });
    expect(purgeButton()).toBeDisabled();
    expect(screen.getByText(/trước khi dọn\. Việc dọn bài dùng thời hạn đã lưu \(30 ngày\)/)).toBeInTheDocument();

    await userEvent.setup().click(screen.getByRole("button", { name: "Lưu thời hạn giữ" }));
    await waitFor(() => expect(purgeButton()).toBeEnabled());
    expect(screen.queryByText(/trước khi dọn/)).not.toBeInTheDocument();
  });

  it("shows the preview count in the confirmation and cancelling does not purge", async () => {
    const user = userEvent.setup();
    const preview = vi
      .spyOn(api, "dataPurgePreview")
      .mockResolvedValue({ retention_days: 30, posts_to_purge: 38 });
    const purge = vi.spyOn(api, "dataPurge");
    await renderData();

    await user.click(purgeButton());
    const dialog = await screen.findByRole("dialog", { name: "Xác nhận dọn bài hết hạn" });
    expect(preview).toHaveBeenCalledWith(30);
    expect(within(dialog).getByText("38 bài")).toBeInTheDocument();
    expect(dialog).toHaveTextContent("Không thể hoàn tác");
    expect(dialog).toHaveTextContent("Bài đã thành tin và bài còn chờ AI chấm được giữ nguyên");

    await user.click(within(dialog).getByRole("button", { name: "Huỷ bỏ" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(purge).not.toHaveBeenCalled();
  });

  it("purges with the saved retention after confirmation and refreshes storage", async () => {
    const user = userEvent.setup();
    const stats = vi.spyOn(api, "dataStorageStats");
    const preview = vi
      .spyOn(api, "dataPurgePreview")
      .mockResolvedValue({ retention_days: 45, posts_to_purge: 3 });
    const purge = vi
      .spyOn(api, "dataPurge")
      .mockResolvedValue({ posts_purged: 3, evaluations_cleaned: 3 });
    await renderData();
    await saveRetention(45);
    await waitFor(() => expect(stats).toHaveBeenCalled());
    const loadsBefore = stats.mock.calls.length;

    await user.click(purgeButton());
    const dialog = await screen.findByRole("dialog", { name: "Xác nhận dọn bài hết hạn" });
    await user.click(within(dialog).getByRole("button", { name: "Xoá nội dung 3 bài" }));

    expect(preview).toHaveBeenCalledWith(45);
    expect(purge).toHaveBeenCalledWith(45);
    expect(await screen.findByText(/Đã xoá nội dung 3 bài lưu quá 45 ngày/)).toBeInTheDocument();
    await waitFor(() => expect(stats.mock.calls.length).toBeGreaterThan(loadsBefore));
  });

  it("does not open a confirmation when nothing is expired", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "dataPurgePreview").mockResolvedValue({ retention_days: 30, posts_to_purge: 0 });
    const purge = vi.spyOn(api, "dataPurge");
    await renderData();
    await user.click(purgeButton());
    expect(await screen.findByText("Không có bài nào lưu quá 30 ngày cần dọn.")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(purge).not.toHaveBeenCalled();
  });

  it("shows purge and backup errors in the banner", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "dataPurgePreview").mockResolvedValue({ retention_days: 30, posts_to_purge: 5 });
    vi.spyOn(api, "dataPurge").mockRejectedValue(new Error("Ổ đĩa đầy"));
    vi.spyOn(api, "dataBackup").mockRejectedValue(new Error("Không ghi được tệp"));
    await renderData();

    await user.click(purgeButton());
    const dialog = await screen.findByRole("dialog", { name: "Xác nhận dọn bài hết hạn" });
    await user.click(within(dialog).getByRole("button", { name: "Xoá nội dung 5 bài" }));
    expect(await screen.findByText("Không dọn được bài hết hạn. Ổ đĩa đầy")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Sao lưu cơ sở dữ liệu ngay" }));
    expect(
      await screen.findByText("Không sao lưu được cơ sở dữ liệu. Không ghi được tệp"),
    ).toBeInTheDocument();
  });

  it("renders storage stats and reloads them after a backup", async () => {
    const user = userEvent.setup();
    const stats = vi.spyOn(api, "dataStorageStats").mockResolvedValue(STATS);
    await renderData();

    const block = screen.getByRole("region", { name: "Dung lượng lưu trữ" });
    await within(block).findByText("1.234 bài");
    expect(within(block).getByText("Bài đã xoá nội dung, giữ mã để lọc trùng")).toBeInTheDocument();
    expect(within(block).getByText("56 bài")).toBeInTheDocument();
    expect(within(block).getByText("Bài được giữ vì đã thành tin")).toBeInTheDocument();
    expect(within(block).getByText("7 bài")).toBeInTheDocument();
    expect(within(block).getByText("12,5 MB")).toBeInTheDocument();
    expect(within(block).getByText("01/10/2026")).toBeInTheDocument();
    expect(block).toHaveTextContent("backups/ (giữ 5 bản gần nhất)");
    const loadsBefore = stats.mock.calls.length;

    await user.click(screen.getByRole("button", { name: "Sao lưu cơ sở dữ liệu ngay" }));
    await screen.findByText(/Đã sao lưu cơ sở dữ liệu tới/);
    await waitFor(() => expect(stats.mock.calls.length).toBeGreaterThan(loadsBefore));
  });

  it("shows an error when storage stats cannot be loaded", async () => {
    vi.spyOn(api, "dataStorageStats").mockRejectedValue(new Error("Cơ sở dữ liệu đang bận"));
    await renderData();
    expect(
      await screen.findByText("Không tải được số liệu lưu trữ. Cơ sở dữ liệu đang bận"),
    ).toBeInTheDocument();
  });

  it("mock backend rejects retention outside 7–90 like the desktop", async () => {
    await expect(api.dataPurge(5)).rejects.toThrow(/từ 7 đến 90 ngày/);
    await expect(api.dataPurgePreview(91)).rejects.toThrow(/từ 7 đến 90 ngày/);
    await expect(api.settingsSet({ unmatched_retention_days: 120 })).rejects.toThrow(/từ 7 đến 90 ngày/);
    await expect(api.dataPurgePreview()).resolves.toMatchObject({ retention_days: 30 });
  });
});

describe("Kết nối › lượt quét", () => {
  const run = (id: string, posts_dropped: number): CrawlRun => ({
    id,
    source_id: "01JCF100000000000000000001",
    source_name: `Nhóm ${id}`,
    reason: "scheduled",
    status: "ok",
    started_at: Date.now() - 60_000,
    ended_at: Date.now(),
    posts_seen: 20,
    posts_new: 5,
    page_loads: 1,
    strategy: "network",
    error: null,
    posts_dropped,
  });

  it("shows posts the extension dropped because its queue was full", async () => {
    vi.spyOn(api, "crawlRunList").mockResolvedValue([run("a", 12), run("b", 0), run("c", 3)]);
    const health = await api.healthGet();
    await act(async () => {
      render(<HealthScreen health={health} onRefreshHealth={vi.fn(async () => {})} />);
    });

    expect(await screen.findByText("Tiện ích phải bỏ 12 bài (hàng đợi đầy)")).toBeInTheDocument();
    expect(screen.getByText("Tiện ích phải bỏ 3 bài (hàng đợi đầy)")).toBeInTheDocument();
    expect(screen.getAllByText(/Tiện ích phải bỏ \d+ bài \(hàng đợi đầy\)$/)).toHaveLength(2);
    expect(
      screen.getByText(/Tiện ích phải bỏ 15 bài \(hàng đợi đầy\) trong 3 lượt quét gần nhất/),
    ).toBeInTheDocument();
  });

  it("shows no dropped line when nothing was dropped", async () => {
    vi.spyOn(api, "crawlRunList").mockResolvedValue([run("a", 0)]);
    const health = await api.healthGet();
    await act(async () => {
      render(<HealthScreen health={health} onRefreshHealth={vi.fn(async () => {})} />);
    });
    await screen.findByText("Nhóm a");
    expect(screen.queryByText(/hàng đợi đầy/)).not.toBeInTheDocument();
  });
});
