# DealSonar

**DealSonar** is a 100% local-first lead discovery & CRM desktop system for Vietnamese and multilingual Facebook Groups — combining a Manifest V3 Chrome Extension, a stateless Native Messaging relay, and a Rust + Tauri v2 Desktop App with local SQLite FTS5 storage, deterministic Vietnamese rule engines, CLI-based AI extraction (`claude`, `codex`, `agy`), and instant Telegram / Webhook / OS notifications. No cloud backend is required.

---

## Architecture Overview

```text
┌───────────────────────────┐   4-byte LE JSON frames    ┌───────────────────────────┐
│     Chrome Extension      │ ◄─────── stdio ──────────► │   dealsonar-native-host   │
│  (MV3: Network + DOM +    │   com.dealsonar.host       │  (Stateless Frame Relay)  │
│   Safety Rate Limiter)    │                            └─────────────┬─────────────┘
└───────────────────────────┘                                          │
                                                           Unix Socket / Named Pipe
                                                             (0700 / Per-User ACL)
                                                                       │
┌──────────────────────────────────────────────────────────────────────▼─────────────┐
│                        DealSonar Desktop App (`dealsonar`)                         │
│  ┌──────────────────────────────────────────────────────────────────────────────┐  │
│  │ Tauri v2 Shell (`apps/desktop`): React 18 UI, System Tray, Single-Instance,  │  │
│  │ Autostart, Strict CSP, Safe Permalink Opener, 76 IPC Commands & Push Events  │  │
│  └──────────────────────────────────────┬───────────────────────────────────────┘  │
│                                         ▼                                          │
│  ┌──────────────────────────────────────────────────────────────────────────────┐  │
│  │ `dealsonar-core`: Multi-Profile IPC Server, Pipeline T0–T7, Crawl Scheduler, │  │
│  │ Streaming Preview, Shadow/Active Ruleset Lifecycle, Ed25519 Plan Limits      │  │
│  └──────┬──────────────────────┬───────────────────────┬────────────────────────┘  │
│         ▼                      ▼                       ▼                           │
│  `dealsonar-store`      `dealsonar-rules`      `dealsonar-ai-bridge`               │
│  SQLite WAL + FTS5 +    VN Text Folding,       Isolated CLI Subprocesses           │
│  SimHash + Contacts     Phones, Money, DSL     (`claude` / `codex` / `agy` / mock) │
│                                                        │                           │
│                                                        ▼                           │
│                                                `dealsonar-notify`                  │
│                                                OS Keychain, Telegram HTML Bot,     │
│                                                Signed HMAC Webhooks, CSV & XLSX    │
└────────────────────────────────────────────────────────────────────────────────────┘
```

### Repository Layout

```text
apps/
  desktop/               Tauri v2 Rust desktop shell (`dealsonar` binary + `dealsonar_desktop` lib)
    capabilities/        Minimal Tauri v2 capability permissions (`core`, `notification`, `autostart`)
    icons/               RGBA PNG, macOS `.icns`, and Windows `.ico` bundle & tray icons
    src/                 Lifecycle, Vietnamese system tray, logging, URL security, 76 IPC commands
    templates/           7 built-in Radar JSON templates (BĐS, Tuyển dụng, Dịch vụ, Xe cũ, B2B, ...)
    tests/               UI <-> Desktop contract suite & real binary-to-binary E2E suite
    ui/                  React 18 + TypeScript + Vite Vietnamese desktop interface
  extension/             Chrome Manifest V3 extension (GraphQL/Comet network tap, DOM fallback, native side panel)
crates/
  protocol/              Protocol v2 envelopes, 4-byte LE framing, Unix/NamedPipe IPC, Native Host manifest
  native-host/           `dealsonar-native-host` stdio <-> local IPC relay binary
  rules/                 Vietnamese normalization, phone/price/area/location extractors & DSL v1 engine
  store/                 SQLite (WAL + FTS5) storage, migrations, SimHash dedup, CRM leads, jobs & outbox
  ai-bridge/             Sandboxed CLI adapters (`claude`, `codex`, `agy`), PII redaction & `eval` runner
  notify/                OS Keyring secret store, Telegram Bot client, HMAC-SHA256 webhooks, CSV/XLSX export
  core/                  Central `CoreService` orchestrating T0–T7 pipeline, scheduler, licensing & health
docs/                    Complete product & technical specifications (`docs/README.md`) + golden eval suite
scripts/                 Developer helpers (`install-native-host-dev.sh`, `verify-protocol-fixtures.mjs`)
```

---

## Prerequisites & Setup

- **Rust**: Toolchain pinned via [`rust-toolchain.toml`](rust-toolchain.toml) (`1.83.0` compatible)
- **Node.js**: `>= 22`
- **pnpm**: `9.12.3` (`corepack enable`)
- **Optional AI CLI** (for live AI extraction): Claude Code (`claude`), OpenAI Codex (`codex`), or Antigravity (`agy`)

Install workspace dependencies and build the UI + Extension bundles:

```bash
pnpm install --frozen-lockfile
pnpm ui:build
pnpm ext:build
cargo build --workspace
```

---

## Running & Pairing DealSonar Locally

### 1. Start the Desktop App

```bash
# Build frontend assets and launch the Tauri v2 desktop shell
pnpm ui:build
pnpm desktop
```

For hot-reload UI development in a browser (backed by deterministic mock state) or alongside Tauri:

```bash
pnpm ui:dev
```

Startup flags supported by the `dealsonar` binary:
- `--minimized` / `--autostart`: boots silently into the system tray without opening the main window.
- `DEALSONAR_DATA_DIR=/custom/path`: overrides the OS data directory (`~/Library/Application Support/DealSonar` on macOS, `%APPDATA%\DealSonar` on Windows, `~/.local/share/dealsonar` on Linux).

### 2. Load & Pair the Chrome Extension + Native Messaging Host

1. Build the extension (`pnpm ext:build`) and open `chrome://extensions` in Google Chrome / Brave / Edge.
2. Enable **Developer mode**, click **Load unpacked**, and select `apps/extension/dist`.
3. The built extension keeps the manifest `key`, so its ID is the stable `hkmjpcenjjebhpjicnbpmogidfcbmbjn` and the Desktop app accepts it without any step (go to step 4). Only for an extension loaded with a different ID, copy the 32-character **Extension ID** shown on the card and register the Native Messaging Host manifest for it:
   ```bash
   ./scripts/install-native-host-dev.sh <YOUR_32_CHAR_EXTENSION_ID>
   ```
4. In the DealSonar Desktop App, click **Kiểm tra lại** in **Onboarding — Bước 1: Kết nối Chrome Extension** (or verify connection status in **Sức khoẻ**).
   - DealSonar preserves your paired `chrome-extension://<ID>/` origin in `com.dealsonar.host.json` and automatically refreshes the `dealsonar-native-host` binary path on future app updates (`refresh_native_host_manifest_if_paired`).

5. Click the DealSonar toolbar icon to open the **side panel** beside Facebook. After updating an unpacked install, click **Reload** on its `chrome://extensions` card first.
   - Select the current Facebook group or a group from the Desktop crawl plan, then click **Quét ngay**. Each click scans one group. Expand **Tùy chọn quét** to set **1–100 posts** (default 30), **0–5 scroll steps** (default 3), and choose **Đọc tab hiện tại** or **Quét bằng tab nền**. Preferences save automatically in this browser profile and persist across panel/browser restarts. Current-tab mode requires the selected group in the active tab and never scrolls; background mode always opens its own temporary tab, scrolls up to the chosen limit, then closes it. Scans can stop early when encountering known posts, session issues, or the execution deadline.
   - Automatic scanning is **off by default**, including the first upgrade to the side panel. Turn on **Quét tự động** to use the Desktop plan. This preference persists across browser restarts; Facebook session checks, safety pauses, and load limits apply to manual scans too.
   - The panel updates when you switch tabs and shows scan progress, the latest result, queued posts, and connection status. DealSonar Desktop must be running and connected for scanning.

### 3. Create a Radar from a Codex or Claude chat

Open DealSonar Desktop and pair at least one relevant Facebook group. At every start the app
writes, under its data folder (macOS: `~/Library/Application Support/DealSonar`):

- `agent-cli/bin/dealsonar-radar` (plus `dealsonar-radar.cmd` on Windows): the command agents run.
  It starts the bundled `dealsonar-native-host` with `--agent-cli`, with this install's data folder
  and IPC endpoint set, so it works from any shell and follows the app after an update or a move.
- `agent-cli/skills/dealsonar-radar/SKILL.md`: the steps for agents, with that command's absolute path.

Give your agent the skill once. For Claude Code:

```bash
mkdir -p ~/.claude/skills
ln -s "$HOME/Library/Application Support/DealSonar/agent-cli/skills/dealsonar-radar" ~/.claude/skills/dealsonar-radar
```

Other agents take the same folder in their own skills directory. Because it is a link, the
skill DealSonar rewrites stays current. To run the command yourself, add `agent-cli/bin` to `PATH`
or call it by its path:

```bash
dealsonar-radar help
dealsonar-radar interpret "Tìm người cần thuê căn hộ ở Tân Phú dưới 8 triệu"
dealsonar-radar sources
dealsonar-radar prepare draft.json        # or - to read stdin
dealsonar-radar preview <radar_id> --wait
```

Each command prints JSON. Exit code 1 means DealSonar refused or is not running (the reason is on stderr).
Exit code 2 means a usage error or a command only the person can do in the app, such as `enable`.

Start a new chat and ask, for example:

> Dùng DealSonar tạo Radar tìm người cần thuê căn hộ ở Tân Phú, ngân sách dưới 8 triệu/tháng.
> Tự chọn nhóm phù hợp và chạy xem thử.

The agent reads the goal with `dealsonar-radar interpret`, which applies the same interpretation as the
desktop wizard, then selects from existing, connected DealSonar groups, saves a draft with
`prepare`, waits for the real preview with `preview --wait` and reports the counts and warnings.
Both the wizard and the agent show the trade side, the excluded audience, the fields, the groups
and the assumptions made, so you can correct them. When a goal does not say which side to follow
(for example finding a vehicle versus finding cargo), the Radar stays neutral (both sides, nobody
excluded) and you are asked. A Radar stays a draft until you click **Bật radar**. Open
**Radar → Xem kết quả** in DealSonar to inspect individual posts, review notifications and click
**Bật radar**. If the selected groups have no cached posts, the preview may need the connected
Chrome extension to fetch them. The command gives group names, activity counts and preview
summaries. Individual posts stay in the DealSonar review.

---

## Scripts & Quality Gates

| Command | Description |
|---|---|
| `pnpm ui:dev` | Start Vite dev server for `apps/desktop/ui` (`http://localhost:5173`) |
| `pnpm ui:build` | Typecheck and build production UI bundle into `apps/desktop/ui/dist` |
| `pnpm ui:test` | Run Vitest unit, flow, template, and XSS/permalink security tests for UI |
| `pnpm ext:build` | Build Chrome MV3 extension into `apps/extension/dist` |
| `pnpm ext:test` | Run Vitest extractor, scheduler, budget, and protocol tests for Extension |
| `pnpm protocol:verify` | Verify cross-language Rust ↔ TypeScript Protocol v2 golden fixtures |
| `pnpm eval:bds` | Run Golden Evaluation benchmark on Vietnamese Real Estate (`bds.jsonl`) |
| `pnpm lint` | Run TypeScript typechecks (`extension` + `desktop-ui`), `cargo clippy -D warnings`, and `cargo fmt --check` |
| `pnpm test` | Run all Extension tests, Desktop UI tests, protocol fixture checks, and `cargo test --workspace` |

### GitHub Actions CI and releases

`.github/workflows/ci.yml` runs on branch pushes, pull requests, and manual dispatch.
It builds/typechecks both frontends, runs their Vitest suites and protocol fixture
checks, then runs the Rust workspace tests on Linux, Windows, macOS Apple Silicon,
and macOS Intel. Rust formatting and Clippy remain available through `pnpm lint`.

Push a version tag to run the same CI gates and build a GitHub Release:

```bash
git tag v0.3.0
git push origin v0.3.0
```

Use `vMAJOR.MINOR.PATCH` or a SemVer prerelease such as `v0.3.0-rc.1`.
Prerelease tags create a GitHub prerelease. Version components must fit Chrome's
0–65535 range and cannot all be zero. The tag sets the desktop bundle version and
the extension manifest version (`version_name` also retains any prerelease suffix).
Source package versions are not changed by the workflow.

Release downloads include:

- `DealSonar-extension-<tag>-internal-unpacked.zip`: extract and **Load unpacked** (internal trials; keeps the manifest `key`, so the extension ID is stable).
- `DealSonar-extension-<tag>-webstore.zip`: the same build without the manifest `key`, for upload to the Chrome Web Store.
- Windows x64: NSIS `.exe` installer.
- Linux x64: `.deb` and `.AppImage` (internal only, not a supported customer platform).
- macOS Intel and Apple Silicon: separate `.dmg` installers.
- `SHA256SUMS.txt`, `release-manifest.json` (channel, blockers, per-installer signing state) and one `*.provenance.json` per installer.

Each desktop installer includes `dealsonar-native-host` alongside the app binary.
The release is published only after every CI gate and platform build succeeds;
successful build jobs also retain their downloads as Actions artifacts for 7 days.
Rerunning the same tag replaces the assets and notes on its existing release.

**Internal trial vs customer release.** `scripts/release-manifest.mjs` publishes a tag as a
normal release only when the owner has confirmed the distribution decision, every committed
platform's installer is verified signed (Authenticode on Windows; Developer ID + notarization on
macOS) and the extension is published on the Chrome Web Store. Anything else becomes a
**prerelease titled "(bản thử nội bộ)"** with the blockers listed. Without publisher credentials
builds still succeed (Windows unsigned, macOS ad-hoc `signingIdentity: "-"`, which is not a
publisher identity); when credentials are configured, signing is mandatory and a failure fails the
job. Credentials, accounts and the open owner decisions are listed in
[docs/delivery/04-distribution.md](docs/delivery/04-distribution.md); customers follow
[docs/delivery/customer-install-guide.md](docs/delivery/customer-install-guide.md); real
install-and-pair runs are recorded in `docs/delivery/distribution-evidence.json`
(`pnpm dist:verify` validates the identity, scripts and ledger).

### Full Verification Checklist

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --filter @dealsonar/extension typecheck && pnpm --filter @dealsonar/extension test && pnpm --filter @dealsonar/extension build
pnpm --filter @dealsonar/desktop-ui typecheck && pnpm --filter @dealsonar/desktop-ui test && pnpm --filter @dealsonar/desktop-ui build
```

---

## Security & Privacy Highlights

- **Strict WebView Isolation**: Content Security Policy blocks all remote scripts, frames, and network origins (`connect-src ipc: http://ipc.localhost`). Post text is rendered exclusively as plain text + `<mark>` slices (`dangerouslySetInnerHTML` is banned by automated tests).
- **Safe Permalink Opener**: Both UI and Rust WebView navigation/command guards strictly allow opening only `https://www.facebook.com/`, `https://m.facebook.com/`, `https://web.facebook.com/`, and `https://t.me/<bot>` in the OS default browser.
- **Zero Plaintext Secrets**: Telegram bot tokens and HMAC webhook secrets are stored in the OS Keychain (`KeyringSecretStore`), never in SQLite or logs. Diagnostic `.zip` bundles scrub tokens, secrets, phone numbers, and post bodies before export.
- **Data Retention & Logs**: Rotating JSON logs in `<data_dir>/logs/` are automatically pruned after 7 days, and unmatched posts are purged per configurable retention (`unmatched_retention_days`).
