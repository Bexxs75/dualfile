import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { HOME, setupApp } from "./test-utils";
import { activeTabOf } from "./app/state";
import { newSshProfile } from "./components/dialogs/ConnectionProfileForm";
import { buildPlaces } from "./state/places";
import { parseRemotePath } from "./state/paths";
import type { ConnectionProfile } from "./ipc/types";

/** #151: Die Ordnersperre folgt einer Neuverbindung, aber nur zu demselben Server und Benutzer. */

async function lockedDisconnected(failResolution = false) {
  const app = await setupApp({ left: HOME });
  if (failResolution) vi.spyOn(app.api, "sshHostResolve").mockRejectedValue(new Error("offline"));
  const { controller, store } = app.runtime;
  const { profile } = await app.api.connectionSave({ ...newSshProfile("eddie"), transport: "openssh", user: "anna" });
  await act(async () => { await controller.refreshConnections(); });
  await act(async () => { void controller.chooseConnection(0, profile); });
  const tab = () => activeTabOf(store.getState(), 0);
  await expect.poll(() => tab().path).toMatch(/^sftp:/);
  const root = parseRemotePath(tab().path)!.root;
  await act(async () => { await controller.navigateTo(0, `${root}/projekte`); });
  act(() => controller.toggleTabLock(0, 0));
  await act(async () => { await controller.navigateTo(0, `${root}/projekte/app`); });
  await act(async () => { await controller.disconnectConnection(profile.id); });
  return { app, profile, root, tab };
}

type Setup = Awaited<ReturnType<typeof lockedDisconnected>>;

const viaList = async ({ app }: Setup, profile: ConnectionProfile) => {
  await act(async () => { void app.runtime.controller.chooseConnection(0, profile); });
};
const viaPlaces = async ({ app }: Setup, profile: ConnectionProfile) => {
  const s = app.runtime.store.getState();
  const place = buildPlaces(s.places, s.connections, s.settings, s.home, true).flatMap(section => section.entries).find(e => e.profileId === profile.id)!;
  await act(async () => { await app.runtime.controller.openPlace(place.key); });
};

test.each([["Verbindungsliste", viaList], ["Ortsmenü", viaPlaces]] as const)("%s öffnet den gesperrten Tab nach der Neuverbindung", async (_, open) => {
  const setup = await lockedDisconnected();
  const { app, profile, root, tab } = setup;
  await open(setup, profile);
  await expect.poll(() => parseRemotePath(tab().path)?.root).not.toBe(root);
  const live = parseRemotePath(tab().path)!.root;
  expect(tab()).toMatchObject({ path: `${live}/projekte/app`, lockRoot: `${live}/projekte` });
  expect(app.pane(0).querySelectorAll(".crumb.locked")).toHaveLength(1);
  // Zurück bleibt innerhalb der Sperre möglich, außerhalb bleibt gesperrt.
  await act(async () => { await app.runtime.controller.goBack(0); });
  expect(tab().path).toBe(`${live}/projekte`);
  await act(async () => { await app.runtime.controller.navigateTo(0, `${live}/dokumente`); });
  expect(tab().path).toBe(`${live}/projekte`);
});

test.each([["anderer Host", { host: "other" }], ["anderer Benutzer", { user: "bert" }]] as const)("%s im selben Profil gilt nicht als derselbe Server", async (_, change) => {
  const setup = await lockedDisconnected();
  const { app, profile, root, tab } = setup;
  const before = { path: tab().path, lockRoot: tab().lockRoot };
  const { profile: edited } = await app.api.connectionSave({ ...profile, ...change });
  await act(async () => { await app.runtime.controller.refreshConnections(); });
  await viaList(setup, edited);
  await expect.poll(() => app.runtime.store.getState().connections.some(e => e.connected)).toBe(true);
  await act(async () => { await app.runtime.controller.goBack(0); });
  expect(tab()).toMatchObject(before);
  expect(before.lockRoot).toBe(`${root}/projekte`);
});

test("Benutzerwechsel bei bestehender Verbindung macht die alte Sperre nicht zur Sperre des neuen Benutzers", async () => {
  const app = await setupApp({ left: HOME });
  const { controller, store } = app.runtime;
  const { profile } = await app.api.connectionSave({ ...newSshProfile("eddie"), transport: "openssh", user: "anna" });
  await act(async () => { await controller.refreshConnections(); });
  await act(async () => { void controller.chooseConnection(0, profile); });
  const tab = () => activeTabOf(store.getState(), 0);
  await expect.poll(() => tab().path).toMatch(/^sftp:/);
  act(() => controller.toggleTabLock(0, 0));
  const lockRoot = tab().lockRoot;
  // Der Kern trennt beim Benutzerwechsel nicht: die alte Verbindung läuft noch als „anna“.
  const { profile: edited } = await app.api.connectionSave({ ...profile, user: "bert" });
  await act(async () => { await controller.refreshConnections(); });
  await act(async () => { await controller.disconnectConnection(profile.id); });
  await act(async () => { void controller.chooseConnection(0, edited); });
  await expect.poll(() => store.getState().connections.some(e => e.connected)).toBe(true);
  expect(tab().lockRoot).toBe(lockRoot);
  expect(tab().path).toBe(lockRoot);
});

test("ein anderes Profil zum selben Server öffnet den gesperrten Tab nicht", async () => {
  const setup = await lockedDisconnected();
  const { app, profile, tab } = setup;
  const before = { path: tab().path, lockRoot: tab().lockRoot };
  const { profile: other } = await app.api.connectionSave({ ...profile, id: "", name: "zweites" });
  await act(async () => { await app.runtime.controller.refreshConnections(); });
  await viaList(setup, other);
  await expect.poll(() => app.runtime.store.getState().connections.some(e => e.connected)).toBe(true);
  expect(tab()).toMatchObject(before);
});

test("fehlgeschlagene SSH-Auflösung belegt keine gemeinsame Identität", async () => {
  const setup = await lockedDisconnected(true);
  const { app, profile, tab } = setup;
  const before = { path: tab().path, lockRoot: tab().lockRoot };
  await viaList(setup, profile);
  await expect.poll(() => app.runtime.store.getState().connections.some(e => e.connected)).toBe(true);
  expect(tab()).toMatchObject(before);
});

test("Großschreibung von Alias und Host erhält die Ordnersperre", async () => {
  const setup = await lockedDisconnected();
  const { app, profile, root, tab } = setup;
  const { profile: edited } = await app.api.connectionSave({ ...profile, host: profile.host.toUpperCase() });
  await act(async () => { await app.runtime.controller.refreshConnections(); });
  await viaList(setup, edited);
  await expect.poll(() => app.runtime.store.getState().connections.some(e => e.connected)).toBe(true);
  const live = parseRemotePath(tab().path)!.root;
  expect(live).not.toBe(root);
  expect(tab()).toMatchObject({ path: `${live}/projekte/app`, lockRoot: `${live}/projekte` });
});
