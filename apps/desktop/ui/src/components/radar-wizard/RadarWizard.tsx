// Radar creation and review.

import React, { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { StepDescribe } from "./StepDescribe";
import { StepFields } from "./StepFields";
import { StepSources } from "./StepSources";
import { StepPreview } from "./StepPreview";
import { type AiProgressStage, type RadarWizardProps, useRadarWizard } from "./useRadarWizard";
import { Button, Modal, ModalBody, ModalFooter, ModalHeader } from "../ui";
import { describeAiError } from "./aiErrors";

const AI_PROGRESS_ITEMS: Array<{ stage: 1 | 2 | 3; label: string; detail: string; usual: string; slowAfter: number }> = [
  {
    stage: 1,
    label: "Phân tích nhu cầu",
    detail: "AI đang đọc mô tả, tạo bộ lọc và chọn nhóm Facebook phù hợp.",
    usual: "Thường mất 10–40 giây.",
    slowAfter: 45,
  },
  {
    stage: 2,
    label: "Lấy bài từ nhóm",
    detail: "Đang lưu bản nháp và lấy bài gần đây từ các nhóm đã chọn.",
    usual: "Có thể mất tới 30 giây.",
    slowAfter: 35,
  },
  {
    stage: 3,
    label: "Chấm thử trên bài thật",
    detail: "AI đang chấm từng lô bài để bạn xem Radar bắt được gì.",
    usual: "Lô đầu có thể mất tới 2 phút.",
    slowAfter: 150,
  },
];

const StepCheck: React.FC = () => (
  <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.2" aria-hidden="true">
    <path d="M3.5 8.5L6.5 11.5L12.5 4.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

function useElapsedSeconds(runningKey: string | null): number {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    setSeconds(0);
    if (runningKey === null) return;
    const startedAt = Date.now();
    const timer = window.setInterval(() => setSeconds(Math.floor((Date.now() - startedAt) / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, [runningKey]);
  return seconds;
}

/** Shows which step is running, how long it has taken, and which step failed. */
export const AiProgressSteps: React.FC<{
  stage: AiProgressStage;
  failedStage: 1 | 2 | 3 | null;
  /** Whether the preview screen already explains steps 2–3 in its own banner. */
  previewExplains: boolean;
  evaluated?: number;
  total?: number;
}> = ({ stage, failedStage, previewExplains, evaluated, total }) => {
  const seconds = useElapsedSeconds(stage === null ? null : String(stage));
  const current = AI_PROGRESS_ITEMS.find((item) => item.stage === stage);
  const showDetail = current && !(previewExplains && current.stage !== 1);
  return (
    <div className="radar-progress" data-failed={failedStage !== null ? "true" : undefined}>
      <ol className="radar-progress-steps" aria-label="Tiến trình thiết lập bằng AI">
        {AI_PROGRESS_ITEMS.map((item) => {
          const state = failedStage === item.stage ? "failed"
            : stage === item.stage ? "active"
            : (stage !== null && item.stage < stage) || (failedStage !== null && item.stage < failedStage) ? "done"
            : "pending";
          return (
            <li key={item.stage} className="radar-progress-step" data-state={state}
              aria-current={state === "active" ? "step" : undefined}>
              <span className="radar-progress-marker" aria-hidden="true">
                {state === "done" ? <StepCheck />
                  : state === "failed" ? "!"
                  : state === "active" ? <span className="radar-progress-spinner" />
                  : item.stage}
              </span>
              <span>
                {item.label}
                {state === "failed" && <span className="visually-hidden"> (lỗi)</span>}
              </span>
            </li>
          );
        })}
      </ol>
      {current && (
        <div className="radar-progress-working" role="status" aria-live="polite">
          <div className="radar-progress-bar" aria-hidden="true"><span /></div>
          <p className="radar-progress-wait">
            <span>Đang xử lý, vui lòng đợi</span>
            <span className="radar-progress-dots" aria-hidden="true"><i /><i /><i /></span>
          </p>
          {showDetail && (
            <p className="radar-progress-detail">
              <span>
                {current.detail}
                {current.stage === 3 && total ? ` Đã chấm ${evaluated ?? 0}/${total} bài.` : ""}
              </span>
              <span className="radar-progress-time">
                {seconds >= current.slowAfter
                  ? `Đã chờ ${seconds} giây — chậm hơn thường lệ, bạn cứ chờ thêm; nếu lỗi DealSonar sẽ cho bạn thử lại.`
                  : `Đã chờ ${seconds} giây. ${current.usual}`}
              </span>
            </p>
          )}
        </div>
      )}
    </div>
  );
};

/** An AI failure in plain words, with a way to run the failed step again. */
const AiErrorCard: React.FC<{ message: string; retry: (() => void) | null; busy: boolean; onDismiss: () => void }> = ({
  message, retry, busy, onDismiss,
}) => {
  const friendly = describeAiError(message);
  return (
    <div role="alert" className="health-banner danger radar-ai-error">
      <div className="radar-ai-error-text">
        <strong>{friendly.title}</strong>
        <span>{friendly.hint}</span>
        {friendly.detail && (
          <details>
            <summary>Chi tiết lỗi</summary>
            <code>{friendly.detail}</code>
          </details>
        )}
      </div>
      <div className="radar-ai-error-actions">
        {retry && (
          <Button size="sm" variant="primary" disabled={busy} onClick={retry}>Thử lại</Button>
        )}
        <Button size="sm" disabled={busy} onClick={onDismiss}>Bỏ qua</Button>
      </div>
    </div>
  );
};

export const RadarWizard: React.FC<RadarWizardProps> = (props) => {
  const w = useRadarWizard(props);
  const {
    editRadar, onClose, description, selectedSourceIds, sources, sourcesOpen,
    setSourcesOpen, sourcesSuggested, step, setStep, previewState, attachedPreview,
    previewLoading, previewRunning, previewBusy, suggesting, saving, errorMsg,
    setErrorMsg, isEditingActive, preparePreview, handleSaveRadar,
    advancedOpen, setAdvancedOpen, aiProgressStage, sideAmbiguous, chooseSide,
    aiFailure, setAiFailure,
  } = w;
  const reviewing = step === 4;
  const busy = previewBusy || suggesting || saving;
  const isFullMode = advancedOpen || Boolean(editRadar);
  const selectedSources = sources.filter(source => selectedSourceIds.includes(source.id));

  const close = () => {
    if (previewRunning && !attachedPreview && previewState) {
      void api.radarPreviewCancel(previewState.radar_id, previewState.preview_id)
        .then(onClose).catch(err => setErrorMsg(String(err)));
    } else {
      onClose();
    }
  };

  const sourcesDisclosure = (
    <details className="radar-ai-sources" open={sourcesOpen}
      onToggle={event => setSourcesOpen(event.currentTarget.open)}>
      <summary>
        <span>
          <strong>{selectedSourceIds.length
            ? `${sourcesSuggested ? "AI đã chọn" : "Đã chọn"} ${selectedSourceIds.length} nhóm Facebook`
            : "Nguồn Facebook"}</strong>
          <span className="field-hint">
            {selectedSources.length ? selectedSources.map(source => source.name).join(" · ")
              : sources.length ? "AI sẽ tìm nhóm phù hợp khi phân tích mô tả."
              : "Chưa có nhóm. Mở Facebook để thêm nguồn."}
          </span>
        </span>
        <span className="radar-source-action">Xem nguồn</span>
      </summary>
      <StepSources w={w} />
    </details>
  );

  return (
    <Modal label="Trình tạo và sửa Radar" className="radar-studio radar-ai-wizard">
      <ModalHeader className="radar-studio-header">
        <div className="radar-studio-title">
          <div className="radar-crumb">Radar / {editRadar ? "Sửa" : "Tạo mới"}</div>
          <h2>{editRadar ? `Chỉnh sửa Radar: ${editRadar.radar.name}` : "Tạo Radar mới"}</h2>
        </div>
        <button type="button" className="radar-close-button" aria-label="Đóng"
          disabled={previewLoading || suggesting || saving} onClick={close}>
          <span className="radar-close-label">Đóng</span><span aria-hidden="true">×</span>
        </button>
        <nav className="radar-two-stages" aria-label="Các bước tạo Radar">
          <span className={reviewing ? "is-done" : "is-now"} aria-current={reviewing ? undefined : "step"}>
            <b>{reviewing ? <StepCheck /> : 1}</b> Nhập nhu cầu
          </span>
          <span className="radar-stage-sep" aria-hidden="true" />
          <span className={reviewing ? "is-now" : undefined} aria-current={reviewing ? "step" : undefined}>
            <b>2</b> Xem thử &amp; bật
          </span>
        </nav>
      </ModalHeader>

      <ModalBody className="radar-studio-body">
        {(aiProgressStage !== null || aiFailure !== null) && (
          <AiProgressSteps stage={aiProgressStage} failedStage={aiProgressStage === null ? aiFailure?.stage ?? null : null}
            previewExplains={reviewing && previewState !== null}
            evaluated={previewState?.evaluated_posts} total={previewState?.total_posts} />
        )}
        {errorMsg && (aiFailure && aiFailure.stage !== 3 ? (
          <AiErrorCard message={errorMsg} retry={aiFailure.retry} busy={busy}
            onDismiss={() => { setErrorMsg(null); setAiFailure(null); }} />
        ) : (
          <div role="alert" className="health-banner danger">{errorMsg}</div>
        ))}
        {reviewing ? <StepPreview w={w} /> : isFullMode ? (
          <fieldset className="radar-ai-setup" disabled={busy}>
            <legend className="radar-setup-title">Bạn muốn tìm gì?</legend>
            <div className="radar-ai-columns">
              <StepDescribe w={w} />
              <section className="radar-ai-criteria" aria-label="AI hiểu nhu cầu của bạn">
                <h3>AI hiểu nhu cầu của bạn</h3>
                {suggesting && <p role="status">Đang phân tích mô tả và kiểm tra các nhóm phù hợp…</p>}
                <StepFields w={w} />
              </section>
            </div>
            {sourcesDisclosure}
          </fieldset>
        ) : (
          <fieldset className="radar-ai-setup radar-simple-setup" disabled={busy}>
            <legend className="radar-setup-title">Bạn muốn tìm gì?</legend>
            <StepDescribe w={w} />
            {sideAmbiguous && (
              <div role="group" aria-label="Chọn phía giao dịch" className="radar-ambiguous-card">
                <strong>Chưa rõ bạn muốn theo dõi bài của ai.</strong>
                <p className="field-hint">
                  Chọn một phía để AI tiếp tục chọn nhóm và chấm thử trên bài thật.
                </p>
                <div className="toolbar-row">
                  <Button size="sm" onClick={() => chooseSide("demand")}>Người đang cần mua / thuê / tìm</Button>
                  <Button size="sm" onClick={() => chooseSide("supply")}>Người đang bán / cho thuê / cung cấp</Button>
                  <Button size="sm" onClick={() => chooseSide("any")}>Giữ cả hai chiều</Button>
                </div>
              </div>
            )}
            {sourcesOpen && sourcesDisclosure}
          </fieldset>
        )}
      </ModalBody>

      <ModalFooter className="radar-studio-footer radar-ai-actions">
        {reviewing ? (
          <>
            <Button disabled={busy} onClick={() => { setAdvancedOpen(true); setStep(1); }}>Sửa lại tiêu chí</Button>
            <div className="radar-review-actions">
              <Button disabled={busy} onClick={() => void handleSaveRadar(false)}>Giữ bản nháp</Button>
              <Button variant="primary"
                disabled={busy || previewState?.status !== "done" || !previewState.total_posts}
                onClick={() => void handleSaveRadar(true)}>
                {isEditingActive ? "Áp dụng & Bật radar" : "Bật radar"}
              </Button>
            </div>
          </>
        ) : isFullMode ? (
          <>
            <span className="field-hint">
              {editRadar ? "Xem thử cấu hình trước khi áp dụng." : "DealSonar lưu bản nháp khi chạy xem thử."}
            </span>
            <div className="radar-review-actions">
              <Button disabled={busy} onClick={onClose}>Lưu bản nháp &amp; Đóng</Button>
              <Button variant="primary" disabled={busy || !description.trim()} onClick={() => void preparePreview()}>
                {suggesting ? "AI đang chuẩn bị…" : "Chạy xem thử"}
              </Button>
            </div>
          </>
        ) : (
          <>
            <Button disabled={busy} onClick={() => setAdvancedOpen(true)}>Tùy chỉnh chi tiết</Button>
            <div className="radar-review-actions">
              <Button disabled={busy} onClick={onClose}>Lưu bản nháp &amp; Đóng</Button>
              <Button variant="primary" disabled={busy || !description.trim()} onClick={() => void preparePreview()}>
                {suggesting ? "AI đang chuẩn bị…" : "Tạo & xem thử với AI"}
              </Button>
            </div>
          </>
        )}
      </ModalFooter>
    </Modal>
  );
};
