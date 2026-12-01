import React from "react";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { PostsScreen } from "../screens/PostsScreen";
import { api } from "../lib/api";
import { getMockCommandCalls } from "../lib/mockBackend";
import { state } from "../lib/mock/store";
import type { PostBrowsePage, PostBrowseQuery } from "../types/ipc";

const SRC1 = "01JCF100000000000000000001";
const SRC2 = "01JCF100000000000000000002";
const RADAR1 = "01JCF300000000000000000001";

afterEach(() => {
  vi.restoreAllMocks();
});

function browseQueries(): PostBrowseQuery[] {
  return getMockCommandCalls()
    .filter((c) => c.cmd === "post_browse")
    .map((c) => c.args.query as PostBrowseQuery);
}

function lastQuery(): PostBrowseQuery {
  const all = browseQueries();
  return all[all.length - 1]!;
}

/** The body row whose author cell is `author` (and, if given, that shows `text`). */
function rowOf(author: string, text?: string): HTMLElement {
  const row = screen
    .getAllByRole("row")
    .find((r) => within(r).queryByText(author, { selector: "td" }) && (!text || within(r).queryByText(text)));
  if (!row) throw new Error(`Không thấy dòng của ${author}`);
  return row;
}

async function renderPosts() {
  const [sources, radars, settings] = await Promise.all([api.sourceList(), api.radarList(), api.settingsGet()]);
  const onLeadChanged = vi.fn();
  render(
    <PostsScreen sources={sources} radars={radars} settings={settings} refreshToken={0} onLeadChanged={onLeadChanged} />
  );
  await screen.findByText("Sàn BĐS Thành Đạt");
  return { onLeadChanged };
}

describe("Bài đã thu", () => {
  it("opens from a Group row filtered by that group, and closes the detail with Escape", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "Cơ hội" });
    await user.click(screen.getByRole("button", { name: /^Radar/i }));
    await user.click(screen.getByRole("tab", { name: "Group" }));
    const source = state.sources.find((s) => s.id === SRC1)!;
    const row = await screen.findByRole("row", { name: new RegExp(source.name) });
    await user.click(within(row).getByRole("button", { name: "Xem bài đã quét" }));

    expect(await screen.findByRole("heading", { name: "Bài đã thu" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Bài đã thu" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("combobox", { name: "Lọc theo group" })).toHaveValue(SRC1);
    await screen.findByText("Sàn BĐS Thành Đạt");
    expect(lastQuery().source_ids).toEqual([SRC1]);
    expect(screen.queryByText("Trần Thu Hà")).not.toBeInTheDocument();
    expect(screen.getByText(/xoá nội dung sau 30 ngày/)).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: /Bài đã quét/ })).not.toBeInTheDocument();

    await user.click(rowOf("Sàn BĐS Thành Đạt"));
    expect(await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Chi tiết bài đã thu" })).not.toBeInTheDocument());
  });

  it("opens from «Tìm trong tất cả bài đã đọc» with the search box focused", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "Cơ hội" });
    await user.click(screen.getByRole("button", { name: /^Radar/i }));
    await user.click(screen.getByRole("tab", { name: "Group" }));
    await user.click(await screen.findByRole("button", { name: "Tìm trong tất cả bài đã đọc" }));

    const search = await screen.findByRole("searchbox", { name: "Tìm trong bài đã thu" });
    await waitFor(() => expect(search).toHaveFocus());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await user.type(search, "hoa hong{Enter}");
    await waitFor(() => expect(lastQuery().search).toBe("hoa hong"));
    expect(await screen.findByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText("Trần Thu Hà")).not.toBeInTheDocument());
  });

  it("sends every filter in the query and starts again from the first page", async () => {
    const user = userEvent.setup();
    await renderPosts();
    expect(lastQuery()).toMatchObject({ source_ids: null, since: null, status: null, radar_id: null, search: null, cursor: null, limit: 30 });

    await user.selectOptions(screen.getByRole("combobox", { name: "Lọc theo group" }), SRC2);
    await waitFor(() => expect(lastQuery().source_ids).toEqual([SRC2]));

    const before = Date.now();
    await user.selectOptions(screen.getByRole("combobox", { name: "Thời gian thu" }), "24h");
    await waitFor(() => expect(lastQuery().since).not.toBeNull());
    expect(lastQuery().since!).toBeGreaterThanOrEqual(before - 86_400_000 - 1000);
    expect(lastQuery().since!).toBeLessThanOrEqual(Date.now() - 86_400_000 + 1000);

    await user.selectOptions(screen.getByRole("combobox", { name: "Trạng thái bài" }), "rejected");
    await waitFor(() => expect(lastQuery().status).toBe("rejected"));

    await user.selectOptions(screen.getByRole("combobox", { name: /^Radar/ }), RADAR1);
    await waitFor(() => expect(lastQuery().radar_id).toBe(RADAR1));
    expect(screen.getByText(/Trạng thái đang tính theo radar «Khách thuê căn hộ Cầu Giấy»/)).toBeInTheDocument();

    await user.click(screen.getByRole("checkbox", { name: "Chỉ bài bị cắt bớt" }));
    await waitFor(() => expect(lastQuery().truncated_only).toBe(true));

    const calls = browseQueries().length;
    await user.type(screen.getByRole("searchbox", { name: "Tìm trong bài đã thu" }), "cau giay");
    expect(browseQueries()).toHaveLength(calls);
    await user.click(screen.getByRole("button", { name: "Tìm" }));
    await waitFor(() => expect(lastQuery().search).toBe("cau giay"));
    expect(browseQueries().every((q) => q.cursor === null)).toBe(true);

    await user.click(screen.getAllByRole("button", { name: "Xoá bộ lọc" })[0]!);
    await waitFor(() =>
      expect(lastQuery()).toMatchObject({ source_ids: null, since: null, status: null, radar_id: null, search: null, truncated_only: null })
    );
    expect(screen.getByRole("searchbox", { name: "Tìm trong bài đã thu" })).toHaveValue("");
    expect(localStorage.getItem("dealsonar.workspace.posts-status")).toBe(JSON.stringify("all"));
  });

  it("labels each status in Vietnamese with reasons and flags", async () => {
    await renderPosts();
    expect(screen.getByText("9 bài")).toBeInTheDocument();
    const pending = rowOf("Đặng Thị Mai");
    expect(within(pending).getByText("Chờ AI")).toBeInTheDocument();
    expect(within(pending).getByText("Bị cắt bớt")).toBeInTheDocument();
    expect(within(pending).getByText("2 đính kèm")).toBeInTheDocument();
    expect(within(pending).getByText("Không rõ giờ đăng")).toBeInTheDocument();
    const lead = rowOf("Nguyễn Minh Tuấn", "Đã thành tin");
    expect(within(lead).getByText("Trùng ở 2 group")).toBeInTheDocument();
    expect(within(lead).getByText(/^Đăng /)).toBeInTheDocument();
    expect(within(rowOf("Nguyễn Minh Tuấn", "Trùng")).getByText("Trùng")).toBeInTheDocument();
    const rejected = rowOf("Sàn BĐS Thành Đạt");
    expect(within(rejected).getByText("Bị loại")).toBeInTheDocument();
    expect(within(rejected).getByText("Người cùng nghề đăng bài")).toBeInTheDocument();
    expect(within(rowOf("Hoàng Minh Đức")).getByText("AI lỗi")).toBeInTheDocument();
    expect(within(rowOf("Bùi Văn Long")).getByText("Chưa chấm")).toBeInTheDocument();
    expect(within(rowOf("Trần Thu Hà")).getByText("3 đính kèm")).toBeInTheDocument();
    // Purged posts are never listed.
    expect(screen.queryByText("Ngô Thanh Hương")).not.toBeInTheDocument();
  });

  it("pages with a cursor stack and shows a capped count", async () => {
    const user = userEvent.setup();
    const base = state.posts.find((p) => p.id === "01JCF600000000000000000004")!;
    for (let i = 0; i < 35; i++) {
      state.posts.push({ ...base, id: `old-${String(i).padStart(2, "0")}`, author_name: `Người cũ ${i}`, captured_at: base.captured_at - (i + 100) * 3_600_000 });
    }
    await renderPosts();
    expect(screen.getByText("44 bài")).toBeInTheDocument();
    expect(screen.getAllByRole("row")).toHaveLength(31);
    expect(screen.getByRole("button", { name: "Trang trước" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Trang tiếp theo" }));
    expect(await screen.findByText("Người cũ 34")).toBeInTheDocument();
    expect(lastQuery().cursor).toEqual({ at: expect.any(Number), id: expect.any(String) });
    expect(screen.getAllByRole("row")).toHaveLength(15);
    expect(screen.getByRole("button", { name: "Trang tiếp theo" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Trang trước" }));
    expect(await screen.findByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
    expect(lastQuery().cursor).toBeNull();

    const capped: PostBrowsePage = { items: [], next_cursor: null, total_capped: 1000, total_is_capped: true };
    const real = await api.postBrowse({});
    vi.spyOn(api, "postBrowse").mockResolvedValue({ ...capped, items: real.items });
    await user.selectOptions(screen.getByRole("combobox", { name: "Trạng thái bài" }), "lead");
    expect(await screen.findByText("1.000+ bài")).toBeInTheDocument();
  });

  it("ignores a slow stale response after the filters changed", async () => {
    const user = userEvent.setup();
    await renderPosts();
    const real = api.postBrowse;
    let releaseStale: (() => void) | null = null;
    const stale: PostBrowsePage = {
      items: [{ ...(await real({})).items[0]!, id: "stale", author_name: "Kết quả cũ" }],
      next_cursor: null,
      total_capped: 1,
      total_is_capped: false,
    };
    vi.spyOn(api, "postBrowse")
      .mockImplementationOnce(() => new Promise((resolve) => { releaseStale = () => resolve(stale); }))
      .mockImplementation((q) => real(q));
    await user.selectOptions(screen.getByRole("combobox", { name: "Trạng thái bài" }), "lead");
    await user.selectOptions(screen.getByRole("combobox", { name: "Trạng thái bài" }), "rejected");
    await waitFor(() => expect(screen.queryByText("Trần Thu Hà")).not.toBeInTheDocument());
    await act(async () => { releaseStale?.(); });
    expect(screen.queryByText("Kết quả cũ")).not.toBeInTheDocument();
    expect(screen.getByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
  });

  it("opens safe permalinks and explains blocked ones", async () => {
    const user = userEvent.setup();
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    state.posts.find((p) => p.author_name === "Bùi Văn Long")!.permalink = "javascript:alert(1)";
    await renderPosts();

    await user.click(within(rowOf("Sàn BĐS Thành Đạt")).getByRole("button", { name: "Mở trên Facebook" }));
    expect(open).toHaveBeenCalledWith(
      "https://www.facebook.com/groups/thuenhacaugiay/posts/98765432104/",
      "_blank",
      "noopener,noreferrer"
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(within(rowOf("Bùi Văn Long")).getByRole("button", { name: "Mở trên Facebook" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Đã chặn mở liên kết");
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("shows a load error with a working retry", async () => {
    const user = userEvent.setup();
    const [sources, radars, settings] = await Promise.all([api.sourceList(), api.radarList(), api.settingsGet()]);
    const spy = vi.spyOn(api, "postBrowse").mockRejectedValueOnce(new Error("Mất kết nối cơ sở dữ liệu"));
    render(<PostsScreen sources={sources} radars={radars} settings={settings} refreshToken={0} onLeadChanged={vi.fn()} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Mất kết nối cơ sở dữ liệu");
    expect(screen.queryByText("Chưa có bài nào được thu.")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Thử lại" }));
    expect(await screen.findByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it("offers a next step when nothing was collected or nothing matches", async () => {
    const user = userEvent.setup();
    await renderPosts();
    await user.type(screen.getByRole("searchbox", { name: "Tìm trong bài đã thu" }), "khong co bai nay{Enter}");
    expect(await screen.findByText("Không có bài nào khớp bộ lọc.")).toBeInTheDocument();
    const clear = screen.getAllByRole("button", { name: "Xoá bộ lọc" });
    await user.click(clear[clear.length - 1]!);
    expect(await screen.findByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
  });

  it("sends the user to Group when no post was collected yet", async () => {
    const user = userEvent.setup();
    state.posts = [];
    const [sources, radars, settings] = await Promise.all([api.sourceList(), api.radarList(), api.settingsGet()]);
    render(<PostsScreen sources={sources} radars={radars} settings={settings} refreshToken={0} onLeadChanged={vi.fn()} />);
    expect(await screen.findByText("Chưa có bài nào được thu.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Mở Group để quét" }));
    expect(location.hash).toBe("#sources");
  });

  it("explains how each radar judged a post and lets the user mark a miss", async () => {
    const user = userEvent.setup();
    const feedback = vi.spyOn(api, "leadFeedback");
    await renderPosts();
    rowOf("Sàn BĐS Thành Đạt").focus();
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    expect(await within(dialog).findByText("Khách thuê căn hộ Cầu Giấy · phiên bản 1")).toBeInTheDocument();
    expect(within(dialog).getByText("Không khớp")).toBeInTheDocument();
    expect(within(dialog).getByText("Bộ luật")).toBeInTheDocument();
    expect(within(dialog).getByText("Người cùng nghề đăng bài")).toBeInTheDocument();
    expect(within(dialog).getByText("Điểm 8%")).toBeInTheDocument();
    expect(within(dialog).getByText(/Lý do: Phát hiện cụm từ môi giới/)).toBeInTheDocument();
    expect(within(dialog).getByText(/Bên em có quỹ căn 2PN/)).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Đánh dấu bỏ sót" }));
    expect(await within(dialog).findByRole("button", { name: "Đã đánh dấu bỏ sót" })).toBeDisabled();
    // Same call as the rejected list in Cơ hội.
    expect(feedback).toHaveBeenCalledWith({
      evaluation_id: "01JCF800000000000000000091",
      post_id: "01JCF600000000000000000004",
      radar_version_id: "01JCF400000000000000000001",
      label: "missed",
      origin: "app",
    });
    expect(state.rejectedEvaluations.find((e) => e.evaluation_id === "01JCF800000000000000000091")?.marked_missed).toBe(true);
  });

  it("explains a post no radar evaluated", async () => {
    const user = userEvent.setup();
    await renderPosts();
    await user.click(rowOf("Bùi Văn Long"));
    const dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    expect(await within(dialog).findByText("Chưa radar nào chấm bài này.")).toBeInTheDocument();
    expect(within(dialog).getByText("Lúc thu bài chưa có Radar nào đang bật cho group này.")).toBeInTheDocument();
    expect(within(dialog).getByText(/Radar đang theo dõi group này: Xe máy cũ dưới 20 triệu \(Tạm dừng\)/)).toBeInTheDocument();
  });

  it("opens the lead of a post, lists duplicate copies and shows an unknown publish time", async () => {
    const user = userEvent.setup();
    await renderPosts();
    await user.click(rowOf("Nguyễn Minh Tuấn", "Đã thành tin"));
    let dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    const copies = await within(dialog).findByRole("region", { name: "Bài trùng ở group khác" });
    expect(within(copies).getByText(/Nhà Đất Chính Chủ Hà Nội/)).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Mở tin" }));
    const leadDialog = await screen.findByRole("dialog", { name: "Chi tiết tin" });
    expect(await within(leadDialog).findByText(/Vợ chồng cần thuê căn hộ 2PN Dịch Vọng Hậu/)).toBeInTheDocument();
    await user.click(within(leadDialog).getByRole("button", { name: "Đóng" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Chi tiết tin" })).not.toBeInTheDocument());

    await user.click(within(dialog).getByRole("button", { name: "Đóng" }));
    await user.click(rowOf("Đặng Thị Mai"));
    dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    expect(await within(dialog).findByText("Không rõ giờ đăng")).toBeInTheDocument();
    expect(within(dialog).getByText(/Facebook chỉ hiện một phần bài này/)).toBeInTheDocument();
    expect(within(dialog).getByText("Đang chờ AI")).toBeInTheDocument();
    expect(within(dialog).getByText("2 đính kèm")).toBeInTheDocument();
  });

  it("purges selected posts after confirmation and reports what was kept", async () => {
    const user = userEvent.setup();
    const purge = vi.spyOn(api, "postPurgeContent");
    await renderPosts();
    await user.click(within(rowOf("Sàn BĐS Thành Đạt")).getByRole("checkbox"));
    await user.click(within(rowOf("Trần Thu Hà")).getByRole("checkbox"));
    await user.click(within(rowOf("Đặng Thị Mai")).getByRole("checkbox"));
    expect(screen.getByText("Đã chọn 3 bài")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Xoá nội dung bài đã chọn" }));
    const confirm = screen.getByRole("dialog", { name: "Xoá nội dung bài đã chọn" });
    expect(within(confirm).getByText(/không hoàn tác được/)).toBeInTheDocument();
    await user.click(within(confirm).getByRole("button", { name: "Xoá nội dung 3 bài" }));

    expect(await screen.findByText(
      "Đã xoá nội dung 1 bài. Giữ lại 1 bài đã thành tin. Giữ lại 1 bài đang chờ AI hoặc AI lỗi."
    )).toBeInTheDocument();
    expect(purge).toHaveBeenCalledWith([
      "01JCF600000000000000000004",
      "01JCF600000000000000000002",
      "01JCF600000000000000000006",
    ]);
    await waitFor(() => expect(screen.queryByText("Sàn BĐS Thành Đạt")).not.toBeInTheDocument());
    expect(screen.getByText("Trần Thu Hà")).toBeInTheDocument();
  });

  it("purges one post from its detail, and cancelling sends nothing", async () => {
    const user = userEvent.setup();
    const purge = vi.spyOn(api, "postPurgeContent");
    await renderPosts();
    await user.click(rowOf("Phạm Quốc Khánh"));
    const dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    await user.click(await within(dialog).findByRole("button", { name: "Xoá nội dung bài" }));
    await user.click(within(screen.getByRole("dialog", { name: "Xoá nội dung bài này" })).getByRole("button", { name: "Huỷ" }));
    expect(purge).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "Xoá nội dung bài" }));
    await user.click(within(screen.getByRole("dialog", { name: "Xoá nội dung bài này" })).getByRole("button", { name: "Xoá nội dung" }));
    expect(await within(dialog).findByText("Đã xoá nội dung 1 bài.")).toBeInTheDocument();
    expect(purge).toHaveBeenCalledWith(["01JCF600000000000000000005"]);
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Xoá nội dung bài" })).toBeDisabled());
    expect(within(dialog).getByText(/Nội dung bài viết đã hết hạn lưu giữ hoặc trống/)).toBeInTheDocument();
  });

  it("purges a whole group only after an explicit confirmation", async () => {
    const user = userEvent.setup();
    const purge = vi.spyOn(api, "sourcePurgeContent");
    await renderPosts();
    expect(screen.queryByRole("button", { name: /các bài chưa thành tin của group này/ })).not.toBeInTheDocument();
    await user.selectOptions(screen.getByRole("combobox", { name: "Lọc theo group" }), SRC2);
    await user.click(await screen.findByRole("button", { name: "Xoá nội dung các bài chưa thành tin của group này" }));
    const confirm = screen.getByRole("dialog", { name: "Xoá nội dung bài của group" });
    expect(within(confirm).getByText(/Nhà Đất Chính Chủ Hà Nội/)).toBeInTheDocument();
    const go = within(confirm).getByRole("button", { name: "Xoá nội dung các bài chưa thành tin" });
    expect(go).toBeDisabled();
    await user.click(within(confirm).getByRole("checkbox", { name: /không khôi phục được/ }));
    await user.click(go);
    expect(await screen.findByText("Đã xoá nội dung 2 bài. Giữ lại 1 bài đã thành tin.")).toBeInTheDocument();
    expect(purge).toHaveBeenCalledWith(SRC2);
    await waitFor(() => expect(screen.queryByText("Phạm Quốc Khánh")).not.toBeInTheDocument());
  });

  it("previews one post with a chosen radar without creating a lead", async () => {
    const user = userEvent.setup();
    const start = vi.spyOn(api, "radarPreviewStart");
    const leadsBefore = state.leads.length;
    await renderPosts();
    await user.click(rowOf("Đặng Thị Mai"));
    const dialog = await screen.findByRole("dialog", { name: "Chi tiết bài đã thu" });
    const trial = await within(dialog).findByRole("region", { name: "Chấm thử với Radar" });
    expect(within(trial).getByText(/không tạo tin, không gửi thông báo/)).toBeInTheDocument();
    expect(within(trial).getByRole("combobox", { name: "Radar để chấm thử" })).toHaveValue(RADAR1);
    await user.click(within(trial).getByRole("button", { name: "Chấm thử" }));
    expect(start).toHaveBeenCalledWith({ radar_id: RADAR1, post_ids: ["01JCF600000000000000000006"] });
    expect(await within(trial).findByText(/Khách thuê căn hộ Cầu Giấy: Khớp/, {}, { timeout: 3000 })).toBeInTheDocument();
    expect(within(trial).getByText(/Điểm 82%/)).toBeInTheDocument();
    expect(within(trial).getByText(/Lý do: Người đăng nêu rõ nhu cầu/)).toBeInTheDocument();
    expect(state.leads).toHaveLength(leadsBefore);
  });
});

describe("Cơ hội → Bài đã thu", () => {
  it("mock post_search returns nothing for a blank query, like the real store", async () => {
    expect(await api.postSearch("   ")).toEqual([]);
    expect((await api.postSearch("hoa hong")).map((p) => p.author_name)).toContain("Sàn BĐS Thành Đạt");
  });

  it("links the rejected-post list to the post browser filtered by status and radar", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "Cơ hội" });
    await user.selectOptions(screen.getByRole("combobox", { name: "Lọc theo radar" }), RADAR1);
    await user.click(screen.getByRole("button", { name: "Xem các bài bị loại gần nhất" }));
    const dialog = await screen.findByRole("dialog", { name: "Các bài bị loại gần nhất" });
    expect(within(dialog).getAllByRole("button", { name: "Đánh dấu bỏ sót" }).length).toBeGreaterThan(0);
    await user.click(within(dialog).getByRole("button", { name: "Xem trong Bài đã thu" }));

    expect(await screen.findByRole("heading", { name: "Bài đã thu" })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Trạng thái bài" })).toHaveValue("rejected");
    expect(screen.getByRole("combobox", { name: /^Radar/ })).toHaveValue(RADAR1);
    await waitFor(() => expect(lastQuery()).toMatchObject({ status: "rejected", radar_id: RADAR1 }));
    expect(await screen.findByText("Sàn BĐS Thành Đạt")).toBeInTheDocument();
  });
});
