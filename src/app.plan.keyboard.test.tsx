import { act, fireEvent, render, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { RuntimeProvider } from "./app/context";
import { createRuntime } from "./app/runtime";
import { PlanReviewBody } from "./components/plan/PlanReviewBody";
import { PlanReviewDialog } from "./components/plan/PlanReviewDialog";
import { createMockApi } from "./ipc/mock";
import type { PlanRow } from "./state/planReview";

const row = (id: string, extra?: Partial<PlanRow>): PlanRow => ({
  id, label: id, action: "copy", kind: "file", required: false, editable: false, danger: false, blocked: null, ...extra,
});

function host(rows: readonly PlanRow[], api = createMockApi()) {
  const runtime = createRuntime(api);
  const onEdit = vi.fn();
  const onKeeper = vi.fn();
  const onRun = vi.fn();
  function Example() {
    const [current, setCurrent] = useState<string | null>(null);
    const [deselected, setDeselected] = useState(new Set<string>());
    return <RuntimeProvider runtime={runtime}>
      <PlanReviewBody rows={rows} current={current} onCurrent={setCurrent}
        deselected={deselected} onSelection={setDeselected} onEdit={onEdit} onKeeper={onKeeper} />
    </RuntimeProvider>;
  }
  const view = render(<Example />);
  const grid = within(view.container).getByRole("grid");
  const current = () => document.getElementById(grid.getAttribute("aria-activedescendant") ?? "");
  return { view, grid, current, onEdit, onKeeper, onRun, runtime };
}

test("plan_has_accessible_names_and_roles", () => {
  const { view, grid, current } = host([row("new.gif", { source: "new.gif", target: "Home/new.gif", sourcePath: "/new.gif", size: 12 })]);
  expect(grid).toHaveAttribute("aria-multiselectable", "true");
  expect(grid).toHaveAttribute("aria-rowcount", "2");
  expect(grid).toHaveAttribute("tabindex", "0");
  expect(current()).toHaveAttribute("aria-rowindex", "2");
  expect(current()).toHaveAccessibleName(/new.gif/);
  expect(within(grid).getByRole("checkbox")).toHaveAccessibleName(/new.gif/);
  expect(within(view.container).getByRole("complementary")).toHaveAccessibleName();
  expect(within(view.container).getByRole("status")).toHaveAttribute("aria-live", "polite");
  expect(within(view.container).getByRole("group").querySelectorAll("button[aria-pressed]")).toHaveLength(4);
});

test("grid navigation, visible selection, inline editing, keeper and filter arrows", () => {
  const rows = Array.from({ length: 20 }, (_, i) => row(String(i), { editable: i === 1, keeperEligible: i === 2, target: i === 1 ? "before" : undefined }));
  const { view, grid, current, onEdit, onKeeper } = host(rows);
  const press = (key: string, extra = {}) => fireEvent.keyDown(grid, { key, ...extra });
  grid.focus();
  press("ArrowDown");
  expect(current()).toHaveTextContent("before");
  press("F2");
  let edit = within(view.container).getByRole("textbox");
  fireEvent.change(edit, { target: { value: "after" } });
  fireEvent.keyDown(edit, { key: "Escape" });
  expect(onEdit).not.toHaveBeenCalled();
  press("Enter");
  edit = within(view.container).getByRole("textbox");
  fireEvent.change(edit, { target: { value: "after" } });
  fireEvent.keyDown(edit, { key: "Enter" });
  expect(onEdit).toHaveBeenCalledWith("1", "after");
  press("ArrowDown");
  press("k");
  expect(onKeeper).toHaveBeenCalledWith("2");
  press("ArrowUp");
  press("Home");
  press("PageDown");
  expect(current()).toHaveAttribute("aria-rowindex", "12");
  press("PageUp");
  expect(current()).toHaveAttribute("aria-rowindex", "2");
  press("End");
  expect(current()).toHaveAttribute("aria-rowindex", "21");

  const filters = within(within(view.container).getByRole("group")).getAllByRole("button");
  fireEvent.keyDown(filters[0]!, { key: "ArrowRight" });
  expect(filters[1]).toHaveFocus();
  expect(filters[1]).toHaveAttribute("aria-pressed", "true");
  grid.focus();
  press("Home");
  press(" ");
  expect(current()).toHaveTextContent("before");
  press("a", { ctrlKey: true, shiftKey: true });
  expect(filters[1]).toHaveFocus();
  expect(grid).toHaveAttribute("aria-rowcount", "1");
  fireEvent.keyDown(filters[1]!, { key: "ArrowLeft" });
  press("a", { ctrlKey: true });
  expect(within(grid).getAllByRole("checkbox").every(box => (box as HTMLInputElement).checked)).toBe(true);
});

test("cancel is the default and Enter in the dialog's grid never confirms", () => {
  const runtime = createRuntime(createMockApi());
  const close = vi.fn();
  const run = vi.fn();
  const view = render(<RuntimeProvider runtime={runtime}><PlanReviewDialog kind="rename"
    rows={[row("a", { action: "rename", editable: true })]} deselected={new Set()} onClose={close}
    onSelection={() => {}} onRun={run} /></RuntimeProvider>);
  const cancel = view.container.querySelector("[data-autofocus]");
  expect(cancel).toHaveFocus();
  const grid = within(view.container).getByRole("grid");
  grid.focus();
  fireEvent.keyDown(grid, { key: "Enter" });
  expect(run).not.toHaveBeenCalled();
});

test.each(["copy", "rename"] as const)("plan_handles_10000_rows_with_a_bounded_dom (%s)", action => {
  const rows = Array.from({ length: 10_000 }, (_, i) => row(`item-${i}`, { action }));
  const { grid, current, view } = host(rows);
  const count = () => grid.querySelectorAll('[role="row"]').length;
  expect(count()).toBeLessThanOrEqual(150);
  fireEvent.keyDown(grid, { key: "End" });
  expect(current()).toHaveTextContent("item-9999");
  expect(count()).toBeLessThanOrEqual(150);
  fireEvent.keyDown(grid, { key: "a", ctrlKey: true, shiftKey: true });
  const filters = within(within(view.container).getByRole("group")).getAllByRole("button");
  fireEvent.click(filters[1]!);
  expect(count()).toBe(1);
  fireEvent.click(filters[3]!);
  expect(grid).toHaveAttribute("aria-rowcount", "10001");
  expect(count()).toBeLessThanOrEqual(150);
});

test("plan_preview_is_always_visible_and_reads_only_local_thumbnails", async () => {
  const api = createMockApi();
  const get = vi.spyOn(api, "thumbnailGet").mockResolvedValue({ status: "unsupported" });
  const cancel = vi.spyOn(api, "thumbnailCancelBatch");
  const fileInfo = vi.spyOn(api, "fileInfo");
  const readBlock = vi.spyOn(api, "readBlock");
  const rows = [
    row("local.png", { sourcePath: "/local.png" }),
    row("remote.png", { sourcePath: "sftp:id!/remote.png" }),
    row("archive.png", { sourcePath: "archive:/pkg.zip!/archive.png" }),
    row("trash", { sourcePath: "trash://" }),
    row("huge.png", { sourcePath: "/huge.png", size: 10_000_000_000 }),
  ];
  const { view, grid } = host(rows, api);
  const pane = within(view.container).getByRole("complementary");
  expect(pane).toHaveTextContent("local.png");
  expect(get).not.toHaveBeenCalled();
  await waitFor(() => expect(get).toHaveBeenCalledWith(expect.any(Number), "/local.png", false));
  const batch = get.mock.calls[0]![0];
  fireEvent.keyDown(grid, { key: "ArrowDown" });
  expect(pane).toHaveTextContent("remote.png");
  expect(cancel).toHaveBeenCalledWith(batch);
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 160)); });
  fireEvent.keyDown(grid, { key: "ArrowDown" });
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 160)); });
  fireEvent.keyDown(grid, { key: "ArrowDown" });
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 160)); });
  fireEvent.keyDown(grid, { key: "ArrowDown" });
  expect(pane).toHaveTextContent("huge.png");
  await waitFor(() => expect(pane).toHaveTextContent(/Too large|Zu groß/));
  expect(get).toHaveBeenCalledTimes(1);
  expect(fileInfo).not.toHaveBeenCalled();
  expect(readBlock).not.toHaveBeenCalled();
});

test("plan_report_accounts_for_every_row", async () => {
  const { createTranslator } = await import("./i18n");
  const { jobResults } = await import("./components/plan/PlanReport");
  const reviewed = ["done", "skipped", "failed", "unstarted"].map(id =>
    row(id, { action: "rename", sourcePath: `/before/${id}`, targetPath: `/after/${id}` }));
  const outcome = jobResults(reviewed, {
    id: 1, name: "review", state: "cancelled", filesDone: 1, bytesDone: 0, bytesTotal: 0, bytesPerSecond: 0,
    queuePosition: null, etaSeconds: null, lane: null, donePaths: ["/after/done"], skipped: ["/before/skipped"],
    warnings: [{ path: "/before/skipped", message: "Rolled back" }],
    failed: [{ path: "/before/failed", message: "Cannot write" }],
  }, createTranslator("en"));
  expect(outcome).toHaveLength(reviewed.length);
  expect(outcome.map(row => row.outcome)).toEqual(["done", "skipped", "failed", "notStarted"]);
  expect(outcome[1]?.reason).toBe("Rolled back");
});

test("the plan releases thumbnail Blob URLs on row change and close", async () => {
  const api = createMockApi();
  vi.spyOn(api, "thumbnailGet").mockResolvedValue({ status: "ok", mime: "image/png", bytes: [0] });
  const create = vi.fn()
    .mockReturnValueOnce("blob:first-plan-preview")
    .mockReturnValueOnce("blob:second-plan-preview");
  const release = vi.fn();
  const BaseUrl = URL;
  vi.stubGlobal("URL", class extends BaseUrl {
    static createObjectURL = create;
    static revokeObjectURL = release;
  });
  const { view, grid } = host([
    row("first.png", { sourcePath: "/first.png" }),
    row("second.png", { sourcePath: "/second.png" }),
  ], api);
  try {
    await waitFor(() => expect(view.container.querySelector("aside img")).toHaveAttribute("src", "blob:first-plan-preview"));
    fireEvent.keyDown(grid, { key: "ArrowDown" });
    expect(release).toHaveBeenCalledWith("blob:first-plan-preview");
    await waitFor(() => expect(view.container.querySelector("aside img")).toHaveAttribute("src", "blob:second-plan-preview"));
    view.unmount();
    expect(release).toHaveBeenCalledWith("blob:second-plan-preview");
  } finally {
    view.unmount();
    vi.unstubAllGlobals();
  }
});

test("temporary thumbnail unavailability has a neutral preview message", async () => {
  const api = createMockApi();
  vi.spyOn(api, "thumbnailGet").mockResolvedValue({ status: "unavailable" });
  const { view } = host([row("local.png", { sourcePath: "/local.png" })], api);
  const pane = within(view.container).getByRole("complementary");
  await waitFor(() => expect(pane).toHaveTextContent(/Preview temporarily unavailable|Vorschau gerade nicht verfügbar/));
  expect(pane).not.toHaveTextContent(/location|\(Ort\)/);
});

test("a held Space key approves one overwrite only", () => {
  const onOverwrite = vi.fn();
  const rows = ["a", "b"].map(id => row(id, { replaceable: true, blocked: { code: "targetExists" } }));
  const view = render(<RuntimeProvider runtime={createRuntime(createMockApi())}>
    <PlanReviewBody rows={rows} current="a" onCurrent={() => {}} deselected={new Set()} onSelection={() => {}} onOverwrite={onOverwrite} />
  </RuntimeProvider>);
  const grid = within(view.container).getByRole("grid");
  grid.focus();
  fireEvent.keyDown(grid, { key: " " });
  fireEvent.keyDown(grid, { key: " ", repeat: true });
  fireEvent.keyDown(grid, { key: " ", repeat: true });
  expect(onOverwrite.mock.calls).toEqual([["a"]]);
  fireEvent.keyUp(grid, { key: " " });
  fireEvent.keyDown(grid, { key: " " });
  expect(onOverwrite).toHaveBeenCalledTimes(2);
});
