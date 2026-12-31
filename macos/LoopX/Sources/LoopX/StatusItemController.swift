import AppKit
import LoopXKit

@MainActor
final class StatusItemController: NSObject {
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let model: AppModel
    private let menu = NSMenu()
    var onOpenDashboard: () -> Void = {}
    var onOpenSettings: () -> Void = {}
    var onOpenPage: (String) -> Void = { _ in }
    var onCheckForUpdates: (() -> Void)?
    var onRunLoop: (String) -> Void = { _ in }
    var onToggleHidden: () -> Void = {}
    var onModeChange: (DisplayMode) -> Void = { _ in }
    var isHidden: () -> Bool = { false }

    init(model: AppModel) {
        self.model = model
        super.init()
        item.menu = menu
        menu.delegate = self
        update(model.notch)
    }

    func update(_ state: NotchState) {
        guard let button = item.button else { return }
        let img = NSImage(systemSymbolName: state.style.symbol, accessibilityDescription: "LoopX: \(state.title)")
        // Template images follow the menu bar's appearance; attention states are tinted so they stand out.
        switch state.kind {
        case .idle, .running:
            img?.isTemplate = true; button.contentTintColor = nil
            button.image = img
            button.toolTip = "LoopX – \(state.title)"
        default:
            let cfg = NSImage.SymbolConfiguration(paletteColors: [Self.color(state.style.accent)])
            button.image = img?.withSymbolConfiguration(cfg); img?.isTemplate = false
            button.toolTip = state.title
        }
        // The number of things that need the user sits beside the icon; the item is icon-sized when there are none.
        if let badge = StatusBadge.text(for: state) {
            button.title = " " + badge
            button.imagePosition = .imageLeft
            button.font = .monospacedDigitSystemFont(ofSize: NSFont.systemFontSize, weight: .semibold)
            button.toolTip = StatusBadge.tooltip(count: StatusBadge.count(for: state))
        } else {
            button.title = ""
            button.imagePosition = .imageOnly
        }
    }

    static func color(_ a: NotchAccent) -> NSColor {
        switch a {
        case .neutral: return .secondaryLabelColor
        case .blue: return .systemCyan
        case .orange: return .systemOrange
        case .green: return .systemGreen
        case .red: return .systemRed
        case .purple: return .systemPurple
        }
    }

    @objc private func openDashboard() { onOpenDashboard() }
    @objc private func openSettings() { onOpenSettings() }
    @objc private func openPage(_ s: NSMenuItem) { if let p = s.representedObject as? String { onOpenPage(p) } }
    @objc private func checkForUpdates() { onCheckForUpdates?() }
    @objc private func toggleHidden() { onToggleHidden() }
    @objc private func setMode(_ s: NSMenuItem) { if let m = DisplayMode(rawValue: s.representedObject as? String ?? "") { onModeChange(m) } }
    @objc private func quit() { NSApp.terminate(nil) }
}

extension StatusItemController: NSMenuDelegate {
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let st = model.notch
        if let notice = model.connection.notice {
            let i = NSMenuItem(title: notice, action: nil, keyEquivalent: ""); i.isEnabled = false
            i.image = Self.symbol("exclamationmark.circle", .systemOrange)
            menu.addItem(i); menu.addItem(.separator())
        }
        let waiting = StatusBadge.count(for: st)
        if waiting > 0 {
            page(StatusBadge.tooltip(count: waiting), "/needs-you", image: Self.symbol("bell.badge.fill", .systemOrange))
            menu.addItem(.separator())
        }
        let running = st.tasks.filter { $0.state == .running || $0.state == .queued }
        if !running.isEmpty {
            menu.addItem(.sectionHeader(title: "Now"))
            for t in running.prefix(5) {
                let on = t.state == .running
                page(t.title, "/tasks", detail: t.status(now: Date()),
                     image: Self.symbol(on ? "arrow.triangle.2.circlepath" : "clock", on ? .systemBlue : .secondaryLabelColor))
            }
        }
        let rows = LastRuns.rows(in: model.snapshot, now: Date())
        if !rows.isEmpty {
            menu.addItem(.sectionHeader(title: "Last Runs"))
            for r in rows {
                page(r.title, r.path, detail: r.when,
                     image: r.failed ? Self.symbol("xmark.octagon.fill", .systemRed) : Self.symbol("checkmark.circle", .secondaryLabelColor))
            }
        }
        if !running.isEmpty || !rows.isEmpty { menu.addItem(.separator()) }
        for a in st.approvals.prefix(3) {
            let t = a.title ?? a.id
            let allow = NSMenuItem(title: "Allow: \(t)", action: #selector(approve(_:)), keyEquivalent: "")
            allow.representedObject = a.id; allow.target = self; menu.addItem(allow)
            if a.id == st.approvals.first?.id { allow.setShortcut(.init("y")) }
            let deny = NSMenuItem(title: "Deny: \(t)", action: #selector(deny(_:)), keyEquivalent: "")
            deny.representedObject = a.id; deny.target = self; menu.addItem(deny)
            if a.id == st.approvals.first?.id { deny.setShortcut(.init("n")) }
            let changes = NSMenuItem(title: "Request Changes: \(t)…", action: #selector(requestChanges(_:)), keyEquivalent: "")
            changes.representedObject = a.id; changes.target = self; menu.addItem(changes)
        }
        if !st.approvals.isEmpty { menu.addItem(.separator()) }
        add("Open Dashboard", #selector(openDashboard), "d")
        let go = NSMenu()
        for e in DashboardMenu.views {
            let i = NSMenuItem(title: e.title, action: #selector(openPage(_:)), keyEquivalent: "")
            i.setShortcut(e.shortcut)
            i.representedObject = e.path; i.target = self; go.addItem(i)
        }
        let goHost = NSMenuItem(title: "Go to", action: nil, keyEquivalent: ""); goHost.submenu = go
        menu.addItem(goHost)
        let starts = IslandStarts.available(tasks: st.tasks, disabled: st.disabledLoops)
        if !starts.isEmpty {
            let run = NSMenu()
            for (n, s) in starts.prefix(9).enumerated() {
                let i = NSMenuItem(title: LoopNames.display(s.loop), action: #selector(runLoop(_:)), keyEquivalent: "")
                i.setShortcut(.init("\(n + 1)", [.control, .option]))
                i.representedObject = s.loop; i.target = self
                i.image = NSImage(systemSymbolName: s.symbol, accessibilityDescription: nil)
                run.addItem(i)
            }
            let host = NSMenuItem(title: "Run Now", action: nil, keyEquivalent: ""); host.submenu = run
            menu.addItem(host)
        }
        menu.addItem(.separator())
        let hide = add(isHidden() ? "Show Notch" : "Hide Notch", #selector(toggleHidden), "")
        hide.setShortcut(.init("h", [.command, .shift]))
        hide.isEnabled = model.settings.displayMode != .off
        let modes = NSMenu()
        for (n, (m, t)) in [(DisplayMode.notch, "Notch"), (.hud, "Floating Panel"), (.off, "Menu Bar Only")].enumerated() {
            let i = NSMenuItem(title: t, action: #selector(setMode(_:)), keyEquivalent: "")
            i.setShortcut(.init("\(n + 1)", [.control]))
            i.representedObject = m.rawValue; i.target = self
            i.state = model.settings.displayMode == m ? .on : .off
            modes.addItem(i)
        }
        let modeItem = NSMenuItem(title: "Show LoopX In", action: nil, keyEquivalent: ""); modeItem.submenu = modes
        menu.addItem(modeItem)
        menu.addItem(.separator())
        add("Settings…", #selector(openSettings), ",")
        if onCheckForUpdates != nil { add("Check for Updates…", #selector(checkForUpdates), "u") }
        add("Quit LoopX", #selector(quit), "q")
    }

    /// A row that opens a dashboard page: its name, and beside it in grey what there is to say about it.
    private func page(_ title: String, _ path: String, detail: String? = nil, image: NSImage?) {
        let i = NSMenuItem(title: title, action: #selector(openPage(_:)), keyEquivalent: "")
        if let detail {
            let short = detail.count > 40 ? detail.prefix(39) + "…" : detail[...]
            let t = NSMutableAttributedString(string: title, attributes: [.font: NSFont.menuFont(ofSize: 0)])
            t.append(NSAttributedString(string: "  \(short)", attributes: [
                .font: NSFont.menuFont(ofSize: NSFont.smallSystemFontSize), .foregroundColor: NSColor.secondaryLabelColor]))
            i.attributedTitle = t
        }
        i.image = image; i.representedObject = path; i.target = self
        menu.addItem(i)
    }

    private static func symbol(_ name: String, _ color: NSColor) -> NSImage? {
        NSImage(systemSymbolName: name, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(paletteColors: [color]))
    }

    @discardableResult
    private func add(_ title: String, _ sel: Selector, _ key: String) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: sel, keyEquivalent: key); i.target = self; menu.addItem(i); return i
    }
    @objc private func runLoop(_ s: NSMenuItem) { if let l = s.representedObject as? String { onRunLoop(l) } }
    @objc private func approve(_ s: NSMenuItem) { if let id = s.representedObject as? String { model.perform(.approve(id: id)) } }
    @objc private func deny(_ s: NSMenuItem) { if let id = s.representedObject as? String { model.perform(.deny(id: id)) } }
    @objc private func requestChanges(_ s: NSMenuItem) { if let id = s.representedObject as? String { model.perform(.requestChanges(id: id)) } }
}
