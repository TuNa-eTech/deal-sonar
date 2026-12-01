// Mock handlers: data lifecycle (backup, purge, delete).

import type { RadarUpdateResult } from "../../../types/ipc";
import { getRadarDetail } from "./radars";
import type { MockCommandTable } from "./types";
import { invokeMockCommand } from "../index";
import { resetMockBackend, state } from "../store";
import { validateRetentionDays } from "../retention";

const DAY_MS = 86_400_000;

function effectiveRetentionDays(days: unknown): number {
  return days == null ? state.settings.unmatched_retention_days : validateRetentionDays(days);
}

/** Posts `data_purge` would remove: still stored, older than the window, not a lead. */
function expiredPosts(now: number, days: number) {
  const leadPostIds = new Set(state.leads.map((l) => l.post_id));
  return state.posts.filter(
    (p) => p.purged_at == null && p.captured_at < now - days * DAY_MS && !leadPostIds.has(p.id),
  );
}

export const dataCommands: MockCommandTable = {
  workspace_action: async (args) => {
    const input=(args.input??{}) as Record<string,unknown>;
    if(args.action==="backups")return {paths:["/mock/backups/dealsonar.sqlite3"],pending:false};
    if(args.action==="restore"){if(input.confirm!=="KHOI PHUC")throw new Error("Nhập KHOI PHUC để xác nhận");return {restart_required:true};}
    if(args.action==="restore_cancel")return {cancelled:true};
    if(args.action==="rollback"){
      const d=getRadarDetail(String(input.radar_id));
      if(d.radar.current_version!==input.expected_version)throw new Error("Radar đã thay đổi");
      const v=d.versions.find(v=>v.version===input.version);if(!v)throw new Error("Phiên bản không tồn tại");
      const result=await invokeMockCommand<RadarUpdateResult>("radar_update",{input:{id:d.radar.id,description:v.description,user_profession:v.user_profession,fields:v.fields,match_policy:v.match_policy,confirm_version_upgrade:true}});return result.detail;
    }
    throw new Error("Thao tác không được hỗ trợ");
  },

  data_backup: async () => {
    return {
      path: `~/Library/Application Support/DealSonar/backups/dealsonar-manual-${Date.now()}.db`,
      created_at: Date.now(),
    };
  },

  data_purge: async (args) => {
    const days = effectiveRetentionDays(args.unmatched_retention_days);
    const now = Date.now();
    const expired = expiredPosts(now, days);
    for (const post of expired) {
      post.text = null;
      post.purged_at = now;
    }
    return {
      posts_purged: expired.length,
      evaluations_cleaned: expired.length,
    };
  },

  data_purge_preview: async (args) => {
    const days = effectiveRetentionDays(args.unmatched_retention_days);
    return { retention_days: days, posts_to_purge: expiredPosts(Date.now(), days).length };
  },

  data_storage_stats: async () => {
    const retained = state.posts.filter((p) => p.purged_at == null);
    const capturedTimes = retained.map((p) => p.captured_at);
    return {
      retained_posts: retained.length,
      purged_posts: state.posts.length - retained.length,
      posts_with_lead: new Set(state.leads.map((l) => l.post_id)).size,
      oldest_retained_captured_at: capturedTimes.length ? Math.min(...capturedTimes) : null,
      // Synthetic file size: a fresh database plus ~2 KB per stored post.
      db_size_bytes: 3_145_728 + state.posts.length * 2_048,
      unmatched_retention_days: state.settings.unmatched_retention_days,
    };
  },

  data_delete_all: async (args) => {
    const phrase = String(args.confirm_phrase ?? "").trim();
    if (phrase !== "XOA TOAN BO") {
      throw new Error("Cụm từ xác nhận không khớp.");
    }
    const preservedCalls = state.calls;
    resetMockBackend({ onboarding: true, emptyRadars: true });
    state.calls = preservedCalls;
    return { deleted: true };
  },
};
