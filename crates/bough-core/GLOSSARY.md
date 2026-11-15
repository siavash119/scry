# Bough

General-purpose multi-window desktop browser shell with hierarchical Tree Style Tabs, container folders, private tabs and windows, navigation history, and pluggable custom views.

## Language

### Workspace & Windows

**BrowserShell**:
The multi-window browser runtime owning open application windows, cross-window tab drag-and-drop and tear-off, sidebar chrome, session persistence, closed history, and in-page search chrome.
_Avoid_: AppWrapper, WindowManager, BrowserFrame

**AppWindowState**:
An open browser window owning its own `TabTree`, sidebar visibility and address bar state, history and search bar state, and window geometry while sharing global tab sessions and closed history.
_Avoid_: WindowContext, SecondaryShell

**TabTree**:
The per-window hierarchical Tree Style Tab workspace owning root and nested child tabs, Container folders, active tab selection, and recursive `TabBadge` rollups.
_Avoid_: TabManager, TabWorkspace, SidebarState

**TabSubtree**:
A detached root tab and all of its recursive descendants with parent-child links intact, used for cross-window drag-and-drop, tear-off to a new window, and closed-tab snapshots.
_Avoid_: DetachedBranch, TabFragment

**TabBadge**:
A domain-neutral status indicator on a tab row representing primary unread counts, highlighted activity counts, or an alert label, rolled up across collapsed ancestor tabs and Container folders.
_Avoid_: UnreadPill, RowCounter

### Privacy & History

**PrivateTab**:
An ephemeral tab whose navigation state and view data exist exclusively in memory and are excluded from session persistence and normal closed-tab history; child tabs opened from a `PrivateTab` inherit its private status.
_Avoid_: IncognitoTab, EphemeralTab

**PrivateWindow**:
A browser window in which every tab is a `PrivateTab` and whose closed-tab and closed-window history lives in an isolated ephemeral stack cleared as soon as the last `PrivateWindow` closes.
_Avoid_: IncognitoWindow, StealthWindow

**ClosedTabEntry**:
A snapshot of a closed `TabSubtree` and its former parent/sibling position stored in the closed-tabs history stack for restoration.
_Avoid_: DeletedTab, TabBackup

**ClosedWindowEntry**:
A snapshot of a closed browser window's `TabTree` and geometry stored in the closed-windows history stack for restoration.
_Avoid_: WindowBackup, SavedWindowState

**RouteHistory**:
The per-tab back and forward stack of prior routes visited when a tab navigates in-place rather than opening a child tab.
_Avoid_: JumpList, BrowserBackStack

### Routing & Views

**BrowserHost**:
The seam satisfied by an embedding application to resolve address-bar input into `NavAction`s, manage per-tab domain state, render active tab views, and optionally participate in in-page search and Container overrides.
_Avoid_: AppDelegate, ShellController

**ViewRouter**:
A `BrowserHost` adapter that composes multiple independent `ViewPlugin`s in a single browser, dispatching URLs, tab states, and view rendering to whichever plugin owns a tab's route.
_Avoid_: PluginManager, ViewRegistry

**ViewPlugin**:
A self-contained view module registered with a `ViewRouter` that claims matching URL patterns and owns the state, messages, and rendering for its tabs.
_Avoid_: TabApplet, SubApp

**NavAction**:
A declarative navigation intent returned by URL submission or view interaction specifying whether to open a child tab (replacing an empty Blank tab), open in the background, focus an existing matching tab within the same privacy scope, or replace the active tab in-place.
_Avoid_: RouteCommand, OpenPolicy
