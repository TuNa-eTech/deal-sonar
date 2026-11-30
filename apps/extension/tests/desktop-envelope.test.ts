import "fake-indexeddb/auto";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createInitialStorageState, type ExtensionStorageState } from "../src/background/storage";
import type { DesktopEnvelope } from "../src/protocol";

let state: ExtensionStorageState;
let createAlarm: ReturnType<typeof vi.fn>;
let clearAlarm: ReturnType<typeof vi.fn>;
let postMessage: ReturnType<typeof vi.fn>;

beforeEach(() => {
  vi.resetModules();
  state = createInitialStorageState();
  state.connection = { connected: true, desktop_available: true };
  state.config.plan.entries = [
    {
      source_ref: { platform: "facebook", kind: "group", external_id: "12345" },
      interval_s: 900,
      priority: 0,
      max_posts_per_visit: 30,
    },
  ];
  // Prevent runSchedulerTick from spawning tabs during test
  state.config.policy.active_hours = { from: "00:00", to: "00:01" };
  state.config.policy.only_when_idle = true;

  createAlarm = vi.fn(async () => {});
  clearAlarm = vi.fn(async () => true);
  postMessage = vi.fn();

  vi.stubGlobal("chrome", {
    runtime: { id: "hkmjpcenjjebhpjicnbpmogidfcbmbjn", onMessage: { addListener: vi.fn() } },
    storage: {
      local: {
        get: async (key: string) => ({ [key]: structuredClone(state) }),
        set: async (value: Record<string, ExtensionStorageState>) => {
          state = structuredClone(Object.values(value)[0]!);
        },
      },
    },
    alarms: { create: createAlarm, clear: clearAlarm, onAlarm: { addListener: vi.fn() } },
    action: { setBadgeText: vi.fn(), setBadgeBackgroundColor: vi.fn() },
    tabs: { query: vi.fn(async () => []) },
    idle: { queryState: async () => "active" },
  });
});

afterEach(async () => {
  await new Promise((r) => setTimeout(r, 50));
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const envelope = <T extends DesktopEnvelope["type"]>(
  type: T,
  payload: Extract<DesktopEnvelope, { type: T }>["payload"],
): DesktopEnvelope =>
  ({
    v: 2,
    id: "01JCF7Z3K8AAAAAAAAAAAAAAAA",
    type,
    ts: Date.now(),
    reply_to: null,
    payload,
  }) as DesktopEnvelope;

describe("handleDesktopEnvelope crawl.set_automatic", () => {
  it("updates automatic_scanning, syncs scheduler alarm, and emits session.status", async () => {
    const { runtime } = await import("../src/background/context");
    const { handleDesktopEnvelope } = await import("../src/background/desktop-envelope");
    runtime.nativePort = { postMessage } as unknown as chrome.runtime.Port;

    await handleDesktopEnvelope(envelope("crawl.set_automatic", { enabled: true }));

    expect(state.automatic_scanning).toBe(true);
    expect(createAlarm).toHaveBeenCalledWith(
      "dealsonar:scheduler",
      expect.objectContaining({ when: expect.any(Number) }),
    );
    expect(postMessage).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "session.status",
        payload: expect.objectContaining({
          platform: "facebook",
          state: "ok",
          runtime: expect.objectContaining({
            automatic_scanning: true,
          }),
        }),
      }),
    );

    postMessage.mockClear();
    clearAlarm.mockClear();

    await handleDesktopEnvelope(envelope("crawl.set_automatic", { enabled: false }));

    expect(state.automatic_scanning).toBe(false);
    expect(clearAlarm).toHaveBeenCalledWith("dealsonar:scheduler");
    expect(postMessage).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "session.status",
        payload: expect.objectContaining({
          platform: "facebook",
          state: "ok",
          runtime: expect.objectContaining({
            automatic_scanning: false,
            next_crawl_at: null,
          }),
        }),
      }),
    );
  });
});
