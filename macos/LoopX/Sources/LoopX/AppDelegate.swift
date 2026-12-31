import AppKit
import SwiftUI
import LoopXKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model: AppModel
    let notifier = TaskNotifier()
    let island: IslandModel
    let notch: NotchController
    let status: StatusItemController
    let dashboard = DashboardWindowController()
    let hotkey = HotkeyManager()
    let updater = Updater()
    let scheduler: SchedulerRunner
    let settingsModel: SettingsModel
    let reminderPanel: ReminderPanelController
    private lazy var lifecycle: AppLifecycle? = model.backendConfig.loopxBinary.map {
        AppLifecycle(runLoopx: AppLifecycle.process($0), backend: model.backendConfig.backendService)
    }
    private var settingsWindow: NSWindow?

    override init() {
        let settings = SettingsStore()
        model = AppModel(settings: settings)
        island = IslandModel(app: model)
        notch = NotchController(model: model, island: island)
        status = StatusItemController(model: model)
        settingsModel = SettingsModel(store: settings, login: LaunchAtLogin(service: SMAppServiceAdapter(.mainApp)))
        reminderPanel = ReminderPanelController(model: model, settings: settingsModel)
        scheduler = SchedulerRunner(binary: model.backendConfig.loopxBinary, skipLowPower: {
            settings.pauseSchedulerOnLowPower
        })
        super.init()
        settingsModel.cli = model.backendConfig.loopxBinary.map { CLIInstaller(binary: $0.path) }
        settingsModel.bundledLoopxVersion = model.backendConfig.discovery.bundledVersion
        wire()
    }

    private func wire() {
        dashboard.baseURLProvider = { [weak self] in self?.model.lock?.baseURL }
        dashboard.modeProvider = { [weak self] in self?.settingsModel.dashboardWindow ?? .maximized }
        dashboard.statusProvider = { [weak self] in
            switch self?.model.connection {
            case .failed(let m)?: return (m, true)
            default: return ("Starting the backend…", false)
            }
        }
        dashboard.appVersion = settingsModel.appVersion
        dashboard.onNeedsBackend = { [weak self] in
            guard let self, self.model.lock == nil else { return }
            Task { await self.model.ensureBackend() }
        }
        model.openDashboard = { [weak self] in self?.dashboard.show() }
        model.openPage = { [weak self] p in self?.dashboard.open(path: p) }
        notifier.onActivate = { [weak self] in self?.dashboard.show() }
        model.onTaskNotifications = { [weak self] in self?.notifier.post($0) }
        let previous = model.onNotchChange
        model.onNotchChange = { [weak self] old, new in
            previous(old, new)
            // The Automations menu follows the sidebar's list: rebuild it when that list changes.
            if old.enabledLoops != new.enabledLoops || old.sidebarLoops != new.sidebarLoops, let self {
                NSApp.mainMenu = self.makeMainMenu()
            }
            self?.status.update(new)
            self?.dashboard.backendChanged()
        }
        status.onOpenDashboard = { [weak self] in self?.dashboard.show() }
        dashboard.onTheme = { [weak self] a, m in self?.settingsModel.applyTheme(accent: a, colorMode: m) }
        settingsModel.onThemeChange = { [weak self] in self?.applySettingsAppearance() }
        settingsModel.onOpenPage = { [weak self] p in self?.dashboard.open(path: p) }
        if updater.isEnabled { dashboard.onInstallUpdate = { [weak self] in self?.updater.checkForUpdates() } }
        if updater.isEnabled { settingsModel.onCheckForUpdates = { [weak self] in self?.updater.checkForUpdates() } }
        status.onOpenSettings = { [weak self] in self?.showSettings() }
        status.onOpenPage = { [weak self] p in self?.dashboard.open(path: p) }
        status.onRunLoop = { [weak self] l in self?.confirmAndRun(l) }
        if updater.isEnabled { status.onCheckForUpdates = { [weak self] in self?.updater.checkForUpdates() } }
        updater.snapshot = { [weak self] in self?.model.snapshot }
        model.onSnapshot = { [weak self] in self?.updater.snapshotChanged($0) }
        status.onToggleHidden = { [weak self] in self?.notch.toggleHidden() }
        status.isHidden = { [weak self] in self?.notch.isHidden ?? false }
        status.onModeChange = { [weak self] m in self?.settingsModel.displayMode = m }
        settingsModel.onChange = { [weak self] in
            guard let self else { return }
            self.notch.refresh()
            self.hotkey.register(self.settingsModel.hotkey)
            self.scheduler.setEnabled(self.settingsModel.runScheduler)
            self.model.refreshKeepAwake()
        }
        NotificationCenter.default.addObserver(forName: ProcessInfo.thermalStateDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.model.refreshKeepAwake() }
        }
        hotkey.onPress = { [weak self] in self?.notch.toggleHidden() }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)   // Dock icon and the app's own menu bar; the status item stays as a shortcut
        NSApp.mainMenu = makeMainMenu()
        notch.refresh()
        hotkey.register(settingsModel.hotkey)
        scheduler.setEnabled(settingsModel.runScheduler)
        notifier.requestAuthorization()
        model.refreshKeepAwake()
        if let lifecycle { DispatchQueue.global(qos: .utility).async { lifecycle.launched() } }
        model.start()
        if !settingsModel.launchAtLogin { dashboard.show() }
        offerCLIInstall()
        // The takeover prompt is modal-ish: ask once, as soon as discovery finds an older backend.
        Task { @MainActor in
            for await _ in model.$takeoverOffer.values {
                guard let offer = model.takeoverOffer else { continue }
                askTakeover(offer)
            }
        }
        Task { @MainActor in
            for await _ in model.$lock.values { dashboard.backendChanged() }
        }
        Task { @MainActor in
            for await _ in model.$connection.values { dashboard.refreshPlaceholder() }
        }
    }

    /// An accessory app has no menu bar of its own, but the key equivalents (⌘Q, ⌘W, ⌘C/⌘V, ⌘,)
    /// are dispatched through the main menu, so it must exist even while the bar is not shown.
    private func makeMainMenu() -> NSMenu {
        func item(_ title: String, _ action: Selector?, _ key: String, target: AnyObject? = nil,
                  _ flags: NSEvent.ModifierFlags = .command) -> NSMenuItem {
            let i = NSMenuItem(title: title, action: action, keyEquivalent: key)
            i.keyEquivalentModifierMask = flags; i.target = target
            return i
        }
        func submenu(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
            let m = NSMenu(title: title); items.forEach(m.addItem)
            let host = NSMenuItem(title: title, action: nil, keyEquivalent: ""); host.submenu = m
            return host
        }
        let main = NSMenu()
        let update = updater.isEnabled ? [item("Check for Updates…", #selector(checkForUpdatesFromMenu), "", target: self)] : []
        func page(_ e: DashboardMenu.Entry) -> NSMenuItem {
            let i = item(e.title, #selector(openPageFromMenu(_:)), "", target: self)
            i.setShortcut(e.shortcut)
            i.representedObject = e.path
            return i
        }
        func own(_ title: String, _ action: Selector) -> NSMenuItem {
            item(title, action, "", target: self).shortcut(DashboardMenu.developer[title])
        }
        // The Mac's usual order: the app, Edit, View, the app's own menus, Window, Help.
        main.addItem(submenu("LoopX", [
            item("About LoopX", #selector(NSApplication.orderFrontStandardAboutPanel(_:)), ""),
        ] + update + [
            .separator(),
            item("Settings…", #selector(openSettingsFromMenu), ",", target: self),
            own("Install Command Line Tool…", #selector(installCLIFromMenu)),
            .separator(),
            item("Hide LoopX", #selector(NSApplication.hide(_:)), "h"),
            item("Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            item("Show All", #selector(NSApplication.unhideAllApplications(_:)), ""),
            .separator(),
            item("Quit LoopX", #selector(NSApplication.terminate(_:)), "q"),
        ]))
        main.addItem(submenu("Edit", [
            item("Undo", Selector(("undo:")), "z"),
            item("Redo", Selector(("redo:")), "z", [.command, .shift]),
            .separator(),
            item("Cut", #selector(NSText.cut(_:)), "x"),
            item("Copy", #selector(NSText.copy(_:)), "c"),
            item("Paste", #selector(NSText.paste(_:)), "v"),
            item("Select All", #selector(NSText.selectAll(_:)), "a"),
        ]))
        main.addItem(submenu("View", [
            item("Reload Page", #selector(reloadPage), "r", target: self),
            .separator(),
            own("Open in Browser", #selector(openInBrowser)),
            own("Copy Dashboard URL", #selector(copyDashboardURL)),
        ]))
        main.addItem(submenu("Go", [
            item("Back", #selector(pageBack), "[", target: self),
            item("Forward", #selector(pageForward), "]", target: self),
            .separator(),
        ] + DashboardMenu.go.map { g in
            switch g {
            case .page(let e): return page(e)
            case .submenu(let title, let entries): return submenu(title, entries.map(page))
            case .separator: return .separator()
            }
        }))
        let sections = DashboardMenu.sections(enabled: model.notch.enabledLoops, sidebar: model.notch.sidebarLoops)
        if let loops = sections.first(where: { $0.title == "Automations" })?.entries {
            main.addItem(submenu("Automations", loops.prefix(1).map(page) + (loops.count > 1 ? [.separator()] : [])
                + loops.dropFirst().map(page)))
        }
        let window = submenu("Window", [
            item("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"),
            item("Zoom", #selector(NSWindow.performZoom(_:)), ""),
            item("Close", #selector(NSWindow.performClose(_:)), "w"),
            .separator(),
            item("Open Dashboard", #selector(openDashboardFromMenu), "d", target: self),
        ])
        main.addItem(window)
        let help = submenu("Help", DashboardMenu.links.map { l in
            let i = item(l.title, #selector(openLink(_:)), "", target: self)
            i.setShortcut(l.shortcut)
            i.representedObject = l.url
            return i
        } + [.separator(), own("Reveal ~/.loopx in Finder", #selector(revealHome))])
        main.addItem(help)
        NSApp.helpMenu = help.submenu
        return main
    }

    @objc private func checkForUpdatesFromMenu() { updater.checkForUpdates() }
    @objc private func openSettingsFromMenu() { showSettings() }
    @objc private func openDashboardFromMenu() { dashboard.show() }
    @objc private func openPageFromMenu(_ s: NSMenuItem) { if let p = s.representedObject as? String { dashboard.open(path: p) } }
    @objc private func openLink(_ s: NSMenuItem) { if let u = s.representedObject as? URL { NSWorkspace.shared.open(u) } }
    @objc private func reloadPage() { dashboard.reload() }
    @objc private func pageBack() { dashboard.goBack() }
    @objc private func pageForward() { dashboard.goForward() }
    private var dashboardURL: URL? { dashboard.currentURL ?? model.lock?.baseURL }
    @objc private func openInBrowser() { if let u = dashboardURL { NSWorkspace.shared.open(u) } }
    @objc private func copyDashboardURL() {
        guard let u = dashboardURL else { return }
        NSPasteboard.general.clearContents(); NSPasteboard.general.setString(u.absoluteString, forType: .string)
    }
    @objc private func revealHome() {
        let dir = ProcessInfo.processInfo.environment["LOOP_ENGINEERING_HOME"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".loopx")
        NSWorkspace.shared.activateFileViewerSelecting([dir])
    }
    @objc private func installCLIFromMenu() {
        settingsModel.refreshCLI()
        guard settingsModel.cli != nil else { return }
        switch settingsModel.cliStatus {
        case .notInstalled, .outdated: settingsModel.installCLI()
        case .installed, .conflict: break
        }
        showSettings()
    }

    /// `loopx://run/<loop>` and `loopx://open/<page>`; anything `LoopXURL` does not accept is ignored.
    func application(_ application: NSApplication, open urls: [URL]) {
        for case let action? in urls.map(LoopXURL.parse) {
            switch action {
            case .open(let path): dashboard.open(path: path)
            case .run(let loop): confirmAndRun(loop, fromLink: true)
            }
        }
    }

    /// Starting a loop acts on real GitLab, Slack or mail, so every entry point asks first.
    func confirmAndRun(_ loop: String, fromLink: Bool = false) {
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = IslandStarts.confirmText(loop: loop)
        a.informativeText = fromLink ? "This was requested by a loopx:// link." : ""
        a.addButton(withTitle: "Run")
        a.addButton(withTitle: "Cancel")
        guard a.runModal() == .alertFirstButtonReturn else { return }
        guard let lock = model.lock else { return showRunError(IslandAPIError.unreachable("no backend").message) }
        Task { @MainActor in
            do { try await IslandAPI(lock: lock).runLoop(loop) }
            catch let e as IslandAPIError { showRunError(e.message) }
            catch { showRunError(error.localizedDescription) }
        }
    }

    private func showRunError(_ message: String) {
        let a = NSAlert()
        a.alertStyle = .warning
        a.messageText = "Could not start the automation"
        a.informativeText = message
        a.runModal()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    /// Clicking the Dock icon with no window open brings the dashboard back.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { dashboard.show() }
        return true
    }

    /// One-time offer to put `loopx` on the PATH, so nobody has to link it by hand.
    private func offerCLIInstall() {
        let store = SettingsStore()
        settingsModel.refreshCLI()
        guard settingsModel.cli != nil, !store.cliPromptShown, settingsModel.cliStatus == .notInstalled else { return }
        store.cliPromptShown = true
        let a = NSAlert()
        a.messageText = "Install the loopx command?"
        a.informativeText = "This lets you run loopx from Terminal (for example loopx doctor). macOS will ask for your administrator password. You can also do it later from Settings."
        a.addButton(withTitle: "Install")
        a.addButton(withTitle: "Not Now")
        NSApp.activate(ignoringOtherApps: true)
        if a.runModal() == .alertFirstButtonReturn { settingsModel.installCLI() }
    }

    func applicationWillTerminate(_ notification: Notification) {
        hotkey.unregister(); scheduler.setEnabled(false); model.stop()
        lifecycle?.quit(backendPid: model.lock?.pid)
    }

    private func askTakeover(_ offer: TakeoverOffer) {
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = "A newer loopx backend is bundled"
        a.informativeText = "loopx \(offer.runningVersion) is already running, but this app includes \(offer.bundledVersion). Replace the running backend? Automations in progress will be interrupted."
        a.addButton(withTitle: "Replace")
        a.addButton(withTitle: "Keep Running Version")
        if a.runModal() == .alertFirstButtonReturn { model.acceptTakeover() } else { model.declineTakeover() }
    }

    /// Light/dark follows the dashboard's choice; "Auto" leaves the window on the system appearance.
    private func applySettingsAppearance() {
        settingsWindow?.appearance = settingsModel.colorMode.appearance
    }

    func showSettings() {
        dashboard.readTheme()
        if settingsWindow == nil {
            let w = NSWindow(contentRect: NSRect(origin: .zero, size: SettingsView.windowSize),
                             styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
            w.title = "LoopX Settings"
            w.titlebarAppearsTransparent = true
            w.titleVisibility = .hidden
            w.isMovableByWindowBackground = true
            w.contentView = NSHostingView(rootView: SettingsView(settings: settingsModel, app: model))
            w.isReleasedWhenClosed = false
            w.center()
            settingsWindow = w
            applySettingsAppearance()
        }
        NSApp.activate(ignoringOtherApps: true)
        settingsWindow?.makeKeyAndOrderFront(nil)
    }

    /// `LOOPX_APP_SELFTEST=1`: build the whole UI without a backend, lay it out, report, exit.
    func selfTest() -> Bool {
        var lines: [String] = []
        let screen = ScreenInfo(id: 1, frame: CGRect(x: 0, y: 0, width: 1512, height: 982), safeAreaTop: 32,
                                auxiliaryTopLeft: CGRect(x: 0, y: 950, width: 663, height: 32),
                                auxiliaryTopRight: CGRect(x: 849, y: 950, width: 663, height: 32))
        notch.screensProvider = { [screen] in [screen] }
        notch.refresh()
        lines.append("panel=\(NSStringFromRect(notch.panel.frame))")
        notch.setExpanded(true)
        notch.host_layoutForSelfTest()
        lines.append("expanded=\(NSStringFromRect(notch.panel.frame))")
        status.update(NotchState.idle)
        let menuOK = status.item.menu != nil
        dashboard.ensureWindow()
        let webOK = dashboard.webView != nil
        let settingsHost = NSHostingView(rootView: SettingsView(settings: settingsModel, app: model))
        settingsHost.layoutSubtreeIfNeeded()
        let panelLevel = notch.panel.level.rawValue
        let all = notch.panel.collectionBehavior.contains(.canJoinAllSpaces) && notch.panel.collectionBehavior.contains(.fullScreenAuxiliary)
        lines.append("backend=\(model.backendConfig.starter is SMAppServiceStarter ? "bundled-agent" : "process") bundledVersion=\(model.backendConfig.discovery.bundledVersion)")
        lines.append("level=\(panelLevel) spaces=\(all) menu=\(menuOK) web=\(webOK) settings=\(settingsHost.fittingSize)")
        print("LoopX selftest ok: " + lines.joined(separator: " "))
        return menuOK && webOK && all
    }
}

extension NotchController {
    func host_layoutForSelfTest() { panel.contentView?.layoutSubtreeIfNeeded() }
}

extension NSMenuItem {
    func setShortcut(_ s: DashboardMenu.Shortcut) {
        keyEquivalent = s.key
        var m: NSEvent.ModifierFlags = []
        if s.modifiers.contains(.command) { m.insert(.command) }
        if s.modifiers.contains(.shift) { m.insert(.shift) }
        if s.modifiers.contains(.option) { m.insert(.option) }
        if s.modifiers.contains(.control) { m.insert(.control) }
        keyEquivalentModifierMask = m
    }
    @discardableResult func shortcut(_ s: DashboardMenu.Shortcut?) -> NSMenuItem {
        if let s { setShortcut(s) }
        return self
    }
}
