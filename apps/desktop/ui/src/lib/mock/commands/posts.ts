// Mock handlers: posts and rejected evaluations.

import { removeVietnameseDiacritics } from "../../format";
import type {
  ManualPurgeResult,
  Post,
  PostBrowseItem,
  PostBrowsePage,
  PostBrowseQuery,
  PostDetailView,
  PostStatus,
  RejectReason,
  SourcePostCursor,
  SourcePostPage,
} from "../../../types/ipc";
import type { MockCommandTable } from "./types";
import type { MockEvaluation, MockPostExtra } from "../seed";
import { state } from "../store";

const BROWSE_COUNT_CAP = 1000;

function extraOf(postId: string): MockPostExtra {
  return state.postExtras[postId] ?? { attachment_count: 0, dup_cluster_id: null, is_cluster_head: true };
}

function liveEvaluations(postId: string, radarId: string | null): MockEvaluation[] {
  return state.evaluations.filter((e) => e.post_id === postId && (!radarId || e.radar_id === radarId));
}

function leadsOf(postId: string, radarId: string | null) {
  return state.leads.filter((l) => l.post_id === postId && (!radarId || l.radar_id === radarId));
}

function clusterSize(postId: string): number {
  const cluster = extraOf(postId).dup_cluster_id;
  return cluster ? state.posts.filter((p) => extraOf(p.id).dup_cluster_id === cluster).length : 1;
}

/** Same precedence as the store: lead > pending_ai > ai_failed > duplicate > rejected > not_evaluated. */
function postStatus(postId: string, radarId: string | null): PostStatus {
  if (leadsOf(postId, radarId).length > 0) return "lead";
  const evals = liveEvaluations(postId, radarId);
  if (evals.some((e) => e.state === "pending_ai")) return "pending_ai";
  if (evals.some((e) => e.state === "ai_failed")) return "ai_failed";
  if (!extraOf(postId).is_cluster_head || evals.some((e) => e.reject_reason === "duplicate")) return "duplicate";
  if (evals.length > 0) return "rejected";
  return "not_evaluated";
}

function fold(text: string): string {
  return removeVietnameseDiacritics(text).toLowerCase();
}

function browseItem(post: Post, radarId: string | null): PostBrowseItem {
  const evals = liveEvaluations(post.id, radarId);
  const rejectReasons: RejectReason[] = [];
  for (const e of evals) {
    if (e.state === "done" && e.reject_reason && !rejectReasons.includes(e.reject_reason)) {
      rejectReasons.push(e.reject_reason);
    }
  }
  const extra = extraOf(post.id);
  return {
    id: post.id,
    source_id: post.source_id,
    source_name: post.source_name,
    author_name: post.author_name,
    permalink: post.permalink,
    text: post.text ?? "",
    text_truncated: post.text_truncated,
    created_at: post.created_at,
    captured_at: post.captured_at,
    strategy: post.strategy,
    attachment_count: extra.attachment_count,
    is_cluster_head: extra.is_cluster_head,
    cluster_size: clusterSize(post.id),
    lead_ids: leadsOf(post.id, radarId).map((l) => l.id),
    radars_evaluated: new Set(evals.map((e) => e.radar_id)).size,
    reject_reasons: rejectReasons,
    status: postStatus(post.id, radarId),
  };
}

/** Purge the content of retained posts, keeping leads and posts still waiting for AI. */
function purgePosts(ids: string[]): ManualPurgeResult {
  const result: ManualPurgeResult = {
    purged: 0,
    skipped_with_lead: 0,
    skipped_pending_ai: 0,
    already_purged_or_missing: 0,
  };
  const now = Date.now();
  for (const id of new Set(ids)) {
    const post = state.posts.find((p) => p.id === id);
    if (!post || post.text === null) {
      result.already_purged_or_missing += 1;
    } else if (leadsOf(id, null).length > 0) {
      result.skipped_with_lead += 1;
    } else if (liveEvaluations(id, null).some((e) => e.state !== "done")) {
      result.skipped_pending_ai += 1;
    } else {
      post.text = null;
      post.purged_at = now;
      result.purged += 1;
    }
  }
  return result;
}

export const postCommands: MockCommandTable = {
  post_get: async (args) => {
    const id = String(args.id ?? "");
    const post = state.posts.find((p) => p.id === id);
    if (!post) throw new Error(`Không tìm thấy bài viết: ${id}`);
    return structuredClone(post);
  },

  post_list_by_source: async (args): Promise<SourcePostPage> => {
    const pageSize = 30;
    const before = args.before as SourcePostCursor | null;
    const timestamp = (post: Post) => post.created_at ?? post.captured_at;
    const items = state.posts
      .filter((post) => post.source_id === args.source_id && post.text !== null)
      .filter((post) => !before || timestamp(post) < before.at ||
        (timestamp(post) === before.at && post.id < before.id))
      .sort((a, b) => timestamp(b) - timestamp(a) || (a.id < b.id ? 1 : -1))
      .slice(0, pageSize + 1);
    const hasMore = items.length > pageSize;
    if (hasMore) items.pop();
    const last = items[items.length - 1];
    return structuredClone({
      items,
      next_cursor: hasMore && last ? { at: timestamp(last), id: last.id } : null,
    });
  },

  post_search: async (args) => {
    const q = fold(String(args.query ?? "").trim());
    // The real store returns nothing for a blank query.
    if (!q) return [];
    const sourceId = args.source_id ? String(args.source_id) : null;
    const limit = Number(args.limit ?? 30);
    let matched = state.posts.filter((p) => p.text !== null);
    if (sourceId) {
      matched = matched.filter((p) => p.source_id === sourceId);
    }
    matched = matched.filter((p) => fold(`${p.text ?? ""} ${p.author_name}`).includes(q));
    return structuredClone(matched.slice(0, limit));
  },

  post_browse: async (args): Promise<PostBrowsePage> => {
    const query = (args.query ?? {}) as PostBrowseQuery;
    const limit = query.limit ?? 30;
    if (!Number.isInteger(limit) || limit < 1 || limit > 100) {
      throw new Error("Số bài mỗi trang phải từ 1 đến 100.");
    }
    if (query.since != null && query.until != null && query.since > query.until) {
      throw new Error("Khoảng thời gian không hợp lệ: thời điểm bắt đầu phải trước thời điểm kết thúc.");
    }
    const radarId = query.radar_id?.trim() || null;
    if (radarId && !state.radars.some((r) => r.id === radarId)) {
      throw new Error(`Không tìm thấy radar: ${radarId}`);
    }
    const sourceIds = (query.source_ids ?? []).filter((id) => id.trim());
    const search = fold(query.search?.trim() ?? "");
    const status = query.status ?? "all";

    const matched = state.posts
      .filter((p) => p.text !== null)
      .filter((p) => !sourceIds.length || sourceIds.includes(p.source_id))
      .filter((p) => query.since == null || p.captured_at >= query.since)
      .filter((p) => query.until == null || p.captured_at <= query.until)
      .filter((p) => !query.truncated_only || p.text_truncated)
      .filter((p) => !search || fold(`${p.text ?? ""} ${p.author_name}`).includes(search))
      .filter((p) => status === "all" || postStatus(p.id, radarId) === status)
      .sort((a, b) => b.captured_at - a.captured_at || (a.id < b.id ? 1 : -1));

    const cursor = query.cursor;
    const afterCursor = cursor
      ? matched.filter((p) => p.captured_at < cursor.at || (p.captured_at === cursor.at && p.id < cursor.id))
      : matched;
    const page = afterCursor.slice(0, limit + 1);
    const hasMore = page.length > limit;
    if (hasMore) page.pop();
    const last = page[page.length - 1];
    return structuredClone({
      items: page.map((p) => browseItem(p, radarId)),
      next_cursor: hasMore && last ? { at: last.captured_at, id: last.id } : null,
      total_capped: Math.min(matched.length, BROWSE_COUNT_CAP),
      total_is_capped: matched.length > BROWSE_COUNT_CAP,
    });
  },

  post_detail: async (args): Promise<PostDetailView> => {
    const id = String(args.id ?? "");
    const post = state.posts.find((p) => p.id === id);
    if (!post) throw new Error(`Không tìm thấy bài viết: ${id}`);
    const radarName = (radarId: string) => state.radars.find((r) => r.id === radarId)?.name ?? "Radar đã xoá";
    const evaluations = liveEvaluations(id, null)
      .map((e) => {
        const lead = state.leads.find((l) => l.post_id === id && l.radar_id === e.radar_id);
        const { post_id, ...rest } = e;
        void post_id;
        return {
          ...rest,
          radar_name: radarName(e.radar_id),
          lead_id: lead?.id ?? null,
          lead_status: lead?.status ?? null,
        };
      })
      .sort((a, b) => a.radar_name.localeCompare(b.radar_name, "vi") || b.radar_version - a.radar_version);
    const cluster = extraOf(id).dup_cluster_id;
    return structuredClone({
      post,
      status: postStatus(id, null),
      cluster_size: clusterSize(id),
      evaluations,
      leads: leadsOf(id, null).map((l) => ({
        lead_id: l.id,
        radar_id: l.radar_id,
        radar_name: l.radar_name,
        status: l.status,
        created_at: l.created_at,
      })),
      cluster_copies: cluster
        ? state.posts
            .filter((p) => p.id !== id && extraOf(p.id).dup_cluster_id === cluster)
            .sort((a, b) => a.captured_at - b.captured_at)
            .map((p) => ({
              id: p.id,
              source_id: p.source_id,
              source_name: p.source_name,
              permalink: p.permalink,
              captured_at: p.captured_at,
              is_cluster_head: extraOf(p.id).is_cluster_head,
              purged: p.text === null,
            }))
        : [],
      watching_radars: state.radars
        .filter((r) => r.source_ids.includes(post.source_id))
        .map((r) => ({ id: r.id, name: r.name, status: r.status })),
    });
  },

  post_purge_content: async (args): Promise<ManualPurgeResult> => {
    const ids = Array.isArray(args.post_ids) ? args.post_ids.map(String) : [];
    if (ids.length === 0) throw new Error("Chọn ít nhất một bài để xoá nội dung");
    if (ids.length > 500) throw new Error("Chỉ xoá nội dung tối đa 500 bài mỗi lần");
    return purgePosts(ids);
  },

  source_purge_content: async (args): Promise<ManualPurgeResult> => {
    const sourceId = String(args.source_id ?? "");
    if (!state.sources.some((s) => s.id === sourceId)) throw new Error(`Không tìm thấy group: ${sourceId}`);
    return purgePosts(state.posts.filter((p) => p.source_id === sourceId && p.text !== null).map((p) => p.id));
  },

  evaluation_list_rejected: async (args) => {
    const radarId = String(args.radar_id ?? "");
    const items = radarId
      ? state.rejectedEvaluations.filter((e) => e.radar_id === radarId)
      : state.rejectedEvaluations;
    return structuredClone(items);
  },
};
