import React from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { RadarsScreen } from "../screens/RadarsScreen";
import { SourcesScreen } from "../screens/SourcesScreen";
import { api } from "../lib/api";
import { isIdleSource, radarFixHint, radarWeekSummary } from "../lib/weeklyReview";
import type { Radar, Source } from "../types/ipc";

const NOW = 1_794_470_400_000;
const DAY = 86_400_000;

function source(over: Partial<Source>): Source {
  return {
    id: "s",
    platform: "facebook",
    kind: "group",
    external_id: "s",
    name: "Group S",
    url: "https://www.facebook.com/groups/s/",
    privacy: "public",
    member_count: 1000,
    profile_id: null,
    followed: true,
    priority: false,
    state: "ok",
    last_crawl_at: NOW,
    avg_new_posts: 1,
    posts_per_day: 10,
    stored_post_count: 70,
    last_error: null,
    created_at: NOW - 30 * DAY,
    posts_7d: 70,
    leads_7d: 0,
    last_lead_at: null,
    first_post_at: NOW - 30 * DAY,
    ...over,
  };
}

function radar(over: Partial<Radar>): Radar {
  return {
    id: "r",
    name: "Radar R",
    status: "active",
    template_id: null,
    current_version: 1,
    source_ids: [],
    notify: { channel_ids: [], mode: "instant", min_score: 0.6, quiet_hours: null },
    created_at: NOW - 30 * DAY,
    updated_at: NOW,
    leads_7d: 12,
    feedback_7d: 10,
    wrong_7d: 3,
    wrong_rate_7d: 0.3,
    top_wrong_reason: "peer",
    ...over,
  };
}

describe("weekly review rules", () => {
  it("shows the fix suggestion for each wrong reason", () => {
    const hint = (top_wrong_reason: Radar["top_wrong_reason"]) =>
      radarFixHint(radar({ top_wrong_reason }));
    expect(hint("peer")).toBe(
      "Nhiều bài là của người cùng nghề. Hãy ghi rõ nghề của bạn ở bước Mô tả để radar lọc họ ra."
    );
    expect(hint("irrelevant")).toBe(
      "Nhiều bài không đúng nhu cầu. Hãy mô tả cụ thể hơn: khu vực, mức giá, loại hàng."
    );
    expect(hint("duplicate")).toBe(
      "Nhiều tin trùng. Kiểm tra xem có đang theo dõi các group đăng lại cùng bài không."
    );
    expect(hint("spam")).toBe("Nhiều tin rác. Cân nhắc bỏ các group nhiều quảng cáo.");
    expect(hint("wrong_fields")).toBe(
      "Thông tin trích sai. Xem lại tên và kiểu các trường ở bước Trường."
    );
  });

  it("needs at least 5 answers and 30% wrong before suggesting anything", () => {
    expect(radarFixHint(radar({ feedback_7d: 4, wrong_7d: 4, wrong_rate_7d: 1 }))).toBeNull();
    expect(radarFixHint(radar({ feedback_7d: 5, wrong_7d: 2, wrong_rate_7d: 0.4 }))).not.toBeNull();
    expect(radarFixHint(radar({ feedback_7d: 10, wrong_7d: 2, wrong_rate_7d: 0.2 }))).toBeNull();
    expect(radarFixHint(radar({ feedback_7d: 10, wrong_7d: 3, wrong_rate_7d: 0.3 }))).not.toBeNull();
    expect(radarFixHint(radar({ feedback_7d: 0, wrong_7d: 0, top_wrong_reason: undefined }))).toBeNull();
  });

  it("summarises the week on one line", () => {
    expect(
      radarWeekSummary(radar({ leads_7d: 12, feedback_7d: 12, wrong_7d: 3, wrong_rate_7d: 0.25 }))
    ).toBe("7 ngày: 12 tin · 3 bị báo sai (25%) · lý do chính: Cùng nghề");
    expect(radarWeekSummary(radar({ leads_7d: 5, feedback_7d: 0, wrong_7d: 0, top_wrong_reason: undefined }))).toBe(
      "7 ngày: 5 tin · chưa có phản hồi"
    );
    expect(
      radarWeekSummary(radar({ leads_7d: 5, feedback_7d: 4, wrong_7d: 0, wrong_rate_7d: 0, top_wrong_reason: undefined }))
    ).toBe("7 ngày: 5 tin · 0 bị báo sai (0%)");
    expect(radarWeekSummary(radar({ leads_7d: undefined }))).toBeNull();
  });

  it("flags only followed groups with posts, no leads and at least 7 days of reading", () => {
    expect(isIdleSource(source({}), NOW)).toBe(true);
    expect(isIdleSource(source({ leads_7d: 1 }), NOW)).toBe(false);
    expect(isIdleSource(source({ posts_7d: 0 }), NOW)).toBe(false);
    expect(isIdleSource(source({ followed: false }), NOW)).toBe(false);
    expect(isIdleSource(source({ first_post_at: NOW - 2 * DAY }), NOW)).toBe(false);
    expect(isIdleSource(source({ first_post_at: NOW - 7 * DAY }), NOW)).toBe(true);
    expect(isIdleSource(source({ first_post_at: null }), NOW)).toBe(false);
    // An older backend that does not send the numbers must not trigger the label.
    expect(isIdleSource(source({ posts_7d: undefined, leads_7d: undefined }), NOW)).toBe(false);
  });
});

describe("Group screen weekly review", () => {
  async function renderSources(sources: Source[], onChanged = vi.fn()) {
    const license = await api.licenseGet();
    render(<SourcesScreen sources={sources} license={license} onChanged={onChanged} />);
    return onChanged;
  }

  const rowOf = (name: string) =>
    screen.getAllByRole("row").find((r) => within(r).queryByText(name))!;

  it("shows leads in 7 days per group and sorts by that column", async () => {
    const user = userEvent.setup();
    await renderSources([
      source({ id: "a", name: "Group Ít", leads_7d: 2, last_lead_at: Date.now() - 3_600_000 }),
      source({ id: "b", name: "Group Nhiều", leads_7d: 30, last_lead_at: Date.now() - 3_600_000 }),
      source({ id: "c", name: "Group Không", leads_7d: 0 }),
    ]);

    const header = screen.getByRole("columnheader", { name: /Tin đúng 7 ngày/ });
    expect(header).toHaveAttribute("aria-sort", "none");
    expect(within(rowOf("Group Nhiều")).getByText("30 tin")).toBeInTheDocument();
    expect(within(rowOf("Group Ít")).getByText(/Tin gần nhất/)).toBeInTheDocument();
    expect(within(rowOf("Group Không")).getByText("Chưa có tin đúng")).toBeInTheDocument();

    const names = () =>
      screen
        .getAllByRole("row")
        .slice(1)
        .map((r) => r.querySelector("td:first-child strong")!.textContent);
    expect(names()).toEqual(["Group Ít", "Group Nhiều", "Group Không"]);

    await user.click(header);
    expect(header).toHaveAttribute("aria-sort", "descending");
    expect(names()).toEqual(["Group Nhiều", "Group Ít", "Group Không"]);

    await user.click(header);
    expect(header).toHaveAttribute("aria-sort", "ascending");
    expect(names()).toEqual(["Group Không", "Group Ít", "Group Nhiều"]);

    await user.click(header);
    expect(header).toHaveAttribute("aria-sort", "none");
    expect(names()).toEqual(["Group Ít", "Group Nhiều", "Group Không"]);
  });

  it("labels only groups that were followed long enough, had posts and gave no lead", async () => {
    await renderSources([
      source({ id: "idle", name: "Group Vô ích" }),
      source({ id: "new", name: "Group Mới", first_post_at: Date.now() - 2 * DAY }),
      source({ id: "good", name: "Group Tốt", leads_7d: 5, last_lead_at: Date.now() }),
      source({ id: "quiet", name: "Group Im", posts_7d: 0 }),
      source({ id: "off", name: "Group Đã bỏ", followed: false }),
    ]);
    expect(screen.getAllByText("Chưa ra tin nào trong 7 ngày")).toHaveLength(1);
    expect(within(rowOf("Group Vô ích")).getByText("Chưa ra tin nào trong 7 ngày")).toBeInTheDocument();
    for (const name of ["Group Mới", "Group Tốt", "Group Im", "Group Đã bỏ"]) {
      expect(within(rowOf(name)).queryByText("Chưa ra tin nào trong 7 ngày")).not.toBeInTheDocument();
    }
  });

  it("never unfollows by itself; the button uses the normal unfollow action", async () => {
    const user = userEvent.setup();
    const unfollow = vi.spyOn(api, "sourceUnfollow");
    vi.spyOn(window, "confirm").mockReturnValue(true);
    const target = (await api.sourceList()).find((s) => isIdleSource(s))!;
    const onChanged = await renderSources([target]);
    expect(unfollow).not.toHaveBeenCalled();

    await user.click(
      within(rowOf(target.name)).getByRole("button", { name: /^Bỏ theo dõi .*chưa ra tin nào/ })
    );
    await waitFor(() => expect(unfollow).toHaveBeenCalledWith(target.id));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
  });

  it("shows the idle label in the demo data for the two-week group only", async () => {
    const sources = await api.sourceList();
    await renderSources(sources);
    const labelled = sources.filter((s) => isIdleSource(s));
    expect(labelled.map((s) => s.name)).toEqual(["Nhà Đất Chính Chủ Hà Nội (Không Trung Gian)"]);
    expect(screen.getAllByText("Chưa ra tin nào trong 7 ngày")).toHaveLength(1);
  });
});

describe("Radar screen weekly review", () => {
  async function renderRadars(radars: Radar[], onEditRadar = vi.fn()) {
    const license = await api.licenseGet();
    render(
      <RadarsScreen
        radars={radars}
        license={license}
        onCreateNew={vi.fn()}
        onEditRadar={onEditRadar}
        onChanged={vi.fn()}
      />
    );
    await screen.findByText(/Phễu 7 ngày/);
    return onEditRadar;
  }

  it("shows the 7-day line and a matching suggestion for each reason", async () => {
    const [r1, r2, r3, r4] = await api.radarList();
    await renderRadars([
      { ...r1!, leads_7d: 12, feedback_7d: 12, wrong_7d: 3, wrong_rate_7d: 0.25, top_wrong_reason: "peer" },
      { ...r2!, leads_7d: 20, feedback_7d: 10, wrong_7d: 5, wrong_rate_7d: 0.5, top_wrong_reason: "irrelevant" },
      { ...r3!, leads_7d: 9, feedback_7d: 6, wrong_7d: 3, wrong_rate_7d: 0.5, top_wrong_reason: "duplicate" },
      { ...r4!, leads_7d: 7, feedback_7d: 5, wrong_7d: 5, wrong_rate_7d: 1, top_wrong_reason: "spam" },
    ]);

    expect(screen.getByText("7 ngày: 12 tin · 3 bị báo sai (25%) · lý do chính: Cùng nghề")).toBeInTheDocument();
    expect(screen.getByText(/lý do chính: Không liên quan/)).toBeInTheDocument();
    expect(screen.getByText(/lý do chính: Trùng bài/)).toBeInTheDocument();
    expect(screen.getByText(/lý do chính: Tin rác/)).toBeInTheDocument();

    // 25% is below the 30% bar, so the first radar gets no suggestion.
    expect(screen.queryByText(/Nhiều bài là của người cùng nghề/)).not.toBeInTheDocument();
    expect(screen.getByText(/Nhiều bài không đúng nhu cầu/)).toBeInTheDocument();
    expect(screen.getByText(/Nhiều tin trùng/)).toBeInTheDocument();
    expect(screen.getByText(/Nhiều tin rác/)).toBeInTheDocument();
  });

  it("suggests checking fields when extraction was wrong, and opens the radar editor", async () => {
    const user = userEvent.setup();
    const [r1] = await api.radarList();
    const onEditRadar = await renderRadars([
      { ...r1!, leads_7d: 8, feedback_7d: 8, wrong_7d: 4, wrong_rate_7d: 0.5, top_wrong_reason: "wrong_fields" },
    ]);
    expect(screen.getByText(/lý do chính: Trích sai trường/)).toBeInTheDocument();
    expect(
      screen.getByText("Thông tin trích sai. Xem lại tên và kiểu các trường ở bước Trường.")
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: `Sửa radar ${r1!.name}` }));
    await waitFor(() => expect(onEditRadar).toHaveBeenCalled());
    expect(onEditRadar.mock.calls[0]![0].radar.id).toBe(r1!.id);
    expect(onEditRadar.mock.calls[0]![1]).toBe(1);
  });

  it("gives no suggestion with fewer than 5 answers, however many are wrong", async () => {
    const [r1] = await api.radarList();
    await renderRadars([
      { ...r1!, leads_7d: 6, feedback_7d: 4, wrong_7d: 4, wrong_rate_7d: 1, top_wrong_reason: "spam" },
    ]);
    expect(screen.getByText("7 ngày: 6 tin · 4 bị báo sai (100%) · lý do chính: Tin rác")).toBeInTheDocument();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
    expect(screen.queryByText(/Nhiều tin rác/)).not.toBeInTheDocument();
  });

  it("says there is no feedback yet instead of a rate", async () => {
    const [r1] = await api.radarList();
    await renderRadars([
      { ...r1!, leads_7d: 3, feedback_7d: 0, wrong_7d: 0, wrong_rate_7d: undefined, top_wrong_reason: undefined },
    ]);
    expect(screen.getByText("7 ngày: 3 tin · chưa có phản hồi")).toBeInTheDocument();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });

  it("covers every case in the demo data", async () => {
    await renderRadars(await api.radarList());
    expect(screen.getByText("7 ngày: 41 tin · 4 bị báo sai (40%) · lý do chính: Cùng nghề")).toBeInTheDocument();
    expect(screen.getByText("7 ngày: 3 tin · chưa có phản hồi")).toBeInTheDocument();
    expect(screen.getAllByRole("note")).toHaveLength(2);
  });
});
