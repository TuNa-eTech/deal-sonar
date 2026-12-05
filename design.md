# DealSonar desktop design

Design system: **DealSora** (claude.ai design system artifact `4PMTe7bzoQTEeo6hwM1242`), screens from the "DealSora — UI/UX" canvas (`Vok8NMHSEwdJeA1J6kq5sK`). Modern macOS minimal.

- One signal colour: `accent` (green) only for the primary action, links, the selected item and focus. At most one accent button per screen.
- Colour is meaning: `heat` = fresh lead, `warn` = needs checking, `danger` = error or outage. Not for decoration.
- Hairlines, not shadows. `shadow-pop` only for menus, toasts, popovers; `shadow-window` for dialogs.
- Lists before charts. Rows 48–56px, body 13px, macOS type scale (26 / 17 / 15 / 13 / 12 / 11).
- Controls 28px (small 22px), radius 5 / 7 / 10 / 12, 4px spacing grid.
- System font (SF Pro on Mac, Inter fallback), SF Mono for phone numbers and numeric columns. No remote fonts.
- Light and dark themes follow the OS (`prefers-color-scheme`).
- No emoji, no exclamation marks; Vietnamese, verb first.

Implementation:

- `ui/src/styles/tokens.css` holds the DealSora palette (`--ds-*`) and maps it onto the role tokens every screen uses (`--bg-*`, `--text-*`, `--primary*`, `--border*`, `--success/warning/danger*`, `--heat*`). Use role tokens, never literal colours.
- `ui/src/styles/dealsora.css` loads last and restyles the shared classes (shell, buttons, fields, chips, tables, segmented tabs, modals) and each screen.
- Shell: translucent 232px sidebar with three groups (Cơ hội, Radar, Cài đặt), every screen one click away; macOS overlay title bar so the window buttons sit in the sidebar. Below 960px the sidebar becomes a sheet opened from the toolbar.
