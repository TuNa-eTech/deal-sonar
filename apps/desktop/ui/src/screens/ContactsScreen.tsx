import { readWorkspace, saveWorkspace } from "../lib/workspace";
import React, { useCallback, useEffect, useMemo, useState } from "react";
import { LeadDetailPanel } from "../components/LeadDetailPanel";
import { offerUndo } from "../components/UndoCenter";
import { api } from "../lib/api";
import { domesticPhoneDigits, formatDomesticPhone, formatExactTime, formatRelativeTime } from "../lib/format";
import type {
  BlocklistEntry,
  BlocklistKind,
  Contact,
  ContactDetail,
  Lead,
  LeadEvent,
  LeadStatus,
  Radar,
} from "../types/ipc";
import { Badge, Button, Input, Modal, ModalBody, Select, Textarea } from "../components/ui";

interface ContactsScreenProps {
  radars: Radar[];
}

type ContactFilter = "all" | "repeat" | "blocked";

const FILTERS: Array<{ key: ContactFilter; label: string }> = [
  { key: "all", label: "Tất cả" },
  { key: "repeat", label: "Đăng nhiều tin" },
  { key: "blocked", label: "Đã chặn" },
];

/** "Nguyễn Minh Tuấn" → "NT"; a name without letters → "?". */
export function contactInitials(name: string): string {
  const words = name.trim().split(/\s+/).filter((w) => /\p{L}/u.test(w));
  if (words.length === 0) return "?";
  const first = words[0]![0]!;
  const last = words.length > 1 ? words[words.length - 1]![0]! : "";
  return (first + last).toUpperCase();
}

const STAGES = ["Phát hiện", "Đã liên hệ", "Thương lượng", "Thành công / Thất bại"] as const;

function stageOf(status: LeadStatus): number {
  switch (status) {
    case "contacted":
      return 1;
    case "negotiating":
      return 2;
    case "won":
    case "lost":
    case "ignored":
      return 3;
    default:
      return 0;
  }
}

/** Where the relationship stands: the furthest any of this person's leads has got. */
export function relationshipStage(leads: Lead[]): number {
  return leads.reduce((max, l) => Math.max(max, stageOf(l.status)), 0);
}

const STATUS_WORDS: Partial<Record<LeadStatus, string>> = {
  contacted: "Đã liên hệ",
  negotiating: "Đang thương lượng",
  won: "Kết quả: chốt thành công",
  lost: "Kết quả: không chốt",
  ignored: "Bỏ qua tin",
};

interface TimelineEntry {
  key: string;
  at: number;
  tone: "heat" | "accent" | "muted";
  what: string;
  detail: string;
  leadId: string;
}

/** One time-ordered story of everything that happened with this person, newest first. */
export function buildTimeline(leads: Lead[], events: Record<string, LeadEvent[]>, now: number): TimelineEntry[] {
  const entries: TimelineEntry[] = [];
  for (const lead of leads) {
    entries.push({
      key: `${lead.id}-created`,
      at: lead.post_created_at ?? lead.created_at,
      tone: "muted",
      what: `Tin mới: ${lead.summary}`,
      detail: `Radar ${lead.radar_name} · ${lead.source_name}`,
      leadId: lead.id,
    });
    for (const ev of events[lead.id] ?? []) {
      const data = (ev.data ?? {}) as { status?: LeadStatus; note?: string | null };
      if (ev.kind === "status_changed" && data.status && STATUS_WORDS[data.status]) {
        entries.push({
          key: ev.id,
          at: ev.created_at,
          tone: "accent",
          what: STATUS_WORDS[data.status]!,
          detail: data.note ? `Ghi chú: ${data.note}` : lead.summary,
          leadId: lead.id,
        });
      } else if (ev.kind === "noted" && data.note) {
        entries.push({ key: ev.id, at: ev.created_at, tone: "accent", what: "Ghi chú", detail: data.note, leadId: lead.id });
      }
    }
    if (lead.follow_up_at && stageOf(lead.status) < 3) {
      const late = lead.follow_up_at < now;
      entries.push({
        key: `${lead.id}-follow`,
        at: lead.follow_up_at,
        tone: late ? "heat" : "accent",
        what: late ? "Quá hạn: gọi lại" : "Hẹn gọi lại",
        detail: lead.note?.trim() || lead.summary,
        leadId: lead.id,
      });
    }
  }
  return entries.sort((a, b) => b.at - a.at);
}

function nextStep(leads: Lead[], now: number): Lead | null {
  return (
    leads
      .filter((l) => l.follow_up_at && stageOf(l.status) < 3)
      .sort((a, b) => (a.follow_up_at ?? 0) - (b.follow_up_at ?? 0))[0] ?? null
  );
}

function dueText(at: number, now: number): string {
  if (at >= now) return `lúc ${formatExactTime(at)}`;
  const days = Math.floor((now - at) / 86_400_000);
  return days >= 1 ? `quá hạn ${days} ngày` : `quá hạn ${Math.max(1, Math.floor((now - at) / 3_600_000))} giờ`;
}

function shortDate(ts: number, now: number): string {
  const d = new Date(ts);
  const n = new Date(now);
  const time = d.toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === n.toDateString()) return `Hôm nay ${time}`;
  const y = new Date(now - 86_400_000);
  if (d.toDateString() === y.toDateString()) return `Hôm qua ${time}`;
  return `${String(d.getDate()).padStart(2, "0")}/${String(d.getMonth() + 1).padStart(2, "0")}`;
}

export const ContactsScreen: React.FC<ContactsScreenProps> = ({ radars }) => {
  const [leadId, setLeadId] = useState<string | null>(null);
  const [tab, setTab] = useState<"contacts" | "blocklist">("contacts");
  const [filter, setFilter] = useState<ContactFilter>("all");

  const [contacts, setContacts] = useState<Contact[]>([]);
  const [contactSearch, setContactSearch] = useState("");
  const [selectedContact, setSelectedContact] = useState<ContactDetail | null>(null);
  const [events, setEvents] = useState<Record<string, LeadEvent[]>>({});
  const [noteDraft, setNoteDraft] = useState("");

  const [blocklist, setBlocklist] = useState<BlocklistEntry[]>([]);
  const [newBlockKind, setNewBlockKind] = useState<BlocklistKind>("author");
  const [newBlockVal, setNewBlockVal] = useState("");
  const [newBlockReason, setNewBlockReason] = useState("");
  const [newBlockRadarId, setNewBlockRadarId] = useState<string>("");

  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [now] = useState(Date.now);

  const loadContacts = useCallback(async () => {
    const list = await api.contactList(contactSearch.trim() || null);
    setContacts(list);
  }, [contactSearch]);

  const loadBlocklist = useCallback(async () => {
    const list = await api.blocklistList();
    setBlocklist(list);
  }, []);

  useEffect(() => {
    void loadContacts();
    void loadBlocklist();
  }, [loadContacts, loadBlocklist]);

  const openContact = useCallback(async (id: string) => {
    const d = await api.contactGet(id);
    setSelectedContact(d);
    setNoteDraft(readWorkspace<string | null>(`contact-note-${id}`, null) ?? d.contact.note ?? "");
    const details = await Promise.all(d.leads.slice(0, 20).map((l) => api.leadGet(l.id).catch(() => null)));
    setEvents(Object.fromEntries(details.filter(Boolean).map((x) => [x!.lead.id, x!.events])));
  }, []);

  const visible = useMemo(
    () =>
      contacts.filter((c) =>
        filter === "repeat" ? c.lead_count > 1 : filter === "blocked" ? c.is_blocked : true
      ),
    [contacts, filter]
  );

  // Open the first person so the detail side is never empty on arrival.
  useEffect(() => {
    if (!selectedContact && visible[0]) void openContact(visible[0].id);
  }, [visible, selectedContact, openContact]);

  const handleSaveContactNote = async () => {
    if (!selectedContact) return;
    await api.contactNote(selectedContact.contact.id, noteDraft);
    saveWorkspace(`contact-note-${selectedContact.contact.id}`, null);
    await openContact(selectedContact.contact.id);
    await loadContacts();
    setStatusMsg("Đã lưu ghi chú liên hệ.");
  };

  const handleBlockContact = async (c: Contact) => {
    const before = new Set((await api.blocklistList()).map((b) => b.id));
    const result = await api.contactBlock(c.id, "Chặn từ màn Liên hệ");
    const added = result.blocked_entries.filter((b) => !before.has(b.id));
    if (added.length)
      offerUndo(`Đã chặn ${c.display_name}`, async () => {
        for (const b of added) await api.blocklistRemove(b.id);
        await loadContacts();
        await loadBlocklist();
      });
    await loadContacts();
    await loadBlocklist();
    if (selectedContact?.contact.id === c.id) await openContact(c.id);
    setStatusMsg(`Đã chặn liên hệ «${c.display_name}».`);
  };

  const handleAddBlocklist = async () => {
    if (!newBlockVal.trim()) return;
    const existing = new Set((await api.blocklistList()).map((b) => b.id));
    const added = await api.blocklistAdd(newBlockKind, newBlockVal.trim(), newBlockReason.trim() || null, newBlockRadarId || null);
    if (!existing.has(added.id))
      offerUndo("Đã thêm mục chặn", async () => {
        await api.blocklistRemove(added.id);
        await loadBlocklist();
        await loadContacts();
      });
    setNewBlockVal("");
    setNewBlockReason("");
    await loadBlocklist();
    setStatusMsg("Đã thêm mục mới vào Danh sách chặn.");
  };

  const copyPhone = async (phone: string) => {
    try {
      await navigator.clipboard.writeText(domesticPhoneDigits(phone));
      setStatusMsg(`Đã chép số ${formatDomesticPhone(phone)}.`);
    } catch {
      setStatusMsg("Không chép được số. Hãy chọn số và chép bằng tay.");
    }
  };

  const detail = selectedContact;
  const person = detail?.contact;
  const leads = detail?.leads ?? [];
  const stage = relationshipStage(leads);
  const next = nextStep(leads, now);
  const timeline = detail ? buildTimeline(leads, events, now) : [];
  const groups = new Set(leads.map((l) => l.source_id)).size;
  const firstSeen = leads.length ? Math.min(...leads.map((l) => l.post_created_at ?? l.created_at)) : person?.created_at;

  const list = (
    <section className="contacts-list" aria-label="Danh sách liên hệ">
      <div className="contacts-list-head">
        <h1 className="screen-title">Liên hệ</h1>
        <button type="button" className="contacts-link" aria-pressed={tab === "blocklist"} onClick={() => setTab(tab === "blocklist" ? "contacts" : "blocklist")}>
          {tab === "blocklist" ? "Về danh sách liên hệ" : `Danh sách chặn (${blocklist.length})`}
        </button>
      </div>
      <p className="contacts-sub">Gộp theo số điện thoại · {contacts.length} người</p>
      <Input
        type="search"
        aria-label="Tìm liên hệ"
        placeholder="Tìm theo tên, số điện thoại, ghi chú…"
        value={contactSearch}
        onChange={(e) => setContactSearch(e.target.value)}
      />
      <div className="contacts-filters" role="group" aria-label="Lọc liên hệ">
        {FILTERS.map((f) => (
          <button key={f.key} type="button" className={`contacts-filter ${filter === f.key ? "on" : ""}`} aria-pressed={filter === f.key} onClick={() => setFilter(f.key)}>
            {f.label}
          </button>
        ))}
      </div>
      <ul className="contacts-people">
        {visible.map((c) => (
          <li key={c.id}>
            <button
              type="button"
              className={`contact-person ${person?.id === c.id ? "on" : ""}`}
              aria-current={person?.id === c.id ? "true" : undefined}
              onClick={() => {
                setTab("contacts");
                void openContact(c.id);
              }}
            >
              <span className="contact-avatar" aria-hidden="true">{contactInitials(c.display_name)}</span>
              <span className="contact-person-main">
                <span className="contact-person-name">
                  <strong>{c.display_name}</strong>
                  {c.is_blocked && <Badge tone="danger">Đã chặn</Badge>}
                </span>
                <span className="contact-person-phone">{c.phones.length ? c.phones.map(formatDomesticPhone).join(", ") : "Chưa có SĐT"}</span>
              </span>
              <span className="contact-person-meta">{c.lead_count} tin</span>
            </button>
          </li>
        ))}
        {visible.length === 0 && <li className="contacts-none">{contacts.length ? "Không có liên hệ nào khớp bộ lọc." : "Chưa có liên hệ nào."}</li>}
      </ul>
    </section>
  );

  return (
    <div className="contacts-workspace">
      {leadId && (
        <Modal label="Cơ hội của liên hệ">
          <ModalBody>
            <LeadDetailPanel
              key={leadId}
              leadId={leadId}
              onClose={() => {
                setLeadId(null);
                if (person) void openContact(person.id);
              }}
              onUpdated={() => void loadContacts()}
            />
          </ModalBody>
        </Modal>
      )}

      <div className="contacts-split">
        {list}

        <section className="contacts-detail" aria-label={tab === "blocklist" ? "Danh sách chặn" : "Chi tiết liên hệ"}>
          {statusMsg && (
            <div className="health-banner info" role="status">
              <span>{statusMsg}</span>
            </div>
          )}

          {tab === "blocklist" ? (
            <>
              <header className="contacts-detail-head">
                <div>
                  <h2>Danh sách chặn</h2>
                  <p className="field-hint">Tin từ tác giả, số điện thoại hoặc từ khoá trong danh sách này bị loại trước khi tới AI.</p>
                </div>
              </header>
              <div className="blocklist-editor">
                <div className="blocklist-fields">
                  <Select aria-label="Loại mục chặn" value={newBlockKind} onChange={(e) => setNewBlockKind(e.target.value as BlocklistKind)}>
                    <option value="author">Tác giả</option>
                    <option value="phone">Số điện thoại</option>
                    <option value="keyword">Từ khoá</option>
                  </Select>
                  <Input type="text" aria-label="Giá trị chặn" placeholder="Tên tác giả, 0912…, hoặc cụm từ khoá" value={newBlockVal} onChange={(e) => setNewBlockVal(e.target.value)} />
                  <Input type="text" aria-label="Lý do chặn" placeholder="Lý do (tuỳ chọn)" value={newBlockReason} onChange={(e) => setNewBlockReason(e.target.value)} />
                  <Select aria-label="Phạm vi radar chặn" value={newBlockRadarId} onChange={(e) => setNewBlockRadarId(e.target.value)}>
                    <option value="">Áp dụng mọi radar</option>
                    {radars.map((r) => (
                      <option key={r.id} value={r.id}>
                        Chỉ {r.name}
                      </option>
                    ))}
                  </Select>
                  <Button variant="primary" onClick={() => void handleAddBlocklist()}>
                    Thêm vào danh sách chặn
                  </Button>
                </div>
              </div>
              <div className="table-wrap">
                <table className="crm-table">
                  <thead>
                    <tr>
                      <th>Loại</th>
                      <th>Giá trị</th>
                      <th>Phạm vi</th>
                      <th>Lý do</th>
                      <th>Thêm lúc</th>
                      <th>
                        <span className="visually-hidden">Thao tác</span>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {blocklist.map((b) => (
                      <tr key={b.id}>
                        <td>
                          <Badge>{b.kind === "author" ? "Tác giả" : b.kind === "phone" ? "Số điện thoại" : "Từ khoá"}</Badge>
                        </td>
                        <td>
                          <strong>{b.display_label ?? b.value}</strong>
                        </td>
                        <td>{b.radar_id ? radars.find((r) => r.id === b.radar_id)?.name ?? b.radar_id : "Mọi radar"}</td>
                        <td>{b.reason ?? "—"}</td>
                        <td>{formatRelativeTime(b.created_at)}</td>
                        <td>
                          <Button
                            size="sm"
                            onClick={async () => {
                              await api.blocklistRemove(b.id);
                              offerUndo("Đã bỏ chặn", async () => {
                                await api.blocklistAdd(b.kind, b.value, b.reason, b.radar_id);
                                await loadBlocklist();
                                await loadContacts();
                              });
                              await loadContacts();
                              await loadBlocklist();
                            }}
                          >
                            Bỏ chặn
                          </Button>
                        </td>
                      </tr>
                    ))}
                    {blocklist.length === 0 && (
                      <tr>
                        <td colSpan={6} className="text-muted">
                          Chưa chặn ai.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </>
          ) : !person ? (
            <div className="contacts-empty text-muted">Chọn một liên hệ bên trái để xem tiến trình, lịch hẹn và các tin của người đó.</div>
          ) : (
            <>
              <header className="contacts-detail-head">
                <span className="contact-avatar large" aria-hidden="true">{contactInitials(person.display_name)}</span>
                <div className="contacts-detail-who">
                  <h2>{person.display_name}</h2>
                  <div className="contacts-detail-facts">
                    {person.phones.map((p) => (
                      <span key={p} className="contact-phone-big">{formatDomesticPhone(p)}</span>
                    ))}
                    {person.is_blocked && <Badge tone="danger">Đã chặn</Badge>}
                    <span className="text-muted">
                      {leads.length} tin · {groups} group{firstSeen ? ` · lần đầu thấy ${shortDate(firstSeen, now)}` : ""}
                    </span>
                  </div>
                </div>
                <div className="contacts-detail-actions">
                  {person.phones[0] && <Button onClick={() => void copyPhone(person.phones[0]!)}>Chép số</Button>}
                  <Button variant="danger" disabled={person.is_blocked} onClick={() => void handleBlockContact(person)}>
                    {person.is_blocked ? "Đã chặn" : "Chặn"}
                  </Button>
                </div>
              </header>

              <section className="contact-card-ds" aria-label="Tiến trình quan hệ">
                <div className="contact-label">Tiến trình quan hệ</div>
                <ol className="contact-steps">
                  {STAGES.map((label, i) => (
                    <li key={label} className={i < stage ? "done" : i === stage ? (stage === 3 ? "done" : "now") : ""} aria-current={i === stage ? "step" : undefined}>
                      <i aria-hidden="true" />
                      {label}
                    </li>
                  ))}
                </ol>
                {next ? (
                  <div className={`contact-next ${(next.follow_up_at ?? 0) < now ? "late" : ""}`}>
                    <span>
                      <strong>Việc tiếp theo:</strong> {next.note?.trim() || `gọi lại về “${next.summary}”`} — {dueText(next.follow_up_at!, now)}
                    </span>
                    <Button size="sm" onClick={() => setLeadId(next.id)}>
                      Dời lịch
                    </Button>
                  </div>
                ) : (
                  <p className="field-hint contact-next-none">Chưa có lịch gọi lại. Đặt lịch trong một tin bên dưới.</p>
                )}
              </section>

              <section aria-label="Dòng thời gian">
                <div className="contact-label">Dòng thời gian</div>
                <ol className="contact-timeline">
                  {timeline.map((e) => (
                    <li key={e.key} className={`tone-${e.tone}`}>
                      <span className="contact-timeline-dot" aria-hidden="true" />
                      <div>
                        <div className="contact-timeline-head">
                          <button type="button" onClick={() => setLeadId(e.leadId)}>
                            {e.what}
                          </button>
                          <time dateTime={new Date(e.at).toISOString()}>{shortDate(e.at, now)}</time>
                        </div>
                        <p>{e.detail}</p>
                      </div>
                    </li>
                  ))}
                </ol>
              </section>

              <section className="field-group contact-note">
                <label className="contact-label" htmlFor="contact-note">
                  Ghi chú về người này
                </label>
                <Textarea
                  id="contact-note"
                  value={noteDraft}
                  placeholder="Ví dụ: khách thiện chí, hay đổi giờ hẹn…"
                  onChange={(e) => {
                    setNoteDraft(e.target.value);
                    saveWorkspace(`contact-note-${person.id}`, e.target.value);
                  }}
                />
                <div className="contact-note-actions">
                  {noteDraft !== (person.note ?? "") && <small role="status">Chưa lưu · bản nhập được giữ trên máy</small>}
                  <Button size="sm" onClick={() => void handleSaveContactNote()}>
                    Lưu ghi chú
                  </Button>
                </div>
              </section>

              <p className="contacts-tip">
                Liên hệ được gộp theo số điện thoại. Chặn một người sẽ loại mọi tin sau này từ tác giả và số đó ở tất cả radar.
              </p>
            </>
          )}
        </section>
      </div>
    </div>
  );
};
