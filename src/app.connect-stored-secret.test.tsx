import { act, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { setupApp } from "./test-utils";
import { newSshProfile } from "./components/dialogs/ConnectionProfileForm";
import { CoreError } from "./ipc/api";
import { DEMO_FINGERPRINT_SFTP, DEMO_PASSWORD } from "./ipc/mock";
import type { ConnectionProfile } from "./ipc/types";

const passwordField = () => document.querySelector('input[type="password"]');

async function open(withSecret: boolean, keyFile = false) {
  const app = await setupApp();
  const saved = await app.api.connectionSave({ ...newSshProfile("demo-sftp"), transport: "builtin", port: 22, user: "demo", auth: keyFile ? { kind: "keyFile", path: "/home/demo/.ssh/id" } : { kind: "password" }, saveSecret: true });
  if (withSecret) await app.api.secretSet(saved.profile.id, DEMO_PASSWORD);
  await act(async () => { await app.runtime.controller.refreshConnections(); });
  const profile = app.runtime.store.getState().connections.find(e => e.profile.id === saved.profile.id)!.profile;
  return { app, profile };
}
const show = (app: Awaited<ReturnType<typeof open>>["app"], profile: ConnectionProfile) =>
  act(() => app.runtime.store.dispatch({ type: "dialog", dialog: { kind: "connections", entry: { action: "connect", profile } } }));

test("stored secret: connect without a password dialog (#48)", async () => {
  const { app, profile } = await open(true);
  const connect = vi.spyOn(app.api, "connectionConnect");
  show(app, profile);
  await waitFor(() => expect(connect).toHaveBeenCalled());
  expect(connect.mock.calls[0][1]).toBeUndefined();
  expect(passwordField()).toBeNull();
});

test.each([false, true])("missing secret prompts before host trust (key file %s)", async (keyFile) => {
  const { app, profile } = await open(false, keyFile);
  const connect = vi.spyOn(app.api, "connectionConnect");
  show(app, profile);
  await waitFor(() => expect(passwordField()).not.toBeNull());
  // Typed text must land in the field, not on the list's close button.
  await waitFor(() => expect(document.activeElement).toBe(passwordField()));
  expect(connect).toHaveBeenCalledTimes(1);
  expect(screen.queryByText(/Einmal vertrauen/)).toBeNull();
});

test("stored secret rejected by the server: password dialog follows", async () => {
  const { app, profile } = await open(true);
  const connect = vi.spyOn(app.api, "connectionConnect").mockRejectedValueOnce(new CoreError("auth", "auth"));
  show(app, profile);
  await waitFor(() => expect(passwordField()).not.toBeNull());
  expect(connect).toHaveBeenCalledTimes(1);
});

test.each(["direct", "trust", "secretSet", "unsaved"])("session-only warning for %s", async (path) => {
  const app = await setupApp({ keychain: false });
  const ftp = path === "direct" || path === "unsaved";
  const { profile } = await app.api.connectionSave({
    ...newSshProfile(ftp ? "demo-ftp" : "demo-sftp"), protocol: ftp ? "ftp" : "sftp",
    transport: "builtin", port: ftp ? 21 : 22, user: "demo", allowPlaintext: ftp, saveSecret: path !== "unsaved",
  });
  const warning = /nicht im Schlüsselbund gespeichert/;
  await act(async () => {
    if (path === "secretSet") await app.api.secretSet(profile.id, DEMO_PASSWORD);
    else {
      const result = await app.api.connectionConnect(profile.id, DEMO_PASSWORD);
      if (path === "trust") {
        expect(result.state).toBe("needsTrust");
        await app.api.connectionTrust(profile.id, "once", DEMO_FINGERPRINT_SFTP);
      } else expect(result.state).toBe("connected");
    }
  });
  if (path === "unsaved") expect(screen.queryByText(warning)).toBeNull();
  else expect(screen.getByText(warning)).toHaveTextContent("bis zum Beenden von Dualfile");
});
