import React, { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import {
  formatExactTime,
  formatRelativeTime,
  RADAR_STATUS_LABELS,
  REJECT_REASON_LABELS,
} from "../lib/format";
import { openFacebookPermalink, renderHighlightedPostText } from "../lib/security";
import { readWorkspace, saveWorkspace, useWorkspace } from "../lib/workspace";
import type {
  DecidedBy,
  ManualPurgeResult,
  PostBrowseCursor,
  PostBrowseItem,
  PostBrowsePage,
  PostBrowseQuery,
  PostDetailView,
  PostEvaluationView,
  PostStatus,
  PostStatusFilter,
  PreviewRunState,
  Radar,
  Settings,
  Source,
} from "../types/ipc";
import { LeadDetailPanel } from "../components/LeadDetailPanel";
import { Badge, Button, Modal, ModalBody, ModalFooter, ModalHeader, Select } from "../components/ui";
import type { BadgeTone } from "../components/ui";

export type PostTimeRange = "24h" | "7d" | "30d" | "all";

const RANGE_OPTIONS: Array<{ key: PostTimeRange; label: string; ms: number | null }> = [
  { key: "24h", label: "24 giờ", ms: 86_400_000 },
  { key: "7d", label: "7 ngày", ms: 7 * 86_400_000 },
  { key: "30d", label: "30 ngày", ms: 30 * 86_400_000 },
  { key: "all", label: "Tất cả", ms: null },
];

export const POST_STATUS_LABELS: Record<PostStatus, string> = {
  lead: "Đã thành tin",
  pending_ai: "Chờ AI",
  ai_failed: "AI lỗi",
  duplicate: "Trùng",
  rejected: "Bị loại",
  not_evaluated: "Chưa chấm",
};

const STATUS_TONES: Record<PostStatus, BadgeTone> = {
  lead: "success",
  pending_ai: "warning",
  ai_failed: "danger",
  duplicate: "neutral",
  rejected: "danger",
  not_evaluated: "neutral",
};

const DECIDED_BY_LABELS: Record<DecidedBy, string> = {
  dedup: "Lọc trùng",
  prefilter: "Lọc sơ bộ",
  rule: "Bộ luật",
  ai: "AI",
  postfilter: "Lọc sau AI",
};

const PAGE_SIZE = 30;

/** Filters of the post browser, each saved under `posts-<key>`. */
export interface PostFilters {
  source: string;
  range: PostTimeRange;
  status: PostStatusFilter;
  radar: string;
  search: string;
  truncated: boolean;
}

const DEFAULT_FILTERS: PostFilters = {
  source: "",
  range: "all",
  status: "all",
  radar: "",
  search: "",
  truncated: false,
};

/**
 * Open the "Bài đã thu" tab with exactly these filters (others reset), optionally focusing search.
 * Works from any screen: saves the workspace keys the tab reads on mount, then routes by hash.
 */
export function openPostsTab(filters: Partial<PostFilters> = {}, options: { focusSearch?: boolean } = {}): void {
  const next = { ...DEFAULT_FILTERS, ...filters };
  (Object.keys(next) as Array<keyof PostFilters>).forEach((key) => saveWorkspace(`posts-${key}`, next[key]));
  if (options.focusSearch) saveWorkspace("posts-focus-search", true);
  location.hash = "posts";
}

function purgeSummary(result: ManualPurgeResult): string {
  const parts = [`Đã xoá nội dung ${result.purged.toLocaleString("vi-VN")} bài.`];
  if (result.skipped_with_lead) parts.push(`Giữ lại ${result.skipped_with_lead} bài đã thành tin.`);
  if (result.skipped_pending_ai) parts.push(`Giữ lại ${result.skipped_pending_ai} bài đang chờ AI hoặc AI lỗi.`);
  if (result.already_purged_or_missing) {
    parts.push(`${result.already_purged_or_missing} bài đã bị xoá nội dung trước đó hoặc không còn.`);
  }
  return parts.join(" ");
}

function PostFlags({ truncated, attachments, clusterSize }: { truncated: boolean; attachments: number; clusterSize: number }) {
  if (!truncated && attachments === 0 && clusterSize <= 1) return null;
  return (
    <span className="post-flags">
      {truncated && <Badge>Bị cắt bớt</Badge>}
      {attachments > 0 && <Badge>{attachments} đính kèm</Badge>}
      {clusterSize > 1 && <Badge>Trùng ở {clusterSize} group</Badge>}
    </span>
  );
}

interface ConfirmPurgeDialogProps {
  title: string;
  confirmLabel: string;
  busy: boolean;
  /** Ask for an explicit "I understand" tick before the confirm button unlocks. */
  requireAck?: boolean;
  error?: string | null;
  children: React.ReactNode;
  onConfirm: () => void;
  onCancel: () => void;
}

function ConfirmPurgeDialog({ title, confirmLabel, busy, requireAck, error, children, onConfirm, onCancel }: ConfirmPurgeDialogProps) {
  const [ack, setAck] = useState(false);
  return (
    <Modal label={title} size="sm">
      <ModalHeader>
        <h3>{title}</h3>
      </ModalHeader>
      <ModalBody>
        {children}
        <p className="field-hint">
          Việc này không hoàn tác được. Bài đã thành tin và bài đang chờ AI (hoặc AI lỗi) sẽ được giữ nguyên. Bài đã xoá
          nội dung vẫn được nhớ để không bị thu lại như bài mới.
        </p>
        {requireAck && (
          <label className="post-purge-ack">
            <input type="checkbox" checked={ack} onChange={(e) => setAck(e.target.checked)} />
            <span>Tôi hiểu nội dung bị xoá sẽ không khôi phục được</span>
          </label>
        )}
        {error && <p role="alert" className="field-hint post-error">{error}</p>}
      </ModalBody>
      <ModalFooter>
        <Button onClick={onCancel} disabled={busy}>Huỷ</Button>
        <Button variant="danger" disabled={busy || (requireAck && !ack)} onClick={onConfirm}>
          {busy ? "Đang xoá…" : confirmLabel}
        </Button>
      </ModalFooter>
    </Modal>
  );
}

interface PostsScreenProps {
  sources: Source[];
  radars: Radar[];
  settings: Settings;
  refreshToken: number;
  onLeadChanged: () => void;
}

export const PostsScreen: React.FC<PostsScreenProps> = ({ sources, radars, settings, refreshToken, onLeadChanged }) => {
  const [sourceId, setSourceId] = useWorkspace<string>("posts-source", DEFAULT_FILTERS.source);
  const [range, setRange] = useWorkspace<PostTimeRange>("posts-range", DEFAULT_FILTERS.range);
  const [status, setStatus] = useWorkspace<PostStatusFilter>("posts-status", DEFAULT_FILTERS.status);
  const [storedRadarId, setRadarId] = useWorkspace<string>("posts-radar", DEFAULT_FILTERS.radar);
  const [search, setSearch] = useWorkspace<string>("posts-search", DEFAULT_FILTERS.search);
  const [truncated, setTruncated] = useWorkspace<boolean>("posts-truncated", DEFAULT_FILTERS.truncated);
  const [searchDraft, setSearchDraft] = useState(search);
  // A radar deleted since the filter was saved would make every request fail.
  const radarId = radars.some((r) => r.id === storedRadarId) ? storedRadarId : "";

  const [cursor, setCursor] = useState<PostBrowseCursor | null>(null);
  const [pageHistory, setPageHistory] = useState<(PostBrowseCursor | null)[]>([]);
  const [page, setPage] = useState<PostBrowsePage | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [linkError, setLinkError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [detailId, setDetailId] = useState<string | null>(null);
  const [leadId, setLeadId] = useState<string | null>(null);
  const [purgeTarget, setPurgeTarget] = useState<"selected" | "source" | null>(null);
  const [purgeBusy, setPurgeBusy] = useState(false);
  const [purgeError, setPurgeError] = useState<string | null>(null);
  const seq = useRef(0);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (readWorkspace("posts-focus-search", false)) {
      saveWorkspace("posts-focus-search", false);
      searchRef.current?.focus();
    }
  }, []);

  /** Any filter change starts again from the first page. */
  const changeFilter = <T,>(set: (value: T) => void) => (value: T) => {
    set(value);
    setCursor(null);
    setPageHistory([]);
  };

  const buildQuery = useCallback((pageCursor: PostBrowseCursor | null): PostBrowseQuery => {
    const rangeMs = RANGE_OPTIONS.find((r) => r.key === range)?.ms ?? null;
    return {
      source_ids: sourceId ? [sourceId] : null,
      since: rangeMs === null ? null : Date.now() - rangeMs,
      status: status === "all" ? null : status,
      radar_id: radarId || null,
      search: search.trim() || null,
      truncated_only: truncated || null,
      cursor: pageCursor,
      limit: PAGE_SIZE,
    };
  }, [sourceId, range, status, radarId, search, truncated]);

  const load = useCallback(async () => {
    const request = ++seq.current;
    setLoading(true);
    setError(null);
    try {
      const res = await api.postBrowse(buildQuery(cursor));
      if (request !== seq.current) return;
      setPage(res);
      setSelected([]);
    } catch (e) {
      if (request === seq.current) setError(String(e));
    } finally {
      if (request === seq.current) setLoading(false);
    }
  }, [buildQuery, cursor]);

  useEffect(() => {
    void load();
    return () => { seq.current++; };
  }, [load, refreshToken]);

  const filtered =
    sourceId !== DEFAULT_FILTERS.source || range !== DEFAULT_FILTERS.range || status !== DEFAULT_FILTERS.status ||
    radarId !== DEFAULT_FILTERS.radar || search.trim() !== "" || truncated;

  const clearFilters = () => {
    setSourceId(DEFAULT_FILTERS.source);
    setRange(DEFAULT_FILTERS.range);
    setStatus(DEFAULT_FILTERS.status);
    setRadarId(DEFAULT_FILTERS.radar);
    setSearch(DEFAULT_FILTERS.search);
    setSearchDraft("");
    setTruncated(DEFAULT_FILTERS.truncated);
    setCursor(null);
    setPageHistory([]);
  };

  const submitSearch = (e: React.FormEvent) => {
    e.preventDefault();
    changeFilter(setSearch)(searchDraft.trim());
  };

  const openPermalink = (permalink: string) => {
    const result = openFacebookPermalink(permalink);
    setLinkError(result.error);
  };

  const runPurge = async () => {
    if (!purgeTarget) return;
    setPurgeBusy(true);
    setPurgeError(null);
    try {
      const result = purgeTarget === "source"
        ? await api.sourcePurgeContent(sourceId)
        : await api.postPurgeContent(selected);
      setNotice(purgeSummary(result));
      setPurgeTarget(null);
      setSelected([]);
      await load();
    } catch (e) {
      setPurgeError(String(e));
    } finally {
      setPurgeBusy(false);
    }
  };

  const items = page?.items ?? [];
  const sourceName = sources.find((s) => s.id === sourceId)?.name ?? "group đã chọn";
  const radarName = radars.find((r) => r.id === radarId)?.name;
  const countLabel = page
    ? page.total_is_capped ? "1.000+ bài" : `${page.total_capped.toLocaleString("vi-VN")} bài`
    : "";
  const allSelected = items.length > 0 && items.every((it) => selected.includes(it.id));

  return (
    <div className="lead-table-workspace posts-workspace tp-posts-screen">
      <header className="tp-posts-head">
        <div>
          <h1 className="screen-title">Bài đã thu</h1>
          <p className="screen-subtitle">
            Bài gốc từ các group, kể cả bài không thành tin, để hiểu vì sao một bài khớp hoặc không khớp. Bài không thành
            tin sẽ bị xoá nội dung sau {settings.unmatched_retention_days} ngày.
          </p>
        </div>
        {sourceId && (
          <Button onClick={() => { setPurgeError(null); setPurgeTarget("source"); }}>
            Xoá nội dung các bài chưa thành tin của group này
          </Button>
        )}
      </header>

      {error && (
        <div className="health-banner danger" role="alert">
          <span>Không tải được bài đã thu. {error}</span>
          <Button onClick={() => void load()}>Thử lại</Button>
        </div>
      )}
      {linkError && (
        <div className="health-banner danger" role="alert">
          <span>{linkError}</span>
          <Button size="sm" onClick={() => setLinkError(null)}>Ẩn</Button>
        </div>
      )}
      {notice && (
        <div className="tp-toast" role="status">
          <span>{notice}</span>
          <button type="button" onClick={() => setNotice(null)}>Ẩn</button>
        </div>
      )}

      <div className="tp-posts-filters post-filters">
        <label className="tp-flt tp-flt-select">
          <span>Group:</span>
          <select aria-label="Lọc theo group" value={sourceId} onChange={(e) => changeFilter(setSourceId)(e.target.value)}>
            <option value="">Tất cả</option>
            {sources.map((s) => (
              <option key={s.id} value={s.id}>{s.name}</option>
            ))}
          </select>
          <Chevron />
        </label>
        <label className="tp-flt tp-flt-select">
          <select aria-label="Thời gian thu" value={range} onChange={(e) => changeFilter(setRange)(e.target.value as PostTimeRange)}>
            {RANGE_OPTIONS.map((r) => (
              <option key={r.key} value={r.key}>{r.key === "all" ? "Mọi thời điểm" : `${r.label} qua`}</option>
            ))}
          </select>
          <Chevron />
        </label>
        <label className="tp-flt tp-flt-select">
          <span>Radar:</span>
          <select
            aria-label="Radar (trạng thái tính theo radar được chọn)"
            value={radarId}
            onChange={(e) => changeFilter(setRadarId)(e.target.value)}
          >
            <option value="">Tất cả</option>
            {radars.map((r) => (
              <option key={r.id} value={r.id}>{r.name}</option>
            ))}
          </select>
          <Chevron />
        </label>
        <span className="tp-divider" aria-hidden="true" />
        <div className="tp-status-pills" role="group" aria-label="Trạng thái bài">
          {(["all", ...Object.keys(POST_STATUS_LABELS)] as PostStatusFilter[]).map((st) => (
            <button
              key={st}
              type="button"
              className={`tp-flt ${status === st ? "on" : ""}`}
              aria-pressed={status === st}
              onClick={() => changeFilter(setStatus)(st)}
            >
              {st === "all" ? "Tất cả" : POST_STATUS_LABELS[st]}
            </button>
          ))}
        </div>
      </div>

      <div className="tp-posts-filters">
        <form role="search" className="post-search tp-search-form" onSubmit={submitSearch}>
          <label className="tp-search">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={searchRef}
              type="search"
              aria-label="Tìm trong bài đã thu"
              placeholder="Gõ từ khoá, không cần dấu (cau giay, 2pn…)"
              value={searchDraft}
              onChange={(e) => setSearchDraft(e.target.value)}
            />
          </label>
          <Button size="sm" type="submit">Tìm</Button>
        </form>
        <label className={`tp-flt tp-toggle ${truncated ? "on" : ""}`}>
          <input type="checkbox" checked={truncated} onChange={(e) => changeFilter(setTruncated)(e.target.checked)} />
          <span>Chỉ bài bị cắt bớt</span>
        </label>
        <Button size="sm" disabled={!filtered} onClick={clearFilters}>Xoá bộ lọc</Button>
        <span className="tp-posts-count">
          {radarName ? `Trạng thái đang tính theo radar «${radarName}». ` : ""}
          {countLabel}
        </span>
      </div>

      {selected.length > 0 && (
        <div className="bulk-actions">
          <strong>{selected.length} bài đã chọn</strong>
          <span className="lt-bulk-spacer" />
          <Button onClick={() => { setPurgeError(null); setPurgeTarget("selected"); }}>
            Xoá nội dung bài đã chọn
          </Button>
          <Button onClick={() => setSelected([])}>Bỏ chọn</Button>
        </div>
      )}

      {loading && <div className="queue-loading" role="status">Đang tải bài đã thu…</div>}

      {!loading && !error && page && items.length === 0 ? (
        <div className="opportunity-empty tp-posts-empty">
          {filtered ? (
            <>
              <h3>Không có bài nào khớp bộ lọc.</h3>
              <p className="text-muted">Thử khoảng thời gian dài hơn, bỏ bớt điều kiện hoặc tìm bằng từ khoá khác.</p>
              <Button variant="primary" onClick={clearFilters}>Xoá bộ lọc</Button>
            </>
          ) : (
            <>
              <h3>Chưa có bài nào được thu.</h3>
              <p className="text-muted">
                Theo dõi group trong Group rồi bấm «Quét ngay» để tiện ích đọc bài mới. Bài đã đọc sẽ hiện ở đây.
              </p>
              <Button variant="primary" onClick={() => { location.hash = "sources"; }}>Mở Group để quét</Button>
            </>
          )}
        </div>
      ) : (
        <section className="tp-posts-card" aria-busy={loading}>
          <table className="tp-post-list post-table">
            <thead>
              <tr>
                <th className="tp-post-check">
                  <input
                    type="checkbox"
                    aria-label="Chọn tất cả bài trên trang"
                    checked={allSelected}
                    disabled={items.length === 0}
                    onChange={(e) => setSelected(e.target.checked ? items.map((it) => it.id) : [])}
                  />
                </th>
                <th>Bài</th>
                <th><span className="visually-hidden">Thao tác</span></th>
              </tr>
            </thead>
            <tbody>
              {items.map((item) => (
                <PostRow
                  key={item.id}
                  item={item}
                  highlight={search.trim()}
                  checked={selected.includes(item.id)}
                  onCheck={(checked) => setSelected((xs) => (checked ? [...xs, item.id] : xs.filter((id) => id !== item.id)))}
                  onOpen={() => setDetailId(item.id)}
                  onOpenPermalink={() => openPermalink(item.permalink)}
                />
              ))}
            </tbody>
          </table>
        </section>
      )}

      {(pageHistory.length > 0 || page?.next_cursor) && (
        <div className="pagination table-pagination">
          <Button
            size="sm"
            disabled={!pageHistory.length || loading}
            onClick={() => { setCursor(pageHistory[pageHistory.length - 1] ?? null); setPageHistory((xs) => xs.slice(0, -1)); }}
          >
            Trang trước
          </Button>
          <Button
            size="sm"
            disabled={!page?.next_cursor || loading}
            onClick={() => { setPageHistory((xs) => [...xs, cursor]); setCursor(page?.next_cursor ?? null); }}
          >
            Trang tiếp theo
          </Button>
        </div>
      )}

      {purgeTarget === "selected" && (
        <ConfirmPurgeDialog
          title="Xoá nội dung bài đã chọn"
          confirmLabel={`Xoá nội dung ${selected.length} bài`}
          busy={purgeBusy}
          error={purgeError}
          onCancel={() => setPurgeTarget(null)}
          onConfirm={() => void runPurge()}
        >
          <p>Xoá nội dung {selected.length} bài đã chọn khỏi máy này.</p>
        </ConfirmPurgeDialog>
      )}
      {purgeTarget === "source" && (
        <ConfirmPurgeDialog
          title="Xoá nội dung bài của group"
          confirmLabel="Xoá nội dung các bài chưa thành tin"
          busy={purgeBusy}
          error={purgeError}
          requireAck
          onCancel={() => setPurgeTarget(null)}
          onConfirm={() => void runPurge()}
        >
          <p>Xoá nội dung mọi bài chưa thành tin đã thu từ «{sourceName}», ở mọi thời điểm, không chỉ các bài đang hiện.</p>
        </ConfirmPurgeDialog>
      )}

      {detailId && (
        <PostDetailDialog
          key={detailId}
          postId={detailId}
          attachmentCount={items.find((it) => it.id === detailId)?.attachment_count ?? 0}
          radars={radars}
          onSelectPost={setDetailId}
          onClose={() => setDetailId(null)}
          onOpenLead={setLeadId}
          onPurged={() => void load()}
          onLeadChanged={onLeadChanged}
        />
      )}

      {leadId && (
        <Modal label="Chi tiết tin" size="lg">
          <ModalBody>
            <LeadDetailPanel
              key={leadId}
              leadId={leadId}
              onClose={() => setLeadId(null)}
              onUpdated={onLeadChanged}
            />
          </ModalBody>
        </Modal>
      )}
    </div>
  );
};

function Chevron() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" aria-hidden="true">
      <path d="M6 9l6 6 6-6" />
    </svg>
  );
}

interface PostRowProps {
  item: PostBrowseItem;
  highlight: string;
  checked: boolean;
  onCheck: (checked: boolean) => void;
  onOpen: () => void;
  onOpenPermalink: () => void;
}

function PostRow({ item, highlight, checked, onCheck, onOpen, onOpenPermalink }: PostRowProps) {
  return (
    <tr
      tabIndex={0}
      className={`post-row tp-post ${checked ? "selected" : ""}`}
      onClick={onOpen}
      onKeyDown={(e) => {
        if (e.key === "Enter" && e.target === e.currentTarget) onOpen();
      }}
    >
      <td className="tp-post-check" onClick={(e) => e.stopPropagation()}>
        <input
          type="checkbox"
          aria-label={`Chọn bài của ${item.author_name}`}
          checked={checked}
          onChange={(e) => onCheck(e.target.checked)}
        />
      </td>
      <td className="tp-post-main">
        <div className="tp-post-meta">
          <Badge tone={STATUS_TONES[item.status]}>{POST_STATUS_LABELS[item.status]}</Badge>
          <span className="tp-post-source">{item.source_name}</span>
          <span className="tp-post-author">{item.author_name}</span>
          <span className="tp-post-time" title={`Thu lúc ${formatExactTime(item.captured_at)}`}>
            Thu {formatRelativeTime(item.captured_at)}
          </span>
          <span className="tp-post-time">
            {item.created_at === null ? "Không rõ giờ đăng" : `Đăng ${formatExactTime(item.created_at)}`}
          </span>
        </div>
        <div className="post-excerpt tp-post-text">{renderHighlightedPostText(item.text, highlight ? [highlight] : [])}</div>
        {item.status === "rejected" && item.reject_reasons.length > 0 && (
          <div className="tp-post-note">
            Lý do loại: <span>{item.reject_reasons.map((r) => REJECT_REASON_LABELS[r]).join(" · ")}</span>
          </div>
        )}
        <PostFlags truncated={item.text_truncated} attachments={item.attachment_count} clusterSize={item.cluster_size} />
      </td>
      <td className="tp-post-action" onClick={(e) => e.stopPropagation()}>
        <Button size="sm" title="Mở bài gốc trên Facebook" onClick={onOpenPermalink}>Bài gốc</Button>
      </td>
    </tr>
  );
}

function evaluationOutcome(ev: PostEvaluationView): string {
  if (ev.state === "pending_ai") return "Đang chờ AI";
  if (ev.state === "ai_failed") return "AI lỗi";
  return ev.verdict === "match" ? "Khớp" : "Không khớp";
}

type TrialState =
  | { phase: "idle" }
  | { phase: "running" }
  | { phase: "done"; run: PreviewRunState; radarName: string }
  | { phase: "error"; message: string };

interface PostDetailDialogProps {
  postId: string;
  /** Known from the list row; the post detail does not carry it. */
  attachmentCount: number;
  radars: Radar[];
  onSelectPost: (id: string) => void;
  onClose: () => void;
  onOpenLead: (leadId: string) => void;
  onPurged: () => void;
  onLeadChanged: () => void;
}

function PostDetailDialog({ postId, attachmentCount, radars, onSelectPost, onClose, onOpenLead, onPurged, onLeadChanged }: PostDetailDialogProps) {
  const [detail, setDetail] = useState<PostDetailView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [linkError, setLinkError] = useState<string | null>(null);
  const [missed, setMissed] = useState<string[]>([]);
  const [confirmPurge, setConfirmPurge] = useState(false);
  const [purgeBusy, setPurgeBusy] = useState(false);
  const [purgeError, setPurgeError] = useState<string | null>(null);
  const trialRadars = radars.filter((r) => r.status === "active" || r.status === "draft");
  const [chosenTrialRadarId, setTrialRadarId] = useState("");
  const [trial, setTrial] = useState<TrialState>({ phase: "idle" });
  const alive = useRef(true);
  const runningTrial = useRef<{ radarId: string; previewId: string } | null>(null);
  // Default to a radar that watches this post's group, else the first one that can preview.
  const trialRadarId = trialRadars.some((r) => r.id === chosenTrialRadarId)
    ? chosenTrialRadarId
    : trialRadars.find((r) => detail?.watching_radars.some((w) => w.id === r.id))?.id ?? trialRadars[0]?.id ?? "";

  const load = useCallback(async () => {
    setError(null);
    try {
      const view = await api.postDetail(postId);
      if (alive.current) setDetail(view);
    } catch (e) {
      if (alive.current) setError(String(e));
    }
  }, [postId]);

  useEffect(() => {
    alive.current = true;
    void load();
    return () => {
      alive.current = false;
      const running = runningTrial.current;
      if (running) void api.radarPreviewCancel(running.radarId, running.previewId).catch(() => undefined);
    };
  }, [load]);

  const markMissed = async (ev: PostEvaluationView) => {
    setMessage(null);
    try {
      const result = await api.leadFeedback({
        evaluation_id: ev.evaluation_id,
        post_id: postId,
        radar_version_id: ev.radar_version_id,
        label: "missed",
        origin: "app",
      });
      setMissed((xs) => [...xs, ev.evaluation_id]);
      if (result.updated_lead) {
        setMessage("Đã đưa bài về Cơ hội để bạn xử lý.");
        onLeadChanged();
        await load();
      }
    } catch (e) {
      setMessage(String(e));
    }
  };

  const runTrial = async () => {
    const radar = trialRadars.find((r) => r.id === trialRadarId);
    if (!radar) return;
    setTrial({ phase: "running" });
    try {
      let run = await api.radarPreviewStart({ radar_id: radar.id, post_ids: [postId] });
      runningTrial.current = { radarId: radar.id, previewId: run.preview_id };
      for (let i = 0; i < 240 && (run.status === "crawling" || run.status === "evaluating"); i++) {
        await new Promise((resolve) => setTimeout(resolve, 500));
        if (!alive.current) return;
        run = await api.radarPreviewGet(radar.id, run.preview_id);
      }
      if (run.status === "crawling" || run.status === "evaluating") {
        await api.radarPreviewCancel(radar.id, run.preview_id).catch(() => undefined);
        runningTrial.current = null;
        if (alive.current) setTrial({ phase: "error", message: "Chấm thử quá lâu chưa xong. Hãy thử lại sau." });
        return;
      }
      runningTrial.current = null;
      if (alive.current) setTrial({ phase: "done", run, radarName: radar.name });
    } catch (e) {
      runningTrial.current = null;
      if (alive.current) setTrial({ phase: "error", message: String(e) });
    }
  };

  const purge = async () => {
    setPurgeBusy(true);
    setPurgeError(null);
    try {
      const result = await api.postPurgeContent([postId]);
      setMessage(purgeSummary(result));
      setConfirmPurge(false);
      onPurged();
      await load();
    } catch (e) {
      setPurgeError(String(e));
    } finally {
      setPurgeBusy(false);
    }
  };

  const post = detail?.post;
  const purged = post ? post.text === null : false;
  const activeWatching = detail?.watching_radars.filter((r) => r.status === "active") ?? [];
  const leadsWithoutEvaluation = detail?.leads.filter((l) => !detail.evaluations.some((e) => e.lead_id === l.lead_id)) ?? [];
  const trialItem = trial.phase === "done" ? trial.run.items.find((it) => it.post_id === postId) : undefined;

  return (
    <Modal label="Chi tiết bài đã thu" size="lg">
      <ModalHeader>
        <h3>Chi tiết bài đã thu</h3>
        <Button size="sm" onClick={onClose}>Đóng</Button>
      </ModalHeader>
      <ModalBody className="post-detail">
        {error && (
          <div className="health-banner danger" role="alert">
            <span>Không tải được bài. {error}</span>
            <Button onClick={() => void load()}>Thử lại</Button>
          </div>
        )}
        {!detail && !error && <p role="status" className="text-muted">Đang tải bài…</p>}
        {detail && post && (
          <>
            {message && <p role="status" className="health-banner info">{message}</p>}
            {linkError && <p role="alert" className="health-banner danger">{linkError}</p>}
            <dl className="post-detail-meta">
              <dt>Group</dt>
              <dd>{post.source_name}</dd>
              <dt>Tác giả</dt>
              <dd>{post.author_name}</dd>
              <dt>Đăng lúc</dt>
              <dd>{post.created_at === null ? "Không rõ giờ đăng" : formatExactTime(post.created_at)}</dd>
              <dt>Thu lúc</dt>
              <dd>{formatExactTime(post.captured_at)}</dd>
              <dt>Trạng thái</dt>
              <dd>
                <Badge tone={STATUS_TONES[detail.status]}>{POST_STATUS_LABELS[detail.status]}</Badge>
                {purged && <span className="field-hint"> Nội dung đã xoá {post.purged_at ? formatRelativeTime(post.purged_at) : ""}</span>}
              </dd>
            </dl>
            <PostFlags truncated={post.text_truncated} attachments={attachmentCount} clusterSize={detail.cluster_size} />
            {post.text_truncated && (
              <p className="field-hint">Facebook chỉ hiện một phần bài này; nội dung đầy đủ có trên Facebook.</p>
            )}
            <div className="post-plain-text">{renderHighlightedPostText(post.text)}</div>
            <div className="toolbar-row post-detail-actions">
              <Button onClick={() => setLinkError(openFacebookPermalink(post.permalink).error)}>Mở trên Facebook</Button>
              <Button variant="danger" disabled={purged} onClick={() => { setPurgeError(null); setConfirmPurge(true); }}>
                Xoá nội dung bài
              </Button>
            </div>

            <section aria-label="Radar đã chấm bài này" className="post-detail-section">
              <h4>Radar đã chấm bài này</h4>
              {detail.evaluations.length === 0 ? (
                <div className="post-not-evaluated">
                  <p>Chưa radar nào chấm bài này.</p>
                  {activeWatching.length === 0 ? (
                    <p className="field-hint">Lúc thu bài chưa có Radar nào đang bật cho group này.</p>
                  ) : (
                    <p className="field-hint">
                      Radar chỉ chấm bài thu sau khi được bật và gắn với group. Bài này có thể đã được thu trước đó.
                    </p>
                  )}
                  {detail.watching_radars.length > 0 ? (
                    <p className="field-hint">
                      Radar đang theo dõi group này:{" "}
                      {detail.watching_radars.map((r) => `${r.name} (${RADAR_STATUS_LABELS[r.status]})`).join(", ")}.
                    </p>
                  ) : (
                    <p className="field-hint">Hiện chưa có radar nào theo dõi group này.</p>
                  )}
                </div>
              ) : (
                <ul className="post-evaluations">
                  {detail.evaluations.map((ev) => {
                    const rejected = ev.state === "done" && ev.verdict === "no_match";
                    const marked = missed.includes(ev.evaluation_id);
                    return (
                      <li key={ev.evaluation_id}>
                        <div className="management-row-heading">
                          <strong>{ev.radar_name} · phiên bản {ev.radar_version}</strong>
                          <span className="field-hint">{formatExactTime(ev.decided_at ?? ev.created_at)}</span>
                        </div>
                        <div className="post-flags">
                          <Badge tone={ev.verdict === "match" ? "success" : ev.state === "ai_failed" ? "danger" : rejected ? "warning" : "primary"}>
                            {evaluationOutcome(ev)}
                          </Badge>
                          {ev.decided_by && <Badge>{DECIDED_BY_LABELS[ev.decided_by]}</Badge>}
                          {ev.reject_reason && <Badge>{REJECT_REASON_LABELS[ev.reject_reason]}</Badge>}
                          {ev.score !== null && <span className="field-hint">Điểm {(ev.score * 100).toFixed(0)}%</span>}
                        </div>
                        {ev.reason && <p className="field-hint">Lý do: {ev.reason}</p>}
                        <div className="toolbar-row">
                          {ev.lead_id && (
                            <Button size="sm" onClick={() => onOpenLead(ev.lead_id!)}>Mở tin</Button>
                          )}
                          {rejected && !ev.lead_id && (
                            <Button
                              size="sm"
                              variant={marked ? "success" : "default"}
                              disabled={marked}
                              onClick={() => void markMissed(ev)}
                            >
                              {marked ? "Đã đánh dấu bỏ sót" : "Đánh dấu bỏ sót"}
                            </Button>
                          )}
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
              {leadsWithoutEvaluation.length > 0 && (
                <ul className="post-evaluations">
                  {leadsWithoutEvaluation.map((l) => (
                    <li key={l.lead_id} className="management-row-heading">
                      <span>Tin của radar {l.radar_name}</span>
                      <Button size="sm" onClick={() => onOpenLead(l.lead_id)}>Mở tin</Button>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            {detail.cluster_copies.length > 0 && (
              <section aria-label="Bài trùng ở group khác" className="post-detail-section">
                <h4>Bài trùng ở group khác</h4>
                <ul className="post-evaluations">
                  {detail.cluster_copies.map((copy) => (
                    <li key={copy.id} className="management-row-heading">
                      <span>
                        {copy.source_name} · thu {formatRelativeTime(copy.captured_at)}
                        {copy.is_cluster_head ? " · bài gốc" : ""}
                        {copy.purged ? " · đã xoá nội dung" : ""}
                      </span>
                      <Button size="sm" aria-label={`Xem bản ở ${copy.source_name}`} onClick={() => onSelectPost(copy.id)}>
                        Xem bản này
                      </Button>
                    </li>
                  ))}
                </ul>
              </section>
            )}

            <section aria-label="Chấm thử với Radar" className="post-detail-section">
              <h4>Chấm thử với Radar…</h4>
              <p className="field-hint">
                Chấm lại riêng bài này bằng radar bạn chọn. Chấm thử không tạo tin, không gửi thông báo và không đổi kết quả đã lưu.
              </p>
              {trialRadars.length === 0 ? (
                <p className="field-hint">Chưa có radar đang bật hoặc bản nháp để chấm thử.</p>
              ) : (
                <div className="toolbar-row">
                  <Select aria-label="Radar để chấm thử" value={trialRadarId} onChange={(e) => setTrialRadarId(e.target.value)}>
                    {trialRadars.map((r) => (
                      <option key={r.id} value={r.id}>{r.name} ({RADAR_STATUS_LABELS[r.status]})</option>
                    ))}
                  </Select>
                  <Button disabled={purged || trial.phase === "running" || !trialRadarId} onClick={() => void runTrial()}>
                    {trial.phase === "running" ? "Đang chấm thử…" : "Chấm thử"}
                  </Button>
                </div>
              )}
              {purged && <p className="field-hint">Nội dung bài đã xoá nên không chấm thử được.</p>}
              {trial.phase === "running" && <p role="status" className="field-hint">Đang chấm thử bài này…</p>}
              {trial.phase === "error" && <p role="alert" className="field-hint post-error">{trial.message}</p>}
              {trial.phase === "done" && (
                <div role="status" className="post-trial-result">
                  {trial.run.status === "error" ? (
                    <p>Chấm thử lỗi: {trial.run.error ?? "không rõ lý do"}</p>
                  ) : trialItem ? (
                    <>
                      <p>
                        <strong>{trial.radarName}: {trialItem.verdict === "match" ? "Khớp" : "Không khớp"}</strong>{" "}
                        · Điểm {(trialItem.score * 100).toFixed(0)}% · {DECIDED_BY_LABELS[trialItem.decided_by]}
                      </p>
                      <p className="field-hint">Lý do: {trialItem.reason}</p>
                    </>
                  ) : (
                    <p>Không chấm thử được bài này: nội dung đã bị xoá hoặc bài không còn.</p>
                  )}
                </div>
              )}
            </section>
          </>
        )}
      </ModalBody>
      {confirmPurge && (
        <ConfirmPurgeDialog
          title="Xoá nội dung bài này"
          confirmLabel="Xoá nội dung"
          busy={purgeBusy}
          error={purgeError}
          onCancel={() => setConfirmPurge(false)}
          onConfirm={() => void purge()}
        >
          <p>Xoá nội dung bài của {post?.author_name ?? "tác giả"} khỏi máy này.</p>
        </ConfirmPurgeDialog>
      )}
    </Modal>
  );
}
