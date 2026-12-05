// 5. Data Retention, Backup, Purge & Delete All (`04-data-model.md §5`, `03-risks-compliance.md §3.3`)

import React, { useCallback, useEffect, useState } from "react";
import { BackupRestore } from "../../components/BackupRestore";
import { api } from "../../lib/api";
import type { DataPurgePreview, DataStorageStats } from "../../types/ipc";
import type { SettingsScreenModel } from "./useSettingsScreen";
import { Button, Modal, ModalBody, ModalFooter, ModalHeader } from "../../components/ui";
import { SectionFooter, SettingsBlock } from "./SettingsBlock";

const MIN_RETENTION_DAYS = 7;
const MAX_RETENTION_DAYS = 90;

function errorText(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) return String(err.message);
  return String(err);
}

function formatCount(n: number): string {
  return n.toLocaleString("vi-VN");
}

function formatMegabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toLocaleString("vi-VN", { maximumFractionDigits: 1 })} MB`;
}

function formatDate(tsMs: number): string {
  return new Intl.DateTimeFormat("vi-VN", { day: "2-digit", month: "2-digit", year: "numeric" }).format(
    new Date(tsMs),
  );
}

type StorageState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ok"; stats: DataStorageStats };

export const DataSection: React.FC<{ s: SettingsScreenModel }> = ({ s }) => {
  const {
    draft,
    setDraft,
    baseline,
    saving,
    section,
    setDeleteStep,
    setDeletePhrase,
    setBanner,
    savePatch,
    storageVersion,
    refreshStorage,
    isSectionDirty,
    revertSection,
  } = s;

  const [busy, setBusy] = useState<"backup" | "preview" | "purge" | null>(null);
  const [purgeConfirm, setPurgeConfirm] = useState<DataPurgePreview | null>(null);
  const [storage, setStorage] = useState<StorageState>({ kind: "loading" });
  // How many posts the next clean-up would empty, with the saved retention.
  const [nextPurge, setNextPurge] = useState<DataPurgePreview | null>(null);

  // Purge always runs with the saved setting, never with the unsaved draft.
  const savedDays = baseline.current.unmatched_retention_days;
  const draftDays = draft.unmatched_retention_days;
  const draftInRange =
    Number.isInteger(draftDays) && draftDays >= MIN_RETENTION_DAYS && draftDays <= MAX_RETENTION_DAYS;
  const draftUnsaved = draftDays !== savedDays;

  const visible = section === "data";
  const loadStorage = useCallback(async () => {
    setStorage({ kind: "loading" });
    try {
      setStorage({ kind: "ok", stats: await api.dataStorageStats() });
    } catch (err) {
      setStorage({ kind: "error", message: errorText(err) });
    }
  }, []);

  useEffect(() => {
    if (visible) void loadStorage();
  }, [visible, storageVersion, loadStorage]);

  useEffect(() => {
    if (!visible) return;
    let cancelled = false;
    api
      .dataPurgePreview(savedDays)
      .then((p) => {
        if (!cancelled) setNextPurge(p);
      })
      .catch(() => {
        if (!cancelled) setNextPurge(null);
      });
    return () => {
      cancelled = true;
    };
  }, [visible, storageVersion, savedDays]);

  const handleBackup = async () => {
    setBusy("backup");
    try {
      const res = await api.dataBackup();
      setBanner({ kind: "ok", text: `Đã sao lưu cơ sở dữ liệu tới: ${res.path}` });
      refreshStorage();
    } catch (err) {
      setBanner({ kind: "err", text: `Không sao lưu được cơ sở dữ liệu. ${errorText(err)}` });
    } finally {
      setBusy(null);
    }
  };

  const handlePurgeClick = async () => {
    setBusy("preview");
    try {
      const preview = await api.dataPurgePreview(savedDays);
      if (preview.posts_to_purge === 0) {
        setBanner({
          kind: "ok",
          text: `Không có bài nào lưu quá ${preview.retention_days} ngày cần dọn.`,
        });
      } else {
        setPurgeConfirm(preview);
      }
    } catch (err) {
      setBanner({ kind: "err", text: `Không kiểm tra được số bài hết hạn. ${errorText(err)}` });
    } finally {
      setBusy(null);
    }
  };

  const handlePurgeConfirm = async () => {
    if (!purgeConfirm) return;
    const days = purgeConfirm.retention_days;
    setBusy("purge");
    try {
      const res = await api.dataPurge(days);
      setBanner({
        kind: "ok",
        text: `Đã xoá nội dung ${formatCount(res.posts_purged)} bài lưu quá ${days} ngày (giữ mã để lọc trùng).`,
      });
    } catch (err) {
      setBanner({ kind: "err", text: `Không dọn được bài hết hạn. ${errorText(err)}` });
    } finally {
      setBusy(null);
      setPurgeConfirm(null);
      refreshStorage();
    }
  };

  return (
    <div className="settings-section" hidden={!visible}>
      <div className="settings-privacy">
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M12 3l8 3v6c0 4.5-3.4 8-8 9-4.6-1-8-4.5-8-9V6z" />
        </svg>
        <span>
          Dữ liệu lưu tại máy của bạn. Nội dung bài có thể được gửi tới nhà cung cấp AI và kênh nhận
          thông báo bạn đã chọn.
        </span>
      </div>

      <div className="settings-card">
        <SettingsBlock
          title="Dọn bài hết hạn"
          description="Xoá nội dung bài không khớp sau một thời gian, chỉ giữ mã để không thu lại như bài mới. Bài đã thành tin được giữ nguyên."
        >
          <div className="settings-range-head">
            <label htmlFor="settings-retention-days">Giữ nội dung trong</label>
            <strong>{Number.isFinite(draftDays) ? draftDays : savedDays} ngày</strong>
          </div>
          <input
            id="settings-retention-days"
            className="settings-range"
            type="range"
            aria-label="Giữ nội dung bài không khớp (7–90 ngày, mặc định 30)"
            min={MIN_RETENTION_DAYS}
            max={MAX_RETENTION_DAYS}
            value={Number.isFinite(draftDays) ? draftDays : savedDays}
            onChange={(e) =>
              setDraft((d) => ({ ...d, unmatched_retention_days: Math.trunc(Number(e.target.value)) }))
            }
          />
          <div className="settings-range-scale" aria-hidden="true">
            <span>{MIN_RETENTION_DAYS} ngày</span>
            <span>{MAX_RETENTION_DAYS} ngày</span>
          </div>
          {nextPurge && nextPurge.posts_to_purge > 0 && (
            <div className="settings-note is-warn">
              Lần dọn tới sẽ xoá nội dung của <strong>{formatCount(nextPurge.posts_to_purge)} bài</strong> cũ
              hơn {nextPurge.retention_days} ngày.
            </div>
          )}
          <div className="settings-inline">
            <Button
              disabled={busy !== null || draftUnsaved}
              aria-describedby={draftUnsaved ? "settings-purge-hint" : undefined}
              onClick={() => void handlePurgeClick()}
            >
              {busy === "preview" ? "Đang kiểm tra…" : busy === "purge" ? "Đang dọn…" : "Dọn bài hết hạn ngay"}
            </Button>
          </div>
          {draftUnsaved && (
            <p id="settings-purge-hint" className="field-hint">
              Bấm “Lưu thời hạn giữ” trước khi dọn. Việc dọn bài dùng thời hạn đã lưu ({savedDays} ngày).
            </p>
          )}
        </SettingsBlock>

        <SettingsBlock
          title="Sao lưu & khôi phục"
          description="Bản sao lưu nằm trong thư mục backups/ trên máy. Khôi phục được chuẩn bị trước và chỉ thay dữ liệu khi bạn mở lại ứng dụng."
        >
          <div className="settings-inline">
            <Button disabled={busy !== null} onClick={() => void handleBackup()}>
              {busy === "backup" ? "Đang sao lưu…" : "Sao lưu cơ sở dữ liệu ngay"}
            </Button>
          </div>
          <BackupRestore />
        </SettingsBlock>

        <SettingsBlock
          title="Dung lượng lưu trữ"
          regionId="data-storage-title"
          description="Bản sao lưu tự động trong thư mục backups/ (giữ 5 bản gần nhất) có thể vẫn chứa nội dung cũ hơn cho đến khi được thay bằng bản mới."
        >
          {storage.kind === "loading" && <p role="status">Đang tải số liệu lưu trữ…</p>}
          {storage.kind === "error" && (
            <p role="alert">Không tải được số liệu lưu trữ. {storage.message}</p>
          )}
          {storage.kind === "ok" && (
            <>
              <dl className="settings-stats">
                <div>
                  <dt>Bài còn nội dung</dt>
                  <dd>{formatCount(storage.stats.retained_posts)} bài</dd>
                </div>
                <div>
                  <dt>Bài đã xoá nội dung, giữ mã để lọc trùng</dt>
                  <dd>{formatCount(storage.stats.purged_posts)} bài</dd>
                </div>
                <div>
                  <dt>Bài được giữ vì đã thành tin</dt>
                  <dd>{formatCount(storage.stats.posts_with_lead)} bài</dd>
                </div>
                <div>
                  <dt>Bài cũ nhất còn nội dung</dt>
                  <dd>
                    {storage.stats.oldest_retained_captured_at != null
                      ? formatDate(storage.stats.oldest_retained_captured_at)
                      : "Chưa có bài nào"}
                  </dd>
                </div>
                <div>
                  <dt>Dung lượng cơ sở dữ liệu</dt>
                  <dd>{formatMegabytes(storage.stats.db_size_bytes)}</dd>
                </div>
              </dl>
              <p className="field-hint">
                Bài không khớp được giữ nội dung {storage.stats.unmatched_retention_days} ngày rồi tự xoá.
              </p>
            </>
          )}
          <div className="settings-inline">
            <Button size="sm" disabled={storage.kind === "loading"} onClick={() => void loadStorage()}>
              Làm mới số liệu
            </Button>
          </div>
        </SettingsBlock>

        <SettingsBlock
          title="Xoá toàn bộ dữ liệu"
          tone="danger"
          description="Xoá cơ sở dữ liệu, radar, tin, bản sao lưu, nhật ký và token trong kho khoá. Không thể hoàn tác."
        >
          <div className="settings-inline">
            <Button
              variant="danger"
              onClick={() => {
                setDeletePhrase("");
                setDeleteStep(1);
              }}
            >
              Xoá toàn bộ dữ liệu…
            </Button>
          </div>
        </SettingsBlock>
      </div>

      <SectionFooter label="Dữ liệu" dirty={isSectionDirty("data")} onCancel={() => revertSection("data")}>
        <Button
          variant="primary"
          disabled={saving || !draftInRange || !draftUnsaved}
          onClick={() => void savePatch({ unmatched_retention_days: draftDays })}
        >
          Lưu thời hạn giữ
        </Button>
      </SectionFooter>

      {purgeConfirm && (
        <Modal label="Xác nhận dọn bài hết hạn" size="sm">
          <ModalHeader>
            <h3 style={{ margin: 0 }}>Dọn bài hết hạn</h3>
          </ModalHeader>
          <ModalBody>
            <p style={{ marginTop: 0 }}>
              Xoá nội dung <strong>{formatCount(purgeConfirm.posts_to_purge)} bài</strong> không khớp
              đã lưu quá {purgeConfirm.retention_days} ngày. Không thể hoàn tác.
            </p>
            <p style={{ marginBottom: 0 }}>
              DealSonar chỉ giữ mã của các bài này để không thu lại chúng như bài mới. Bài đã thành
              tin và bài còn chờ AI chấm được giữ nguyên.
            </p>
          </ModalBody>
          <ModalFooter>
            <Button disabled={busy === "purge"} onClick={() => setPurgeConfirm(null)}>
              Huỷ bỏ
            </Button>
            <Button variant="danger" disabled={busy === "purge"} onClick={() => void handlePurgeConfirm()}>
              {busy === "purge" ? "Đang dọn…" : `Xoá nội dung ${formatCount(purgeConfirm.posts_to_purge)} bài`}
            </Button>
          </ModalFooter>
        </Modal>
      )}
    </div>
  );
};
