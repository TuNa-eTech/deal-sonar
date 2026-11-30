import React, { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { GlobalHealthBanner } from "../components/GlobalHealthBanner";
import { api } from "../lib/api";
import { formatActiveDuration, formatAbsenceMessage } from "../lib/format";
import { setMockHealth } from "../lib/mock/store";
import type { AbsenceNotice, HealthStatus } from "../types/ipc";

const notice: AbsenceNotice = {
  id: "absence-1",
  kind: "sleep",
  from: new Date(2026, 2, 10, 22, 10).getTime(),
  to: new Date(2026, 2, 11, 7, 5).getTime(),
  active_ms: 65 * 60_000,
  catchup: "scanning",
  groups_scanned: 6,
  groups_total: 18,
};

async function health(absence: AbsenceNotice | null): Promise<HealthStatus> {
  return { ...(await api.healthGet()), automatic_scanning: true, absence };
}

function renderBanner(h: HealthStatus, onDismissAbsence = vi.fn()) {
  render(
    <GlobalHealthBanner
      health={h}
      onRetryConnect={vi.fn()}
      onRetryAi={vi.fn()}
      onResumeCrawl={vi.fn()}
      onOpenRadars={vi.fn()}
      onDismissAbsence={onDismissAbsence}
    />
  );
  return onDismissAbsence;
}

describe("máy đã tắt hoặc ngủ: dải thông báo", () => {
  it("while the catch-up scan runs it shows the missed stretch and 6/18 progress", async () => {
    renderBanner(await health(notice));
    const strip = screen.getByRole("status");
    expect(strip.textContent).toContain("Máy đã tắt hoặc ngủ từ 22:10 10/03 đến 07:05 11/03");
    expect(strip.textContent).toContain("1 giờ 5 phút trong giờ hoạt động");
    expect(strip.textContent).toContain("Đang quét bù 6/18 group…");
    expect(strip.textContent).not.toContain("có người liên hệ trước");
  });

  it("when the catch-up is over it shows the result and the warning about earlier contacts", async () => {
    renderBanner(await health({ ...notice, catchup: "done", groups_scanned: 14 }));
    const text = screen.getByRole("status").textContent ?? "";
    expect(text).toContain("Đã quét bù 14/18 group.");
    expect(text).toContain("Bài đăng trong khoảng này có thể đã có người liên hệ trước.");
    expect(text).not.toContain("Đang quét bù");
  });

  it("closing it asks the app to remember the absence id", async () => {
    const onDismiss = renderBanner(await health(notice));
    fireEvent.click(screen.getByRole("button", { name: "Đóng" }));
    expect(onDismiss).toHaveBeenCalledWith("absence-1");
  });

  it("is gone after closing and does not come back for the same absence", async () => {
    setMockHealth({ absence: notice });
    const Harness: React.FC = () => {
      const [h, setH] = useState<HealthStatus | null>(null);
      React.useEffect(() => {
        void api.healthGet().then(setH);
      }, []);
      return (
        <GlobalHealthBanner
          health={h}
          onRetryConnect={vi.fn()}
          onRetryAi={vi.fn()}
          onResumeCrawl={vi.fn()}
          onOpenRadars={vi.fn()}
          onEnableAutoScan={vi.fn()}
          onDismissAbsence={async (id) => setH(await api.absenceDismiss(id))}
        />
      );
    };
    render(<Harness />);
    const close = await screen.findByRole("button", { name: "Đóng" });
    fireEvent.click(close);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Đóng" })).toBeNull());
    expect((await api.healthGet()).absence).toBeNull();
  });

  it("shows nothing without an absence and words an app restart differently from a sleep", async () => {
    renderBanner(await health(null));
    expect(screen.queryByRole("button", { name: "Đóng" })).toBeNull();
    expect(formatAbsenceMessage({ ...notice, kind: "app_closed" })).toContain("DealSonar đã tắt từ");
  });
});

describe("formatActiveDuration", () => {
  it("reads as minutes, hours, or both", () => {
    expect(formatActiveDuration(45 * 60_000)).toBe("45 phút");
    expect(formatActiveDuration(120 * 60_000)).toBe("2 giờ");
    expect(formatActiveDuration(65 * 60_000)).toBe("1 giờ 5 phút");
  });
});
