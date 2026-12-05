import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { RuntimeProvider } from "../../app/context";
import { createRuntime, type AppRuntime } from "../../app/runtime";
import { defaultSettings } from "../../app/state";
import { createMockApi } from "../../ipc/mock";
import { ManualScheduler } from "../../test-utils";
import { AppImageRelocation } from "./AppImageRelocation";

const runtimes: AppRuntime[] = [];
afterEach(() => runtimes.splice(0).forEach(rt => rt.controller.dispose()));
async function setup(needed = true, language: "en" | "de" = "en") {
  const api = createMockApi({ scheduler: new ManualScheduler(), initialSettings: { ...defaultSettings, language } });
  const status = vi.spyOn(api, "appimageRelocationStatus").mockResolvedValue({ needed, source: "/home/me/Downloads/Version.AppImage", target: "/home/me/Applications/Dualfile.AppImage" });
  const move = vi.spyOn(api, "appimageRelocate").mockResolvedValue();
  const rt = createRuntime(api); runtimes.push(rt); await rt.controller.start();
  const save = vi.spyOn(api, "saveSettings");
  const active = vi.fn();
  const view = () => <RuntimeProvider runtime={rt}><AppImageRelocation hidden={false} onActiveChange={active} /></RuntimeProvider>;
  const rendered = render(view());
  await waitFor(() => expect(active).toHaveBeenCalledWith(needed));
  return { ...rendered, view, move, save, status, active, user: userEvent.setup() };
}
test("shows source, destination and default move action only when needed", async () => {
  const f = await setup();
  expect(screen.getByRole("dialog", { name: "Move Dualfile to your applications folder?" })).toBeInTheDocument();
  expect(screen.getByText("/home/me/Applications/Dualfile.AppImage")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Move and restart" })).toHaveAttribute("data-autofocus");
  expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  await f.user.click(screen.getByRole("button", { name: "Move and restart" }));
  expect(f.move).toHaveBeenCalledOnce();
  expect(f.save).not.toHaveBeenCalled();
});
test("not now closes without remembering and next startup asks again", async () => {
  const f = await setup();
  await f.user.click(screen.getByRole("button", { name: "Not now" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(f.save).not.toHaveBeenCalled(); expect(f.move).not.toHaveBeenCalled();
  f.unmount(); render(f.view());
  expect(await screen.findByRole("dialog")).toBeInTheDocument();
  expect(f.status).toHaveBeenCalledTimes(2);
});
test("reports backend errors and lets the user retry or continue", async () => {
  const f = await setup(); f.move.mockRejectedValueOnce(new Error("File already exists"));
  await f.user.click(screen.getByRole("button", { name: "Move and restart" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("File already exists");
  expect(screen.getByRole("button", { name: "Not now" })).toBeEnabled();
});
test("does not ask for native, Flatpak or already relocated starts", async () => {
  await setup(false); expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});
test("German dialog and Escape decline", async () => {
  const f = await setup(true, "de");
  expect(screen.getByRole("dialog", { name: "Dualfile in den Programme-Ordner verschieben?" })).toBeInTheDocument();
  await f.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(f.save).not.toHaveBeenCalled();
});
