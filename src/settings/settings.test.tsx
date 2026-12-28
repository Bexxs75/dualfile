import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { setupApp } from "../test-utils";
import { defaultSettings } from "../app/state";
import { accentPresetsForTheme, themes, themeVariables } from "../themes/tokens";
import { parseSettingsParams } from "../SettingsWindow";
import { currentVersion } from "../release-notes";
import type { Settings } from "../ipc/types";
import type { DualfileApi } from "../ipc/api";
import type { AutostartMode } from "../ipc/system";

afterEach(() => vi.useRealTimers());
async function setup(settings: Partial<Settings> = {}, wrap?: (api: DualfileApi) => DualfileApi) {
  vi.spyOn(navigator, "language", "get").mockReturnValue("de-DE");
  const app = await setupApp({ settings: { ...defaultSettings, lastSeenVersion: currentVersion, autostartPrompted: true, ...settings }, ...(wrap ? { wrap } : {}) });
  await app.user.keyboard("{Control>},{/Control}");
  return { ...app, dlg: within(app.dialog()), state: () => app.runtime.store.getState().settings };
}

test("new design previews follow automatic and custom accents", async () => {
  const app = await setup({ accentAutomatic: true });
  for (const theme of ["graphit", "silber", "komet", "creme", "mokka", "nebula"] as const) {
    expect(parseSettingsParams(`?theme=${theme}`).appearance.theme).toBe(theme);
    const name = theme[0]!.toUpperCase() + theme.slice(1);
    await app.user.click(app.dlg.getByRole("radio", { name }));
    const preview = app.dialog().querySelector<HTMLElement>(".settings-preview")!;
    expect(preview.dataset.fm).toBe(theme);
    const automatic = themeVariables(app.state());
    expect(automatic["--accent"]).toBe(themes[theme].accent);
    for (const key of ["--accent", "--sel", "--cur"]) {
      expect(preview.style.getPropertyValue(key)).toBe(automatic[key]);
    }
    edit(app, { accent: "#345678", accentAutomatic: false });
    expect(preview.style.getPropertyValue("--accent")).toBe("#345678");
    for (const key of ["--sel", "--cur"]) {
      expect(preview.style.getPropertyValue(key)).not.toBe(automatic[key]);
      expect(preview.style.getPropertyValue(key)).toBe(themeVariables(app.state())[key]);
    }
    edit(app, { accentAutomatic: true });
  }
});

test("search matches options/help across sections, highlights, counts and navigates out of results", async () => {
  const app = await setup();
  const search = app.dlg.getByRole("searchbox");
  await app.user.type(search, "Papier");
  expect(app.dlg.getByRole("radio", { name: "Papier" }).querySelector("mark")).toHaveTextContent("Papier");
  expect(app.dlg.getByRole("tab", { name: "Darstellung 1" })).toHaveTextContent("1");
  expect(app.dlg.getByRole("tab", { name: "Terminal 0" })).toHaveClass("dim");
  await app.user.click(app.dlg.getByRole("radio", { name: "Papier" }));
  expect(app.state().theme).toBe("papier");
  await app.user.click(app.dlg.getByRole("button", { name: "Darstellung" }));
  expect(search).toHaveValue("");
  expect(app.dlg.getByRole("tab", { name: "Darstellung geändert" })).toHaveAttribute("aria-selected", "true");
  await app.user.type(search, "Avahi");
  expect(app.dlg.getByRole("switch", { name: "Dienste im lokalen Netzwerk suchen" })).toBeInTheDocument();
  expect(app.dialog().querySelector("mark")).toHaveTextContent("Avahi");
  await app.user.clear(search);
  await app.user.type(search, "Schriftgrosse");
  expect(app.dlg.getByRole("slider", { name: "Schriftgröße" })).toBeInTheDocument();
  await app.user.clear(search);
  await app.user.type(search, "Schriftstärke");
  expect(app.dlg.getByRole("radiogroup", { name: "Schriftstärke" })).toBeInTheDocument();
  await app.user.clear(search);
  await app.user.type(search, "no-such-setting");
  expect(app.dlg.getByRole("status")).toHaveTextContent("Nichts gefunden");
});

const edit = (app: Awaited<ReturnType<typeof setup>>, patch: Partial<Settings>) => act(() => app.runtime.controller.updateSettings(s => ({ ...s, ...patch })));

test("modified values and keys share the counter, combine with search and reset individually to the start state", async () => {
  const app = await setup();
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  edit(app, { fontSize: 19, sidebarCollapsed: ["devices"], paneColorLeft: "#123456", keybindings: { copy: "Alt+C" } });
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (4)" }));
  expect(app.dialog().querySelectorAll("[data-setting]")).toHaveLength(3);
  expect(app.dlg.getByText("Kopieren", { selector: ".keys-name" })).toBeInTheDocument();
  expect(app.dlg.getByText(/4 Werte seit dem Start geändert\./)).toBeInTheDocument();
  await app.user.type(app.dlg.getByRole("searchbox"), "Alt+C");
  expect(app.dialog().querySelectorAll(".keys-row")).toHaveLength(1);
  expect(app.dialog().querySelector("mark")).toHaveTextContent("Alt+C");
  await app.user.click(app.dlg.getByRole("button", { name: /^Zurücksetzen$/ }));
  expect(app.state().keybindings?.copy).toBeUndefined();
  expect(app.dlg.getByRole("button", { name: "Geändert (3)" })).toBeInTheDocument();
  await app.user.clear(app.dlg.getByRole("searchbox"));
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Schriftgröße" }));
  expect(app.state().fontSize).toBe(defaultSettings.fontSize);
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Angezeigte Bereiche" }));
  expect(app.state().sidebarCollapsed).toEqual([]);
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Linkes Fenster" }));
  expect(app.state().paneColorLeft).toBe("");
  expect(app.dlg.getByRole("status")).toHaveTextContent("Seit dem Start wurde nichts geändert.");
});

test("values that already differ from the factory state at start are not marked; revert goes back to the start value", async () => {
  const app = await setup({ fontSize: 19, sidebarCollapsed: ["devices"], paneColorLeft: "#123456", keybindings: { copy: "Alt+C" } });
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  expect(app.dialog().querySelector(".modified-dot")).toBeNull();
  expect(app.dlg.getByText("Änderungen gelten sofort. 0 Werte seit dem Start geändert.")).toBeInTheDocument();
  edit(app, { fontSize: 14 });
  expect(app.dlg.getByRole("button", { name: "Geändert (1)" })).toBeInTheDocument();
  expect(app.dlg.getByRole("tab", { name: "Darstellung geändert" })).toBeInTheDocument();
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Schriftgröße" }));
  expect(app.state().fontSize).toBe(19);
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
});

test("the baseline survives closing and reopening the dialog", async () => {
  const app = await setup({ fontSize: 19 });
  edit(app, { fontSize: 14 });
  await app.user.keyboard("{Escape}");
  await app.user.keyboard("{Control>},{/Control}");
  expect(within(app.dialog()).getByRole("button", { name: "Geändert (1)" })).toBeInTheDocument();
});

test("autostart is compared with the start state and reverts to it", async () => {
  let disk: AutostartMode = "minimized";
  const set = vi.fn(async (mode: AutostartMode) => (disk = mode));
  const app = await setup({}, api => ({ ...api, systemStatus: async () => ({ appImage: true, startMenuExists: true, autostart: disk }), autostartSet: set }));
  await vi.waitFor(() => expect(app.runtime.store.getState().settingsBase?.autostart).toBe("minimized"));
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  expect(app.dlg.queryByRole("button", { name: "Zurücksetzen: Mit dem System starten" })).toBeNull();
  await act(async () => { await app.runtime.system.setAutostart("shown"); });
  await vi.waitFor(() => expect(app.dlg.getByRole("button", { name: "Geändert (1)" })).toBeInTheDocument());
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (1)" }));
  await app.user.click(app.dlg.getByRole("button", { name: /^Zurücksetzen: / }));
  expect(set).toHaveBeenLastCalledWith("minimized");
});

test("key rows mark, enable and reset against the keys at start (custom start key, change, factory key)", async () => {
  const app = await setup({ keybindings: { copy: "Alt+C" } });
  await app.user.click(app.dlg.getByRole("tab", { name: "Tastatur" }));
  const row = () => [...app.dialog().querySelectorAll<HTMLElement>(".keys-row")].find(r => r.querySelector(".keys-name")?.textContent === "Kopieren")!;
  const reset = () => within(row()).getByRole("button", { name: "Zurücksetzen" });
  expect(row().querySelector(".keys-caps.custom")).toBeNull();
  expect(reset()).toBeDisabled();
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  edit(app, { keybindings: { copy: "Alt+X" } });
  expect(app.dlg.getByRole("button", { name: "Geändert (1)" })).toBeInTheDocument();
  expect(row().querySelector(".keys-caps.custom")).not.toBeNull();
  await app.user.click(reset());
  expect(app.state().keybindings).toEqual({ copy: "Alt+C" });
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  expect(reset()).toBeDisabled();
  // Going back to the factory key (F5) is a change against the start state as well.
  edit(app, { keybindings: {} });
  expect(app.dlg.getByRole("button", { name: "Geändert (1)" })).toBeInTheDocument();
  expect(row().querySelector(".keys-caps.custom")).not.toBeNull();
  await app.user.click(reset());
  expect(app.state().keybindings).toEqual({ copy: "Alt+C" });
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
});

test("reverting a key to its start key asks when another command uses it now", async () => {
  const app = await setup({ keybindings: { copy: "Alt+C" } });
  await app.user.click(app.dlg.getByRole("tab", { name: "Tastatur" }));
  edit(app, { keybindings: { copy: "Alt+X", move: "Alt+C" } });
  const row = [...app.dialog().querySelectorAll<HTMLElement>(".keys-row")].find(r => r.querySelector(".keys-name")?.textContent === "Kopieren")!;
  await app.user.click(within(row).getByRole("button", { name: "Zurücksetzen" }));
  expect(app.dlg.getByRole("alert")).toHaveTextContent("Verschieben");
  expect(app.state().keybindings).toEqual({ copy: "Alt+X", move: "Alt+C" });
  await app.user.click(app.dlg.getByRole("button", { name: "Ersetzen" }));
  expect(app.state().keybindings).toEqual({ copy: "Alt+C", move: "" });
});

test("reset everything needs two clicks and expires, preserving unrelated preferences", async () => {
  const app = await setup({ fontSize: 19, keybindings: { copy: "Alt+C" }, terminalHeight: 350 });
  vi.useFakeTimers();
  fireEvent.click(app.dlg.getByRole("button", { name: "Alles auf Standard …" }));
  expect(app.state().fontSize).toBe(19);
  act(() => vi.advanceTimersByTime(3500));
  expect(app.dlg.queryByRole("button", { name: "Wirklich alles zurücksetzen?" })).toBeNull();
  fireEvent.click(app.dlg.getByRole("button", { name: "Alles auf Standard …" }));
  fireEvent.click(app.dlg.getByRole("button", { name: "Wirklich alles zurücksetzen?" }));
  expect(app.state().fontSize).toBe(defaultSettings.fontSize);
  expect(app.state().keybindings).toEqual({});
  expect(app.state().terminalHeight).toBe(350);
  // "Alles auf Standard" returns to the factory state; what differed at start now counts as changed (font size, Kopieren key).
  expect(app.dlg.getByRole("button", { name: "Geändert (2)" })).toBeInTheDocument();
});

test("Ctrl+F, Escape and roving section navigation", async () => {
  const app = await setup();
  const tab = app.dlg.getByRole("tab", { name: "Darstellung" });
  tab.focus();
  await app.user.keyboard("{Home}");
  expect(app.dlg.getByRole("tab", { name: "Allgemein" })).toHaveFocus();
  await app.user.keyboard("{ArrowDown}");
  expect(tab).toHaveFocus();
  await app.user.keyboard("{End}");
  expect(app.dlg.getByRole("tab", { name: "Info & Hilfe" })).toHaveFocus();
  await app.user.keyboard("{ArrowUp}");
  expect(app.dlg.getByRole("tab", { name: "Tastatur" })).toHaveFocus();
  await app.user.tab();
  expect(app.dlg.getByRole("tabpanel")).toHaveFocus();
  await app.user.keyboard("{Control>}f{/Control}");
  expect(app.dlg.getByRole("searchbox")).toHaveFocus();
  await app.user.keyboard("xyz{Escape}");
  expect(app.dlg.getByRole("searchbox")).toHaveValue("");
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("preview tracks real design, accent, density, font, tint and extra columns", async () => {
  const app = await setup();
  const preview = () => app.dialog().querySelector<HTMLElement>(".settings-preview")!;
  expect(preview()).toHaveAttribute("aria-hidden", "true");
  await app.user.click(app.dlg.getByRole("radio", { name: "Weiß" }));
  expect(preview()).toHaveAttribute("data-fm", "weiss");
  expect(preview().style.getPropertyValue("--panel")).toBe("#ffffff");
  const preset = accentPresetsForTheme(app.state().theme)[1]!;
  await app.user.click(app.dlg.getByRole("button", { name: preset }));
  expect(preview().style.getPropertyValue("--accent")).toBe(preset);
  await app.user.click(app.dlg.getByRole("radio", { name: "Kompakt" }));
  expect(preview().style.getPropertyValue("--rowh")).toBe("22px");
  fireEvent.change(app.dlg.getByRole("slider", { name: "Schriftgröße" }), { target: { value: "20" } });
  expect(preview().style.getPropertyValue("--fs")).toBe("20px");
  expect(preview().style.getPropertyValue("--fw")).toBe("500");
  await app.user.click(app.dlg.getByRole("radio", { name: "Fett" }));
  expect(app.state().fontWeight).toBe("bold");
  expect(preview().style.getPropertyValue("--fw")).toBe("700");
  await app.user.click(app.dlg.getByRole("tab", { name: "Dateiliste" }));
  const body = () => preview().querySelector<HTMLElement>(".list-body")!;
  const head = () => preview().querySelector<HTMLElement>(".head")!;
  expect(app.dlg.getByText("Erst eine Fensterfarbe wählen.")).toBeInTheDocument();
  expect(app.dialog().querySelectorAll(".color-box.none")).toHaveLength(2);
  fireEvent.change(app.dlg.getByLabelText("Linkes Fenster"), { target: { value: "#004080" } });
  expect(body().style.getPropertyValue("--panel")).toBe("#004080");
  expect(head().style.getPropertyValue("--panel")).toBe("");
  fireEvent.change(app.dlg.getByRole("slider", { name: "Deckung der Fensterfarbe" }), { target: { value: "80" } });
  expect(body().style.getPropertyValue("--panel")).not.toBe("#004080");
  await app.user.click(app.dlg.getByRole("checkbox", { name: "Besitzer (uid) anzeigen" }));
  expect(preview().querySelector(".list")).toHaveClass("owner-columns");
  // The actual list's container queries hide metadata by data-column.
  expect(head().querySelector('[data-column="modified"]')).toBeInTheDocument();
  expect(body().querySelectorAll('[data-column="modified"]')).toHaveLength(3);
  expect(body().querySelectorAll('[data-column="type"]')).toHaveLength(3);
  expect(body().querySelectorAll(".owner")).toHaveLength(3);
  await app.user.click(app.dlg.getByRole("switch", { name: "Dateiendung in eigener Spalte" }));
  expect(head()).toHaveClass("ext-split");
});

test("missing shell is login, accent accepts bare hex, sidebar slider is bounded and hidden state explicit", async () => {
  const app = await setup({ terminalShell: undefined });
  fireEvent.change(app.dlg.getByLabelText("Eigener Farbwert (#rrggbb)"), { target: { value: "112233" } });
  expect(app.state()).toMatchObject({ accent: "#112233", accentAutomatic: false });
  await app.user.click(app.dlg.getByRole("tab", { name: "Terminal" }));
  expect(app.dlg.getByRole("combobox", { name: "Terminal-Shell" })).toHaveValue("login");
  await app.user.click(app.dlg.getByRole("tab", { name: "Seitenleiste" }));
  const width = app.dlg.getByRole("slider", { name: "Breite der Seitenleiste" });
  expect(width).toHaveAttribute("min", "160"); expect(width).toHaveAttribute("max", "400"); expect(width).toHaveAttribute("step", "1");
  expect(app.dlg.getByText("Nichts ausgeblendet")).toBeInTheDocument();
});

test.each([["de", "https://wiki.dualfileapp.com/de/"], ["en", "https://wiki.dualfileapp.com/"], ["auto", "https://wiki.dualfileapp.com/de/"]] as const)("wiki resolves %s and info deep link", async (language, url) => {
  const app = await setup({ language });
  const openUrl = vi.spyOn(app.api, "openUrl");
  await app.user.type(app.dlg.getByRole("searchbox"), "no-such-setting");
  act(() => app.runtime.controller.openDialog({ kind: "settings", tab: "info" }));
  const name = language === "en" ? "Open manual (wiki)" : "Handbuch (Wiki) öffnen";
  await app.user.click(app.dlg.getByRole("button", { name }));
  expect(openUrl).toHaveBeenCalledWith(url);
});

test.each([["appearance", "darstellung"], ["system", "allgemein"], ["keyboard", "tastatur"], ["info", "info"], ["terminal", "terminal"]])("window query %s", (tab, expected) => {
  expect(parseSettingsParams(`?tab=${tab}`).tab).toBe(expected);
});

test("all changed control types can be reset while search remains usable", async () => {
  const app = await setup();
  edit(app, { showParentEntry: false, density: "compact", terminalShell: "bash", showPermissionsColumn: true });
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (4)" }));
  for (const label of ["Eintrag „..“ anzeigen", "Zeilenhöhe", "Terminal-Shell", "Rechte anzeigen"]) {
    await app.user.click(app.dlg.getByRole("button", { name: `Zurücksetzen: ${label}` }));
  }
  expect(app.dlg.getByRole("status")).toHaveTextContent("Seit dem Start wurde nichts geändert.");
});

test("search includes the additional-column group and highlights sidebar options and actions", async () => {
  const app = await setup();
  const search = app.dlg.getByRole("searchbox");
  await app.user.type(search, "Zusatzliche Spalten");
  expect(app.dlg.getAllByRole("checkbox")).toHaveLength(3);
  await app.user.clear(search);
  await app.user.type(search, "Verbindungen");
  expect(app.dlg.getByRole("checkbox", { name: "Verbindungen" }).closest("label")?.querySelector("mark")).toHaveTextContent("Verbindungen");
  await app.user.clear(search);
  await app.user.type(search, "Handbuch");
  expect(app.dlg.getByRole("button", { name: "Handbuch (Wiki) öffnen" }).querySelector("mark")).toHaveTextContent("Handbuch");
  await app.user.clear(search);
  await app.user.type(search, "Start");
  expect(app.dlg.getByRole("combobox", { name: "Mit dem System starten" })).toBeInTheDocument();
});

test("English search uses translated options and help", async () => {
  const app = await setup({ language: "en" });
  await app.user.type(app.dlg.getByRole("searchbox"), "Paper");
  expect(app.dlg.getByRole("radio", { name: "Paper" }).querySelector("mark")).toHaveTextContent("Paper");
  await app.user.clear(app.dlg.getByRole("searchbox"));
  await app.user.type(app.dlg.getByRole("searchbox"), "Avahi");
  expect(app.dlg.getByRole("switch")).toBeInTheDocument();
});


test("accent counts once in filter, footer and accessible tab, and resets together", async () => {
  const app = await setup();
  edit(app, { accentAutomatic: false, accent: "#123456" });
  expect(app.dlg.getByRole("tab", { name: "Darstellung geändert" })).toBeInTheDocument();
  expect(app.dialog().querySelector(".settings-footer")).toHaveTextContent("1 Werte");
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (1)" }));
  expect(app.dialog().querySelectorAll("[data-setting]")).toHaveLength(1);
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Akzentfarbe" }));
  expect(app.state()).toMatchObject({ accentAutomatic: true, accent: defaultSettings.accent });
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
});

test("segment row is named by its visible label", async () => {
  const app = await setup();
  const group = app.dlg.getByRole("radiogroup", { name: "Zeilenhöhe" });
  expect(group).toHaveAttribute("aria-labelledby", "label-density");
  expect(within(group).getByRole("radio", { name: "Normal" })).toBeInTheDocument();
});

test("dragged sidebar width is rounded and the slider preserves every pixel", async () => {
  const app = await setup();
  act(() => app.runtime.controller.setSidebarWidth(237.4));
  await app.user.click(app.dlg.getByRole("tab", { name: /Seitenleiste/ }));
  const slider = app.dlg.getByRole("slider", { name: "Breite der Seitenleiste" });
  expect(slider).toHaveValue("237");
  expect(slider).toHaveAttribute("step", "1");
  expect(app.dlg.getByText("237 px")).toBeInTheDocument();
  fireEvent.change(slider, { target: { value: "238" } });
  expect(app.state().sidebarWidth).toBe(238);
});


test("automatic accent and hidden terminal colours leave counters and tabs at defaults", async () => {
  const app = await setup();
  edit(app, { accent: "#123456", terminalBg: "#000000", terminalFg: "#ffffff" });
  expect(app.dlg.getByRole("tab", { name: "Darstellung" })).toBeInTheDocument();
  expect(app.dlg.getByRole("tab", { name: "Terminal" })).toBeInTheDocument();
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (0)" }));
  expect(app.dlg.getByRole("status")).toHaveTextContent("Seit dem Start wurde nichts geändert.");
  await app.user.click(app.dlg.getByRole("tab", { name: "Terminal 0" }));
  await app.user.click(app.dlg.getByRole("button", { name: /Eigene/ }));
  expect(app.dlg.getByRole("button", { name: "Geändert (3)" })).toBeInTheDocument();
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (3)" }));
  expect(app.dialog().querySelectorAll("[data-setting]")).toHaveLength(3);
});

test("Allgemein: remembering the settings window size offers Fragen / Immer merken / Nie merken with hint, remembered size and a reset that keeps the mode", async () => {
  const app = await setup({ settingsWindowSize: { width: 900, height: 700 } });
  await app.user.click(app.dlg.getByRole("tab", { name: "Allgemein" }));
  const row = within(app.dialog().querySelector<HTMLElement>('[data-setting="settingsWindowSizeMode"]')!);
  expect(app.dlg.getByText("Einstellungsfenster", { selector: "h3" })).toBeInTheDocument();
  expect(row.getByText("Größe des Einstellungsfensters merken")).toBeInTheDocument();
  const options = row.getAllByRole("radio");
  expect(options.map(option => option.textContent)).toEqual(["Fragen", "Immer merken", "Nie merken"]);
  expect(row.getByRole("radio", { name: "Fragen" })).toHaveAttribute("aria-checked", "true");
  expect(row.getByText(/Beim Schließen fragt Dualfile/)).toBeInTheDocument();
  expect(row.getByText("Gemerkt: 900 × 700")).toBeInTheDocument();
  await app.user.click(row.getByRole("radio", { name: "Immer merken" }));
  expect(app.state().settingsWindowSizeMode).toBe("always");
  expect(row.getByText(/ohne Rückfrage gespeichert/)).toBeInTheDocument();
  await app.user.click(row.getByRole("radio", { name: "Nie merken" }));
  expect(app.state().settingsWindowSizeMode).toBe("never");
  expect(row.getByText(/immer in der Standardgröße/)).toBeInTheDocument();
  // "Zurücksetzen" forgets only the size.
  await app.user.click(row.getByRole("button", { name: "Gemerkte Fenstergröße zurücksetzen" }));
  expect(app.state().settingsWindowSize).toEqual({ width: 0, height: 0 });
  expect(app.state().settingsWindowSizeMode).toBe("never");
  expect(row.getByText("Gemerkt: nichts (Standardgröße)")).toBeInTheDocument();
  expect(row.getByRole("button", { name: "Gemerkte Fenstergröße zurücksetzen" })).toBeDisabled();
});

test("Allgemein: the window-size row takes part in search, the Geändert filter and per-row reset", async () => {
  const app = await setup();
  await app.user.type(app.dlg.getByRole("searchbox"), "Fenstergröße");
  expect(app.dialog().querySelector('[data-setting="settingsWindowSizeMode"]')).not.toBeNull();
  await app.user.clear(app.dlg.getByRole("searchbox"));
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
  edit(app, { settingsWindowSizeMode: "always", settingsWindowSize: { width: 800, height: 600 } });
  await app.user.click(app.dlg.getByRole("button", { name: "Geändert (1)" }));
  expect(app.dialog().querySelectorAll("[data-setting]")).toHaveLength(1);
  await app.user.click(app.dlg.getByRole("button", { name: "Zurücksetzen: Größe des Einstellungsfensters merken" }));
  expect(app.state().settingsWindowSizeMode).toBe("ask");
  expect(app.state().settingsWindowSize).toEqual({ width: 0, height: 0 });
  expect(app.dlg.getByRole("button", { name: "Geändert (0)" })).toBeInTheDocument();
});

test("Alles zurücksetzen also forgets the remembered window size and returns to Fragen", async () => {
  const app = await setup({ settingsWindowSizeMode: "never", settingsWindowSize: { width: 800, height: 600 } });
  await app.user.click(app.dlg.getByRole("button", { name: /Alles auf Standard/ }));
  await app.user.click(app.dlg.getByRole("button", { name: /Wirklich alles zurücksetzen/ }));
  expect(app.state().settingsWindowSizeMode).toBe("ask");
  expect(app.state().settingsWindowSize).toEqual({ width: 0, height: 0 });
});


test("folder integration requires an explicit click and can be undone with one click", async () => {
  const set = vi.fn(async (_enabled: boolean) => {});
  let enabled = false;
  const app = await setup({}, api => ({ ...api,
    systemStatus: async () => ({ appImage: true, startMenuExists: true, autostart: "off", folderIntegration: { enabled, otherOwner: true, error: null } }),
    folderIntegrationSet: async value => { await set(value); enabled = value; },
  }));
  await app.user.click(app.dlg.getByRole("tab", { name: "Allgemein" }));
  const checkbox = app.dlg.getByRole("checkbox", { name: "Ordner aus anderen Programmen in Dualfile öffnen" });
  expect(checkbox).not.toBeChecked();
  expect(set).not.toHaveBeenCalled();
  await app.user.click(checkbox);
  await waitFor(() => expect(checkbox).toBeChecked());
  expect(set).toHaveBeenLastCalledWith(true);
  expect(app.dlg.getByText(/Ein anderer Dateimanager hält/)).toBeInTheDocument();
  await app.user.click(checkbox);
  await waitFor(() => expect(checkbox).not.toBeChecked());
  expect(set).toHaveBeenLastCalledWith(false);
});

test("Flatpak hides host folder integration", async () => {
  const app = await setup({}, api => ({ ...api, systemStatus: async () => ({ packaging: "flatpak", appImage: false, startMenuExists: false, autostart: "off" }) }));
  await app.user.click(app.dlg.getByRole("tab", { name: "Allgemein" }));
  expect(app.dlg.queryByRole("checkbox", { name: "Ordner aus anderen Programmen in Dualfile öffnen" })).not.toBeInTheDocument();
});

test.each(["de", "en"] as const)("missing ffmpeg has localized installation help (%s)", async language => {
  const app = await setupApp({ language, wrap: api => ({ ...api, thumbnailVideoAvailable: async () => false }) });
  act(() => app.runtime.controller.openDialog({ kind: "settings", tab: "dateiliste" }));
  const hint = await screen.findByText(language === "de" ? /ffmpeg nicht gefunden/ : /ffmpeg not found/);
  expect(hint).toHaveAttribute("role", "status");
  expect(hint).toHaveClass("field-error");
  expect(hint).toHaveTextContent("ffmpeg.org");
  expect(hint).toHaveTextContent("PATH");
});

test.each([true, null])("available or unknown ffmpeg does not claim it is missing (%s)", async available => {
  const app = await setupApp({ language: "en", wrap: api => ({ ...api, thumbnailVideoAvailable: async () => {
    if (available === null) throw new Error("IPC unavailable");
    return available;
  } }) });
  act(() => app.runtime.controller.openDialog({ kind: "settings", tab: "dateiliste" }));
  expect(await screen.findByText(/Video previews need ffmpeg/)).toBeInTheDocument();
  expect(screen.queryByText(/ffmpeg not found/)).toBeNull();
});

test("system check shows statuses, remembers the distro, copies commands and refreshes", async () => {
  const app = await setup();
  const info = app.dlg.getByRole("tab", { name: "Info & Hilfe" });
  await app.user.click(info);
  const table = within(await app.dlg.findByRole("table", { name: "Hilfsprogramme" }));
  expect(table.getByRole("row", { name: /Fehlt.*7-Zip/ })).toHaveTextContent("sudo pacman -S 7zip");
  expect(table.getByRole("row", { name: /Gefunden.*ffmpeg/ })).not.toHaveTextContent("sudo");
  expect(table.getByRole("row", { name: /Nicht nötig.*Avahi/ })).toBeInTheDocument();
  await app.user.selectOptions(app.dlg.getByLabelText(/Installationsbefehl für/), "deb");
  const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValueOnce().mockRejectedValueOnce(new Error());
  const rar = within(table.getByRole("row", { name: /Fehlt.*7-Zip/ }));
  await app.user.click(rar.getByRole("button", { name: "Kopieren" }));
  expect(write).toHaveBeenCalledWith("sudo apt install 7zip");
  await app.user.click(await rar.findByRole("button", { name: "Kopiert" }));
  expect(await rar.findByText("Markieren und Strg+C")).toBeInTheDocument();
  write.mockRestore();
  await app.user.click(app.dlg.getByRole("tab", { name: "Allgemein" }));
  await app.user.click(info);
  expect(await app.dlg.findByText("sudo apt install 7zip")).toBeInTheDocument();
  const report = await app.runtime.api.systemCheck();
  vi.spyOn(app.runtime.api, "systemCheck").mockResolvedValueOnce({ ...report, packaging: "appImage", bundled: true, rar: "7zz" });
  await app.user.click(app.dlg.getByRole("button", { name: "Erneut prüfen" }));
  expect(await app.dlg.findByText("Im AppImage mitgeliefert")).toBeInTheDocument();
  expect(app.dlg.queryByText("sudo apt install 7zip")).toBeNull();
  localStorage.removeItem("dualfile.systemCheck.distro");
});
