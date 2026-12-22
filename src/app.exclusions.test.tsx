import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { ExclusionRule, GlobIssue } from "./ipc/types";
import { HOME, setupApp } from "./test-utils";

const rule = (id: string, pattern: string, enabled = true): ExclusionRule =>
  ({ id, enabled, scope: "everywhere", kind: { glob: { pattern, target: "both", ignoreCase: false } }, note: "" });

test("exclusion section manages preset and place-scoped rules in one list", async () => {
  const app = await setupApp();
  await act(() => app.runtime.controller.openSettings("ausschluss"));
  const dialog = within(screen.getByRole("dialog", { name: "Einstellungen" }));
  const tabs = dialog.getAllByRole("tab");
  const exclusion = tabs.findIndex(tab => tab.textContent === "Ausschlussregeln");
  expect(tabs[exclusion - 1]).toHaveTextContent("Kopieren");
  expect(tabs[exclusion + 1]).toHaveTextContent("Werkzeuge");
  const preset = within(dialog.getByRole("checkbox", { name: "Regel aktivieren: .git" }).closest("li")!);
  expect(preset.getByText("Voreinstellung")).toBeVisible();
  expect(preset.queryByRole("button", { name: "Löschen" })).toBeNull();
  await app.user.click(preset.getByRole("checkbox"));
  expect(app.runtime.store.getState().settings.exclusions.builtin).toEqual([{ id: "builtin.git", enabled: false, scope: "everywhere" }]);
  await app.user.click(preset.getByRole("button", { name: "Zurücksetzen" }));
  await app.user.click(dialog.getByRole("radio", { name: "Nur dieser Ort" }));
  await app.user.click(dialog.getByRole("button", { name: "Ordner des aktiven Fensters" }));
  expect(dialog.getByText("Gilt auch hier (überall)")).toBeVisible();
  expect(within(dialog.getByRole("checkbox", { name: "Regel aktivieren: .git" }).closest("li")!).queryByRole("button", { name: "Bearbeiten" })).toBeNull();
  await app.user.click(dialog.getByRole("button", { name: "Regel hinzufügen" }));
  const pattern = dialog.getByLabelText("Muster");
  expect(app.runtime.store.getState().settings.exclusions.rules[0]?.enabled).toBe(false);
  await act(() => app.runtime.controller.flushExclusions());
  expect(await app.base.exclusionStatus([HOME])).toMatchObject({ rulesInvalid: 0 });
  fireEvent.change(pattern, { target: { value: "*.tmp" } });
  await waitFor(() => expect(app.runtime.store.getState().settings.exclusions.rules[0]?.enabled).toBe(true));
  await act(() => app.runtime.controller.flushExclusions());
  expect((await app.base.loadSettings()).settings.exclusions.rules[0]).toMatchObject({
    scope: { place: HOME }, kind: { glob: { pattern: "*.tmp" } },
  });
  const row = within(pattern.closest("li")!);
  await app.user.click(row.getByRole("checkbox", { name: "Regel aktivieren: *.tmp" }));
  expect(app.runtime.store.getState().settings.exclusions.rules[0]?.enabled).toBe(false);
  await app.user.click(row.getByRole("button", { name: "Löschen" }));
  expect(app.runtime.store.getState().settings.exclusions.rules).toEqual([]);
});

test("exclusion pattern errors are described and stale answers are discarded", async () => {
  let late: (issue: GlobIssue | null) => void = () => {};
  const app = await setupApp({
    settings: { exclusions: { rules: [rule("editable", "*.tmp")], builtin: [], useGitignore: false } },
    wrap: api => ({
      ...api,
      checkExclusionPattern: vi.fn((pattern, kind) => pattern === "[slow"
        ? new Promise<GlobIssue | null>(resolve => { late = resolve; })
        : api.checkExclusionPattern(pattern, kind)),
    }),
  });
  await act(() => app.runtime.controller.openSettings("ausschluss"));
  const row = within(screen.getByRole("checkbox", { name: "Regel aktivieren: *.tmp" }).closest("li")!);
  await app.user.click(row.getByRole("button", { name: "Bearbeiten" }));
  const field = row.getByLabelText("Muster");
  fireEvent.change(field, { target: { value: "[slow" } });
  await waitFor(() => expect(app.runtime.controller.api.checkExclusionPattern).toHaveBeenCalledWith("[slow", "glob"));
  fireEvent.change(field, { target: { value: "[abc" } });
  const alert = await row.findByRole("alert");
  expect(field).toHaveAttribute("aria-invalid", "true");
  expect(field).toHaveAttribute("aria-describedby", alert.id);
  expect(row.getByRole("checkbox", { name: /Regel aktivieren/ })).not.toBeChecked();
  await act(() => app.runtime.controller.flushExclusions());
  await act(async () => late(null));
  expect(row.getByRole("alert")).toBeVisible();
});

test("rule limit is visible at 150 custom rules", async () => {
  const app = await setupApp({ settings: { exclusions: {
    rules: Array.from({ length: 150 }, (_, i) => rule(`rule-${i}`, `file-${i}`)), builtin: [], useGitignore: false,
  } } });
  await act(() => app.runtime.controller.openSettings("ausschluss"));
  expect(screen.getByRole("button", { name: "Regel hinzufügen" })).toBeDisabled();
  expect(screen.getByRole("alert")).toHaveTextContent("150 eigene Regeln");
});

test("tool settings link requests the native exclusion tab and saves a relayed patch", async () => {
  const open = vi.fn(async () => "opened" as const);
  let receive: (message: import("./ipc/types").SettingsWindowMessage) => void = () => {};
  const app = await setupApp({ wrap: api => ({
    ...api, settingsWindowOpen: open,
    onSettingsWindowMessage: handler => { receive = handler; return () => {}; },
  }) });
  act(() => app.runtime.controller.openTool("usage", HOME));
  await app.user.click(within(screen.getByRole("dialog", { name: "Speicherbelegung" })).getByRole("button", { name: "Regeln ansehen" }));
  expect(open).toHaveBeenCalledWith("ausschluss", "Einstellungen", expect.any(Object), null);
  const exclusions = { rules: [rule("native", "*.tmp")], builtin: [], useGitignore: true };
  await act(async () => {
    receive({ kind: "session", session: "rules", seq: 0 });
    receive({ kind: "patch", session: "rules", seq: 1, patch: { exclusions } });
  });
  await act(() => app.runtime.controller.flushExclusions());
  expect((await app.base.loadSettings()).settings.exclusions).toEqual(exclusions);
});

test("loaded invalid rule describes its collapsed checkbox without an IPC request", async () => {
  const check = vi.fn();
  const app = await setupApp({
    settings: { exclusions: { rules: [rule("broken", "[abc")], builtin: [], useGitignore: false } },
    wrap: api => ({ ...api, checkExclusionPattern: (...args) => { check(...args); return api.checkExclusionPattern(...args); } }),
  });
  await act(() => app.runtime.controller.openSettings("ausschluss"));
  const toggle = screen.getByRole("checkbox", { name: "Regel aktivieren: [abc" });
  expect(toggle).not.toBeChecked();
  const alert = within(toggle.closest("li")!).getByRole("alert");
  expect(toggle).toHaveAttribute("aria-describedby", alert.id);
  expect(screen.queryByLabelText("Muster")).toBeNull();
  expect(check).not.toHaveBeenCalled();
});

test("exclusion scope radios move focus and the tab stop with arrow keys", async () => {
  const app = await setupApp();
  await act(() => app.runtime.controller.openSettings("ausschluss"));
  const global = screen.getByRole("radio", { name: "Überall" });
  const local = screen.getByRole("radio", { name: "Nur dieser Ort" });
  expect(global).toHaveAttribute("tabindex", "0");
  expect(local).toHaveAttribute("tabindex", "-1");
  act(() => global.focus());
  await app.user.keyboard("{ArrowRight}");
  expect(local).toHaveFocus();
  expect(local).toHaveAttribute("aria-checked", "true");
  expect(local).toHaveAttribute("tabindex", "0");
  expect(global).toHaveAttribute("tabindex", "-1");
  await app.user.keyboard("{ArrowLeft}");
  expect(global).toHaveFocus();
});
