import { SortDialog } from "./components/dialogs/SortDialog";
import { Confirmation } from "./components/dialogs/SpaceDialogs";
import { PlaceConfirmDialog, PlacePropertiesDialog } from "./components/dialogs/PlaceDialogs";
import { SidebarLayout } from "./components/Sidebar";
import { SystemUpdates } from "./components/dialogs/SystemDialogs";
import { JobDialogs } from "./components/dialogs/JobDialogs";
import { SshPromptDialogs } from "./components/dialogs/SshPromptDialog";
import { ConnectionsDialog } from "./components/dialogs/ConnectionsDialog";
import { useEffect, useMemo } from "react";
import { MainTitleBar } from "./components/TitleBar";
import { RuntimeProvider, useAppState, useController, useLanguage, useRuntime, useT } from "./app/context";
import { useGlobalKeys } from "./app/keyboard";
import { createRuntime, type AppRuntime } from "./app/runtime";
import type { ControllerOptions } from "./app/controller";
import { ConflictDialog } from "./components/dialogs/ConflictDialog";
import { TransferReviewDialog } from "./components/dialogs/TransferReviewDialog";
import { ConfirmTransferDialog } from "./components/dialogs/ConfirmTransferDialog";
import { TrashPurgeDialog } from "./components/dialogs/TrashPurgeDialog";
import { BookmarkDialog } from "./components/dialogs/BookmarkDialog";
import { DeleteDialog } from "./components/dialogs/DeleteDialog";
import { PackDialog } from "./components/dialogs/PackDialog";
import { CompareDialog } from "./components/dialogs/CompareDialog";
import { DiffDialog } from "./components/dialogs/DiffDialog";
import { SyncDialog } from "./components/dialogs/SyncDialog";
import { MissingOpenerDialog } from "./components/SystemCheck";
import { ArchiveErrorDialog } from "./components/dialogs/ArchiveErrorDialog";
import { MakeDirDialog, MakeFileDialog, RenameDialog } from "./components/dialogs/NameDialog";
import { MultiRenameDialog } from "./components/dialogs/MultiRenameDialog";
import { PatternDialog } from "./components/dialogs/PatternDialog";
import { PropertiesDialog } from "./components/dialogs/PropertiesDialog";
import { LogDialog } from "./components/dialogs/LogDialog";
import { WhatsNewDialog } from "./components/dialogs/WhatsNewDialog";
import { SettingsDialog } from "./components/dialogs/SettingsDialog";
import { SearchDialog } from "./components/dialogs/SearchDialog";
import { ContextMenu } from "./components/ContextMenu";
import { DragHint } from "./components/DragHint";
import { FKeys } from "./components/FKeys";
import { TerminalPanel } from "./components/TerminalPanel";
import { realFolder } from "./app/search";
import { activeTabOf } from "./app/state";
import { JobsPanel } from "./components/JobsPanel";
import { NoticeBar } from "./components/NoticeBar";
import { Lister } from "./components/lister/Lister";
import { Pane } from "./components/Pane";
import { RunProgramDialog } from "./components/dialogs/RunProgramDialog";
import { ThumbCacheDialog } from "./components/dialogs/ThumbCacheDialog";
import { Ribbon } from "./components/Ribbon";
import { UndoHistory } from "./components/UndoHistory";
import { Toasts } from "./components/Toasts";
import { Toolbar } from "./components/Toolbar";
import type { DualfileApi } from "./ipc/api";
import { applyTheme } from "./themes/tokens";

function Dialogs({ api }: { api: DualfileApi }) {
  const dialog = useAppState((state) => state.dialog);
  const controller = useController();
  const conflict = useAppState((state) => state.conflicts[0]);
  const lister = useAppState((state) => state.lister);
  const compare = useAppState((state) => state.compare);
  const diff = useAppState((state) => state.diff);
  return (
    <>
      {dialog?.kind === "trashConfirm" ? <Confirmation count={dialog.paths.length} size={0} names={dialog.paths} showAll={dialog.search} confirmDefault confirm={() => void controller.confirmTrash()} cancel={() => controller.closeDialog()} /> : null}
      {dialog?.kind === "trashPurge" ? <TrashPurgeDialog names={dialog.items.map(item => item.name)} /> : null}
      {dialog?.kind === "thumbCacheClear" ? <ThumbCacheDialog busy={dialog.busy === true} /> : null}
      {dialog?.kind === "placeConfirm" ? <PlaceConfirmDialog dialog={dialog} /> : null}
      {dialog?.kind === "placeProperties" ? <PlacePropertiesDialog placeKey={dialog.key} /> : null}
      {dialog?.kind === "transfer" ? dialog.review || dialog.checking === "review"
        ? <TransferReviewDialog key={dialog.review?.token ?? "checking"} plan={dialog.plan} initial={dialog.review} />
        : <ConfirmTransferDialog plan={dialog.plan} checking={dialog.checking === "confirm"} /> : null}
      {dialog?.kind === "delete" ? <DeleteDialog model={dialog.model} reason={dialog.reason} /> : null}
      {dialog?.kind === "rename" ? <RenameDialog parent={dialog.dir} name={dialog.name} existing={dialog.existing} /> : null}
      {dialog?.kind === "sort" ? <SortDialog dialog={dialog} /> : null}
      {dialog?.kind === "multiRename" ? <MultiRenameDialog dialog={dialog} /> : null}
      {dialog?.kind === "makeDir" ? <MakeDirDialog parent={dialog.parent} existing={dialog.existing} /> : null}
      {dialog?.kind === "makeFile" ? <MakeFileDialog parent={dialog.parent} existing={dialog.existing} /> : null}
      {dialog?.kind === "pack" ? (
        <PackDialog sourceNames={dialog.sourceNames} destination={dialog.destination} existing={dialog.existing} suggestion={dialog.suggestion} />
      ) : null}
      {dialog?.kind === "runProgram" ? <RunProgramDialog path={dialog.path} program={dialog.program} /> : null}
      {dialog?.kind === "xdgMissing" && <MissingOpenerDialog path={dialog.path} />}
      {dialog?.kind === "archiveError" ? <ArchiveErrorDialog missingRar={dialog.missingRar} path={dialog.path} message={dialog.message} external={dialog.external} /> : null}
      {dialog?.kind === "properties" ? <PropertiesDialog key={dialog.path} {...dialog} /> : null}
      {dialog?.kind === "pattern" ? <PatternDialog mode={dialog.mode} w={dialog.w} /> : null}
      {dialog?.kind === "history" ? <UndoHistory /> : null}
      {dialog?.kind === "connections" ? <ConnectionsDialog entry={dialog.entry} api={api} onClose={() => controller.closeDialog()} /> : null}
      {dialog?.kind === "whatsNew" ? <WhatsNewDialog versions={dialog.versions} /> : null}
      {dialog?.kind === "log" ? <LogDialog /> : null}
      {dialog?.kind === "search" ? <SearchDialog w={dialog.w} from={dialog.from} /> : null}
      {dialog?.kind === "bookmark" ? <BookmarkDialog path={dialog.path} /> : null}
      {lister ? <Lister w={lister.w} /> : null}
      {compare ? <CompareDialog session={compare} /> : null}
      {compare?.sync ? <SyncDialog session={compare} sync={compare.sync} /> : null}
      {diff ? <DiffDialog session={diff} /> : null}
      {dialog?.kind === "settings" ? <SettingsDialog /> : null}
      <JobDialogs />
      {conflict ? <ConflictDialog key={`${conflict.jobId}:${conflict.destinationPath}`} conflict={conflict} fixedTarget={compare?.sync?.jobId === conflict.jobId || controller.jobKindOf(conflict.jobId) === "sync"} /> : null}
    </>
  );
}

function Shell({ api }: { api: DualfileApi }) {
  const { store, controller, system, settingsWindow } = useRuntime();
  const tr = useT();
  const language = useLanguage();
  const terminal = useAppState(state => state.terminal);
  const terminalCwd = useAppState(state => realFolder(state, activeTabOf(state, state.active).path));
  const phase = useAppState((state) => state.phase);
  const theme = useAppState((state) => state.settings.theme);
  const accentAutomatic = useAppState((state) => state.settings.accentAutomatic);
  const accent = useAppState((state) => state.settings.accent);
  const density = useAppState((state) => state.settings.density);
  const fontSize = useAppState((state) => state.settings.fontSize);
  const fontWeight = useAppState((state) => state.settings.fontWeight);

  useEffect(() => {
    let mounted = true;
    let stopBridge: (() => void) | undefined;
    void controller.start().then(() => {
      if (mounted && store.getState().phase === "ready") { void system.start(controller.language()); stopBridge = settingsWindow.start(); }
    });
    return () => { mounted = false; stopBridge?.(); controller.dispose(); };
  }, [controller, store, system, settingsWindow]);
  useGlobalKeys(store, controller);
  useEffect(() => applyTheme(document.documentElement, { theme, accent, accentAutomatic, density, fontSize, fontWeight }), [theme, accent, accentAutomatic, density, fontSize, fontWeight]);
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  if (phase !== "ready") return <main className="app" aria-label={tr("app.title")} aria-busy="true" />;
  return (
    <main className="app" aria-label={tr("app.title")}>
      <MainTitleBar />
      <Toolbar />
      <NoticeBar />
      <SystemUpdates />
      <Ribbon />
      <SidebarLayout>
        <Pane w={0} />
        <Pane w={1} />
      </SidebarLayout>
      {terminal && <TerminalPanel api={api} cwd={terminalCwd} />}
      <JobsPanel />
      <FKeys />
      <Toasts />
      <DragHint />
      <ContextMenu />
      <Dialogs api={api} />
    </main>
  );
}

export interface AppProps {
  /** Schnittstelle zum Kern: in der App die echte, im Entwurf und in Tests `createMockApi()`. */
  api: DualfileApi;
  options?: ControllerOptions;
  /** Fertig gebauter Speicher samt Controller (Tests brauchen Zugriff darauf). */
  runtime?: AppRuntime;
}

export function App({ api, options, runtime }: AppProps) {
  const built = useMemo(() => runtime ?? createRuntime(api, options), [api, options, runtime]);
  return (
    <RuntimeProvider runtime={built}>
      <Shell api={api} />
      <SshPromptDialogs api={api} />
    </RuntimeProvider>
  );
}
