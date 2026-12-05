import React, { useEffect, useState } from "react";
import {offerUndo} from "../components/UndoCenter";
import { api } from "../lib/api";
import { formatRelativeTime } from "../lib/format";
import { openSafeSetupUrl } from "../lib/security";
import { isIdleSource } from "../lib/weeklyReview";
import type { LicenseStatus, Radar, Source } from "../types/ipc";
import { Badge, Button, Input } from "../components/ui";
import type { BadgeTone } from "../components/ui/Badge";
import { openPostsTab } from "./PostsScreen";

const ALLOWED_GROUP_URL_PREFIXES = [
  "https://www.facebook.com/groups/",
  "https://m.facebook.com/groups/",
  "https://web.facebook.com/groups/",
];

const DAY_MS = 24 * 60 * 60 * 1000;
/** Below this share of posts turning into leads a group mostly costs scan time. */
const LOW_QUALITY = 0.01;
/** Too few posts in 7 days to judge a group's quality. */
const MIN_POSTS_FOR_QUALITY = 30;

function isValidFacebookGroupUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!ALLOWED_GROUP_URL_PREFIXES.some((prefix) => trimmed.startsWith(prefix))) {
    return false;
  }
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "https:" && !parsed.username && !parsed.password;
  } catch {
    return false;
  }
}

/** Share of the group's posts in the last 7 days that became a lead the user kept. */
export function sourceQuality(s: Source): number | null {
  if (s.posts_7d === undefined || s.leads_7d === undefined || s.posts_7d <= 0) return null;
  return Math.min(1, s.leads_7d / s.posts_7d);
}

/** A followed group that gives (almost) nothing back: worth unfollowing to free a scan slot. */
export function isWeakSource(s: Source, nowMs: number = Date.now()): boolean {
  if (isIdleSource(s, nowMs)) return true;
  if (!s.followed) return false;
  const q = sourceQuality(s);
  return q !== null && (s.posts_7d ?? 0) >= MIN_POSTS_FOR_QUALITY && q < LOW_QUALITY;
}

function formatPercent(share: number): string {
  return `${(share * 100).toLocaleString("vi-VN", { minimumFractionDigits: 1, maximumFractionDigits: 1 })}%`;
}

function clock(ts: number): string {
  return new Date(ts).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
}

function scanChip(s: Source, now: number): { text: string; tone: BadgeTone } {
  if (s.state === "inaccessible") return { text: "Không truy cập được", tone: "danger" };
  if (s.state === "error") return { text: s.last_crawl_at ? `Lỗi · ${clock(s.last_crawl_at)}` : "Lỗi", tone: "danger" };
  if (!s.last_crawl_at) return { text: "Chưa quét", tone: "neutral" };
  if (now - s.last_crawl_at > DAY_MS) return { text: formatRelativeTime(s.last_crawl_at, now), tone: "warning" };
  return { text: `${clock(s.last_crawl_at)} · Ổn định`, tone: "success" };
}

interface SourcesScreenProps {
  sources: Source[];
  license: LicenseStatus;
  onChanged: () => void;
}

export const SourcesScreen: React.FC<SourcesScreenProps> = ({
  sources,
  license,
  onChanged,
}) => {
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [scans, setScans] = useState<Record<string, {runId?: string; started?: number; text: string; busy: boolean}>>({});
  const [radars, setRadars] = useState<Radar[]>([]);
  const [onlyWeak, setOnlyWeak] = useState(false);

  useEffect(() => {
    let cancelled = false;
    api.radarList()
      .then((list) => { if (!cancelled) setRadars(list); })
      .catch(() => { if (!cancelled) setRadars([]); });
    return () => { cancelled = true; };
  }, [sources]);

  useEffect(() => {
    const pending = Object.entries(scans).filter(([, scan]) => scan.busy && scan.runId);
    if (!pending.length) return;
    let cancelled = false;
    const refresh = async () => {
      for (const [id, scan] of pending) {
        try {
          const runs = await api.crawlRunList(id, 10);
          if (cancelled) return;
          const result = runs.find(run => run.id === scan.runId);
          if (!result && Date.now() - (scan.started ?? 0) < 90_000) continue;
          const text = result
            ? result.status === "ok" || result.status === "empty"
              ? `Quét hoàn tất · ${result.posts_new} bài mới`
              : `Quét chưa hoàn tất · ${result.error ?? "kiểm tra kết nối và quyền truy cập nhóm"}`
            : "Chưa nhận kết quả. Kiểm tra tiện ích DealSonar trong Chrome.";
          setScans(current => current[id]?.runId === scan.runId
            ? { ...current, [id]: { text, busy: false } }
            : current);
        } catch (error) {
          if (!cancelled) setScans(current => current[id]?.runId === scan.runId
            ? { ...current, [id]: {text: `Chưa đọc được lượt quét. ${String(error)}`, busy: false} }
            : current);
        }
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 2500);
    return () => { cancelled = true; window.clearInterval(timer); };
  }, [scans]);

  const [groupUrl, setGroupUrl] = useState("");
  const [groupUrlError, setGroupUrlError] = useState<string | null>(null);
  const [groupUrlHint, setGroupUrlHint] = useState<string | null>(null);

  const handleQuickOpenGroup = () => {
    const trimmed = groupUrl.trim();
    if (!isValidFacebookGroupUrl(trimmed) || !openSafeSetupUrl(trimmed)) {
      setGroupUrlHint(null);
      setGroupUrlError(
        "Hãy dán đúng link nhóm Facebook (bắt đầu bằng https://www.facebook.com/groups/...)"
      );
      return;
    }
    setGroupUrlError(null);
    setGroupUrlHint(
      "Đã mở nhóm trong Chrome. Sau khi vào nhóm, bấm Làm mới danh sách nếu chưa thấy tự cập nhật."
    );
  };

  const now = Date.now();
  const weakSources = sources.filter((s) => isWeakSource(s, now));

  const [leadSort, setLeadSort] = useState<"desc" | "asc" | null>(null);
  const toggleLeadSort = () =>
    setLeadSort((current) => (current === null ? "desc" : current === "desc" ? "asc" : null));
  const listed = onlyWeak && weakSources.length > 0 ? weakSources : sources;
  const shownSources = leadSort
    ? [...listed].sort((a, b) =>
        leadSort === "desc"
          ? (b.leads_7d ?? 0) - (a.leads_7d ?? 0)
          : (a.leads_7d ?? 0) - (b.leads_7d ?? 0)
      )
    : listed;

  const followed = sources.filter((s) => s.followed);
  const followedCount = followed.length;
  const priorityCount = sources.filter((s) => s.priority).length;

  // Scan coverage of the followed groups over the last 24 hours.
  const failing = followed.filter((s) => s.state !== "ok").length;
  const fresh = followed.filter((s) => s.state === "ok" && s.last_crawl_at != null && now - s.last_crawl_at <= DAY_MS).length;
  const stale = followedCount - failing - fresh;
  const lastScanAt = followed.reduce<number | null>((max, s) => (s.last_crawl_at && (!max || s.last_crawl_at > max) ? s.last_crawl_at : max), null);
  const runningScans = Object.values(scans).filter((scan) => scan.busy).length;

  const radarsOf = (s: Source) => radars.filter((r) => r.status !== "archived" && r.source_ids.includes(s.id));

  const handleToggleFollow = async (s: Source) => {
    setErrorMsg(null);
    try {
      if (s.followed) {
        const allRadars=await api.radarList();
        const affected=allRadars.filter(r=>r.source_ids.includes(s.id));
        if(affected.length&&!window.confirm(`Bỏ theo dõi “${s.name}” ảnh hưởng ${affected.map(r=>r.name).join(", ")}. Bạn có thể hoàn tác sau thao tác. Tiếp tục?`))return;
        await api.sourceUnfollow(s.id);
        offerUndo(`Đã bỏ theo dõi ${s.name}`,async()=>{await api.sourceFollow(s.id);if(s.priority)await api.sourceSetPriority(s.id,true);onChanged();});
      } else {
        await api.sourceFollow(s.id);
      }
      onChanged();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTogglePriority = async (s: Source) => {
    setErrorMsg(null);
    try {
      await api.sourceSetPriority(s.id, !s.priority);
      onChanged();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCrawlNow = async (s: Source) => {
    setErrorMsg(null);
    setScans(current => ({...current, [s.id]: {text: "Đang gửi lệnh…", busy: true}}));
    try {
      const result = await api.sourceCrawlNow(s.id, "manual");
      setScans(current => ({...current, [s.id]: result.queued
        ? {runId: result.run_id, started: Date.now(), text: "Đã gửi lệnh · đang chờ tiện ích báo kết quả", busy: true}
        : {text: "Chưa gửi được. Mở Chrome có tiện ích DealSonar rồi thử lại.", busy: false}}));
    } catch (error) {
      setScans(current => ({...current, [s.id]: {text: String(error), busy: false}}));
    }
  };

  const share = (count: number) => (followedCount ? `${(count / followedCount) * 100}%` : "0%");

  return (
    <div className="sources-workspace">
      <header className="screen-header">
        <div>
          <h1 className="screen-title">Group</h1>
          <p className="screen-subtitle">
            Đang theo dõi {followedCount}/{license.limits.max_followed_groups} group của gói{" "}
            {license.plan === "pro" ? "Pro" : "Cá nhân"} · ưu tiên {priorityCount}/3 group (chu kỳ 5 phút)
          </p>
        </div>

        <div className="management-header-actions">
          <Button onClick={() => openPostsTab({}, { focusSearch: true })}>
            Tìm trong tất cả bài đã đọc
          </Button>
          <Button
            variant="primary"
            onClick={() => openSafeSetupUrl("https://www.facebook.com/groups/joins/")}
          >
            Mở danh sách Group trong Chrome
          </Button>
        </div>
      </header>

      {followedCount > 0 && (
        <section className="sources-scan" aria-labelledby="sources-scan-title">
          <div className="sources-scan-head">
            <strong id="sources-scan-title">
              {lastScanAt ? `Lượt quét gần nhất lúc ${clock(lastScanAt)}` : "Chưa có lượt quét nào"} · {followedCount} group
            </strong>
            <span className="text-muted">
              {runningScans > 0 ? `${runningScans} lượt quét thủ công đang chạy` : "Quét tự động theo lịch của tiện ích Chrome"}
            </span>
          </div>
          <div className="sources-scan-bar" aria-hidden="true">
            {fresh > 0 && <i className="ok" style={{ width: share(fresh) }} />}
            {stale > 0 && <i className="stale" style={{ width: share(stale) }} />}
            {failing > 0 && <i className="bad" style={{ width: share(failing) }} />}
          </div>
          <ul className="sources-scan-legend">
            <li className="ok">Quét được trong 24 giờ · {fresh}</li>
            <li className="stale">Chưa quét trong 24 giờ · {stale}</li>
            <li className="bad">Lỗi truy cập · {failing}</li>
          </ul>
        </section>
      )}

      {weakSources.length > 0 && (
        <section className="sources-hint" aria-label="Gợi ý dọn group">
          <span>
            <strong>Gợi ý:</strong> {weakSources.length} group có dưới 1% bài thành tin trong 7 ngày. Bỏ theo dõi để
            dành chỗ quét cho group tốt hơn.
          </span>
          <Button size="sm" aria-pressed={onlyWeak} onClick={() => setOnlyWeak((v) => !v)}>
            {onlyWeak ? "Hiện tất cả group" : `Xem ${weakSources.length} group`}
          </Button>
        </section>
      )}

      <div className="sources-quick-open">
        <label htmlFor="sources-quick-open-input">Mở nhanh link Group Facebook</label>
        <Input
          id="sources-quick-open-input"
          aria-label="Mở nhanh link Group Facebook"
          placeholder="Dán link group (https://www.facebook.com/groups/...)..."
          value={groupUrl}
          onChange={(e) => {
            setGroupUrl(e.target.value);
            if (groupUrlError) setGroupUrlError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              handleQuickOpenGroup();
            }
          }}
        />
        <Button size="sm" onClick={handleQuickOpenGroup}>
          Mở trong Chrome
        </Button>
        {groupUrlError && (
          <div role="alert" className="field-hint sources-quick-error">
            {groupUrlError}
          </div>
        )}
        {groupUrlHint && (
          <div role="status" className="field-hint sources-quick-hint">
            {groupUrlHint}
          </div>
        )}
      </div>

      {errorMsg && (
        <div className="health-banner danger">
          <span>{errorMsg}</span>
        </div>
      )}
      {sources.length === 0 && (
        <section className="sources-empty">
          <h2>Chưa có nhóm Facebook</h2>
          <p className="text-muted">Mở danh sách nhóm Facebook trong Chrome có tiện ích DealSonar, rồi chờ đồng bộ. Nếu chưa thấy nhóm, kiểm tra kết nối Chrome và làm mới danh sách.</p>
          <div className="management-row-actions">
            <Button onClick={onChanged}>Làm mới danh sách</Button>
            <Button onClick={() => { location.hash = "health"; }}>Kiểm tra kết nối Chrome</Button>
          </div>
        </section>
      )}

      {sources.length > 0 && (
        <div className="table-wrap source-directory">
          <table className="crm-table sources-table">
            <thead>
              <tr>
                <th>Group</th>
                <th>Radar đang dùng</th>
                <th>Chất lượng</th>
                <th
                  className="sortable"
                  tabIndex={0}
                  aria-sort={leadSort === "desc" ? "descending" : leadSort === "asc" ? "ascending" : "none"}
                  onClick={toggleLeadSort}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") toggleLeadSort();
                  }}
                >
                  Tin đúng 7 ngày {leadSort === "desc" ? "↓" : leadSort === "asc" ? "↑" : ""}
                </th>
                <th>Quét gần nhất</th>
                <th><span className="visually-hidden">Thao tác</span></th>
              </tr>
            </thead>
            <tbody>
              {shownSources.map((s) => {
                const quality = sourceQuality(s);
                const used = radarsOf(s);
                const chip = scanChip(s, now);
                const weak = quality !== null && quality < LOW_QUALITY;
                return (
                  <tr key={s.id} className={s.followed ? undefined : "unfollowed"}>
                    <td className="sources-name">
                      <strong>{s.name}</strong>
                      <div className="field-hint">
                        {s.member_count ? `${s.member_count.toLocaleString("vi-VN")} thành viên · ` : ""}
                        ~{s.posts_per_day} bài/ngày · {s.privacy === "private" ? "Group kín" : "Công khai"}
                      </div>
                      <div className="field-hint">
                        Đã lưu {s.stored_post_count.toLocaleString("vi-VN")} bài trong kho
                      </div>
                    </td>
                    <td>
                      {used.length === 0 ? (
                        <span className="text-muted">Chưa radar nào</span>
                      ) : (
                        <span className="sources-radars">
                          {used.map((r) => <Badge key={r.id}>{r.name}</Badge>)}
                        </span>
                      )}
                    </td>
                    <td>
                      {quality === null ? (
                        <span className="text-muted" title="Chưa có bài nào trong 7 ngày để tính">—</span>
                      ) : (
                        <span
                          className="sources-quality"
                          title={`${(s.leads_7d ?? 0).toLocaleString("vi-VN")} tin từ ${(s.posts_7d ?? 0).toLocaleString("vi-VN")} bài trong 7 ngày`}
                        >
                          <span className="sources-quality-bar" aria-hidden="true">
                            <i className={weak ? "weak" : undefined} style={{ width: `${Math.min(100, quality * 1000)}%` }} />
                          </span>
                          <span className="sources-quality-value">{formatPercent(quality)}</span>
                        </span>
                      )}
                    </td>
                    <td>
                      {s.leads_7d === undefined ? (
                        "—"
                      ) : (
                        <>
                          <strong>{s.leads_7d.toLocaleString("vi-VN")} tin</strong>
                          <div className="field-hint">
                            {s.last_lead_at ? `Tin gần nhất ${formatRelativeTime(s.last_lead_at)}` : "Chưa có tin đúng"}
                          </div>
                          {isIdleSource(s) && (
                            <div className="source-idle">
                              <Badge tone="warning">Chưa ra tin nào trong 7 ngày</Badge>
                              <Button
                                size="sm"
                                aria-label={`Bỏ theo dõi ${s.name}: chưa ra tin nào trong 7 ngày`}
                                onClick={() => void handleToggleFollow(s)}
                              >
                                Bỏ theo dõi
                              </Button>
                            </div>
                          )}
                        </>
                      )}
                    </td>
                    <td>
                      <Badge tone={chip.tone}>{chip.text}</Badge>
                      {s.state !== "ok" && s.last_error && <div className="sources-error">{s.last_error}</div>}
                    </td>
                    <td>
                      <div className="management-row-actions sources-actions">
                        <Button
                          variant={s.followed ? "default" : "primary"} size="sm"
                          onClick={() => void handleToggleFollow(s)}
                        >
                          {s.followed ? "Bỏ theo dõi" : "Theo dõi"}
                        </Button>
                        <Button
                          size="sm"
                          disabled={!s.followed || scans[s.id]?.busy}
                          onClick={() => void handleCrawlNow(s).catch(e=>setErrorMsg(String(e)))}
                        >
                          Quét ngay
                        </Button>
                        <Button size="sm" onClick={() => openPostsTab({ source: s.id })}>
                          Xem bài đã quét
                        </Button>
                        <Button
                          size="sm"
                          className={s.priority ? "priority-selected" : undefined}
                          aria-pressed={s.priority}
                          title={s.priority ? "Bỏ ưu tiên: quét theo chu kỳ thường" : "Ưu tiên: quét mỗi 5 phút"}
                          disabled={!s.followed}
                          onClick={() => void handleTogglePriority(s)}
                        >
                          {s.priority ? "Ưu tiên" : "Thường"}
                        </Button>
                        {scans[s.id] && <small role="status" className="sources-scan-status">{scans[s.id]?.text}</small>}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
};
