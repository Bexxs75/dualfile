import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { CoreError, type DualfileApi } from "./ipc/api";
import { createMockApi } from "./ipc/mock";
import { emptySortWhen } from "./ipc/sortMock";
import type { JobStatus, SortPlan, SortRow, SortRule } from "./ipc/types";
import { DOCS, DOWNLOADS, setupApp } from "./test-utils";

type App = Awaited<ReturnType<typeof setupApp>>;
const rule: SortRule = {
  id: "text", name: "Textdateien", enabled: true,
  when: { ...emptySortWhen(), extensions: ["txt"] }, date: "modified", target: "Text",
};

const reviewButton = () => screen.getByRole("button", { name: "Plan prüfen …" });
const reviewDialog = () => screen.getByRole("alertdialog", { name: "Einsortierplan prüfen" });
const runButton = () => within(reviewDialog()).getByRole("button", { name: /^Einsortieren: / });
const setField = (name: string, value: string) => fireEvent.change(screen.getByLabelText(name), { target: { value } });

async function open(app: App) {
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Einsortieren nach Regeln …" }));
  return screen.findByRole("dialog", { name: /Einsortieren in/ });
}

async function review(app: App) {
  await waitFor(() => expect(reviewButton()).toBeEnabled());
  await app.user.click(reviewButton());
  return screen.findByRole("alertdialog", { name: "Einsortierplan prüfen" });
}

test("sort_template_photos_by_year_month", async () => {
  const app = await setupApp({ left: DOCS });
  await open(app);
  await app.user.click(screen.getByRole("button", { name: "Vorlage: Fotos nach Jahr/Monat" }));
  expect(screen.getByText("Beispiel: 2024/03")).toBeInTheDocument();
  expect(screen.getByLabelText("Bilder")).toBeChecked();
  const saved = app.runtime.store.getState().settings.sort?.rules[0];
  expect(saved).toMatchObject({ name: "Fotos nach Jahr/Monat", date: "exif", target: "{YYYY}/{MM}", when: { kinds: ["image"] } });
  await app.user.click(screen.getByRole("button", { name: "Abbrechen" }));
  expect(app.runtime.store.getState().settings.sort?.rules[0]).toEqual(saved);
});

test("sort_dialog_edits_rules_and_saves_only_valid_lists", async () => {
  const save = vi.fn<(settings: Parameters<DualfileApi["saveSettings"]>[0]) => void>();
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, saveSettings: settings => { save(settings); return api.saveSettings(settings); },
  }) });
  await open(app);
  setField("Zielvorlage", "../escape");
  expect(screen.getByLabelText("Zielvorlage")).toHaveAttribute("aria-invalid", "true");
  expect(reviewButton()).toBeDisabled();
  setField("Zielvorlage", "Text");
  setField("Namensmuster", "folder/*");
  expect(screen.getByLabelText("Namensmuster")).toHaveAttribute("aria-invalid", "true");
  expect(reviewButton()).toBeDisabled();
  setField("Namensmuster", "");
  setField("Größe ab (Byte)", "9");
  setField("Größe bis (Byte)", "2");
  expect(screen.getByText("Ungültiger Größenbereich.")).toBeInTheDocument();
  expect(reviewButton()).toBeDisabled();
  setField("Größe bis (Byte)", "12");
  await waitFor(() => expect(save.mock.calls.some(([settings]) => settings.sort?.rules[0]?.when.sizeMax === 12)).toBe(true));
  expect(save.mock.calls.every(([settings]) => settings.sort?.rules.every(item => !item.target.includes("..") && !item.when.namePattern?.includes("/")))).toBe(true);
});

test("sort_plan_shows_rule_and_unassigned_reason", async () => {
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } } });
  await open(app);
  expect(screen.getByText("Alle Dateien in diesem Ordner (eine Ebene)")).toBeInTheDocument();
  const plan = await review(app);
  expect(within(plan).getAllByText(/Regel: Textdateien/).length).toBeGreaterThan(0);
  await app.user.click(within(plan).getByRole("button", { name: "Nicht zugeordnet" }));
  const rows = within(plan).getAllByRole("row").slice(1);
  expect(rows.length).toBeGreaterThan(0);
  for (const row of rows) {
    expect(row).toHaveTextContent("Keine Regel passt");
    expect(within(row).queryByRole("checkbox")).toBeNull();
  }
});

test("sort_run_sends_exactly_the_executable_names", async () => {
  const run = vi.fn<DualfileApi["sortRun"]>();
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [{ ...rule, when: { ...emptySortWhen(), sizeMin: 0 } }] } }, wrap: api => {
    run.mockImplementation(api.sortRun);
    return { ...api, sortRun: run };
  } });
  await open(app);
  const plan = await review(app);
  const checkboxes = within(plan).getAllByRole("checkbox");
  const expected = checkboxes.slice(1).map(checkbox => checkbox.getAttribute("aria-label")!.replace(/^Auswählen: /, ""));
  await app.user.click(checkboxes[0]!);
  const selected = within(plan).getAllByRole("row").slice(1).filter(row => within(row).queryByRole<HTMLInputElement>("checkbox")?.checked)
    .map(row => row.querySelectorAll('[role="gridcell"]')[2]!.textContent);
  expect(selected).toHaveLength(expected.length);
  await app.user.click(runButton());
  await act(() => app.scheduler.runAll());
  expect(run).toHaveBeenCalledWith(expect.any(String), selected);
  expect(within(plan).getByText(/rückgängig/i)).toBeInTheDocument();
});

test("sort_confirm_revalidates_targets_before_plan_and_before_run", async () => {
  const makePlan = vi.fn<DualfileApi["sortPlan"]>();
  const run = vi.fn<DualfileApi["sortRun"]>();
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => {
    makePlan.mockImplementation(api.sortPlan);
    return { ...api, sortPlan: makePlan, sortRun: run };
  } });
  await open(app);
  act(() => app.runtime.controller.command("selectAll"));
  await app.user.click(reviewButton());
  expect(makePlan).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).toBeNull();
  await open(app);
  await review(app);
  act(() => app.runtime.controller.command("invertSelection"));
  await app.user.click(runButton());
  expect(run).not.toHaveBeenCalled();
});

test("sort_persists_rules_before_planning_and_stops_on_save_failure", async () => {
  const app = await setupApp({ left: DOCS, options: { saveDelayMs: 60_000 }, wrap: api => ({
    ...api,
    saveSettings: async settings => {
      if (settings.sort?.rules.some(item => item.target === "Failure")) throw new Error("Save failed");
      return api.saveSettings(settings);
    },
  }) });
  await open(app);
  await app.user.click(screen.getByRole("button", { name: "Regel hinzufügen" }));
  setField("Endungen (durch Komma getrennt)", "txt");
  setField("Zielvorlage", "Failure");
  await app.user.click(reviewButton());
  expect(await within(screen.getByRole("dialog", { name: /Einsortieren in/ })).findByText(/Save failed/)).toBeInTheDocument();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  setField("Zielvorlage", "Immediate");
  const plan = await review(app);
  expect(within(plan).getAllByText(/Immediate\/notizen.txt/).length).toBeGreaterThan(0);
});

test("sort_unsupported_places_and_expired_plan", async () => {
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortRun: async () => { throw new CoreError("invalidToken", "invalidToken"); },
  }) });
  await open(app);
  await review(app);
  await app.user.click(runButton());
  expect(await screen.findByText(/Plan ist abgelaufen/)).toBeInTheDocument();
  expect(screen.getByRole("dialog", { name: /Einsortieren in/ })).toBeInTheDocument();
});

const testRow = (name: string): SortRow => ({
  name, size: 1, modified: null, targetDir: "Text", targetDirExists: true, reason: null, ruleId: rule.id, ruleName: rule.name, outcome: "move", dateText: null,
});
function dto(rows: SortRow[], total = rows.length): SortPlan {
  return {
    token: "review", source: DOCS, targetRoot: DOCS, rows, total, truncated: null, counts: { move: total, unassigned: 0, blocked: 0 },
    skipped: { folders: 0, links: 0, special: 0, hidden: 0, excluded: 0, unrepresentable: 0 }, ignoreUnverified: false, notes: [],
  };
}

test("sort_report_accounts_for_every_row", async () => {
  const rows = ["a.txt", "b.txt", "c.txt", "d.txt"].map(testRow);
  const status: Partial<JobStatus> = {
    id: 700, title: { kind: "sort", first: "Documents", more: 0 }, state: "cancelled",
    donePaths: [`${DOCS}/a.txt`], skipped: [`${DOCS}/b.txt`],
    failed: [{ path: `${DOCS}/c.txt`, message: "sortMoveFailed" }],
    warnings: [{ path: `${DOCS}/b.txt`, message: "sourceChanged" }, { path: `${DOCS}/c.txt`, message: "rollbackFailed" }, { path: DOCS, message: "undoRecorded" }],
  };
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: async () => dto(rows), sortRun: async () => 700, jobs: async () => [status as JobStatus],
  }) });
  await open(app);
  await review(app);
  await app.user.click(runButton());
  expect(await screen.findByText(/Quelle hat sich seit der Planung geändert/)).toBeInTheDocument();
  expect(screen.getByText(/Zurücksetzen fehlgeschlagen: .*Text\/c.txt/)).toBeInTheDocument();
  expect(screen.getByText(/d.txt/, { selector: "code" }).parentElement).toHaveTextContent(/nicht gestartet/i);
  expect(within(reviewDialog()).getByText(/rückgängig/i)).toBeInTheDocument();
});

test("sort_plan_handles_10000_rows_with_a_bounded_dom", async () => {
  const all = Array.from({ length: 10_000 }, (_, i) => testRow(`file-${i}.txt`));
  const page = vi.fn<DualfileApi["sortPlanPage"]>(async (_token, offset, limit) => ({ rows: all.slice(offset, offset + limit) }));
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: async () => dto(all.slice(0, 200), all.length), sortPlanPage: page,
  }) });
  await open(app);
  const plan = await review(app);
  await waitFor(() => expect(runButton()).toHaveAccessibleName("Einsortieren: 10000"));
  expect(within(plan).getAllByRole("row").length).toBeLessThanOrEqual(150);
  expect(page).toHaveBeenCalledTimes(10);
  expect(page).toHaveBeenNthCalledWith(1, "review", 200, 1_000);
  expect(page).toHaveBeenLastCalledWith("review", 9_200, 800);
});

test("sort_beyond_the_limit_executes_only_loaded_rows", async () => {
  const all = Array.from({ length: 20_001 }, (_, i) => testRow(`file-${i}.txt`));
  const run = vi.fn<DualfileApi["sortRun"]>(async () => { throw new CoreError("invalidToken", "invalidToken"); });
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: async () => dto(all.slice(0, 200), all.length),
    sortPlanPage: async (_token, offset, limit) => ({ rows: all.slice(offset, offset + limit) }), sortRun: run,
  }) });
  await open(app);
  const plan = await review(app);
  await waitFor(() => expect(runButton()).toHaveAccessibleName("Einsortieren: 20000"));
  expect(within(plan).getByText(/20000.*Zeilen/)).toBeInTheDocument();
  await app.user.click(runButton());
  const sent = run.mock.calls[0]?.[1];
  expect(sent).toHaveLength(20_000);
  expect(sent).not.toContain("file-20000.txt");
});

test.each([
  ["de", "Werkzeuge", "Einsortieren nach Regeln …", "Plan prüfen …", /Projektordner \(\.git\)/],
  ["en", "Tools", "Sort by rules …", "Review plan …", /project folder \(\.git\)/],
] as const)("sort_project_marker_is_localized_in_%s", async (language, tools, sort, next, message) => {
  const app = await setupApp({ left: DOCS, language, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: async () => { throw new CoreError("projectFolder", "projectFolder", "exclude.builtin.git.label"); },
  }) });
  await app.user.click(screen.getByRole("button", { name: tools }));
  await app.user.click(screen.getByRole("menuitem", { name: sort }));
  await app.user.click(screen.getByRole("button", { name: next }));
  expect(await screen.findByText(message)).toBeInTheDocument();
});

test("sort_preview_is_always_visible_and_reads_only_local_thumbnails", async () => {
  const thumbnail = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unsupported" }));
  const readBlock = vi.fn<DualfileApi["readBlock"]>();
  const fileInfo = vi.fn<DualfileApi["fileInfo"]>();
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, thumbnailGet: thumbnail, readBlock, fileInfo,
    sortPlan: async () => dto([testRow("a.jpg"), { ...testRow("b.jpg"), previewAllowed: false }]),
  }) });
  await open(app);
  const plan = await review(app);
  expect(within(plan).getByRole("complementary", { name: "Vorschau" })).toBeInTheDocument();
  await waitFor(() => expect(thumbnail).toHaveBeenCalledWith(expect.any(Number), `${DOCS}/a.jpg`, false));
  const grid = within(plan).getByRole("grid");
  act(() => grid.focus());
  await app.user.keyboard("{ArrowDown}");
  expect(within(plan).getByText("b.jpg", { selector: "p" })).toBeInTheDocument();
  expect(thumbnail.mock.calls.every(([, path, allow]) => path === `${DOCS}/a.jpg` && allow === false)).toBe(true);
  expect(readBlock).not.toHaveBeenCalled();
  expect(fileInfo).not.toHaveBeenCalled();
});

test("sort_rechecks_the_other_pane_after_the_plan_response", async () => {
  let complete!: (plan: SortPlan) => void;
  const makePlan = vi.fn<DualfileApi["sortPlan"]>(() => new Promise(resolve => { complete = resolve; }));
  const run = vi.fn<DualfileApi["sortRun"]>();
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: makePlan, sortRun: run,
  }) });
  await open(app);
  await app.user.click(screen.getByRole("button", { name: "Ordner im anderen Fenster" }));
  await app.user.click(reviewButton());
  await waitFor(() => expect(makePlan).toHaveBeenCalledWith(DOCS, DOWNLOADS, null));
  await act(async () => { await app.runtime.controller.navigateTo(1, DOCS); });
  await act(() => complete({ ...dto([testRow("a.txt")]), targetRoot: DOWNLOADS }));
  await app.user.click(runButton());
  expect(run).not.toHaveBeenCalled();
  expect(screen.queryByRole("alertdialog", { name: "Einsortierplan prüfen" })).toBeNull();
});

test("cross-drive review shows free space and distinguishes retained copies", async () => {
  const rows = ["a.txt", "b.txt"].map(name => ({ ...testRow(name), crossDrive: true }));
  const status: Partial<JobStatus> = {
    id: 701, title: { kind: "sort", first: "Documents", more: 0 }, state: "done",
    donePaths: [`${DOCS}/a.txt`], skipped: [`${DOCS}/b.txt`], failed: [],
    warnings: [{ path: `${DOCS}/b.txt`, message: "sourceRetained" }],
  };
  const app = await setupApp({ left: DOCS, settings: { sort: { rules: [rule] } }, wrap: api => ({
    ...api, sortPlan: async () => ({ ...dto(rows), freeBytes: 2 ** 30 }),
    sortRun: async () => 701, jobs: async () => [status as JobStatus],
  }) });
  await open(app);
  const plan = await review(app);
  expect(plan).toHaveTextContent(/Am Ziel frei/);
  expect(plan).toHaveTextContent(/Kopieren \+ Löschen/);
  await app.user.click(runButton());
  expect(await within(plan).findByText(/Quelle konnte nicht entfernt werden/)).toBeInTheDocument();
  expect(plan).toHaveTextContent(/Verschoben/);
});

test("a temporary file that may be foreign is named after discarding", async () => {
  const app = await setupApp({ wrap: api => ({
    ...api, discardInterruptedMove: async () => "/b/.dualfile-part-123",
    loadSettings: async () => ({ ...await api.loadSettings(), interruptedMoves: [
      { id: "123", source: "/a/one", target: "/b/one", temporary: "/b/.dualfile-part-123", both: false }] }),
  }) });
  await app.user.click(await screen.findByText("Eintrag verwerfen …"));
  await app.user.click(screen.getByText("Eintrag verwerfen"));
  expect(await screen.findByText(/Eintrag verworfen. .*dualfile-part-123 bleibt/)).toBeInTheDocument();
  expect(screen.queryByText(/Unterbrochene Verschiebung/)).toBeNull();
});

test("startup keeps an interrupted move until discard is confirmed", async () => {
  const mock = createMockApi({ interruptedMoves: [
    { id: "123", source: "/a/one", target: "/b/one", temporary: "/b/.dualfile-part-123", both: false },
  ] });
  const app = await setupApp({ wrap: api => ({
    ...api, discardInterruptedMove: mock.discardInterruptedMove,
    loadSettings: async () => ({ ...await api.loadSettings(), interruptedMoves: (await mock.loadSettings()).interruptedMoves }),
  }) });
  expect(await screen.findByText(/Unterbrochene Verschiebung/)).toHaveTextContent("/b/.dualfile-part-123");
  await app.user.click(screen.getByText("Eintrag verwerfen …"));
  expect((await mock.loadSettings()).interruptedMoves).toHaveLength(1);
  await app.user.click(screen.getByText("Eintrag verwerfen"));
  expect((await mock.loadSettings()).interruptedMoves).toBeUndefined();
  expect(screen.queryByText(/Unterbrochene Verschiebung/)).toBeNull();
});
