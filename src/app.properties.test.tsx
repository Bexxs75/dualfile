import { act, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { newSshProfile } from "./components/dialogs/ConnectionProfileForm";
import { joinPath } from "./state/paths";
import { CoreError } from "./ipc/api";
import { DOCS, setupApp } from "./test-utils";

const path = `${DOCS}/notizen.txt`;
const check = "Art am Inhalt prüfen";

async function openFile(app: Awaited<ReturnType<typeof setupApp>>) {
  await app.user.click(app.row(0, "notizen.txt"));
  act(() => app.runtime.controller.openProperties());
  return within(app.dialog());
}

test("properties read just the requested file on click and flag a mismatched signature", async () => {
  const app = await setupApp({ left: DOCS, heads: { [path]: "89504e470d0a1a0a" } });
  const read = vi.spyOn(app.api, "checkFileContent");
  const dialog = await openFile(app);
  expect(dialog.getByText("Dokumente")).toBeVisible();
  expect(dialog.queryByText("Art am Inhalt")).toBeNull();
  expect(read).not.toHaveBeenCalled();
  await app.user.click(dialog.getByText(check));
  expect(read).toHaveBeenCalledExactlyOnceWith(path, expect.any(Number));
  expect(dialog.getByRole("status")).toHaveTextContent(/Bilder.*weicht/);
});

test("folders, broken links and multiple selections have no check button", async () => {
  const app = await setupApp({ left: DOCS });
  await app.user.click(app.row(0, "notizen.txt"));
  await app.user.keyboard("{Control>}");
  await app.user.click(app.row(0, "rechnung-oktober.pdf"));
  await app.user.keyboard("{/Control}");
  expect(app.selected(0)).toHaveLength(2);
  act(() => app.runtime.controller.openProperties());
  expect(within(app.dialog()).queryByText(check)).toBeNull();
  for (const kind of ["dir", "symlink"] as const) {
    act(() => app.runtime.controller.openDialog({ kind: "properties", path, entry: {
      kind, name: "test", size: 0, modified: null, mode: null, hidden: false,
      linkTarget: null, brokenLink: kind === "symlink", error: null,
    } }));
    expect(within(app.dialog()).queryByText(check)).toBeNull();
  }
});

test("read failures allow retry and an empty header never confirms the extension", async () => {
  const app = await setupApp({ left: DOCS, heads: { [path]: "" } });
  vi.spyOn(app.api, "checkFileContent").mockRejectedValueOnce(new CoreError("denied", "permission"))
    .mockRejectedValueOnce(new CoreError("timeout", "timeout"));
  const dialog = await openFile(app);
  for (const message of ["Zugriff verweigert", "Zeitlimit", "Nicht erkannt"]) {
    await app.user.click(dialog.getByText(check));
    expect(dialog.getByRole("status")).toHaveTextContent(message);
  }
});

test("cancel and close stop the pending check and discard late results", async () => {
  const app = await setupApp({ left: DOCS });
  let finish!: () => void;
  const read = vi.spyOn(app.api, "checkFileContent").mockImplementation(() =>
    new Promise(resolve => { finish = () => resolve("image"); }));
  const cancel = vi.spyOn(app.api, "cancelFileContent");
  const dialog = await openFile(app);
  await app.user.click(dialog.getByText(check));
  await app.user.click(dialog.getByText("Abbrechen"));
  expect(cancel).toHaveBeenCalledWith(read.mock.calls[0]![1]);
  await act(async () => finish());
  expect(dialog.queryByText("Art am Inhalt")).toBeNull();
  await app.user.click(dialog.getByText(check));
  await app.user.keyboard("{Escape}");
  expect(cancel).toHaveBeenCalledWith(read.mock.calls[1]![1]);
  await act(async () => finish());
});

test("remote properties check only the named server file, even when batch detection is disabled", async () => {
  const heads: Record<string, string> = {};
  const app = await setupApp({ heads, language: "en" });
  const profile = await app.api.connectionSave(newSshProfile("nas"));
  const connection = await app.api.connectionConnect(profile.profile.id);
  if (connection.state !== "connected") throw Error(connection.state);
  const remote = joinPath(connection.root, "readme.md");
  heads[remote] = "89504e470d0a1a0a";
  const read = vi.spyOn(app.api, "checkFileContent");
  await act(() => app.runtime.controller.navigateTo(0, connection.root));
  await app.user.click(app.row(0, "readme.md"));
  act(() => app.runtime.controller.openProperties());
  const dialog = within(app.dialog());
  expect(read).not.toHaveBeenCalled();
  await app.user.click(dialog.getByText("Check kind by content"));
  expect(read).toHaveBeenCalledExactlyOnceWith(remote, expect.any(Number));
  expect(dialog.getByRole("status")).toHaveTextContent(/Images.*differs/);
});
