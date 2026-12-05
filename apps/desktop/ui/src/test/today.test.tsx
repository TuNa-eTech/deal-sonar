import React from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { getMockCommandCalls } from "../lib/mockBackend";
import { formatTodayDate } from "../screens/TodayScreen";
import { sidebarItem } from "./sidebar";

const openToday = async () => {
  localStorage.setItem("dealsonar.workspace.screen", JSON.stringify("today"));
  window.history.replaceState(null, "", "/#today");
  render(<App />);
  await screen.findByRole("heading", { name: "Hôm nay" });
};

describe("Today screen", () => {
  it("formats the date in Vietnamese", () => {
    expect(formatTodayDate(new Date(2026, 11, 5).getTime())).toBe("Thứ Bảy, 5 tháng 12");
    expect(formatTodayDate(new Date(2026, 11, 6).getTime())).toBe("Chủ Nhật, 6 tháng 12");
  });

  it("is the first sidebar entry and lists leads, appointments and radars", async () => {
    await openToday();
    expect(sidebarItem("Hôm nay")).toHaveAttribute("aria-current", "page");
    const queue = await screen.findByRole("region", { name: "Tin cần xử lý" });
    await waitFor(() => expect(within(queue).getAllByRole("button", { name: /^Mở tin:/ }).length).toBeGreaterThan(0));
    expect(screen.getByRole("region", { name: "Lịch hẹn" })).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Radar" })).getAllByRole("listitem").length).toBeGreaterThan(0);
    expect(screen.getByText(/tin chưa xử lý/)).toBeInTheDocument();
  });

  it("opens the chosen lead in Hộp tin", async () => {
    const user = userEvent.setup();
    await openToday();
    const queue = await screen.findByRole("region", { name: "Tin cần xử lý" });
    const buttons = await within(queue).findAllByRole("button", { name: /^Mở tin:/ });
    const target = buttons[buttons.length - 1]!;
    const summary = target.getAttribute("aria-label")!.replace(/^Mở tin: /, "");
    await user.click(target);
    await screen.findByRole("heading", { name: "Hộp tin" });
    await waitFor(() => expect(document.querySelector(".lead-row-item.selected")?.textContent).toContain(summary));
  });

  it("marks the focused lead contacted with E", async () => {
    const user = userEvent.setup();
    await openToday();
    const queue = await screen.findByRole("region", { name: "Tin cần xử lý" });
    await within(queue).findAllByRole("button", { name: /^Mở tin:/ });
    await user.keyboard("e");
    await waitFor(() =>
      expect(getMockCommandCalls().some((c) => c.cmd === "lead_set_status" && c.args.status === "contacted")).toBe(true)
    );
    expect(await screen.findByText(/Đã đánh dấu đã liên hệ/)).toBeInTheDocument();
  });
});
