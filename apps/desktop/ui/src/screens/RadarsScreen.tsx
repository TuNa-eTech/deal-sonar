import { offerUndo } from "../components/UndoCenter";
import React, { useEffect, useState } from "react";
import {VersionHistory} from "../components/VersionHistory";
import { api } from "../lib/api";
import { formatLifetime, RADAR_STATUS_LABELS } from "../lib/format";
import { radarFixHint, radarWeekSummary } from "../lib/weeklyReview";
import type {
  FunnelStats,
  LicenseStatus,
  Radar,
  RadarDetail,
  Ruleset,
} from "../types/ipc";
import { FunnelChart } from "../components/FunnelChart";
import { RadarCompareDialog } from "../components/RadarCompareDialog";
import { RadarVariantDialog } from "../components/RadarVariantDialog";
import { Badge, Button, Input } from "../components/ui";

interface RadarsScreenProps {
  radars: Radar[];
  license: LicenseStatus;
  onCreateNew: () => void;
  onEditRadar: (detail: RadarDetail, step?: 1 | 3 | 4) => void;
  onChanged: () => void;
}

export const RadarsScreen: React.FC<RadarsScreenProps> = ({
  radars,
  license,
  onCreateNew,
  onEditRadar,
  onChanged,
}) => {
  const [selectedId, setSelectedId] = useState<string>(radars[0]?.id ?? "");
  const [funnel, setFunnel] = useState<FunnelStats | null>(null);
  const [rulesets, setRulesets] = useState<Ruleset[]>([]);
  const [detail, setDetail] = useState<RadarDetail | null>(null);

  const [acceptKws, setAcceptKws] = useState<string>("");
  const [rejectKws, setRejectKws] = useState<string>("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [variantOf, setVariantOf] = useState<string | null>(null);
  const [compareFrom, setCompareFrom] = useState<string | null>(null);

  useEffect(() => {
    if (!radars.some(r => r.id === selectedId)) {
      setSelectedId(radars[0]?.id ?? "");
      setDetail(null);
      setFunnel(null);
    }
  }, [radars, selectedId]);

  const loadInspector = async (radarId: string) => {
    if (!radarId) return;
    const [fStats, rsList, rDetail] = await Promise.all([
      api.radarStats(radarId, 7),
      api.rulesetList(radarId),
      api.radarGet(radarId),
    ]);
    setFunnel(fStats);
    setRulesets(rsList);
    setDetail(rDetail);
    const activeRs = rsList.find((r) => r.state === "active") ?? rsList[0];
    if (activeRs) {
      setAcceptKws(activeRs.body.prefilter.any.join(", "));
      setRejectKws(activeRs.body.prefilter.none.join(", "));
    } else {
      setAcceptKws("");
      setRejectKws("");
    }
  };

  useEffect(() => {
    if (selectedId) {
      void loadInspector(selectedId);
    }
  }, [selectedId, radars]);

  const handleToggleStatus = async (r: Radar) => {
    setErrorMsg(null);
    try {
      if (r.status === "draft" || (r.status === "paused" && !r.source_ids.length)) {
        const step = r.status === "draft" && r.source_ids.length ? 4 : 3;
        onEditRadar(await api.radarGet(r.id), step);
        return;
      }
      const next = r.status === "active" ? "paused" : "active";
      await api.radarSetStatus(r.id, next);
      onChanged();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleArchive = async (r: Radar) => {
    try {
      await api.radarSetStatus(r.id, "archived");
      offerUndo(`Đã lưu trữ và ngừng radar ${r.name}`, async () => {
        await api.radarSetStatus(r.id, r.status);
        onChanged();
      });
      onChanged();
    } catch (error) {
      setErrorMsg(String(error));
    }
  };

  const handleSaveUserKeywords = async () => {
    if (!detail) return;
    setErrorMsg(null);
    const currentRs = rulesets.find((r) => r.state === "active") ?? rulesets[0];
    const baseBody = currentRs?.body ?? {
      dsl: 1 as const,
      prefilter: { any: [], none: [], min_len: 20 },
      classify: [],
      extract: [],
      thresholds: { accept: 0.9, reject: 0.9 },
    };

    const updatedBody = {
      ...baseBody,
      prefilter: {
        ...baseBody.prefilter,
        any: acceptKws
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        none: rejectKws
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
      },
    };

    const saved = await api.rulesetSaveUser(
      detail.radar.id,
      detail.current_version_data.id,
      updatedBody
    );
    setStatusMsg(
      `Đã lưu quy tắc lọc (phiên bản r${saved.revision}) và đưa qua kiểm tra.`
    );
    await loadInspector(detail.radar.id);
  };

  const activeCount = radars.filter((r) => r.status === "active").length;
  const maxActive = license.limits.max_active_radars;
  const activeRuleset = rulesets.find((r) => r.state === "active") ?? rulesets[0] ?? null;
  const rulePct = activeRuleset?.metrics?.rule_handled_pct ?? 0;
  const aiPct = activeRuleset ? 100 - rulePct : 100;

  const statusTone = (status: Radar["status"]) =>
    status === "active" ? "badge-success" : status === "paused" ? "badge-warning" : "";
  const selected = radars.find((r) => r.id === selectedId) ?? null;
  const showDetail = detail?.radar.id === selectedId ? detail : null;
  const weekFeedback = selected?.feedback_7d ?? 0;
  const weekWrongPct = weekFeedback
    ? Math.round((selected?.wrong_rate_7d ?? (selected?.wrong_7d ?? 0) / weekFeedback) * 100)
    : null;

  return (
    <div className="radars-workspace radar-screen">
      <header className="screen-header radar-screen-header">
        <div>
          <div className="radar-crumb">
            {radars.length} radar · Gói {license.plan === "pro" ? "Chuyên nghiệp" : "Cá nhân"}
          </div>
          <h1 className="screen-title">Radar</h1>
          <p className="screen-subtitle">
            Đang chạy {activeCount} / {maxActive === null ? "Không giới hạn" : maxActive} radar (Gói{" "}
            {license.plan === "pro" ? "Chuyên nghiệp" : "Cá nhân"})
          </p>
        </div>
        <div className="screen-actions">
          <Button variant="primary" onClick={onCreateNew}>
            Tạo radar mới
          </Button>
        </div>
      </header>

      {variantOf && (
        <RadarVariantDialog
          sourceRadarId={variantOf}
          license={license}
          onClose={() => setVariantOf(null)}
          onCreated={(created) => {
            setVariantOf(null);
            setErrorMsg(null);
            setSelectedId(created.radar.id);
            setStatusMsg(
              `Đã tạo biến thể “${created.radar.name}” ở trạng thái bản nháp, chưa gửi thông báo. Chọn nguồn, xem thử rồi bật khi sẵn sàng.`
            );
            onChanged();
          }}
        />
      )}

      {compareFrom && (
        <RadarCompareDialog
          radars={radars}
          initialLeftId={compareFrom}
          onClose={() => setCompareFrom(null)}
        />
      )}

      {errorMsg && (
        <div className="health-banner danger">
          <span>{errorMsg}</span>
        </div>
      )}
      {statusMsg && (
        <div className="health-banner info">
          <span>{statusMsg}</span>
        </div>
      )}

      <div className="radar-grid">
        <div className="radar-main">
          <section className="radar-card radar-list-card" aria-labelledby="radar-list-title">
            <div className="radar-card-head">
              <div>
                <h2 id="radar-list-title">Danh sách radar</h2>
                <p className="field-hint">Chọn một radar để xem phễu, quy tắc lọc và lịch sử thay đổi.</p>
              </div>
            </div>
            <div className="radar-directory">
              <table className="crm-table radar-table">
                <thead>
                  <tr>
                    <th>Tên Radar</th>
                    <th>Trạng thái</th>
                    <th className="num">Tin 24 giờ</th>
                    <th className="num">Tỉ lệ báo sai</th>
                    <th>Thao tác</th>
                  </tr>
                </thead>
                <tbody>
                  {radars.map((r) => (
                    <tr
                      key={r.id}
                      className={selectedId === r.id ? "selected" : undefined}
                      onClick={() => setSelectedId(r.id)}
                    >
                      <td className="radar-cell-name">
                        <button type="button" className="radar-name-button" aria-pressed={selectedId === r.id} onClick={() => setSelectedId(r.id)}>{r.name}</button>
                        <div className="radar-row-meta">
                          <span title={`Phiên bản định nghĩa v${r.current_version}`}>v{r.current_version}</span>
                          <span>{r.source_ids.length} group</span>
                          <span>Tin còn giá trị {formatLifetime(r.notify.lead_ttl_hours)}</span>
                        </div>
                        {r.variant_of && (
                          <div className="field-hint">
                            Biến thể của {radars.find((o) => o.id === r.variant_of)?.name ?? "Radar gốc đã lưu trữ"}
                          </div>
                        )}
                        {radarWeekSummary(r) && (
                          <div
                            className="radar-week"
                            title="Tỉ lệ sai tính trên số tin bạn đã bấm Đúng hoặc Sai"
                          >
                            {radarWeekSummary(r)}
                          </div>
                        )}
                        {radarFixHint(r) && (
                          <div
                            className="radar-fix-hint"
                            role="note"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <span>{radarFixHint(r)}</span>
                            <Button
                              size="sm"
                              aria-label={`Sửa radar ${r.name}`}
                              onClick={async () => {
                                onEditRadar(await api.radarGet(r.id), 1);
                              }}
                            >
                              Sửa radar
                            </Button>
                          </div>
                        )}
                      </td>
                      <td>
                        <span className={`badge ${statusTone(r.status)}`}>
                          {RADAR_STATUS_LABELS[r.status]}
                        </span>
                      </td>
                      <td className="num">{(r.leads_24h ?? 0).toLocaleString("vi-VN")} tin</td>
                      <td className="num">{Math.round((r.false_positive_rate ?? 0) * 100)}%</td>
                      <td onClick={(e) => e.stopPropagation()}>
                        <div className="radar-row-actions">
                          <Button
                            size="sm"
                            onClick={async () => {
                              const d = await api.radarGet(r.id);
                              onEditRadar(d, 1);
                            }}
                          >
                            Sửa
                          </Button>
                          {r.status !== "draft" && <Button
                            size="sm"
                            onClick={async () => {
                              const d = await api.radarGet(r.id);
                              onEditRadar(d, 4);
                            }}
                          >
                            Xem thử lại
                          </Button>}
                          <Button
                            size="sm"
                            variant={r.status === "draft" ? "primary" : "default"}
                            onClick={() => void handleToggleStatus(r)}
                          >
                            {r.status === "active" ? "Tạm dừng" : r.status === "draft"
                              ? (r.source_ids.length ? "Xem kết quả" : "Chọn nguồn") : "Chạy lại"}
                          </Button>
                          <Button size="sm" onClick={() => setVariantOf(r.id)}>
                            Tạo biến thể
                          </Button>
                          <Button size="sm" onClick={() => setCompareFrom(r.id)}>
                            So sánh
                          </Button>
                          <Button
                            size="sm"
                            onClick={() => void handleArchive(r)}
                          >
                            Lưu trữ
                          </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>

          {showDetail && (
            <section className="radar-card radar-funnel-card" aria-label="Phễu xử lý">
              <FunnelChart
                stats={funnel}
                title={`Phễu 7 ngày: ${showDetail.radar.name}`}
              />
            </section>
          )}
          {showDetail && <VersionHistory key={showDetail.radar.id+showDetail.radar.current_version} detail={showDetail} onChanged={()=>{onChanged();void loadInspector(showDetail.radar.id);}}/>}
        </div>

        {/* Selected radar: what it looks for, last week, quick rules (`05-pipeline-rules.md §6.5, §11`) */}
        {showDetail && (
          <aside className="radar-side" aria-label={`Chi tiết radar ${showDetail.radar.name}`}>
            <section className="radar-card radar-understanding">
              <div className="radar-label">Hệ thống hiểu radar này là</div>
              <p className="radar-understanding-text">
                {showDetail.current_version_data.description || "Chưa có mô tả."}
              </p>
              {showDetail.current_version_data.fields.length > 0 && (
                <div className="radar-example">
                  <div className="radar-label">Mỗi tin sẽ có các thông tin</div>
                  <div className="radar-example-fields">
                    {showDetail.current_version_data.fields.map((f) => (
                      <span key={f.key} className="badge">{f.label}</span>
                    ))}
                  </div>
                </div>
              )}
              <button
                type="button"
                className="radar-link"
                onClick={() => onEditRadar(showDetail, 1)}
              >
                Nâng cao: chỉnh trường và kiểu dữ liệu
              </button>
            </section>

            {selected && (
              <section className="radar-card" aria-label="Hiệu quả tuần qua">
                <div className="radar-label">Hiệu quả tuần qua · v{selected.current_version}</div>
                <div className="radar-stats">
                  <div>
                    <strong>{(selected.leads_7d ?? 0).toLocaleString("vi-VN")}</strong>
                    <span>tin 7 ngày</span>
                  </div>
                  <div>
                    <strong>{weekWrongPct === null ? "–" : `${weekWrongPct}%`}</strong>
                    <span>{weekWrongPct === null ? "chưa có phản hồi" : "bị đánh sai"}</span>
                  </div>
                  <div>
                    <strong>{(selected.leads_24h ?? 0).toLocaleString("vi-VN")}</strong>
                    <span>tin 24 giờ</span>
                  </div>
                </div>
              </section>
            )}

            <section className="radar-card radar-rules">
              <div className="radar-rules-head">
                <div className="radar-label">Quy tắc lọc nhanh</div>
                {activeRuleset ? (
                  <Badge
                    tone="success"
                    title={`r${activeRuleset.revision} · ${activeRuleset.origin}`}
                  >
                    Đang áp dụng
                  </Badge>
                ) : (
                  <Badge>Chưa có quy tắc (100% qua AI)</Badge>
                )}
              </div>

              <p className="radar-rules-share">
                Quy tắc tự động xử lý {rulePct}% số bài, AI xử lý {aiPct}%
              </p>
              <div className="radar-share-bar" aria-hidden="true">
                <span style={{ width: `${rulePct}%` }} />
              </div>

              {activeRuleset && (
                <div className="radar-rules-body">
                  <div>
                    <span className="radar-rules-key">Bộ trích trường tự động đang bật:</span>{" "}
                    {activeRuleset.body.extract.map((ex) => (
                      <Badge key={ex.field}>
                        {ex.field} ({ex.extractor})
                      </Badge>
                    ))}
                  </div>
                  {activeRuleset.body.classify.length > 0 && (
                    <div>
                      <span className="radar-rules-key">Luật phân loại ({activeRuleset.body.classify.length}):</span>
                      <ul>
                        {activeRuleset.body.classify.map((c) => (
                          <li key={c.id}>
                            [{c.verdict === "match" ? "Khớp" : "Loại"} ≥{" "}
                            {Math.round(c.confidence * 100)}%]{" "}
                            {c.description ?? (c.kw_any ?? []).join(", ")}
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              )}

              <div className="field-group">
                <label className="field-label" htmlFor="rs-accept-kw">
                  Từ khoá nhận sơ bộ (không dấu, cách nhau dấu phẩy)
                </label>
                <Input
                  id="rs-accept-kw"
                  type="text"
                  value={acceptKws}
                  onChange={(e) => setAcceptKws(e.target.value)}
                  placeholder="can thue, tim thue, muon thue"
                />
              </div>

              <div className="field-group">
                <label className="field-label" htmlFor="rs-reject-kw">
                  Từ khoá loại ngay (không dấu, cách nhau dấu phẩy)
                </label>
                <Input
                  id="rs-reject-kw"
                  type="text"
                  value={rejectKws}
                  onChange={(e) => setRejectKws(e.target.value)}
                  placeholder="quy can, hoa hong, tuyen sale"
                />
              </div>

              <div className="radar-row-actions">
                <Button
                  variant="primary" size="sm"
                  onClick={() => void handleSaveUserKeywords()}
                >
                  Lưu chỉnh sửa từ khoá
                </Button>
                <Button
                  size="sm"
                  onClick={async () => {
                    await api.rulesetCompileNow(showDetail.radar.id);
                    setStatusMsg("Đã xếp lịch sinh bộ luật mới bằng AI từ dữ liệu phản hồi.");
                    await loadInspector(showDetail.radar.id);
                  }}
                >
                  Sinh lại bộ luật bằng AI
                </Button>
              </div>
            </section>
          </aside>
        )}
      </div>
    </div>
  );
};
