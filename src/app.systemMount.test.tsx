import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { setupApp } from "./test-utils";
import type { DualfileApi } from "./ipc/api";

const runtime = "/run/user/1000/";
const source = runtime + "gvfs/sftp:host=nas,user=demo/dokumente";

function wrap(api: DualfileApi) {
  const list = api.list.bind(api);
  api.list = async path => path.startsWith(runtime) ? { path, entries: [] } : list(path);
  return api;
}

test("conversion creates a copy and opens the same folder only in the invoking pane", async () => {
  const app = await setupApp({ right: source, wrap });
  const original = app.runtime.store.getState().listings[0].path;
  const secret = vi.spyOn(app.api, "secretSet");
  const unmount = vi.spyOn(app.api, "systemMountUnmount");
  await app.user.click(within(app.pane(1)).getByText("Umwandeln …"));
  expect(app.dialog()).toHaveAccessibleName("Netzwerkort umwandeln");
  expect(within(app.dialog()).getByText("/dokumente")).toBeVisible();
  await app.user.type(screen.getByLabelText("Name"), " 2");
  await app.user.click(screen.getByText("Verbindung anlegen"));
  await screen.findByText("Verbindung „nas 2“ angelegt. Dieses Fenster nutzt sie jetzt.");
  expect(app.runtime.store.getState().listings[1].path).toMatch(/^sftp:[^!]+!\/dokumente$/);
  expect(app.runtime.store.getState().listings[0].path).toBe(original);
  expect(await app.api.connectionsList()).toMatchObject([{ profile: { name: "nas 2", user: "demo", host: "nas", protocol: "sftp", saveSecret: false, startFolder: "/dokumente" }, secretSet: false }]);
  expect(secret).not.toHaveBeenCalled();
  expect(unmount).not.toHaveBeenCalled();
  expect(screen.queryByText("Umwandeln …")).toBeNull();
  await act(async () => { await app.runtime.controller.goBack(1); });
  expect(app.runtime.store.getState().listings[1].path).toBe(source);
});

test("Don't ask again hides the banner for all mounts and persists the setting", async () => {
  const app = await setupApp({ left: source, right: runtime + "kio-fuse-X/smb/user@nas/team", wrap });
  expect(screen.getAllByText("Umwandeln …")).toHaveLength(2);
  await app.user.click(within(app.pane(0)).getByText("Nicht mehr fragen"));
  expect(screen.queryByText("Umwandeln …")).toBeNull();
  await waitFor(async () => expect((await app.api.loadSettings()).settings.showMountBanner).toBe(false));
});

test("the saved setting suppresses the banner until re-enabled in File list", async () => {
  const app = await setupApp({ left: source, settings: { showMountBanner: false }, wrap });
  expect(screen.queryByText("Umwandeln …")).toBeNull();
  await app.user.click(screen.getByRole("button", { name: /Einstellungen/ }));
  await app.user.click(screen.getByRole("tab", { name: "Dateiliste" }));
  const toggle = screen.getByRole("switch", { name: "Hinweis zum Umwandeln von Netzwerkorten anzeigen" });
  expect(toggle).not.toBeChecked();
  await app.user.click(toggle);
  expect(within(app.pane(0)).getByText("Umwandeln …")).toBeVisible();
});

test("exotic mounts stay untouched and plaintext requires explicit consent", async () => {
  const app = await setupApp({ left: runtime + "gvfs/mtp:host=phone", right: runtime + "gvfs/ftp:host=demo-ftp/pub", language: "en", wrap });
  expect(within(app.pane(0)).queryByText("Convert …")).toBeNull();
  await app.user.click(screen.getByText("Convert …"));
  const create = screen.getByText("Create connection");
  expect(create).toBeDisabled();
  await app.user.click(within(app.dialog()).getByRole("checkbox"));
  expect(create).toBeEnabled();
  await app.user.click(create);
  await waitFor(() => expect(document.querySelector('input[type="password"]')).toBeInTheDocument());
  expect(await app.api.connectionsList()).toMatchObject([{ profile: { allowPlaintext: true, saveSecret: false } }]);
  expect(screen.queryByText(/This pane is using it now/)).toBeNull();
});

test("SMB without a user requires a choice and keeps the share separate from the folder", async () => {
  const app = await setupApp({ left: runtime + "kio-fuse-X/smb/demo-smb/team/dokumente", wrap });
  await app.user.click(screen.getByText("Umwandeln …"));
  const create = screen.getByText("Verbindung anlegen");
  expect(create).toBeDisabled();
  await app.user.click(screen.getByLabelText("Als Gast anmelden"));
  await app.user.click(create);
  await waitFor(() => expect(app.runtime.store.getState().listings[0].path).toMatch(/^smb:[^!]+!\/dokumente$/));
  expect(await app.api.connectionsList()).toMatchObject([{ profile: { guest: true, share: "team", startFolder: "/dokumente" } }]);
});

test("cancel and a duplicate name leave the original profile and pane intact", async () => {
  const app = await setupApp({ left: source, wrap });
  await app.user.click(screen.getByText("Umwandeln …"));
  await app.user.click(screen.getByText("Abbrechen"));
  expect(await app.api.connectionsList()).toEqual([]);
  const existing = await app.api.connectionSave({
    id: "", name: "nas", protocol: "sftp", transport: "openssh", host: "other", port: 22,
    user: "", startFolder: "/", tls: "none", auth: { kind: "password" }, saveSecret: false, allowPlaintext: false,
  });
  await app.user.click(screen.getByText("Umwandeln …"));
  await app.user.click(screen.getByText("Verbindung anlegen"));
  expect(await within(app.dialog()).findByRole("alert")).toBeVisible();
  expect(await app.api.connectionsList()).toEqual([existing]);
  expect(app.runtime.store.getState().listings[0].path).toBe(source);
});
