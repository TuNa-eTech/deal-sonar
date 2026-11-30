import React, { act } from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { RadarWizard } from "../components/RadarWizard";
import { api } from "../lib/api";
import {
  getMockCommandCalls,
  resetMockBackend,
  setMockHealth,
} from "../lib/mockBackend";

afterEach(() => vi.restoreAllMocks());

describe("UX Improvements (Phases 1-4)", () => {
  it("creates, previews, refines, and activates a Radar from 1 sentence in Inbox without opening advanced fields", async () => {
    resetMockBackend({ emptyRadars: true });
    const user = userEvent.setup();
    render(<App />);

    await screen.findByRole("heading", { name: "Cơ hội: Tạo radar đầu tiên" });
    const goalInput = screen.getByLabelText("Mô tả nhu cầu tìm kiếm");
    await user.type(goalInput, "Khách cần thuê căn hộ 2PN ở Cầu Giấy dưới 15 triệu/tháng");
    await user.click(screen.getByRole("button", { name: "Tạo & xem thử với AI" }));

    const dialog = await screen.findByRole("dialog", { name: "Trình tạo và sửa Radar" });
    await waitFor(() => {
      expect(within(dialog).getByText(/\(5 \/ 5 bài\)/)).toBeInTheDocument();
    });

    const summary = within(dialog).getByRole("region", { name: "Tóm tắt Radar" });
    expect(within(summary).getByText("7 ngày")).toBeInTheDocument();
    expect(within(summary).getByText(/Khách cần thuê/i)).toBeInTheDocument();

    // Refine via natural language instruction
    const refineInput = within(dialog).getByPlaceholderText(/Yêu cầu AI chỉnh thêm/i);
    await user.type(refineInput, "chỉ lấy bài có số điện thoại");
    await user.click(within(dialog).getByRole("button", { name: "Cập nhật & xem thử lại" }));

    await waitFor(() => {
      const suggestCalls = getMockCommandCalls().filter((c) => c.cmd === "radar_suggest_fields");
      expect(suggestCalls.length).toBeGreaterThanOrEqual(2);
      const lastInput = suggestCalls[suggestCalls.length - 1]!.args.input as { description: string };
      expect(lastInput.description).toContain("chỉ lấy bài có số điện thoại");
    });

    await waitFor(() => {
      expect(within(dialog).getByRole("button", { name: "Bật radar" })).toBeEnabled();
    });
    await user.click(within(dialog).getByRole("button", { name: "Bật radar" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Trình tạo và sửa Radar" })).not.toBeInTheDocument();
    });
    const draftCalls = getMockCommandCalls().filter((c) => c.cmd === "radar_create_draft");
    expect(draftCalls.length).toBeGreaterThanOrEqual(1);
    const createdInput = draftCalls[0]!.args.input as {
      user_profession: string | null;
      notify: { lead_ttl_hours?: number | null };
    };
    expect(createdInput.user_profession).toBe("Môi giới bất động sản");
    expect(createdInput.notify.lead_ttl_hours).toBe(168);
  });

  it("uses ValueInput (no JSON syntax) for between hard filters in StepFields", async () => {
    const user = userEvent.setup();
    const [templates, sources, license] = await Promise.all([
      api.templateList(),
      api.sourceList(),
      api.licenseGet(),
    ]);
    await act(async () => {
      render(
        <RadarWizard
          templates={templates}
          sources={sources}
          license={license}
          onClose={vi.fn()}
          onSaved={vi.fn()}
        />
      );
    });

    const dialog = screen.getByRole("dialog", { name: "Trình tạo và sửa Radar" });
    await user.click(within(dialog).getByRole("button", { name: "Tùy chỉnh chi tiết" }));
    await user.type(within(dialog).getByLabelText("Mô tả nhu cầu"), "Tìm khách thuê căn hộ ở Cầu Giấy");
    await user.click(within(dialog).getByRole("button", { name: "Cập nhật tiêu chí" }));

    await within(dialog).findByRole("button", { name: "+ Điều kiện bắt buộc" });
    await user.click(within(dialog).getByRole("button", { name: "+ Điều kiện bắt buộc" }));

    await user.selectOptions(within(dialog).getByLabelText("Trường điều kiện 1"), "price");
    await user.selectOptions(within(dialog).getByLabelText("So sánh 1"), "between");

    const fromInput = within(dialog).getByLabelText("Điều kiện 1: từ");
    const toInput = within(dialog).getByLabelText("Điều kiện 1: đến");
    await user.type(fromInput, "5000000");
    await user.tab();
    await user.type(toInput, "10000000");
    await user.tab();

    expect((fromInput as HTMLInputElement).value).toBe("5000000");
    expect((toInput as HTMLInputElement).value).toBe("10000000");
    expect(within(dialog).queryByPlaceholderText("[từ, đến]")).not.toBeInTheDocument();
  });

  it("offers quick crawl recovery when preview finds 0 cached posts", async () => {
    const user = userEvent.setup();
    const [templates, sources, license] = await Promise.all([
      api.templateList(),
      api.sourceList(),
      api.licenseGet(),
    ]);
    const draft = await api.radarCreateDraft({
      name: "Nháp nhóm trống",
      description: "Tìm khách thuê căn hộ Cầu Giấy",
      template_id: null,
      user_profession: null,
      fields: templates[0]!.fields,
      match_policy: templates[0]!.match_policy,
      source_ids: [sources[0]!.id],
    });
    vi.spyOn(api, "radarPreviewStart").mockResolvedValue({
      preview_id: "p-empty",
      radar_id: draft.radar.id,
      radar_version: 1,
      status: "done",
      total_posts: 0,
      evaluated_posts: 0,
      items: [],
      warnings: [],
      error: null,
    });
    const crawlSpy = vi.spyOn(api, "sourceCrawlNow").mockResolvedValue({
      queued: true,
      run_id: "run-1",
    });

    await act(async () => {
      render(
        <RadarWizard
          templates={templates}
          sources={sources}
          license={license}
          editRadar={draft}
          initialStep={4}
          onClose={vi.fn()}
          onSaved={vi.fn()}
        />
      );
    });

    const crawlBtn = await screen.findByRole("button", { name: "Quét nhanh nhóm này ngay" });
    await user.click(crawlBtn);
    await waitFor(() => {
      expect(crawlSpy).toHaveBeenCalledWith(sources[0]!.id, "preview");
    });
  });

  it("supports Onboarding notification jump-back, 1-click auto-scan, and non-blocking Step 3", async () => {
    resetMockBackend({ onboarding: true });
    setMockHealth({
      extension_connected: true,
      facebook_session: "ok",
      automatic_scanning: false,
      telegram_channel_count: 0,
      telegram_state: "not_configured",
    });
    const user = userEvent.setup();
    render(<App />);

    const consentDialog = await screen.findByRole("dialog", {
      name: /Đồng ý quyền riêng tư và an toàn/i,
    });
    await user.click(within(consentDialog).getByRole("checkbox"));
    await user.click(within(consentDialog).getByRole("button", { name: /Đồng ý và bắt đầu cài đặt/i }));

    const onboarding = await screen.findByRole("dialog", { name: /Hướng dẫn cài đặt lần đầu/i });
    await user.type(within(onboarding).getByLabelText("Mục tiêu tìm cơ hội"), "Khách cần thuê căn hộ");
    await user.click(within(onboarding).getByRole("button", { name: "Tiếp tục" }));

    // Clicking "Mở cài đặt thông báo" closes onboarding and navigates to Notifications settings
    await user.click(within(onboarding).getByRole("button", { name: "Mở cài đặt thông báo" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: /Hướng dẫn cài đặt lần đầu/i })).not.toBeInTheDocument();
    });
    expect(await screen.findByRole("heading", { name: "Cài đặt hệ thống" })).toBeInTheDocument();
    expect(screen.getByText(/Bạn đang tạm dừng bước thiết lập ban đầu/i)).toBeInTheDocument();

    // Return to onboarding
    await user.click(screen.getByRole("button", { name: "Quay lại tiếp tục thiết lập" }));
    const resumed = await screen.findByRole("dialog", { name: /Hướng dẫn cài đặt lần đầu/i });

    // Enable automatic scanning in 1 click
    const enableScanBtn = await within(resumed).findByRole("button", { name: "Bật quét tự động" });
    await user.click(enableScanBtn);
    await waitFor(() => {
      expect(getMockCommandCalls().map((c) => c.cmd)).toContain("chrome_set_automatic_scanning");
    });

    // Step 3 allows entering workspace directly even without blocking checkbox
    await user.click(within(resumed).getByRole("button", { name: "Tiếp tục" }));
    const enterBtn = within(resumed).getByRole("button", { name: "Vào không gian làm việc" });
    expect(enterBtn).toBeEnabled();
  });

  it("shows plain Vietnamese statuses on HealthScreen and 3-step Telegram BotFather guide in Settings", async () => {
    const openSpy = vi.spyOn(window, "open").mockImplementation(() => null);
    setMockHealth({
      facebook_session: "logged_out",
      ai_state: "not_configured",
      automatic_scanning: false,
      extension_connected: true,
    });
    const user = userEvent.setup();
    render(<App />);

    await screen.findByRole("heading", { name: "Cơ hội" });

    // GlobalHealthBanner offers 1-click auto-scan when connected + automatic_scanning=false
    await user.click(screen.getByRole("button", { name: /^Cài đặt/ }));
    await user.click(screen.getByRole("tab", { name: "Kết nối" }));
    await screen.findByRole("heading", { name: /Kết nối & Chẩn đoán/i });

    expect(screen.getByText("Đã đăng xuất Facebook")).toBeInTheDocument();
    expect(screen.getByText("Chưa kết nối")).toBeInTheDocument();
    expect(screen.queryByText(/logged_out/)).not.toBeInTheDocument();
    expect(screen.queryByText(/not_configured/)).not.toBeInTheDocument();

    // Open Settings -> Thông báo
    await user.click(screen.getByRole("tab", { name: "Cài đặt" }));
    await user.click(screen.getByRole("button", { name: "Thông báo" }));

    await user.click(screen.getByRole("button", { name: "Mở @BotFather trên Telegram" }));
    expect(openSpy).toHaveBeenCalledWith(
      "https://t.me/BotFather",
      "_blank",
      "noopener,noreferrer"
    );

    vi.spyOn(api, "telegramSetToken").mockResolvedValue({
      bot_username: "DealSonarTestBot",
      bot_link: "https://t.me/DealSonarTestBot",
      waiting_for_start: true,
      channels: [],
    });

    await user.type(screen.getByPlaceholderText(/Dán mã Bot Token từ @BotFather/i), "123456:ABCdefGHIjklMNOpqrSTUvwxYZ1234");
    await user.click(screen.getByRole("button", { name: "Kết nối Bot" }));

    expect(
      await screen.findByRole("button", { name: "Mở bot @DealSonarTestBot & gửi /start" })
    ).toBeInTheDocument();
  });
});
