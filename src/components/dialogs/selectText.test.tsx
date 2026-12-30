import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { ReactNode } from "react";
import { RuntimeProvider } from "../../app/context";
import { createRuntime, type AppRuntime } from "../../app/runtime";
import { createMockApi } from "../../ipc/mock";
import type { Entry } from "../../ipc/types";
import type { SystemState } from "../../app/system";
import { currentVersion } from "../../release-notes";
import { deleteDialogModel } from "../../state/operations";
import { WhatsNewDialog } from "./WhatsNewDialog";
import { ArchiveErrorDialog } from "./ArchiveErrorDialog";
import { ConflictDialog } from "./ConflictDialog";
import { JobDialogs } from "./JobDialogs";
import { SettingsDialog } from "./SettingsDialog";
import { SystemUpdates } from "./SystemDialogs";
import { AppImageRelocation } from "./AppImageRelocation";
import { ThumbCacheDialog } from "./ThumbCacheDialog";
import { PlaceConfirmDialog, PlacePropertiesDialog } from "./PlaceDialogs";
import { DeleteDialog } from "./DeleteDialog";
import { TrashPurgeDialog } from "./TrashPurgeDialog";
import { Confirmation } from "./SpaceDialogs";
import { ConnectionsDialog } from "./ConnectionsDialog";
import { newSshProfile } from "./ConnectionProfileForm";
import { SshPromptDialogs } from "./SshPromptDialog";

const runtimes: AppRuntime[] = [];
afterEach(() => {
  cleanup();
  runtimes.splice(0).forEach(rt => rt.controller.dispose());
  window.getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
});
function setup() {
  const api = createMockApi();
  const rt = createRuntime(api);
  runtimes.push(rt);
  rt.store.dispatch({ type: "settings", update: s => ({ ...s, language: "en" }) });
  const show = (node: ReactNode) => render(<RuntimeProvider runtime={rt}><p>Outside dialog sentinel</p>{node}</RuntimeProvider>);
  return { api, rt, show };
}
function assertSelection(dialog: HTMLElement, region = dialog.querySelector<HTMLElement>(".body > div")!, button?: HTMLElement) {
  const initial = button ?? dialog.querySelector<HTMLElement>("[data-autofocus]") ?? dialog.querySelector<HTMLElement>("button")!;
  expect(initial).toHaveFocus();
  expect(region).toBeTruthy();
  expect(region.textContent?.length).toBeGreaterThan(0);
  for (const modifier of ["ctrlKey", "metaKey"]) {
    window.getSelection()?.removeAllRanges();
    expect(fireEvent.keyDown(initial, { key: "a", [modifier]: true })).toBe(false);
    const selection = window.getSelection()!;
    expect(selection.getRangeAt(0).commonAncestorContainer).toBe(region);
    expect(selection.toString()).toBe(region.textContent);
    expect(selection.toString()).not.toContain("Outside dialog sentinel");
    expect(initial).toHaveFocus();
  }
  expect(fireEvent.keyDown(initial, { key: "a" })).toBe(true);
}
// The modal focuses its button in an effect, which may run after findByRole resolved.
async function focusedDialog() {
  const dialog = await screen.findByRole("dialog");
  await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
  return dialog;
}
const entry: Entry = { name: "file.txt", kind: "file", size: 12, modified: null, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null };
const cases: [string, () => ReactNode][] = [
  ["release notes", () => <WhatsNewDialog versions={[currentVersion]} />],
  ["archive error", () => <ArchiveErrorDialog path="/bad.zip" message="Archive unreadable" external />],
  ["conflict", () => <ConflictDialog conflict={{ jobId: 1, sourcePath: "/a/file.txt", destinationPath: "/b/file.txt", source: entry, destination: entry }} />],
  ["thumbnail cache confirmation", () => <ThumbCacheDialog busy={false} />],
  ["place confirmation", () => <PlaceConfirmDialog dialog={{ kind: "placeConfirm", action: "emptyTrash", key: "trash", busy: false }} />],
  ["place properties", () => <PlacePropertiesDialog placeKey="xdg:home" />],
  ["delete confirmation", () => <DeleteDialog reason="permanent" model={deleteDialogModel({ token: "token", files: 1, dirs: 0, links: 0, bytes: 12, firstNames: ["file.txt"], incomplete: false })} />],
  ["trash purge", () => <TrashPurgeDialog names={["file.txt"]} />],
  ["space confirmation", () => <Confirmation count={1} size={12} names={["file.txt"]} confirm={() => {}} cancel={() => {}} />],
];
test.each(cases)("%s: select-all from default button stays in dialog text", async (_name, node) => {
  const { show } = setup();
  show(node());
  assertSelection(screen.queryByRole("alertdialog") ?? screen.getByRole("dialog"));
});
test.each(["close", "item error"])("%s: job dialog selection stays in text", kind => {
  const { rt, show } = setup();
  rt.store.dispatch(kind === "close" ? { type: "closeRequested", count: 2 } : { type: "itemErrorAdd", error: { jobId: 1, name: "file.txt", kind: "io", message: "IO failed" } });
  show(<JobDialogs />);
  assertSelection(screen.queryByRole("alertdialog") ?? screen.getByRole("dialog"));
});
test("Info/About: default settings button selects only the info page", async () => {
  const { rt, show } = setup();
  rt.controller.openDialog({ kind: "settings", tab: "info" });
  show(<SettingsDialog />);
  await act(async () => {});
  const dialog = screen.getByRole("dialog");
  assertSelection(dialog, screen.getByRole("tabpanel"));
  // Info actions keep their own keyboard handling, including events from child spans.
  for (const button of within(screen.getByRole("tabpanel")).getAllByRole("button")) {
    button.focus();
    for (const modifier of ["ctrlKey", "metaKey"]) {
      window.getSelection()?.removeAllRanges();
      expect(fireEvent.keyDown(button.querySelector("span") ?? button, { key: "a", [modifier]: true })).toBe(true);
      expect(window.getSelection()?.rangeCount).toBe(0);
      expect(button).toHaveFocus();
    }
  }
  // The search field remains native even on the info page.
  const input = screen.getByRole("searchbox");
  input.focus();
  expect(fireEvent.keyDown(input, { key: "a", ctrlKey: true })).toBe(true);
  // Nested release notes must not let the parent select the whole info page.
  fireEvent.click(within(dialog).getByRole("button", { name: "What’s new" }));
  const nested = screen.getAllByRole("dialog").at(-1)!;
  assertSelection(nested);
});
test("AppImage relocation: default move button selects only the explanation", async () => {
  const { api, show } = setup();
  vi.spyOn(api, "appimageRelocationStatus").mockResolvedValue({ needed: true, source: "/Downloads/app", target: "/Applications/app" });
  show(<AppImageRelocation hidden={false} onActiveChange={() => {}} />);
  assertSelection(await focusedDialog());
});
test.each(["start menu", "autostart", "update notes", "update progress"])("%s: select-all stays in the system dialog", async kind => {
  const { api, rt, show } = setup();
  const state: SystemState = { ...rt.system.getSnapshot(), status: await api.systemStatus(), prompt: kind === "start menu", autostartPrompt: kind === "autostart", update: { version: "99.0.0", notes: "Update details" }, installing: kind === "update progress", progress: { phase: "download", downloaded: 10, total: 100 } };
  vi.spyOn(rt.system, "getSnapshot").mockReturnValue(state);
  show(<SystemUpdates />);
  if (kind === "update notes") fireEvent.click(screen.getByRole("button", { name: "Changes" }));
  assertSelection(await focusedDialog());
});
test("OpenSSH host-key prompt: selection stays in prompt text", () => {
  const { api, show } = setup();
  show(<SshPromptDialogs api={api} />);
  act(() => { void api.requestSshPrompt("Are you sure you want to continue connecting SHA256:abc"); });
  assertSelection(screen.getByRole("dialog"));
});
test.each(["delete", "trust"])("connection %s: selection stays in confirmation text", async kind => {
  const { api, rt, show } = setup();
  const profile = { ...newSshProfile("nas"), id: "", name: "NAS", transport: "openssh" as const };
  await api.connectionSave(profile);
  await rt.controller.refreshConnections();
  vi.spyOn(api, "connectionConnect").mockResolvedValue({ state: "needsTrust", fingerprint: "SHA256:abc", keyType: "ssh-ed25519", kind: "newHostKey", changed: false });
  show(<ConnectionsDialog api={api} onClose={() => {}} />);
  fireEvent.click(await screen.findByRole("button", { name: kind === "delete" ? "Delete" : "Connect" }));
  await waitFor(() => expect(screen.getByRole("dialog")).toHaveTextContent(kind === "delete" ? "NAS" : "SHA256:abc"));
  // These subviews reuse the modal and have no autofocus marker; focus their existing close button.
  const dialog = screen.getByRole("dialog");
  const close = within(dialog).getByRole("button", { name: "Close" });
  close.focus();
  assertSelection(dialog, undefined, close);
});
