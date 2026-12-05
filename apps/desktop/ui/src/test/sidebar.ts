import { screen, within } from "@testing-library/react";

/** A screen's entry in the app sidebar; its accessible name may end with a count. */
export function sidebarItem(label: string): HTMLElement {
  const nav = screen.getByRole("complementary", { name: "Điều hướng chính" });
  const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return within(nav).getByRole("button", { name: new RegExp(`^${escaped}(\\s|$)`) });
}
