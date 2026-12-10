import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { HOME, setupApp } from "./test-utils";
import { CoreError } from "./ipc/api";
vi.mock("./state/planReview", async importOriginal => ({
  ...await importOriginal<typeof import("./state/planReview")>(),
  PLAN_ROW_LIMIT: 100,
}));

const duplicateReview = () => screen.getByRole("alertdialog", { name: "Duplikatplan prüfen" });
const trashReview = () => within(duplicateReview()).getByRole("button", { name: /^In den Papierkorb: / });
const ROOT = `${HOME}/Vergleich/links`;
async function setup(wrap?: NonNullable<Parameters<typeof setupApp>[0]>["wrap"]) {
  return setupApp({
    left: ROOT,
    compareDemo: true,
    wrap
  });
}
const usage = () => screen.getByRole("dialog", {
  name: "Speicherbelegung"
});
const dupes = () => screen.getByRole("dialog", {
  name: "Duplikate finden …"
});
test("usage start, progress, select, keyboard drilldown/back, trash confirmation and refresh", async () => {
  const trash = vi.fn();
  const app = await setup(api => ({
    ...api,
    trash: paths => {
      trash(paths);
      return api.trash(paths);
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  expect(within(usage()).getByRole("checkbox")).toBeChecked();
  expect(within(usage()).getByRole("button", {
    name: "In den Papierkorb"
  })).toBeDisabled();
  await app.user.click(within(usage()).getByRole("button", {
    name: "Messen"
  }));
  expect(within(usage()).getByRole("progressbar")).toBeInTheDocument();
  await app.runJobs();
  const list = await within(usage()).findByRole("listbox");
  const rows = within(list).getAllByRole("option");
  expect(rows.length).toBeGreaterThan(0);
  fireEvent.keyDown(list, {
    key: "ArrowDown"
  });
  expect(rows[0]).toHaveAttribute("aria-selected", "true");
  const folder = rows.find(r => r.textContent?.includes("ordner-nur"))!;
  await app.user.click(folder);
  fireEvent.keyDown(list, {
    key: "Enter"
  });
  await waitFor(() => expect(within(usage()).getByRole("button", {
    name: "Zurück"
  })).toBeEnabled());
  fireEvent.keyDown(within(usage()).getByRole("listbox"), {
    key: "Backspace"
  });
  await waitFor(() => expect(within(usage()).getByRole("button", {
    name: "Zurück"
  })).toBeDisabled());
  const row = within(usage()).getAllByRole("option").find(r => r.textContent?.includes("nur-links.txt"))!;
  await app.user.click(row);
  await app.user.click(within(usage()).getByRole("button", {
    name: "In den Papierkorb"
  }));
  expect(trash).not.toHaveBeenCalled();
  const confirm = screen.getByRole("alertdialog");
  expect(confirm).toHaveTextContent("Lässt sich im Verlauf rückgängig machen");
  expect(confirm).toContainElement((document.activeElement as HTMLElement));
  await app.user.click(within(confirm).getByRole("button", {
    name: "Ja, Papierkorb"
  }));
  await waitFor(() => expect(trash).toHaveBeenCalledWith([`${ROOT}/nur-links.txt`]));
  await app.runJobs();
});
test("usage escape closes and frees active session, errors are visible", async () => {
  const close = vi.fn();
  const app = await setup(api => ({
    ...api,
    usageClose: id => {
      close(id);
      return api.usageClose(id);
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  await app.user.click(within(usage()).getByRole("button", {
    name: "Messen"
  }));
  await app.user.keyboard("{Escape}");
  await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
  expect(screen.queryByRole("dialog")).toBeNull();
  await app.runJobs();
});
test("scan input error remains in dialog", async () => {
  const app = await setup(api => ({
    ...api,
    usageStart: async () => {
      throw new CoreError("Nur lokale Ordner", "invalidInput");
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  await app.user.click(within(usage()).getByRole("button", {
    name: "Messen"
  }));
  expect(await within(usage()).findByRole("alert")).toHaveTextContent("Nur lokale Ordner");
});
test("dupes roots, progress, keep rule, radio choice, review sends only the selected files for each keeper", async () => {
  const start = vi.fn(), trash = vi.fn(),
    suggest = vi.fn();
  const app = await setup(api => ({
    ...api,
    dupesStart: (...args) => { start(...args); return api.dupesStart(...args); },
    dupesSuggest: (...args) => {
      suggest(...args);
      return api.dupesSuggest(...args);
    },
    dupesTrash: async (id, choices) => {
      trash(id, choices);
      return api.dupesTrash(id, choices);
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  expect(dupes()).toHaveTextContent("Nichts verlässt den Rechner.");
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Ordner hinzufügen"
  }));
  const root = within(dupes()).getByRole("textbox", {
    name: "Ordner 2"
  });
  await app.user.clear(root);
  await app.user.type(root, `${HOME}/Vergleich/rechts`);
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Suche starten"
  }));
  expect(within(dupes()).getByRole("progressbar")).toBeInTheDocument();
  await app.runJobs();
  const rules = await within(dupes()).findByRole("combobox", { name: "Behalten:" });
  await app.user.selectOptions(rules, "newest");
  await waitFor(() => expect(suggest).toHaveBeenCalledWith(expect.any(Number), "newest", ROOT));
  const radios = within(dupes()).getAllByRole("radio");
  await app.user.click(radios[1]!);
  expect(radios[1]).toBeChecked();
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Plan prüfen …"
  }));
  expect(trash).not.toHaveBeenCalled();
  await waitFor(() => expect(trashReview()).toBeEnabled());
  await app.user.click(trashReview());
  await waitFor(() => expect(trash).toHaveBeenCalledTimes(1));
  for (const choice of trash.mock.calls[0]![1]) {
    expect(choice.trashPaths.length).toBeGreaterThan(0);
    expect(choice.trashPaths).not.toContain(choice.keepPath);
  }
  await app.runJobs();
  await waitFor(() => expect(duplicateReview()).toHaveTextContent("im Verlauf"));
  expect(start).toHaveBeenCalledTimes(1);
  await app.user.click(within(duplicateReview().querySelector("footer")!).getByRole("button", { name: "Schließen" }));
  await waitFor(() => expect(start).toHaveBeenCalledTimes(2));
});
test("dupes cancellation and focus trap", async () => {
  const app = await setup();
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Suche starten"
  }));
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Abbrechen"
  }));
  await app.runJobs();
  await waitFor(() => expect(within(dupes()).queryByRole("progressbar")).toBeNull());
  const close = within(dupes()).getByRole("button", {
    name: "Schließen"
  });
  close.focus();
  await app.user.keyboard("{Shift>}{Tab}{/Shift}");
  expect(dupes()).toContainElement((document.activeElement as HTMLElement));
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
});
test("dupes_plan_sends_only_loaded_groups", async () => {
  const sent = vi.fn();
  const group = (i: number) => ({
    confirmed: true,
    groupIndex: i,
    size: 10,
    reclaimableBytes: 10,
    entries: [{
      path: `${ROOT}/${i}a`,
      modified: 1,
      protected: false
    }, {
      path: `${ROOT}/${i}b`,
      modified: 2,
      protected: false
    }]
  });
  const app = await setup(api => ({
    ...api,
    dupesPage: async (_id, offset, limit) => ({
      ready: true,
      progress: {
        stage: "fullHash",
        entries: 102,
        bytes: 1020,
        total: 102
      },
      total: 250,
      reclaimableBytes: 510,
      groups: Array.from({
        length: 250
      }, (_, i) => group(i)).slice(offset, offset + limit),
      incomplete: false,
      issues: []
    }),
    dupesSuggest: async () => Array.from({
      length: 250
    }, (_, i) => ({
      confirmed: true,
      groupIndex: i,
      keepPath: `${ROOT}/${i}a`,
      redundantCount: 1,
      redundantBytes: 10
    })),
    dupesTrash: async (id, choices) => {
      sent(id, choices);
      throw new CoreError("Papierkorb-Testfehler", "io");
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Suche starten"
  }));
  await app.runJobs();
  await waitFor(() => expect(within(dupes()).getAllByRole("radio")).toHaveLength(100));
  await waitFor(() => expect(within(dupes()).getByRole("button", { name: "Plan prüfen …" })).toBeEnabled());
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Plan prüfen …"
  }));
  await waitFor(() => expect(duplicateReview()).toHaveTextContent("Nur die ersten 99 Zeilen"));
  await app.user.click(within(screen.getByRole("alertdialog")).getByRole("button", {
    name: "Abbrechen"
  }));
  expect(sent).not.toHaveBeenCalled();
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Weitere Gruppen laden"
  }));
  expect(within(dupes()).getAllByRole("radio")).toHaveLength(200);
  await app.user.click(within(dupes()).getByRole("button", {
    name: "Plan prüfen …"
  }));
  await waitFor(() => expect(trashReview()).toBeEnabled());
  await app.user.click(trashReview());
  await waitFor(() => expect(sent.mock.calls[0]![1]).toHaveLength(33));
  expect(sent.mock.calls[0]![1].map((choice: { groupIndex: number }) => choice.groupIndex)).toEqual(Array.from({ length: 33 }, (_, i) => i));
  await waitFor(() => expect(duplicateReview()).toHaveTextContent("33 fehlgeschlagen"));
  expect(duplicateReview()).toHaveTextContent("Papierkorb-Testfehler");
});
test("usage handles cancellation", async () => {
  const app = await setup();
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  await app.user.click(within(usage()).getByRole("button", {
    name: "Messen"
  }));
  await app.user.click(within(usage()).getByRole("button", {
    name: "Abbrechen"
  }));
  await app.runJobs();
  expect(await within(usage()).findByRole("alert")).toHaveTextContent("Die Messung wurde abgebrochen.");
});
test("usage other is inert, opening selected folder navigates active pane", async () => {
  const app = await setup(api => ({
    ...api,
    usageNode: async (id, path) => {
      const p = await api.usageNode(id, path);
      return p.ready ? {
        ...p,
        other: {
          size: 20,
          allocated: 24,
          files: 2,
          directories: 0
        }
      } : p;
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  await app.user.click(within(usage()).getByRole("button", {
    name: "Messen"
  }));
  await app.runJobs();
  const other = await within(usage()).findByRole("option", {
    name: /Sonstiges/
  });
  expect(other).toHaveAttribute("aria-disabled", "true");
  await app.user.click(other);
  expect(within(usage()).getByRole("button", {
    name: "Im Fenster öffnen"
  })).toBeDisabled();
  const folder = within(usage()).getAllByRole("option").find(r => r.textContent?.includes("ordner-nur"))!;
  await app.user.click(folder);
  await app.user.click(within(usage()).getByRole("button", {
    name: "Im Fenster öffnen"
  }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const state = app.runtime.store.getState();
  expect(state.windows[0].tabs[state.windows[0].activeTab]!.path).toContain("ordner-nur");
});

test("usage refreshes after partial trash failure and keeps the failure visible", async () => {
  const start = vi.fn();
  let failedId: number | null = null;
  const app = await setup(api => ({
    ...api,
    usageStart: (path, options) => { start(path); return api.usageStart(path, options); },
    trash: async paths => { failedId = await api.trash(paths); return failedId; },
    jobs: async () => (await api.jobs()).map(job => job.id === failedId ? {
      ...job, state: "failed" as const, failed: [{ path: ROOT, message: "Test failure" }]
    } : job),
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Speicherbelegung …" }));
  await app.user.click(within(usage()).getByRole("button", { name: "Messen" }));
  await app.runJobs();
  const row = (await within(usage()).findAllByRole("option")).find(r => r.textContent?.includes("nur-links.txt"))!;
  await app.user.click(row);
  await app.user.click(within(usage()).getByRole("button", { name: "In den Papierkorb" }));
  await app.user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Ja, Papierkorb" }));
  await waitFor(() => expect(start).toHaveBeenCalledTimes(2));
  expect(await within(usage()).findByRole("alert")).toHaveTextContent("Test failure");
  await app.runJobs();
});

test.each(["cancelled", "failed"] as const)("dupes %s partial results cannot be trashed", async state => {
  let ready = false;
  const app = await setup(api => ({ ...api,
    dupesPage: async (...args) => { const p = await api.dupesPage(...args); ready = p.ready; return p; },
    jobs: async () => (await api.jobs()).map(j => ({ ...j, state: ready ? state : j.state })),
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(within(dupes()).getByRole("alert")).toBeVisible());
  expect(within(dupes()).getByRole("button", { name: "Plan prüfen …" })).toBeDisabled();
  if (state === "cancelled") expect(dupes()).toHaveTextContent("Die Suche wurde abgebrochen.");
});

test("dupes incomplete results remain usable after cancellation and a fresh search", async () => {
  let cancelled = true;
  const app = await setup(api => ({ ...api,
    dupesPage: async (...args) => ({ ...(await api.dupesPage(...args)), cancelled, incomplete: true }),
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(dupes()).toHaveTextContent("Die Suche wurde abgebrochen."));
  expect(within(dupes()).getByRole("button", { name: "Plan prüfen …" })).toBeDisabled();
  cancelled = false;
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(within(dupes()).getByRole("button", { name: "Plan prüfen …" })).toBeEnabled());
  expect(dupes()).toHaveTextContent("unvollständig");
  expect(dupes()).not.toHaveTextContent("Die Suche wurde abgebrochen.");
});

test.each([true, false])("dupes confirmation status gates selection and trash (%s)", async confirmed => {
  const trash = vi.fn();
  const app = await setup(api => ({
    ...api,
    dupesPage: async (id, offset, limit) => {
      const page = await api.dupesPage(id, offset, limit);
      return { ...page, groups: page.groups.map(g => ({ ...g, confirmed })) };
    },
    dupesTrash: async (id, choices) => {
      trash(choices);
      return api.dupesTrash(id, choices);
    }
  }));
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Duplikate finden …" }));
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(within(dupes()).getAllByRole("radio").length).toBeGreaterThan(0));
  expect(within(dupes()).getAllByText(new RegExp(confirmed ? "Bestätigt gleich" : "Wahrscheinlich gleich")).length).toBeGreaterThan(0);
  const button = within(dupes()).getByRole("button", { name: "Plan prüfen …" });
  if (confirmed) {
    await waitFor(() => expect(button).toBeEnabled());
    for (const radio of within(dupes()).getAllByRole("radio")) expect(radio).toBeEnabled();
  } else {
    expect(button).toBeDisabled();
    for (const radio of within(dupes()).getAllByRole("radio")) {
      expect(radio).toBeDisabled();
      expect(radio).not.toBeChecked();
      await app.user.click(radio);
    }
    await app.user.selectOptions(within(dupes()).getByRole("combobox", { name: "Behalten:" }), "newest");
    expect(button).toBeDisabled();
    await app.user.click(button);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(trash).not.toHaveBeenCalled();
  }
});

test("project exclusion summary restarts duplicates with a session-only override", async () => {
  const start = vi.fn();
  const app = await setupApp({ left: ROOT, samples: true, wrap: api => ({
    ...api, dupesStart: (roots, opts) => { start(roots, opts); return api.dupesStart(roots, opts); },
  }) });
  const second = await app.base.makeDir(ROOT, "projekt-zwei");
  await app.base.makeDir(second, ".git");
  act(() => app.runtime.controller.openTool("dupes", ROOT));
  expect(await within(dupes()).findByText(/Ausschlussregeln: 21 aktiv/)).toBeVisible();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  expect(start).toHaveBeenLastCalledWith([ROOT], { minSize: 1 });
  expect(await within(dupes()).findByText(/Ausgeschlossen: 21 Regeln, 3 Elemente übersprungen/)).toBeVisible();
  expect(within(dupes()).getByText(/projekt-demo – übersprungen, weil Git-Repo/)).toBeVisible();
  await app.user.selectOptions(within(dupes()).getByRole("combobox", { name: "Dateiart" }), "video");
  await app.user.click(within(within(dupes()).getByText(/projekt-demo – übersprungen/).closest("li")!).getByRole("button", { name: "Trotzdem einbeziehen" }));
  await app.runJobs();
  expect(start).toHaveBeenLastCalledWith([ROOT], { minSize: 1, kinds: ["video"], includeProjects: [`${ROOT}/projekt-demo`] });
  expect(await within(dupes()).findByText(/Ausgeschlossen: 21 Regeln, 2 Elemente übersprungen/)).toBeVisible();
  expect(within(dupes()).queryByText(/projekt-demo – übersprungen/)).toBeNull();
  expect(within(dupes()).getByText(/projekt-zwei – übersprungen, weil Git-Repo/)).toBeVisible();
  await app.user.click(within(dupes()).getByRole("button", { name: "Regeln ansehen" }));
  expect(within(screen.getByRole("dialog", { name: "Einstellungen" })).getByRole("tab", { name: "Ausschlussregeln" })).toHaveAttribute("aria-selected", "true");
});

test("starting usage immediately after enabling a rule waits for persistence", async () => {
  let allowSave = () => {};
  const sequence: string[] = [];
  const app = await setupApp({
    left: ROOT, compareDemo: true,
    settings: { exclusions: { builtin: [], rules: [
      { id: "txt", note: "", enabled: false, scope: "everywhere", kind: { glob: { pattern: "*.txt", target: "files", ignoreCase: false } } },
    ], useGitignore: false } },
    wrap: api => ({ ...api,
      saveSettings: async settings => {
        if (settings.exclusions.rules[0]?.enabled) {
          sequence.push("saving");
          await new Promise<void>(resolve => { allowSave = resolve; });
          sequence.push("saved");
        }
        await api.saveSettings(settings);
      },
      usageStart: (path, opts) => { sequence.push("start"); return api.usageStart(path, opts); },
    }),
  });
  act(() => app.runtime.controller.openTool("usage", ROOT));
  expect(await within(usage()).findByText(/Ausschlussregeln: 21 aktiv/)).toBeVisible();
  await app.user.click(within(usage()).getByRole("button", { name: "Regeln ansehen" }));
  await app.user.click(screen.getByRole("checkbox", { name: "Regel aktivieren: *.txt" }));
  await app.user.click(screen.getByRole("button", { name: "Fertig" }));
  await app.user.click(within(usage()).getByRole("button", { name: "Messen" }));
  await waitFor(() => expect(sequence).toEqual(["saving"]));
  allowSave();
  await app.runJobs();
  await waitFor(() => expect(sequence).toEqual(["saving", "saved", "start"]));
  expect(await within(usage()).findByText(/Ausgeschlossen: 22 Regeln.*Größen ohne ausgeschlossene Elemente/)).toBeVisible();
});

test("include all restarts duplicates with every displayed project path", async () => {
  const start = vi.fn();
  const app = await setupApp({ left: ROOT, samples: true, wrap: api => ({
    ...api, dupesStart: (roots, opts) => { start(roots, opts); return api.dupesStart(roots, opts); },
  }) });
  const second = await app.base.makeDir(ROOT, "projekt-zwei");
  await app.base.makeDir(second, ".git");
  act(() => app.runtime.controller.openTool("dupes", ROOT));
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await app.user.click(await within(dupes()).findByRole("button", { name: "Alle trotzdem einbeziehen" }));
  await app.runJobs();
  expect(start).toHaveBeenLastCalledWith([ROOT], { minSize: 1, includeProjects: [`${ROOT}/projekt-demo`, second] });
  expect(await within(dupes()).findByText(/Ausgeschlossen: 21 Regeln, 1 Element übersprungen/)).toBeVisible();
  expect(within(dupes()).queryByText(/übersprungen, weil Git-Repo/)).toBeNull();
});

test("a failed exclusion save prevents the usage scan and is visible", async () => {
  const start = vi.fn();
  const app = await setupApp({
    left: ROOT, compareDemo: true,
    settings: { exclusions: { builtin: [], rules: [
      { id: "txt", note: "", enabled: false, scope: "everywhere", kind: { glob: { pattern: "*.txt", target: "files", ignoreCase: false } } },
    ], useGitignore: false } },
    wrap: api => ({ ...api,
      saveSettings: async settings => {
        if (settings.exclusions.rules[0]?.enabled) throw new Error("test write denied");
        await api.saveSettings(settings);
      },
      usageStart: (path, opts) => { start(); return api.usageStart(path, opts); },
    }),
  });
  act(() => app.runtime.controller.openTool("usage", ROOT));
  await app.user.click(within(usage()).getByRole("button", { name: "Regeln ansehen" }));
  await app.user.click(screen.getByRole("checkbox", { name: "Regel aktivieren: *.txt" }));
  await app.user.click(screen.getByRole("button", { name: "Fertig" }));
  await app.user.click(within(usage()).getByRole("button", { name: "Messen" }));
  expect(await within(usage()).findByRole("alert")).toHaveTextContent("test write denied");
  expect(start).not.toHaveBeenCalled();
  expect((await app.base.loadSettings()).settings.exclusions.rules[0]?.enabled).toBe(false);
});

test("usage_groups_sizes_by_kind with stable percentages while drilling down", async () => {
  const app = await setup();
  act(() => app.runtime.controller.openTool("usage", ROOT));
  await app.user.click(within(usage()).getByRole("button", { name: "Messen" }));
  await app.runJobs();
  const kinds = await within(usage()).findByRole("list", { name: "Nach Dateiart" });
  const result = () => within(kinds).getAllByRole("listitem").map(row => row.textContent);
  const original = result();
  expect(original.join(" ")).toMatch(/Dokumente.*%.*Datei/);
  expect(within(kinds).queryByRole("option")).toBeNull();
  const folder = within(usage()).getAllByRole("option").find(row => row.textContent?.includes("ordner-nur"))!;
  fireEvent.doubleClick(folder);
  await waitFor(() => expect(within(usage()).getByRole("button", { name: "ordner-nur-links" })).toBeVisible());
  await waitFor(() => expect(within(usage()).queryByText("nur-links.txt")).toBeNull());
  expect(result()).toEqual(original);
});

test("usage_kind_percentages_render_zero_allocated_bytes", async () => {
  const app = await setup();
  await app.base.makeDir(ROOT, "empty-usage");
  const folder = `${ROOT}/empty-usage`;
  await app.base.makeFile(folder, "empty.txt");
  act(() => app.runtime.controller.openTool("usage", folder));
  await app.user.click(within(usage()).getByRole("button", { name: "Messen" }));
  await app.runJobs();
  const kinds = await within(usage()).findByRole("list", { name: "Nach Dateiart" });
  expect(within(kinds).getByRole("listitem")).toHaveTextContent(/Dokumente.*0 B.*–.*1 Datei/);
  expect(kinds.querySelector(".space-bar")).toHaveStyle({ width: "0%" });
});

test("dupes_dialog_filters_by_kind and reports skipped files", async () => {
  const start = vi.fn();
  const app = await setup(api => ({
    ...api, dupesStart(roots, options) {
      start(roots, options);
      return api.dupesStart(roots, options);
    },
  }));
  act(() => app.runtime.controller.openTool("dupes", ROOT));
  const select = within(dupes()).getByRole("combobox", { name: "Dateiart" });
  expect(select).toHaveValue("");
  await app.user.selectOptions(select, "video");
  await app.user.click(within(dupes()).getByRole("button", { name: "Suche starten" }));
  expect(start).toHaveBeenLastCalledWith([ROOT], { minSize: 1, kinds: ["video"] });
  await app.runJobs();
  expect(await within(dupes()).findByText(/Nur Video: \d+ Dateien anderer Art übersprungen/)).toBeVisible();
});
