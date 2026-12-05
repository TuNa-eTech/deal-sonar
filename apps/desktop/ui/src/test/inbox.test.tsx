import React from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { getMockCommandCalls } from "../lib/mockBackend";

async function openInbox() {
  render(<App />);
  await screen.findByRole("heading", { name: "Hộp tin" });
  await screen.findByRole("toolbar", { name: "Quyết định cho tin này" });
}

describe("Inbox layout", () => {
  it("puts the title, queues, search and rows in the queue pane", async () => {
    await openInbox();
    const pane = screen.getByRole("region", { name: "Hàng đợi tin" });
    expect(within(pane).getByRole("heading", { name: "Hộp tin" })).toBeInTheDocument();
    expect(within(pane).getByText(/tin chưa xử lý$/)).toBeInTheDocument();
    const queues = within(pane).getByRole("group", { name: "Hàng chờ" });
    expect(within(queues).getByRole("button", { name: /^Chưa xử lý/ })).toHaveAttribute("aria-pressed", "true");
    expect(within(queues).getByRole("button", { name: /^Hẹn hôm nay/ })).toBeInTheDocument();
    expect(within(pane).getByLabelText("Tìm cơ hội")).toBeInTheDocument();
    expect(pane.querySelectorAll(".lead-row-item").length).toBeGreaterThan(1);
    expect(within(pane).getByRole("button", { name: "Xem các bài bị loại gần nhất" })).toBeInTheDocument();
  });

  it("shows the lead's facts, status chips, original post and radar feedback", async () => {
    await openInbox();
    const detail = screen.getByRole("article", { name: "Chi tiết cơ hội" });
    expect(within(detail).getByText("Nhu cầu")).toBeInTheDocument();
    expect(within(detail).getByRole("region", { name: "Liên hệ" })).toBeInTheDocument();
    const status = within(detail).getByRole("list", { name: "Tình trạng tin" });
    expect(within(status).getByText(/^Xử lý:/)).toBeInTheDocument();
    expect(within(status).getByText(/^Độ phù hợp:/)).toBeInTheDocument();
    expect(within(detail).getByRole("region", { name: "Bài viết gốc" })).toHaveTextContent(/Nội dung gốc/);
    const feedback = within(detail).getByRole("region", { name: "Phản hồi cho radar" });
    expect(within(feedback).getByRole("button", { name: "Đúng" })).toBeInTheDocument();
    expect(within(feedback).getByRole("button", { name: /^Sai/ })).toBeInTheDocument();
  });
});

describe("Inbox actions", () => {
  it("marks the open lead contacted with E", async () => {
    const user = userEvent.setup();
    await openInbox();
    await user.keyboard("e");
    await waitFor(() =>
      expect(getMockCommandCalls().some((c) => c.cmd === "lead_set_status" && c.args.status === "contacted")).toBe(true)
    );
  });

  it("jumps to the follow-up time from Đặt lịch", async () => {
    const user = userEvent.setup();
    await openInbox();
    await user.click(screen.getByRole("button", { name: "Đặt lịch" }));
    expect(screen.getByLabelText("Nhắc liên hệ lại")).toHaveFocus();
  });

  it("keeps blocking and status changes behind the more-actions button", async () => {
    const user = userEvent.setup();
    await openInbox();
    expect(screen.queryByRole("combobox", { name: "Đổi trạng thái tin" })).toBeNull();
    await user.click(screen.getByRole("button", { name: /^Thêm thao tác/ }));
    expect(screen.getByRole("button", { name: "Chặn tác giả ở mọi radar" })).toBeInTheDocument();
    await user.selectOptions(screen.getByRole("combobox", { name: "Đổi trạng thái tin" }), "negotiating");
    await waitFor(() =>
      expect(getMockCommandCalls().some((c) => c.cmd === "lead_set_status" && c.args.status === "negotiating")).toBe(true)
    );
    expect(screen.queryByRole("combobox", { name: "Đổi trạng thái tin" })).toBeNull();
  });
});
