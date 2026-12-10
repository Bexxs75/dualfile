import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import type { NameCheck } from "./ipc/types";
import { DOCS, DOWNLOADS, setupApp } from "./test-utils";

const FAT = "/run/media/demo/USB-Stick";

test.each([DOCS, FAT])("shows a destination-specific name issue at the field in %s", async (left) => {
  const app = await setupApp({ left });
  await app.user.keyboard("{F7}");
  const dialog = within(screen.getByRole("dialog"));
  const field = dialog.getByRole("textbox");
  const button = dialog.getByRole("button", { name: "OK" });
  expect(button).toBeDisabled();
  expect(dialog.queryByRole("alert")).toBeNull();
  fireEvent.change(field, { target: { value: "a:b" } });
  if (left === FAT) {
    const error = await dialog.findByRole("alert");
    expect(error).toHaveTextContent("unzulässiges Zeichen");
    expect(field).toHaveAttribute("aria-describedby", error.id);
    expect(button).toBeDisabled();
    fireEvent.change(field, { target: { value: "gültig" } });
    await waitFor(() => expect(button).toBeEnabled());
    expect(field).toHaveAttribute("aria-describedby", dialog.getByText(/Strenge Namensprüfung/).id);
  } else {
    await waitFor(() => expect(button).toBeEnabled());
    expect(dialog.queryByRole("alert")).toBeNull();
  }
});

test("an older name check cannot overwrite the current result", async () => {
  const replies: ((value: NameCheck) => void)[] = [];
  const app = await setupApp({ left: FAT, wrap: api => ({
    ...api, checkNames: () => new Promise(resolve => replies.push(resolve)),
  }) });
  await app.user.keyboard("{F7}");
  const dialog = within(screen.getByRole("dialog"));
  const field = dialog.getByRole("textbox");
  fireEvent.change(field, { target: { value: "a:b" } });
  await waitFor(() => expect(replies).toHaveLength(1));
  fireEvent.change(field, { target: { value: "ok" } });
  await waitFor(() => expect(replies).toHaveLength(2));
  await act(async () => replies[1]!({ profile: "compatible", issues: [null] }));
  await act(async () => replies[0]!({ profile: "compatible", issues: ["forbiddenChar"] }));
  expect(dialog.queryByRole("alert")).toBeNull();
  expect(dialog.getByRole("button", { name: "OK" })).toBeEnabled();
});

test("archive name failures in the job panel display only the basename", async () => {
  const app = await setupApp();
  const file = await app.base.makeFile(DOCS, "bad:name");
  await app.base.packArchive([file], DOWNLOADS, "private.zip", "zip");
  await app.runJobs();
  await act(async () => {
    await app.api.copy([`archive:${DOWNLOADS}/private.zip!/bad:name`], FAT, "extract");
  });
  await app.runJobs();
  const panel = await screen.findByRole("region", { name: "Aufträge" });
  act(() => app.runtime.controller.setJobsExpanded(true));
  const detail = await within(panel).findByText("Unzulässige Namen: 1");
  const errors = detail.closest("details")!;
  expect(within(errors).getByText("bad:name")).toBeInTheDocument();
  expect(errors).not.toHaveTextContent("private.zip");
  expect(errors).not.toHaveTextContent(DOWNLOADS);
});

test("the archive name field describes the compatible destination", async () => {
  const app = await setupApp({ left: DOCS, right: FAT });
  await app.user.click(app.row(0, "notizen.txt"));
  await app.user.keyboard("{Control>}{Shift>}P{/Shift}{/Control}");
  const dialog = within(screen.getByRole("dialog"));
  const field = dialog.getByRole("textbox", { name: "Name des Archivs" });
  const hint = await dialog.findByText(/Strenge Namensprüfung/);
  expect(hint.id).not.toBe("");
  expect(field).toHaveAttribute("aria-describedby", hint.id);
});
