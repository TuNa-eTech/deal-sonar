import { AppIcon } from "./AppIcon";
import React, { useCallback, useEffect, useState } from "react";
import {UndoCenter,clearUndo} from "./components/UndoCenter";
import { useWorkspace, useDialogAccessibility, clearWorkspace } from "./lib/workspace";
import { api, onDesktopEvent } from "./lib/api";
import type {
  HealthStatus,
  LicenseStatus,
  Radar,
  RadarDetail,
  RadarTemplate,
  Settings,
  Source,
} from "./types/ipc";
import { GlobalHealthBanner } from "./components/GlobalHealthBanner";
import { Heartbeat, isWatching } from "./components/Heartbeat";
import { GoalOnboarding as OnboardingModal } from "./components/GoalOnboarding";
import { RadarWizard } from "./components/RadarWizard";
import { InboxScreen } from "./screens/InboxScreen";
import { TodayScreen } from "./screens/TodayScreen";
import { LeadTableScreen } from "./screens/LeadTableScreen";
import { RadarsScreen } from "./screens/RadarsScreen";
import { SourcesScreen } from "./screens/SourcesScreen";
import { PostsScreen } from "./screens/PostsScreen";
import { ContactsScreen } from "./screens/ContactsScreen";
import { HealthScreen } from "./screens/HealthScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import { Button } from "./components/ui";

export type ScreenKey =
  | "today"
  | "inbox"
  | "table"
  | "contacts"
  | "radars"
  | "sources"
  | "posts"
  | "settings"
  | "health";

type NavKey = ScreenKey | "notifications";

/**
 * One flat macOS-style sidebar in three groups: work the leads, set up what to hunt, keep the
 * machine running. Every screen is one click away; there are no second-level tabs.
 */
const NAV_GROUPS: Array<{ label: string; items: Array<{ key: NavKey; label: string; icon: string }> }> = [
  {
    label: "Cơ hội",
    items: [
      { key: "today", label: "Hôm nay", icon: "today" },
      { key: "inbox", label: "Hộp tin", icon: "inbox" },
      { key: "table", label: "Bảng tin", icon: "table" },
      { key: "contacts", label: "Liên hệ", icon: "contacts" },
    ],
  },
  {
    label: "Radar",
    items: [
      { key: "radars", label: "Radar", icon: "radars" },
      { key: "sources", label: "Group", icon: "sources" },
      { key: "posts", label: "Bài đã thu", icon: "posts" },
    ],
  },
  {
    label: "Cài đặt",
    items: [
      { key: "health", label: "Kết nối", icon: "health" },
      { key: "notifications", label: "Thông báo", icon: "bell" },
      { key: "settings", label: "Cài đặt", icon: "settings" },
    ],
  },
];

const SCREEN_KEYS: ScreenKey[] = ["today", "inbox", "table", "contacts", "radars", "sources", "posts", "settings", "health"];
const IS_MAC = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent);
const IN_TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Old links and saved state may still point at the retired "today" screen. */
function resolveScreen(value: string): ScreenKey | null {
  if (value === "settings/notifications") return "settings";
  return (SCREEN_KEYS as string[]).includes(value) ? (value as ScreenKey) : null;
}

export const App: React.FC = () => {
  useDialogAccessibility();
  const [navigationOpen, setNavigationOpen] = useState(false);
  const [storedScreen, setScreen] = useWorkspace<ScreenKey>("screen", resolveScreen(location.hash.slice(1)) ?? "today");
  const [settingsSection, setSettingsSection] = useState(location.hash === "#settings/notifications" ? "notifications" : "ai");
  const [settingsMount, setSettingsMount] = useState(0);
  const screen = resolveScreen(storedScreen) ?? "today";
  const activeNav: NavKey = screen === "settings" && settingsSection === "notifications" ? "notifications" : screen;
  const openNav = (key: NavKey) => {
    if (key === "notifications" || key === "settings") {
      setSettingsSection(key === "notifications" ? "notifications" : "ai");
      setSettingsMount((n) => n + 1);
      setScreen("settings");
      return;
    }
    setScreen(key);
  };
  useEffect(() => {
    const onHash = () => {
      const next = resolveScreen(location.hash.slice(1));
      if (next === "settings" && location.hash === "#settings/notifications") {
        setSettingsSection("notifications");
        setSettingsMount((n) => n + 1);
      }
      if (next) setScreen(next);
    };
    window.addEventListener("hashchange", onHash);
    onHash();
    return () => window.removeEventListener("hashchange", onHash);
  }, []);
  useEffect(() => {
    const requested = location.hash.slice(1);
    if (requested !== screen && !(screen === "settings" && requested === "settings/notifications")) location.hash = screen;
  }, [screen]);
  useEffect(() => setNavigationOpen(false), [screen]);
  const [booting, setBooting] = useState(true);
  const [bootError, setBootError] = useState<string | null>(null);

  const [settings, setSettings] = useState<Settings | null>(null);
  const [license, setLicense] = useState<LicenseStatus | null>(null);
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [templates, setTemplates] = useState<RadarTemplate[]>([]);
  const [radars, setRadars] = useState<Radar[]>([]);
  const [sources, setSources] = useState<Source[]>([]);
  const [unreadNewCount, setUnreadNewCount] = useState<number>(0);

  const [onboardingOpen, setOnboardingOpen] = useState(false);
  const [onboardingPausedForSettings, setOnboardingPausedForSettings] = useState(false);
  const [wizardState, setWizardState] = useState<{
    open: boolean;
    template: RadarTemplate | null;
    editRadar: RadarDetail | null;
    initialStep: 1 | 2 | 3 | 4;
    goal?: string;
  }>({
    open: false,
    template: null,
    editRadar: null,
    initialStep: 1,
  });

  const [refreshToken, setRefreshToken] = useState(0);
  const [toast, setToast] = useState<string | null>(null);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((cur) => (cur === msg ? null : cur));
    }, 4000);
  };

  const loadCoreData = useCallback(async () => {
    try {
      setBootError(null);
      const [st, lic, hl, tpls, rds, srcs, newLeads] = await Promise.all([
        api.settingsGet(),
        api.licenseGet(),
        api.healthGet(),
        api.templateList(),
        api.radarList(),
        api.sourceList(),
        api.leadList({ unread_only: true, include_weak:true, limit: 1 }),
      ]);
      setSettings(st);
      setLicense(lic);
      setHealth(hl);
      setTemplates(tpls);
      setRadars(rds);
      setSources(srcs);
      setUnreadNewCount(newLeads.total);
      if (!st.onboarding_completed || !st.privacy_consent_accepted) {
        setOnboardingOpen(true);
      }
      setBooting(false);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error("[DealSonar] Lỗi khởi tạo dữ liệu giao diện:", err);
      setBootError(msg);
      setBooting(false);
    }
  }, []);

  useEffect(() => {
    void loadCoreData();
  }, [loadCoreData]);

  // Subscribe to all real-time Tauri push events (`03-desktop.md §4`)
  useEffect(() => {
    const unsubs: Array<() => void> = [];
    let cancelled = false;

    const bind = async () => {
      try {
        const u1 = await onDesktopEvent("lead:new", (lead) => {
          showToast(`Tin mới [${lead.radar_name}]: ${lead.summary}`);
          setRefreshToken((n) => n + 1);
          void loadCoreData();
        });
        const u2 = await onDesktopEvent("lead:updated", () => {
          setRefreshToken((n) => n + 1);
          void loadCoreData();
        });
        const u3 = await onDesktopEvent("health:changed", (hl) => {
          setHealth(hl);
        });
        const u4 = await onDesktopEvent("crawl:finished", () => {
          void api.sourceList().then(setSources);
        });
        const u6 = await onDesktopEvent("lead:reminder", (lead)=>{showToast(`Đến hạn liên hệ: ${lead.summary}`);setRefreshToken(n=>n+1);});
        const u5 = await onDesktopEvent("job:failed", (ev) => {
          showToast(`Công việc nền lỗi (${ev.kind}): ${ev.error}`);
        });
        const draftCreated = await onDesktopEvent("radar:draft-created", () => {
          void api.radarList().then(setRadars).catch(() => void loadCoreData());
        });

        if (cancelled) {
          [u1, u2, u3, u4, u5, u6, draftCreated].forEach((fn) => fn());
        } else {
          unsubs.push(u1, u2, u3, u4, u5, u6, draftCreated);
        }
      } catch (err) {
        console.error("[DealSonar] Không thể đăng ký nhận sự kiện thời gian thực:", err);
      }
    };

    void bind();
    return () => {
      cancelled = true;
      unsubs.forEach((fn) => fn());
    };
  }, [loadCoreData]);

  if (bootError && (!settings || !license)) {
    return (
      <div style={{ padding: 32 }}>
        <h2 style={{ marginBottom: 8 }}>Không thể khởi động giao diện DealSonar</h2>
        <p className="text-muted" style={{ marginBottom: 16 }}>
          {bootError}
        </p>
        <Button
          variant="primary"
          onClick={() => {
            setBooting(true);
            void loadCoreData();
          }}
        >
          Thử lại
        </Button>
      </div>
    );
  }

  if (booting || !settings || !license) {
    return (
      <div style={{ padding: 32 }} className="text-muted">
        Đang khởi động DealSonar…
      </div>
    );
  }

  const active = radars.filter(r => r.status === "active");
  const activeRadars = active.length;
  const activeSourceIds = new Set(active.flatMap(r => r.source_ids));
  const followedGroups = sources.filter(s => s.followed && s.state === "ok" && activeSourceIds.has(s.id)).length;
  const healthAllOk = isWatching(health, activeRadars, followedGroups);
  const navCount: Partial<Record<NavKey, React.ReactNode>> = {
    inbox: unreadNewCount > 0 ? <span className="nav-count" title="Tin chưa đọc" aria-label={`${unreadNewCount} tin chưa đọc`}>{unreadNewCount}</span> : null,
    radars: activeRadars > 0 ? <span className="nav-count" aria-label={`${activeRadars} radar đang chạy`}>{activeRadars}</span> : null,
    sources: followedGroups > 0 ? <span className="nav-count" aria-label={`${followedGroups} group đang theo dõi`}>{followedGroups}</span> : null,
    health: healthAllOk ? null : <span className="nav-alert" role="img" aria-label="Có sự cố kết nối" />,
  };
  const screenTitle = NAV_GROUPS.flatMap((g) => g.items).find((i) => i.key === activeNav)?.label ?? "";
  const followedTotal = sources.filter((s) => s.followed).length;

  return (
    <div className={`app-shell ${IS_MAC && IN_TAURI ? "mac-overlay" : ""}`}>
      <aside className={`sidebar ${navigationOpen ? "navigation-open" : ""}`} aria-label="Điều hướng chính">
        <div className="sidebar-titlebar" data-tauri-drag-region>
          <span className="sidebar-brand-title" data-tauri-drag-region>DealSonar</span>
        </div>

        <nav className="sidebar-nav">
          {NAV_GROUPS.map((group) => (
            <div key={group.label} className="nav-group">
              <div className="nav-section-label">{group.label}</div>
              {group.items.map((item) => (
                <button
                  key={item.key}
                  type="button"
                  className={`nav-item ${activeNav === item.key ? "active" : ""}`}
                  aria-current={activeNav === item.key ? "page" : undefined}
                  onClick={() => openNav(item.key)}
                >
                  <AppIcon name={item.icon} />
                  <span className="nav-label">{item.label}</span>
                  {navCount[item.key]}
                </button>
              ))}
            </div>
          ))}
        </nav>

        <div className="sidebar-footer">
          <Button
            variant="primary"
            block
            onClick={() =>
              setWizardState({
                open: true,
                template: null,
                editRadar: null,
                initialStep: 1,
              })
            }
          >
            Tạo radar
          </Button>
          <Heartbeat health={health} followedGroups={followedGroups} activeRadars={activeRadars} onOpen={() => setScreen("health")} />
          <div className="sidebar-plan">
            <span>{license.plan === "pro" ? "Gói Pro" : "Gói cá nhân"}</span>
            <span className="num">{followedTotal}/{license.limits.max_followed_groups} group</span>
          </div>
        </div>
      </aside>
      {navigationOpen && <div className="sidebar-scrim" onClick={() => setNavigationOpen(false)} aria-hidden="true" />}

      <div className="main-area">
        <div className="workspace-bar" data-tauri-drag-region>
          <Button className="navigation-toggle" aria-label="Mở điều hướng" aria-expanded={navigationOpen} onClick={() => setNavigationOpen(!navigationOpen)}><AppIcon name="menu" /></Button>
          <span className="workspace-title" data-tauri-drag-region>{screenTitle}</span>
        </div>
        <GlobalHealthBanner
          health={health}
          onRetryConnect={async () => {
            await api.chromeConnect();
            const hl = await api.healthGet();
            setHealth(hl);
          }}
          onRetryAi={async()=>{await api.aiProbe();setHealth(await api.healthGet());}}
          onResumeCrawl={async () => {
            await api.chromeConnect({ resume_crawl: true });
            const hl = await api.healthGet();
            setHealth(hl);
          }}
          onDismissAbsence={async (id) => {
            setHealth(await api.absenceDismiss(id));
          }}
          onEnableAutoScan={async () => {
            const hl = await api.chromeSetAutomaticScanning(true);
            setHealth(hl);
          }}
          onOpenRadars={() => setScreen("radars")}
          onOpenHealth={() => setScreen("health")}
        />
        {onboardingPausedForSettings && !onboardingOpen && (
          <div className="health-banner info" role="status">
            <span>Bạn đang tạm dừng bước thiết lập ban đầu để cài đặt thông báo.</span>
            <Button
              size="sm"
              variant="primary"
              onClick={() => {
                setOnboardingPausedForSettings(false);
                setOnboardingOpen(true);
              }}
            >
              Quay lại tiếp tục thiết lập
            </Button>
          </div>
        )}

        <main className={`screen-scroll screen-${screen}`} aria-label={screenTitle}><div id="workspace-panel">
          {screen === "today" && (
            <TodayScreen
              radars={radars}
              health={health}
              settings={settings}
              refreshToken={refreshToken}
              onOpenInbox={() => setScreen("inbox")}
              onOpenTable={() => setScreen("table")}
              onOpenHealth={() => setScreen("health")}
              onOpenRadars={() => setScreen("radars")}
              onCreateRadar={() => setWizardState({ open: true, template: null, editRadar: null, initialStep: 1 })}
              onLeadChanged={() => void loadCoreData()}
            />
          )}

          {screen === "inbox" && (
            <InboxScreen
              radars={radars}
              templates={templates}
              health={health}
              refreshToken={refreshToken}
              onCreateRadarFromTemplate={(tpl) =>
                setWizardState({
                  open: true,
                  template: tpl,
                  editRadar: null,
                  initialStep: 1,
                })
              }
              onCreateRadarFromGoal={(goal: string) =>
                setWizardState({
                  open: true,
                  template: null,
                  goal,
                  editRadar: null,
                  initialStep: 1,
                })
              }
              onLeadChanged={() => void loadCoreData()}
            />
          )}

          {screen === "table" && (
            <LeadTableScreen
              radars={radars}
              license={license}
              refreshToken={refreshToken}
              onLeadChanged={() => void loadCoreData()}
            />
          )}

          {screen === "radars" && (
            <RadarsScreen
              radars={radars}
              license={license}
              onCreateNew={() =>
                setWizardState({
                  open: true,
                  template: null,
                  editRadar: null,
                  initialStep: 1,
                })
              }
              onEditRadar={(detail, step = 1) =>
                setWizardState({
                  open: true,
                  template: null,
                  editRadar: detail,
                  initialStep: step,
                })
              }
              onChanged={() => void loadCoreData()}
            />
          )}

          {screen === "sources" && (
            <SourcesScreen
              sources={sources}
              license={license}
              onChanged={() => void loadCoreData()}
            />
          )}

          {screen === "posts" && (
            <PostsScreen
              sources={sources}
              radars={radars}
              settings={settings}
              refreshToken={refreshToken}
              onLeadChanged={() => void loadCoreData()}
            />
          )}

          {screen === "contacts" && <ContactsScreen radars={radars} />}

          {screen === "health" && (
            <HealthScreen
              health={health}
              onRefreshHealth={async () => {
                const hl = await api.healthGet();
                setHealth(hl);
              }}
            />
          )}

          {screen === "settings" && (
            <SettingsScreen
              key={settingsMount}
              initialSection={settingsSection}
              onSectionChange={setSettingsSection}
              settings={settings}
              license={license}
              onSettingsUpdated={setSettings}
              onLicenseUpdated={setLicense}
              onReopenOnboarding={() => {
                setOnboardingPausedForSettings(false);
                setOnboardingOpen(true);
              }}
              onAllDataDeleted={() => {
                clearWorkspace();clearUndo();
                setScreen("today");
                void loadCoreData();
              }}
            />
          )}
        </div></main>
      </div>

      {/* First-Run Privacy Consent & 3-Step Onboarding Wizard */}
      {onboardingOpen && (
        <OnboardingModal
          settings={settings}
          health={health}
          onSettingsUpdated={setSettings}
          onOpenNotificationSettings={() => {
            setOnboardingOpen(false);
            setOnboardingPausedForSettings(true);
            setSettingsSection("notifications");
            setScreen("settings");
          }}
          onComplete={(openWizard, goal) => {
            setOnboardingOpen(false);
            setOnboardingPausedForSettings(false);
            if (openWizard) {
              setWizardState({
                open: true,
                template: null,
                goal,
                editRadar: null,
                initialStep: 1,
              });
            }
            void loadCoreData();
          }}
        />
      )}

      {/* 4-Step Radar Creation & Edit Wizard */}
      {wizardState.open && (
        <RadarWizard
          templates={templates}
          sources={sources}
          license={license}
          initialTemplate={wizardState.template}
          initialGoal={wizardState.goal}
          editRadar={wizardState.editRadar}
          initialStep={wizardState.initialStep}
          onClose={() =>
            setWizardState({
              open: false,
              template: null,
              editRadar: null,
              initialStep: 1,
            })
          }
          onRadarChanged={() => {
            setRefreshToken((n) => n + 1);
            void loadCoreData();
          }}
          onSaved={() => {
            setScreen("radars");
            setWizardState({
              open: false,
              template: null,
              editRadar: null,
              initialStep: 1,
            });
            setRefreshToken((n) => n + 1);
            void loadCoreData();
          }}
        />
      )}

      <UndoCenter/>
      {toast && <div role="status" className="toast-banner">{toast}</div>}
    </div>
  );
};
