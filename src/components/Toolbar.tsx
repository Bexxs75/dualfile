import { createCommands } from "../app/commands";
import { searchBlock } from "../app/search";
import { CommandPalette } from "./CommandPalette";
import { useEffect, useRef, useState } from "react";
import { ToolbarButtons } from "./ToolbarButtons";
import { SimilarDialog } from "./dialogs/SimilarDialog";
import { UsageDialog, DupesDialog } from "./dialogs/SpaceDialogs";
import { useAppState, useController, useT } from "../app/context";
import { activeTabOf } from "../app/state";
import { isArchivePath, isSearchPath, parseRemotePath } from "../state/paths";
import { Icon, type IconName } from "./Icon";
import { TerminalShortcutHint } from "./ShortcutHint";
import { HeaderMenu, type HeaderMenuItem } from "./HeaderMenu";

export function Toolbar() {
  const [space, setSpace] = useState<{ kind: "usage" | "dupes" | "similar"; root: string } | null>(null);
  const state = useAppState(state => state);
  const bar = useRef<HTMLDivElement>(null);
  const [palette, setPalette] = useState(false);
  const [recent, setRecent] = useState<string[]>([]);
  const path = useAppState(state => activeTabOf(state, state.active).path);
  const connections = useAppState(state => state.connections);
  const remoteConnections = useAppState(state => state.remoteConnections);
  const showHidden = useAppState(state => state.showHidden);
  const terminal = useAppState(state => state.terminal);
  const quickView = useAppState(state => state.quickView);
  const controller = useController();
  const tr = useT();
  const remote = parseRemotePath(path);
  const current = remote ? remoteConnections[remote.id] : undefined;
  const connection = current ?? connections.find(e => e.connected) ?? connections[0];
  const connectionLabel = connection ? `${connection.profile.name} · ${connection.profile.protocol.toUpperCase()}` : tr("ssh.connections");
  const connectionState = connection ? tr(connection.connected ? "header.connected" : "ssh.disconnected") : "";
  const entry = (action: "import" | "connect", profile?: typeof connections[number]["profile"]) => controller.openDialog({ kind: "connections", entry: { action, profile } });
  const connectionItems: HeaderMenuItem[] = connections.map(({ profile, connected }): HeaderMenuItem => {
    const state = tr(connected ? "header.connected" : "ssh.disconnected");
    const toggle = tr(connected ? profile.protocol === "system" ? "system.unmount" : "ssh.disconnect" : "ssh.connect");
    return {
      label: profile.name, detail: `${profile.protocol.toUpperCase()} · ${state}`, connected,
      ariaLabel: `${profile.name} · ${profile.protocol.toUpperCase()} · ${state}`,
      submenu: [
        { label: toggle, ariaLabel: `${profile.name} — ${toggle}`, icon: connected ? "disconnect" : "connect", action: () => { if (connected && profile.protocol === "system") void controller.unmountPlace(`conn:${profile.id}`); else if (connected) void controller.disconnectConnection(profile.id); else entry("connect", profile); } },
        { label: `${tr("ssh.edit")} …`, ariaLabel: `${profile.name} — ${tr("ssh.edit")} …`, icon: "edit", action: () => { void controller.openConnectionEditor(profile); } },
      ],
    };
  });
  if (connections.length) connectionItems.push({ kind: "separator" });
  connectionItems.push(
    { label: tr("ssh.new"), icon: "plus", action: () => { void controller.openConnectionEditor(); } },
    { label: tr("ssh.import"), icon: "import", action: () => entry("import") },
    { label: tr("header.manageConnections"), icon: "list", action: () => controller.openDialog({ kind: "connections" }) },
  );
  const commands = createCommands(state, controller, tr, kind => controller.openTool(kind, path));
  const wideKey = commands.find(c => c.id === "widePane")!.shortcut;
  const tool = (id: string): HeaderMenuItem => {
    const command = commands.find(c => c.id === id)!;
    return { label: command.title, icon: command.icon, hint: command.shortcut, action: command.execute,
      disabled: !command.enabled(state), reason: tr((id === "search" && searchBlock(path)) || (isSearchPath(path) ? "search.reasonReadonly" : isArchivePath(path) ? "menu.reason.archive" : "menu.reason.select")) };
  };
  const tools: HeaderMenuItem[] = [
    { kind: "heading", label: tr("palette.tools") }, ...commands.filter(c => c.group === "tools").map(c => tool(c.id)),
    { label: tr("tools.manage"), icon: "settings", action: () => void controller.openSettings("werkzeuge") }, { kind: "separator" },
    tool("search"), { kind: "separator" },
    { kind: "heading", label: tr("menu.analyze") }, ...["usage", "dupes", "similar"].map(tool),
    { kind: "separator" }, { kind: "heading", label: tr("menu.edit") }, ...["multiRename", "sortRules", "compareDirs"].map(tool),
    { kind: "separator" }, tool("history"),
  ];
  useEffect(() => {
    const open = (event: Event) => setSpace((event as CustomEvent<NonNullable<typeof space>>).detail);
    document.addEventListener("dualfile:tool", open);
    return () => document.removeEventListener("dualfile:tool", open);
  }, []);
  const openPalette = () => {
    document.querySelector<HTMLElement>(`[data-pane="${state.active}"] [role="grid"]`)?.focus();
    setPalette(true);
  };
  useEffect(() => {
    document.addEventListener("dualfile:command-palette", openPalette);
    return () => document.removeEventListener("dualfile:command-palette", openPalette);
  }, [state.active]);
  const iconButton = (icon: IconName, label: string, title: string, action: () => void, pressed?: boolean) => <button type="button" className="header-icon" onMouseDown={e => e.preventDefault()} aria-label={label} title={title} aria-pressed={pressed} onClick={action}><Icon name={icon} /></button>;
  return <>
    <div ref={bar} className="bar header-toolbar bg-surface border-line" role="toolbar" aria-label={tr("ui.toolbar")}>
      <span className="brand text-muted"><Icon name="columns" /><span>{tr("app.title")}</span></span>
      {iconButton("sidebar", tr("sidebar.toggle"), tr("sidebar.toggle"), () => controller.command("toggleSidebar"), state.settings.sidebarMode !== "hidden")}
      {iconButton("hidden", tr("menu.view.hidden"), tr("tip.hidden"), () => controller.command("toggleHidden"), showHidden)}
      {iconButton("swap", tr("menu.view.swapPanes"), tr("tip.swapPanes"), () => controller.command("swapPanes"))}
      {iconButton("preview", tr("menu.view.quickView"), tr("tip.quickView"), () => controller.command("quickView"), quickView)}
      {iconButton("wide", tr("menu.view.widePane"), `${tr("tip.widePane")}${wideKey ? ` (${wideKey})` : ""}`, () => controller.command("widePane"), state.wide)}
      <TerminalShortcutHint>{iconButton("terminal", tr("menu.view.terminal"), tr("hint.terminal.title"), () => controller.command("terminal"), terminal)}</TerminalShortcutHint>
      <HeaderMenu label={tr("header.tools")} items={tools}><Icon name="tools" />{tr("header.tools")}</HeaderMenu>
      <ToolbarButtons commands={commands} bar={bar} />
      <button type="button" className="command-placeholder" onClick={openPalette} aria-haspopup="dialog" aria-expanded={palette}><Icon name="search" /><span>{tr("header.command")}</span><kbd>{tr("header.commandKey")}</kbd></button>
      <span className="sp" />
      <HeaderMenu className="connections-menu" label={`${connectionLabel}${connectionState ? ` · ${connectionState}` : ""}`} title={`${connectionLabel}${connectionState ? ` · ${connectionState}` : ""} (Ctrl+N)`} items={connectionItems}>
        {connection && <span className={`connection-dot ${connection.connected ? "connected" : "disconnected"}`} />}<Icon name="connect" /><span className="connection-name">{connectionLabel}</span>
      </HeaderMenu>
      {iconButton("settings", tr("menu.view.settings"), `${tr("tip.settings")} (Ctrl+,)`, () => controller.openSettings())}
    </div>
    {palette && <CommandPalette commands={commands} recent={recent} onRun={id => setRecent(previous => [id, ...previous.filter(item => item !== id)].slice(0, 5))} onClose={() => setPalette(false)} />}
    {space?.kind === "usage" && <UsageDialog root={space.root} onClose={() => setSpace(null)} />}
    {space?.kind === "similar" && <SimilarDialog root={space.root} onClose={() => setSpace(null)} />}
    {space?.kind === "dupes" && <DupesDialog root={space.root} onClose={() => setSpace(null)} />}
  </>;
}
