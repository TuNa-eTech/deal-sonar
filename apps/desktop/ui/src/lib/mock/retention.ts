// Retention range shared by the mock `settings_set`, `data_purge` and `data_purge_preview`.

/** Same range the backend enforces for `unmatched_retention_days` (`04-data-model.md §5`). */
export function validateRetentionDays(days: unknown): number {
  if (typeof days !== "number" || !Number.isInteger(days) || days < 7 || days > 90) {
    throw new Error("Số ngày giữ bài không khớp phải từ 7 đến 90 ngày");
  }
  return days;
}
