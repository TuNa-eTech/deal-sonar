// Preview on real posts, notification setup, and feedback.

import React, { useState } from "react";
import { OperationStatus } from "../OperationStatus";
import { formatExtractedFieldValue, formatLifetime, lifetimeOptions } from "../../lib/format";
import { describeCondition, describeFilter } from "../../lib/versionDiff";
import { renderHighlightedPostText } from "../../lib/security";
import { INTENT_LABELS } from "./constants";
import type { RadarWizardModel } from "./useRadarWizard";
import type { PreviewItem } from "../../types/ipc";
import { Badge, Button, Input, Select } from "../ui";
import { FilterTraceView } from "./FilterTraceView";
import { describeAiError } from "./aiErrors";

export const StepPreview: React.FC<{ w: RadarWizardModel }> = ({ w }) => {
  const {
    editRadar,
    health,
    channels,
    notify,
    setNotify,
    hardFilters,
    condition,
    readyAck,
    setReadyAck,
    previewTab,
    setPreviewTab,
    isEditingActive,
    setStep,
    setAdvancedOpen,
    setSourcesOpen,
    radarName,
    wantIntent,
    excludePeers,
    fields,
    setFields,
    sources,
    selectedSourceIds,
    requiresVersionConfirm,
    confirmedUpgrade,
    setConfirmedUpgrade,
    previewState,
    previewLoading,
    suggesting,
    saving,
    previewSeconds,
    previewSyncError,
    previewRunning,
    previewBusy,
    crawlingForPreview,
    crawlForPreviewNotice,
    crawlSelectedSourcesForPreview,
    refineWithAi,
    stopPreview,
    startPreviewRun,
    handlePreviewFeedback,
    matchedPreviewItems,
    unmatchedPreviewItems,
    missedPostIds,
  } = w;

  const [refineText, setRefineText] = useState("");

  const channelScope = (notify.inherit_channels ?? (notify.channel_ids.length === 0))
    ? "default" : notify.channel_ids.length ? "selected" : "local";
  const activeChannels = channels.filter(c => c.state === "ok");
  const selectedSourceNames = sources.filter(source => selectedSourceIds.includes(source.id)).map(source => source.name);
  const fieldLabels = new Map(fields.map(f => [f.key, f.label]));
  const filterParts = [
    ...hardFilters.map(f => describeFilter(f, fieldLabels)),
    ...(condition ? [describeCondition(condition, fieldLabels)] : []),
  ];
  const filterSummary = filterParts.length
    ? filterParts.join(" · ")
    : "Không đặt điều kiện cứng (AI đánh giá theo mô tả)";

  const handleRefineSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!refineText.trim()) return;
    void refineWithAi(refineText).then((ok) => {
      if (ok) setRefineText("");
    });
  };

  const evaluated = previewState?.evaluated_posts ?? 0;
  const total = previewState?.total_posts ?? 0;
  const progressPct = total ? Math.min(100, Math.round((evaluated / total) * 100)) : 0;
  const actionsLocked = previewBusy || suggesting || saving;

  const fieldBadges = (it: PreviewItem) => fields.map((fd) => {
    const ef = it.fields[fd.key];
    if (!ef) return null;
    return (
      <Badge key={fd.key} tone="primary">
        {fd.label}: {formatExtractedFieldValue(fd, ef)}
      </Badge>
    );
  });

  const itemMeta = (it: PreviewItem, matched: boolean) => (
    <div className="radar-preview-chips">
      <Badge tone={matched ? "success" : "danger"}>
        Điểm {(it.score * 100).toFixed(0)}% · {it.decided_by === "rule" ? "Bộ luật" : "AI"}
      </Badge>
      <span className="radar-preview-byline">
        {it.author_name} · {it.source_name}
      </span>
    </div>
  );

  return (
    <div className="radar-preview-layout">
      <section className="radar-preview-main" aria-label="Kết quả xem thử">
        <div className="radar-preview-head">
          <div className="radar-preview-head-text">
            <h3>
              Kết quả xem thử trên bài thật{" "}
              {previewState && (
                <span className="radar-preview-count">
                  {`(${previewState.evaluated_posts} / ${previewState.total_posts} bài)`}
                </span>
              )}
              {previewState && (!editRadar || editRadar.radar.status === "draft") &&
                <span className="radar-preview-draft"><Badge>Bản nháp</Badge></span>}
            </h3>
            {selectedSourceNames.length > 0 && <div className="field-hint">{selectedSourceNames.join(" · ")}</div>}
            <div className="field-hint">
              Không tạo cơ hội thật hoặc gửi thông báo. Phản hồi được lưu làm ví dụ; chạy lại để kiểm tra kết quả mới.
            </div>
          </div>
          <div className="radar-preview-head-actions">
            {previewState && total > 0 && (
              <div className="radar-preview-progress" aria-hidden="true">
                <span style={{ width: `${progressPct}%` }} />
              </div>
            )}
            <Button
              size="sm"
              disabled={previewBusy || saving}
              onClick={() => void startPreviewRun()}
            >
              {previewLoading ? "Đang chấm thử…" : "Chạy lại xem thử"}
            </Button>
          </div>
        </div>

        {previewState?.status === "done" && previewState.total_posts === 0 && (
          <section className="health-banner warning radar-zero-posts" role="status" aria-label="Chưa có bài trong nhóm">
            <strong>Chưa có bài viết nào được lưu từ các nhóm đã chọn.</strong>
            <span className="field-hint">
              DealSonar cần có sẵn bài gần đây trong kho để chấm thử trước khi bật. Hãy quét nhanh nhóm ngay bây giờ hoặc chọn nhóm khác.
            </span>
            <div className="radar-zero-posts-actions">
              <Button
                variant="primary"
                size="sm"
                disabled={crawlingForPreview || previewBusy || saving || !selectedSourceIds.length}
                onClick={() => void crawlSelectedSourcesForPreview()}
              >
                {crawlingForPreview ? "Đang quét nhanh nhóm…" : "Quét nhanh nhóm này ngay"}
              </Button>
              <Button
                size="sm"
                disabled={previewBusy || saving}
                onClick={() => void startPreviewRun()}
              >
                Chạy lại xem thử
              </Button>
              <Button
                size="sm"
                disabled={previewBusy || saving}
                onClick={() => {
                  setAdvancedOpen(true);
                  setSourcesOpen(true);
                  setStep(1);
                }}
              >
                Chọn nhóm khác
              </Button>
            </div>
            {crawlForPreviewNotice && <span className="field-hint">{crawlForPreviewNotice}</span>}
          </section>
        )}

        {previewState?.status === "done" && previewState.total_posts > 0 && previewState.total_posts < 5 && (
          <p className="field-hint" role="status">Mẫu xem thử còn ít. Đã chấm {previewState.total_posts} bài.</p>
        )}
        {previewRunning && (
          <div className="health-banner info radar-preview-running">
            <span>
              {previewState?.status === "crawling"
                ? "Đang lấy bài từ Chrome; chờ tối đa 30 giây…"
                : `Đang chấm AI theo lô: đã chấm ${previewState?.evaluated_posts}/${previewState?.total_posts} bài. Lô đầu có thể mất tới 2 phút.`}
              {` Đã chờ ${previewSeconds} giây.`}
            </span>
            <Button size="sm" disabled={previewLoading} onClick={() => void stopPreview()}>
              Dừng xem thử
            </Button>
          </div>
        )}
        {previewSyncError && <div role="status" className="health-banner warning">{previewSyncError}</div>}
        {previewState?.status === "error" && (
          <div role="alert" className="health-banner danger radar-ai-error">
            <div className="radar-ai-error-text">
              <strong>{previewState.error ? describeAiError(previewState.error).title : "Không chấm được bài"}</strong>
              <span>
                {previewState.error ? describeAiError(previewState.error).hint : "Hãy kiểm tra kết nối AI rồi bấm «Thử lại»."}
                {` Đã chấm ${previewState.evaluated_posts}/${previewState.total_posts} bài; ${previewState.failed_posts ?? 0} bài lỗi.`}
              </span>
              {previewState.error && (
                <details>
                  <summary>Chi tiết lỗi</summary>
                  <code>{previewState.error}</code>
                </details>
              )}
            </div>
            <div className="radar-ai-error-actions">
              <Button size="sm" variant="primary" disabled={previewBusy || saving} onClick={() => void startPreviewRun()}>
                Thử lại
              </Button>
            </div>
          </div>
        )}

        {/* Quality warnings (`02-radar-spec.md §5`) */}
        {previewState?.warnings.map((warn, idx) => (
          <div key={`${warn.code}-${idx}`} className="health-banner warning">
            <span>{warn.message}</span>
            {warn.code === "missing_required_field" && warn.field_key && (
              <Button
                size="sm"
                onClick={() => {
                  const updated = fields.map((f) =>
                    f.key === warn.field_key ? { ...f, required: false } : f
                  );
                  setFields(updated);
                  void startPreviewRun(updated);
                }}
              >
                Bỏ bắt buộc «{warn.field_label}» & Chạy lại
              </Button>
            )}
          </div>
        ))}

        {/* Active radar version-upgrade confirmation (`02-radar-spec.md §4`) */}
        {isEditingActive && requiresVersionConfirm && (
          <label className="radar-version-confirm">
            <input
              type="checkbox"
              checked={confirmedUpgrade}
              onChange={(e) => setConfirmedUpgrade(e.target.checked)}
            />
            <span>
              <strong>Xác nhận nâng cấp phiên bản Radar đang chạy:</strong> Trong lúc xem thử,
              radar vẫn đang chạy phiên bản cũ (v{editRadar?.radar.current_version}). Đánh dấu
              để áp dụng phiên bản mới (v{(editRadar?.radar.current_version ?? 1) + 1}) từ thời
              điểm này trở đi.
            </span>
          </label>
        )}

        {missedPostIds.length > 0 && <section className="missed-recheck radar-missed" aria-label="Kiểm tra bài từng bị bỏ sót">
          <strong>Bài bạn đánh dấu «Đáng lẽ phải khớp» ({missedPostIds.length})</strong>
          <ul>
            {missedPostIds.map(id => {
              const item = previewState?.items.find(i => i.post_id === id);
              return <li key={id} data-testid="missed-recheck-item">
                {!item
                  ? <span className="field-hint">Chưa có kết quả cho bài này trong lần xem thử hiện tại.</span>
                  : <>
                      <Badge tone={item.verdict === "match" ? "success" : "danger"}>
                        {item.verdict === "match" ? "Giờ đã khớp" : "Vẫn bị loại"}
                      </Badge>{" "}
                      <span>{item.summary}</span>
                      {item.verdict !== "match" && <div className="field-hint">Lý do loại: {item.reason}</div>}
                      {item.filter_trace && <FilterTraceView trace={item.filter_trace} fields={fields} />}
                    </>}
              </li>;
            })}
          </ul>
        </section>}

        <div className="radar-preview-tabs">
          <button type="button" className="radar-tab" aria-pressed={previewTab === "match"} onClick={() => setPreviewTab("match")}>
            Khớp ({matchedPreviewItems.length})
          </button>
          <button type="button" className="radar-tab" aria-pressed={previewTab === "no_match"} onClick={() => setPreviewTab("no_match")}>
            Bị loại ({unmatchedPreviewItems.length})
          </button>
        </div>

        <div hidden={previewTab !== "match"}>
          <div className="radar-preview-listhead">
            <span className="radar-preview-listtitle is-match">✓ Khớp ({matchedPreviewItems.length})</span>
            <span>Sắp xếp theo điểm giảm dần</span>
          </div>
          <ul className="radar-preview-list">
            {matchedPreviewItems.map((it) => {
              const spans = fields
                .map((fd) => {
                  const ef = it.fields[fd.key];
                  return ef?.raw ? { raw: ef.raw, fieldLabel: fd.label } : null;
                })
                .filter((x): x is { raw: string; fieldLabel: string } => Boolean(x));
              return (
                <li key={it.evaluation_id} className="radar-preview-item">
                  <div className="radar-preview-item-main">
                    <div className="radar-preview-title">{it.summary}</div>
                    <div className="radar-preview-quote">
                      {renderHighlightedPostText(it.post_text, spans)}
                    </div>
                    {itemMeta(it, true)}
                    <div className="radar-preview-reason">Lý do: {it.reason}</div>
                    <div className="radar-preview-fields">{fieldBadges(it)}</div>
                    {it.filter_trace && <FilterTraceView trace={it.filter_trace} fields={fields} />}
                  </div>
                  <div className="radar-preview-item-actions">
                    <Button
                      variant={it.feedback_label === "correct" ? "success" : "default"} size="sm"
                      onClick={() => void handlePreviewFeedback(it, "correct")}
                    >
                      Đúng
                    </Button>
                    <Button
                      variant={it.feedback_label === "irrelevant" ? "danger" : "default"} size="sm"
                      onClick={() => void handlePreviewFeedback(it, "irrelevant")}
                    >
                      Chấm sai
                    </Button>
                  </div>
                </li>
              );
            })}
            {matchedPreviewItems.length === 0 && (
              <li className="radar-preview-none">Chưa có bài khớp nào trong tập xem thử.</li>
            )}
          </ul>
        </div>

        <div hidden={previewTab !== "no_match"}>
          <div className="radar-preview-listhead">
            <span className="radar-preview-listtitle">✕ Không khớp ({unmatchedPreviewItems.length})</span>
            <span>Đã loại tự động</span>
          </div>
          <ul className="radar-preview-list">
            {unmatchedPreviewItems.map((it) => (
              <li key={it.evaluation_id} className="radar-preview-item">
                <div className="radar-preview-item-main">
                  <div className="radar-preview-title">{it.summary}</div>
                  <div className="radar-preview-quote">
                    {renderHighlightedPostText(it.post_text, [])}
                  </div>
                  {itemMeta(it, false)}
                  <div className="radar-preview-reason">Lý do loại: {it.reason}</div>
                  {it.filter_trace && <FilterTraceView trace={it.filter_trace} fields={fields} />}
                </div>
                <div className="radar-preview-item-actions">
                  <Button
                    variant={it.feedback_label === "correct" ? "success" : "default"} size="sm"
                    onClick={() => void handlePreviewFeedback(it, "correct")}
                  >
                    Loại đúng
                  </Button>
                  <Button
                    size="sm"
                    onClick={() => void handlePreviewFeedback(it, "missed")}
                  >
                    Đáng lẽ phải khớp
                  </Button>
                </div>
              </li>
            ))}
            {unmatchedPreviewItems.length === 0 && (
              <li className="radar-preview-none">Chưa có bài nào bị loại.</li>
            )}
          </ul>
        </div>
      </section>

      <aside className="radar-preview-side">
        <section className="radar-side-card radar-plain-summary" aria-label="Tóm tắt Radar">
          <div className="radar-label">Hệ thống hiểu radar này là</div>
          <dl className="radar-summary-list">
            <div>
              <dt>Tên Radar</dt>
              <dd>{radarName.trim() || "Radar mới"}</dd>
            </div>
            <div>
              <dt>Đang tìm</dt>
              <dd>{INTENT_LABELS[wantIntent]}</dd>
            </div>
            <div>
              <dt>Loại người cùng nghề</dt>
              <dd>{excludePeers ? "Có" : "Không"}</dd>
            </div>
            <div>
              <dt>Thời hạn tin</dt>
              <dd>{formatLifetime(notify.lead_ttl_hours)}</dd>
            </div>
            <div>
              <dt>Nhóm quét</dt>
              <dd>{selectedSourceNames.length ? selectedSourceNames.join(" · ") : "Chưa chọn nhóm"}</dd>
            </div>
            <div>
              <dt>Điều kiện lọc</dt>
              <dd>{filterSummary}</dd>
            </div>
          </dl>
          <button
            type="button"
            className="radar-link"
            disabled={actionsLocked}
            onClick={() => {
              setAdvancedOpen(true);
              setStep(1);
            }}
          >
            Tùy chỉnh chi tiết
          </button>
        </section>

        <form className="radar-side-card radar-refine-card" onSubmit={handleRefineSubmit}>
          <div className="radar-label">Chỉnh nhanh bằng AI</div>
          <p className="field-hint">Viết thêm yêu cầu, AI cập nhật tiêu chí rồi chấm lại.</p>
          <Input
            type="text"
            aria-label="Yêu cầu AI chỉnh thêm"
            placeholder="Yêu cầu AI chỉnh thêm (VD: bỏ quận ngoại thành, chỉ lấy bài có SĐT)..."
            value={refineText}
            onChange={(e) => setRefineText(e.target.value)}
            disabled={actionsLocked}
          />
          <Button
            type="submit"
            size="sm"
            disabled={actionsLocked || !refineText.trim()}
          >
            {suggesting ? "Đang cập nhật…" : "Cập nhật & xem thử lại"}
          </Button>
        </form>

        {health && (health.automatic_scanning !== true || !health.extension_connected ||
          health.facebook_session !== "ok" || health.crawl_paused) && (
          <label className="radar-preview-limited">
            <input type="checkbox" checked={readyAck} onChange={event => setReadyAck(event.target.checked)} />
            <span>Tôi hiểu Radar sẽ hoạt động ở chế độ giới hạn cho đến khi Chrome sẵn sàng quét.</span>
          </label>
        )}

        <details className="radar-side-card radar-preview-settings">
          <summary>Cài đặt khi bật Radar</summary>
          <OperationStatus health={health}/>
          <div className="notification-setup">
            <h3>Khi bật radar này</h3>
            <p>{selectedSourceIds.length} nhóm, {fields.length} thông tin, {hardFilters.length} điều kiện bắt buộc{condition?", có nhóm điều kiện":""}. {editRadar?`Đang chỉnh radar “${editRadar.radar.name}”; chỉ áp dụng khi bấm nút cuối.`:"Bản nháp chưa tự thu thập bài."}</p>
            <label>Chế độ thông báo<Select value={notify.mode} onChange={e=>setNotify(n=>({...n,mode:e.target.value as "instant"|"digest"}))}><option value="instant">Báo ngay</option><option value="digest">Gửi gộp</option></Select></label>
            <label>Tin còn giá trị trong<Select aria-label="Tin còn giá trị trong" value={notify.lead_ttl_hours ?? ""} onChange={e=>setNotify(n=>({...n,lead_ttl_hours:e.target.value?Number(e.target.value):null}))}>{lifetimeOptions(notify.lead_ttl_hours).map(o=><option key={o.value} value={o.value}>{o.label}</option>)}</Select></label>
            <p className="field-hint">Tin hết hạn rời hàng chờ «Chưa xử lý» và dừng gửi thông báo. Xem lại tại «Tin hết hạn».</p>
            <label>Điểm tối thiểu để báo<Input type="number" min={0.4} max={1} step={0.05} value={notify.min_score} onChange={e=>setNotify(n=>({...n,min_score:Number(e.target.value)}))}/></label>
            <p className="field-hint">Điểm phù hợp dùng để ưu tiên, không phải xác suất đúng. Cơ hội dưới ngưỡng vẫn có thể xem trong ứng dụng.</p>
            <fieldset>
              <legend>Kênh nhận của radar này</legend>
              <Select aria-label="Phạm vi nhận thông báo" value={channelScope} onChange={e => {
                const scope = e.target.value;
                setNotify(n => ({
                  ...n, inherit_channels: scope === "default",
                  channel_ids: scope === "selected" ? activeChannels.map(c => c.id) : [],
                }));
              }}>
                <option value="local">Chỉ nhận trên máy này</option>
                <option value="default">Dùng tất cả kênh mặc định</option>
                <option value="selected" disabled={!activeChannels.length}>Chọn kênh cho radar này</option>
              </Select>
              {channelScope === "selected" && channels.map(c => <label key={c.id}>
                <input type="checkbox" checked={notify.channel_ids.includes(c.id)} onChange={e =>
                  setNotify(n => ({...n, inherit_channels:false, channel_ids:e.target.checked
                    ? [...n.channel_ids,c.id] : n.channel_ids.filter(id=>id!==c.id)}))}/>
                {c.name} {c.state!=="ok"?"(cần kết nối lại)":""}
              </label>)}
              <p className="field-hint">Kênh ngoài nhận tin: {activeChannels.filter(c =>
                channelScope === "default" || (channelScope === "selected" && notify.channel_ids.includes(c.id))
              ).map(c => c.name).join(", ") || "Không có"}.</p>
            </fieldset>
          </div>
        </details>
      </aside>
    </div>
  );
};
