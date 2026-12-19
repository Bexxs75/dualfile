import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, test, vi } from "vitest";
import { createTranslator } from "../i18n";
import config from "../../src-tauri/tauri.conf.json";
import { TitleBar } from "./TitleBar";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: vi.fn() }));
beforeEach(() => vi.mocked(invoke).mockReset());

function setup(tray = false, maximized = false) {
  const win = {
    minimize: vi.fn(async () => {}), toggleMaximize: vi.fn(async () => {}), close: vi.fn(async () => {}),
    startDragging: vi.fn(async () => {}), startResizeDragging: vi.fn(async () => {}),
    isMaximized: async () => maximized, onResized: async () => () => {},
  };
  const { container } = render(<TitleBar win={win} tr={createTranslator("en")} tray={tray} />);
  return { win, container };
}

test.each([[false, false], [true, true], [true, false]])("minimize with tray enabled=%s usable=%s", async (tray, usable) => {
  vi.mocked(invoke).mockResolvedValue(usable);
  const { win } = setup(tray);
  const button = screen.getByRole("button", { name: "Minimize" });
  expect(button).toHaveAttribute("title", tray ? "Minimize to tray" : "Minimize");
  fireEvent.click(button);
  if (tray) expect(invoke).toHaveBeenCalledWith("tray_hide");
  else expect(invoke).not.toHaveBeenCalled();
  await waitFor(() => expect(win.minimize).toHaveBeenCalledTimes(usable ? 0 : 1));
  expect(win.close).not.toHaveBeenCalled();
});

test("drag, double-click, resize and native close stay separate", () => {
  const { win, container } = setup();
  const title = screen.getByText(`Dualfile ${config.version}`);
  fireEvent.doubleClick(title);
  fireEvent.click(screen.getByRole("button", { name: "Maximize" }));
  expect(win.toggleMaximize).toHaveBeenCalledTimes(2);
  fireEvent.mouseDown(title, { button: 0 });
  fireEvent.mouseMove(title, { buttons: 1, clientX: 8 });
  expect(win.startDragging).toHaveBeenCalledOnce();
  const edges = container.querySelectorAll("[data-edge]");
  expect(edges).toHaveLength(8);
  edges.forEach(edge => {
    fireEvent.mouseDown(edge);
    expect(win.startResizeDragging).toHaveBeenLastCalledWith(edge.getAttribute("data-edge"));
  });
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(win.close).toHaveBeenCalledOnce();
});

test("a maximized window offers restore and no resize handles", async () => {
  const { win, container } = setup(false, true);
  fireEvent.click(await screen.findByRole("button", { name: "Restore" }));
  expect(win.toggleMaximize).toHaveBeenCalledOnce();
  expect(container.querySelector("[data-edge]")).toBeNull();
});
