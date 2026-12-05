import React, { useCallback, useEffect, useRef, useState } from "react";
import { useWorkspace } from "../lib/workspace";
import { parseVietnameseNumber } from "../lib/fieldValues";
import { api } from "../lib/api";
import { formatExtractedFieldValue, LEAD_STATUS_LABELS } from "../lib/format";
import type {
  DynamicFieldFilter,
  FieldDef,
  FilterOperator,
  Lead,
  LeadFilterQuery,
  LeadStatus,
  LicenseStatus,
  Radar,
} from "../types/ipc";
import { AgeChip } from "../components/AgeChip";
import { LeadDetailPanel } from "../components/LeadDetailPanel";
import { Badge, Button, Input, Modal, ModalBody, Select } from "../components/ui";

const OPERATOR_LABELS: Record<FilterOperator, string> = {
  eq: "= Bằng",
  ne: "≠ Khác",
  lte: "≤ Nhỏ hơn hoặc bằng",
  lt: "< Nhỏ hơn",
  gte: "≥ Lớn hơn hoặc bằng",
  gt: "> Lớn hơn",
  between: "↔ Trong khoảng (từ, đến)",
  in: "∈ Thuộc danh sách (phẩy)",
  contains: "⊃ Chứa chuỗi",
  is_empty: "∅ Đang trống",
};

interface FilterDraftRow {
  id: string;
  field: string;
  op: FilterOperator;
  rawInput: string;
  rawInputMax: string;
}

interface LeadTableScreenProps {
  radars: Radar[];
  license: LicenseStatus;
  refreshToken: number;
  onLeadChanged: () => void;
}

export const LeadTableScreen: React.FC<LeadTableScreenProps> = ({
  radars,
  license,
  refreshToken,
  onLeadChanged,
}) => {
  const [selectedRadarId, setSelectedRadarId] = useWorkspace<string>("opportunity-radar", "");
  const [radarFields, setRadarFields] = useState<FieldDef[]>([]);

  const [search, setSearch] = useWorkspace("opportunity-search", "");
  const [statusFilter, setStatusFilter] = useWorkspace<LeadStatus | "all">("opportunity-status", "all");
  const [filterRows, setFilterRows] = useWorkspace<FilterDraftRow[]>("opportunity-filters",[]);
  const [includeWeak,setIncludeWeak]=useWorkspace("opportunity-weak",false);
  const [unread,setUnread]=useWorkspace("opportunity-unread",false);
  const [hiddenColumns,setHiddenColumns]=useWorkspace<string[]>("opportunity-hidden-columns",[]);
  const [selectedRows,setSelectedRows]=useState<string[]>([]);
  const [error,setError]=useState<string|null>(null);
  const [loading,setLoading]=useState(false);
  const [pageHistory,setPageHistory]=useState<(string|null)[]>([]);
  const seq=useRef(0);
  const [sortBy, setSortBy] = useState<string>("created_at");
  const [sortDir, setSortDir] = useState<"asc" | "desc">("desc");
  const [cursor, setCursor] = useState<string | null>(null);

  const [leads, setLeads] = useState<Lead[]>([]);
  const [total, setTotal] = useState<number>(0);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [activeLeadId, setActiveLeadId] = useState<string | null>(null);

  const [includePostText, setIncludePostText] = useState<boolean>(false);
  const [exportMsg, setExportMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedRadarId) {
      setRadarFields([]);
      return;
    }
    let cancelled=false;
    void api.radarGet(selectedRadarId).then((detail) => {
      if(cancelled)return;
      const sorted = [...detail.current_version_data.fields].sort((a, b) => a.order - b.order);
      setRadarFields(sorted);
      setCursor(null);
    }).catch(e=>setError(String(e)));
    return()=>{cancelled=true;};
  }, [selectedRadarId]);

  const buildFilterQuery = useCallback(
    (pageCursor: string | null): LeadFilterQuery => {
      const dynamicFilters: DynamicFieldFilter[] = filterRows
        .filter((row) => row.field && (row.op === "is_empty" || row.rawInput.trim() !== ""))
        .map((row) => {
          const fd = radarFields.find((f) => f.key === row.field);
          const isNumericField =
            fd?.type === "money" || fd?.type === "number" || fd?.type === "range";

          if (row.op === "is_empty") {
            return { field: row.field, op: "is_empty", value: true };
          }
          if (row.op === "between") {
            return {
              field: row.field,
              op: "between",
              value: (()=>{const a=parseVietnameseNumber(row.rawInput),b=parseVietnameseNumber(row.rawInputMax);if(a>b)throw new Error("Khoảng lọc: giá trị từ không được lớn hơn giá trị đến.");return [a,b];})(),
            };
          }
          if (row.op === "in") {
            return {
              field: row.field,
              op: "in",
              value: row.rawInput
                .split(",")
                .map((s) => s.trim())
                .filter(Boolean),
            };
          }
          if (
            isNumericField &&
            (row.op === "lte" ||
              row.op === "lt" ||
              row.op === "gte" ||
              row.op === "gt" ||
              row.op === "eq" || row.op === "ne")
          ) {
            return { field: row.field, op: row.op, value: parseVietnameseNumber(row.rawInput) };
          }
          return { field: row.field, op: row.op, value: row.rawInput.trim() };
        });

      return {
        radar_id: selectedRadarId || null,
        status: statusFilter === "all" ? undefined : [statusFilter],
        include_weak: includeWeak, unread_only:unread,
        filters: dynamicFilters,
        search: search.trim() || null,
        sort: { by: sortBy, dir: sortDir },
        limit: 25,
        cursor: pageCursor,
      };
    },
    [selectedRadarId, statusFilter, filterRows, radarFields, search, sortBy, sortDir,includeWeak,unread]
  );

  const loadTable = useCallback(async () => {
    const request=++seq.current;setLoading(true);setError(null);
    try {
      const res=await api.leadList(buildFilterQuery(cursor));
      if(request!==seq.current)return;
      setLeads(res.items);setTotal(res.total);setNextCursor(res.next_cursor);setSelectedRows([]);
    } catch(e){if(request===seq.current)setError(String(e));} finally {if(request===seq.current)setLoading(false);}
  }, [buildFilterQuery,cursor]);

  useEffect(() => {
    void loadTable();
    return()=>{seq.current++;};
  }, [loadTable, refreshToken]);
  useEffect(()=>{setCursor(null);setPageHistory([]);},[selectedRadarId,statusFilter,filterRows,search,includeWeak,unread]);

  const toggleSort = (col: string) => {
    setCursor(null);
    if (sortBy === col) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortBy(col);
      setSortDir("desc");
    }
  };

  const addFilterRow = () => {
    const defaultField = radarFields[0]?.key ?? "";
    if (!defaultField) return;
    setFilterRows((prev) => [
      ...prev,
      {
        id: `flt-${Date.now()}-${prev.length}`,
        field: defaultField,
        op: "eq",
        rawInput: "",
        rawInputMax: "",
      },
    ]);
  };

  /** Header buttons export the whole filtered set; the bulk bar exports only the checked rows. */
  const handleExport = async (format: "csv" | "xlsx", leadIds?: string[]) => {
    setExportMsg(null);
    const res = await api.leadExport({
      query: buildFilterQuery(null),
      format,
      lead_ids: leadIds?.length ? leadIds : undefined,
      include_post_text: includePostText,
    });
    setExportMsg(
      `Đã xuất ${res.row_count} tin sang định dạng ${format.toUpperCase()}: ${res.path}`
    );
  };

  const clearFilters = () => {
    setSearch("");
    setStatusFilter("all");
    setFilterRows([]);
    setUnread(false);
    setSelectedRadarId("");
    setIncludeWeak(false);
    setSortBy("created_at");
    setSortDir("desc");
  };

  const markContacted = () => {
    setLoading(true);
    void Promise.all(selectedRows.map((id) => api.leadSetStatus(id, "contacted")))
      .then(() => {
        onLeadChanged();
        return loadTable();
      })
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  };

  const visibleFields = radarFields.filter((f) => !hiddenColumns.includes(f.key));
  const selectedRadar = radars.find((r) => r.id === selectedRadarId);
  const exportDisabled = loading || Boolean(error) || total === 0;
  const pageIds = leads.map((l) => l.id);
  const allOnPage = pageIds.length > 0 && pageIds.every((id) => selectedRows.includes(id));
  const someOnPage = !allOnPage && pageIds.some((id) => selectedRows.includes(id));

  const sortHeader = (key: string, label: React.ReactNode, className?: string) => {
    const active = sortBy === key;
    return (
      <th
        key={key}
        tabIndex={0}
        aria-sort={active ? (sortDir === "asc" ? "ascending" : "descending") : undefined}
        onKeyDown={(e) => {
          if (e.key === "Enter") toggleSort(key);
        }}
        className={`sortable ${className ?? ""}`}
        onClick={() => toggleSort(key)}
      >
        {label} {active ? (sortDir === "asc" ? "↑" : "↓") : ""}
      </th>
    );
  };

  return (
    <div className="lead-table-workspace lt-screen">
      <header className="lt-head">
        <div className="lt-head-title">
          <h1 className="screen-title">Bảng tin</h1>
          <label className="tp-flt tp-flt-select">
            <span>Radar:</span>
            <select
              aria-label="Chọn Radar cho Bảng tin"
              value={selectedRadarId}
              onChange={(e) => setSelectedRadarId(e.target.value)}
            >
              <option value="">Tất cả radar</option>
              {radars.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name}
                </option>
              ))}
            </select>
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" aria-hidden="true">
              <path d="M6 9l6 6 6-6" />
            </svg>
          </label>
        </div>

        <div className="lt-head-actions export-actions">
          <details className="lt-columns">
            <summary className="btn">Chọn cột</summary>
            <div className="lt-columns-pop" role="group" aria-label="Cột hiển thị">
              {radarFields.length === 0 ? (
                <p className="field-hint">Chọn một radar để chọn cột theo các trường của radar đó.</p>
              ) : (
                radarFields.map((f) => (
                  <label key={f.key}>
                    <input
                      type="checkbox"
                      checked={!hiddenColumns.includes(f.key)}
                      onChange={(e) =>
                        setHiddenColumns((xs) => (e.target.checked ? xs.filter((k) => k !== f.key) : [...xs, f.key]))
                      }
                    />
                    {f.label}
                  </label>
                ))
              )}
              <hr />
              <label>
                <input type="checkbox" checked={includePostText} onChange={(e) => setIncludePostText(e.target.checked)} />
                Kèm nội dung bài gốc khi xuất
              </label>
            </div>
          </details>
          <Button
            title={`Xuất toàn bộ ${total.toLocaleString("vi-VN")} tin theo bộ lọc`}
            disabled={exportDisabled}
            onClick={() => void handleExport("csv").catch((e) => setError(String(e)))}
          >
            Xuất CSV
          </Button>
          <Button
            title={
              license.limits.allow_xlsx_export
                ? `Xuất Excel XLSX: toàn bộ ${total.toLocaleString("vi-VN")} tin theo bộ lọc`
                : "Xuất XLSX (Gói Chuyên nghiệp)"
            }
            disabled={exportDisabled || !license.limits.allow_xlsx_export}
            onClick={() => void handleExport("xlsx").catch((e) => setError(String(e)))}
          >
            Xuất XLSX
            {!license.limits.allow_xlsx_export && <span className="tp-chip">Chuyên nghiệp</span>}
          </Button>
        </div>
      </header>

      {error && (
        <div className="health-banner danger" role="alert">
          {error}
          <Button onClick={() => void loadTable()}>Thử lại</Button>
        </div>
      )}
      {exportMsg && (
        <div className="health-banner info" role="status">
          <span>{exportMsg}</span>
          <Button size="sm" onClick={() => setExportMsg(null)}>Ẩn</Button>
        </div>
      )}

      <div className="lt-views" role="group" aria-label="Trạng thái bảng tin">
        <span className="lt-views-label">Lọc nhanh</span>
        {(["all", ...(Object.keys(LEAD_STATUS_LABELS) as LeadStatus[]).filter((st) => st !== "viewed")] as Array<LeadStatus | "all">).map((st) => {
          const on = statusFilter === st;
          return (
            <button
              key={st}
              type="button"
              className={`lt-view ${on ? "on" : ""}`}
              aria-pressed={on}
              onClick={() => {
                setCursor(null);
                setStatusFilter(st);
              }}
            >
              {st === "all" ? "Tất cả" : LEAD_STATUS_LABELS[st]}
              {on && !loading && !error ? ` · ${total.toLocaleString("vi-VN")}` : ""}
            </button>
          );
        })}
      </div>

      <div className="lt-filters table-filters">
        <label className="tp-search">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="M20 20l-3.5-3.5" />
          </svg>
          <input
            type="search"
            aria-label="Tìm toàn văn trên Bảng tin"
            placeholder="Tìm toàn văn…"
            value={search}
            onChange={(e) => {
              setCursor(null);
              setSearch(e.target.value);
            }}
          />
        </label>
        <label className={`tp-flt tp-toggle ${includeWeak ? "on" : ""}`}>
          <input type="checkbox" checked={includeWeak} onChange={(e) => setIncludeWeak(e.target.checked)} />
          Gồm tin khớp yếu
        </label>
        <label className={`tp-flt tp-toggle ${unread ? "on" : ""}`}>
          <input type="checkbox" checked={unread} onChange={(e) => setUnread(e.target.checked)} />
          Chỉ chưa đọc
        </label>
        <button type="button" className="tp-flt tp-flt-add" disabled={radarFields.length === 0} onClick={addFilterRow}>
          + Thêm điều kiện lọc theo trường
        </button>
        <Button size="sm" onClick={clearFilters}>Xoá bộ lọc</Button>
        <span className="lt-filters-note">Hộp tin và Bảng tin dùng chung radar, từ khoá và tin khớp yếu</span>
      </div>

      {/* Dynamic Field Filter Builder (`03-desktop.md §4`) */}
      {filterRows.length > 0 && (
        <div className="lt-builder">
          {filterRows.map((row, idx) => (
            <div key={row.id} className="lt-builder-row">
              <Select
                aria-label={`Trường lọc ${idx + 1}`}
                value={row.field}
                onChange={(e) =>
                  setFilterRows((prev) =>
                    prev.map((r, i) => (i === idx ? { ...r, field: e.target.value } : r))
                  )
                }
              >
                {radarFields.map((fd) => (
                  <option key={fd.key} value={fd.key}>
                    {fd.label}
                  </option>
                ))}
              </Select>

              <Select
                aria-label={`Toán tử lọc ${idx + 1}`}
                value={row.op}
                onChange={(e) =>
                  setFilterRows((prev) =>
                    prev.map((r, i) =>
                      i === idx ? { ...r, op: e.target.value as FilterOperator } : r
                    )
                  )
                }
              >
                {(Object.keys(OPERATOR_LABELS) as FilterOperator[]).map((op) => (
                  <option key={op} value={op}>
                    {OPERATOR_LABELS[op]}
                  </option>
                ))}
              </Select>

              {row.op !== "is_empty" && (
                <Input
                  type="text"
                  aria-label={`Giá trị lọc ${idx + 1}`}
                  placeholder={
                    row.op === "in"
                      ? "Cầu Giấy, Nam Từ Liêm"
                      : row.op === "lte"
                        ? "15000000"
                        : "Nhập giá trị…"
                  }
                  value={row.rawInput}
                  onChange={(e) =>
                    setFilterRows((prev) =>
                      prev.map((r, i) => (i === idx ? { ...r, rawInput: e.target.value } : r))
                    )
                  }
                />
              )}

              {row.op === "between" && (
                <Input
                  type="text"
                  aria-label={`Giá trị đến ${idx + 1}`}
                  placeholder="Giá trị đến…"
                  value={row.rawInputMax}
                  onChange={(e) =>
                    setFilterRows((prev) =>
                      prev.map((r, i) => (i === idx ? { ...r, rawInputMax: e.target.value } : r))
                    )
                  }
                />
              )}

              <Button
                size="sm"
                onClick={() => setFilterRows((prev) => prev.filter((_, i) => i !== idx))}
              >
                Xoá
              </Button>
            </div>
          ))}
        </div>
      )}

      {selectedRows.length > 0 && (
        <div className="bulk-actions">
          <strong>{selectedRows.length} hàng đã chọn</strong>
          <span className="lt-bulk-spacer" />
          <Button disabled={loading} onClick={markContacted}>Đánh dấu đã liên hệ</Button>
          <Button
            disabled={loading}
            onClick={() => void handleExport("csv", selectedRows).catch((e) => setError(String(e)))}
          >
            Xuất {selectedRows.length} hàng này
          </Button>
          <Button onClick={() => setSelectedRows([])}>Bỏ chọn</Button>
        </div>
      )}

      {/* Dynamic Columns Table */}
      <div className="table-wrap lead-table-scroll lt-table-wrap" aria-busy={loading}>
        <table className="crm-table lt-table" data-testid="dynamic-lead-table">
          <thead>
            <tr>
              <th className="lt-pin lt-pin-check">
                <input
                  type="checkbox"
                  aria-label="Chọn tất cả tin trên trang"
                  checked={allOnPage}
                  ref={(el) => {
                    if (el) el.indeterminate = someOnPage;
                  }}
                  disabled={pageIds.length === 0}
                  onChange={(e) => setSelectedRows(e.target.checked ? pageIds : [])}
                />
              </th>
              <th className="lt-pin lt-pin-title">Tin</th>
              {sortHeader("created_at", "Tuổi")}
              {visibleFields.map((fd) =>
                sortHeader(fd.key, fd.label, isNumericField(fd) ? "num" : undefined)
              )}
              {sortHeader("score", "Độ phù hợp")}
              <th>Xử lý</th>
              <th>Nguồn</th>
            </tr>
          </thead>
          <tbody>
            {leads.map((lead) => {
              const checked = selectedRows.includes(lead.id);
              return (
                <tr
                  key={lead.id}
                  className={checked ? "selected" : undefined}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && e.target === e.currentTarget) setActiveLeadId(lead.id);
                  }}
                  onClick={() => setActiveLeadId(lead.id)}
                >
                  <td className="lt-pin lt-pin-check" onClick={(e) => e.stopPropagation()}>
                    <input
                      type="checkbox"
                      aria-label={`Chọn ${lead.summary}`}
                      checked={checked}
                      onChange={(e) =>
                        setSelectedRows((xs) => (e.target.checked ? [...xs, lead.id] : xs.filter((id) => id !== lead.id)))
                      }
                    />
                  </td>
                  <td className="lt-pin lt-pin-title" title={lead.summary}>
                    {lead.summary}
                  </td>
                  <td>
                    <AgeChip postedAt={lead.post_created_at ?? lead.created_at} expiresAt={lead.expires_at} />
                  </td>
                  {visibleFields.map((fd) => (
                    <td key={fd.key} className={fieldCellClass(fd)}>
                      {formatExtractedFieldValue(fd, lead.fields[fd.key])}
                    </td>
                  ))}
                  <td>
                    <Badge tone={lead.is_weak_match ? "warning" : "success"} title={`Điểm ${(lead.score * 100).toFixed(0)}%`}>
                      {lead.is_weak_match ? "Khớp yếu" : "Khớp mạnh"}
                      <span className="lt-score">{(lead.score * 100).toFixed(0)}%</span>
                    </Badge>
                  </td>
                  <td>
                    <Badge tone={lead.status === "won" ? "success" : lead.status === "negotiating" ? "primary" : "neutral"}>
                      {LEAD_STATUS_LABELS[lead.status]}
                    </Badge>
                  </td>
                  <td className="lt-source">
                    <div>{lead.author_name}</div>
                    <div className="field-hint">{lead.source_name}</div>
                  </td>
                </tr>
              );
            })}
            {leads.length === 0 && (
              <tr>
                <td colSpan={6 + visibleFields.length} className="lt-empty">
                  {loading ? "Đang tải tin…" : "Không có tin nào khớp với điều kiện lọc hiện tại."}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <footer className="lt-foot">
        <span className="lt-foot-note">
          {selectedRadar
            ? `Cột là các trường của radar «${selectedRadar.name}». Ẩn hoặc hiện cột bằng nút Chọn cột.`
            : "Chọn một radar để hiện cột theo các trường của radar đó."}
        </span>
        <span className="lt-foot-count">Tổng cộng: {total.toLocaleString("vi-VN")} tin</span>
        <div className="pagination table-pagination">
          <Button
            size="sm"
            disabled={!pageHistory.length}
            onClick={() => {
              setCursor(pageHistory[pageHistory.length - 1] ?? null);
              setPageHistory((xs) => xs.slice(0, -1));
            }}
          >
            Trang trước
          </Button>
          <Button
            size="sm"
            disabled={!nextCursor}
            onClick={() => {
              setPageHistory((xs) => [...xs, cursor]);
              setCursor(nextCursor);
            }}
          >
            Trang tiếp theo
          </Button>
        </div>
      </footer>

      {/* Slide-over Lead Detail Modal */}
      {activeLeadId && (
        <Modal label="Chi tiết tin từ Bảng tin" size="lg">
          <ModalBody>
            <LeadDetailPanel
              key={activeLeadId}
              leadId={activeLeadId}
              onClose={() => setActiveLeadId(null)}
              onUpdated={() => {
                void loadTable();
                onLeadChanged();
              }}
            />
          </ModalBody>
        </Modal>
      )}
    </div>
  );
};

function isNumericField(fd: FieldDef): boolean {
  return fd.type === "money" || fd.type === "number" || fd.type === "range";
}

/** Numbers right-aligned in mono; phones and dates in mono too, left-aligned. */
function fieldCellClass(fd: FieldDef): string | undefined {
  if (isNumericField(fd)) return "num";
  if (fd.type === "phone" || fd.type === "date") return "mono";
  return undefined;
}
