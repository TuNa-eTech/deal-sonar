import React from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import type { Lead, LeadEvent } from "../types/ipc";
import { buildTimeline, contactInitials, relationshipStage } from "../screens/ContactsScreen";
import { sidebarItem } from "./sidebar";

const lead = (over: Partial<Lead>): Lead =>
  ({
    id: "l1",
    status: "new",
    summary: "Cần thuê căn hộ Cầu Giấy",
    radar_name: "Thuê nhà",
    source_name: "Group A",
    created_at: 1_000,
    post_created_at: null,
    follow_up_at: null,
    note: null,
    ...over,
  }) as Lead;

describe("Contacts helpers", () => {
  it("builds initials from the first and last word", () => {
    expect(contactInitials("Nguyễn Minh Tuấn")).toBe("NT");
    expect(contactInitials("hà")).toBe("H");
    expect(contactInitials("  0912 ")).toBe("?");
  });

  it("takes the furthest stage across a person's leads", () => {
    expect(relationshipStage([])).toBe(0);
    expect(relationshipStage([lead({ status: "new" }), lead({ status: "negotiating" })])).toBe(2);
    expect(relationshipStage([lead({ status: "contacted" }), lead({ status: "won" })])).toBe(3);
  });

  it("orders the timeline newest first and flags late follow-ups", () => {
    const events: Record<string, LeadEvent[]> = {
      l1: [
        { id: "e1", lead_id: "l1", kind: "status_changed", data: { status: "contacted" }, created_at: 2_000 } as LeadEvent,
        { id: "e2", lead_id: "l1", kind: "noted", data: { note: "Gọi buổi tối" }, created_at: 3_000 } as LeadEvent,
      ],
    };
    const entries = buildTimeline([lead({ status: "contacted", follow_up_at: 4_000 })], events, 5_000);
    expect(entries.map((e) => e.what)).toEqual([
      "Quá hạn: gọi lại",
      "Ghi chú",
      "Đã liên hệ",
      "Tin mới: Cần thuê căn hộ Cầu Giấy",
    ]);
    expect(entries[0]!.tone).toBe("heat");
  });
});

describe("Contacts screen", () => {
  it("opens the first person with progress and timeline", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await waitFor(() => sidebarItem("Liên hệ")));
    await screen.findByRole("heading", { name: "Liên hệ" });
    const list = screen.getByRole("region", { name: "Danh sách liên hệ" });
    await waitFor(() => expect(within(list).getAllByText("0912 345 678").length).toBeGreaterThan(0));
    expect(await screen.findByRole("region", { name: "Tiến trình quan hệ" })).toBeInTheDocument();
    const timeline = screen.getByRole("region", { name: "Dòng thời gian" });
    await waitFor(() => expect(within(timeline).getByText(/^Tin mới:/)).toBeInTheDocument());
    expect(screen.getByRole("heading", { level: 2, name: "Nguyễn Minh Tuấn" })).toBeInTheDocument();
  });
});
