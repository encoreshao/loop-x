import Foundation

/// The dashboard pages the Mac app's menus open. Sections follow the web sidebar's views, with
/// the views that otherwise take a click inside a page (Logs, Daemons, Cost, ...) as direct entries.
public enum DashboardMenu {
    /// A key equivalent, kept free of AppKit so it can be tested; the app maps it onto `NSMenuItem`.
    public struct Shortcut: Hashable, Sendable {
        public struct Modifiers: OptionSet, Hashable, Sendable {
            public let rawValue: Int
            public init(rawValue: Int) { self.rawValue = rawValue }
            public static let command = Modifiers(rawValue: 1)
            public static let shift = Modifiers(rawValue: 2)
            public static let option = Modifiers(rawValue: 4)
            public static let control = Modifiers(rawValue: 8)
        }
        public let key: String
        public let modifiers: Modifiers
        public init(_ key: String, _ modifiers: Modifiers = .command) { self.key = key; self.modifiers = modifiers }
    }

    public struct Entry: Equatable, Sendable {
        public let title: String
        public let path: String
        public let shortcut: Shortcut
        public init(_ title: String, _ path: String, _ shortcut: Shortcut) {
            self.title = title; self.path = path; self.shortcut = shortcut
        }
    }
    public struct Section: Equatable, Sendable {
        public let title: String
        public let entries: [Entry]
    }

    /// Not a bare "/": that opens the Office for those who last used it.
    public static let home = Entry("Home", "/?view=overview", Shortcut("0"))

    public static let sections: [Section] = [
        Section(title: "Home", entries: [
            home,
            Entry("Activity", "/?view=activity", Shortcut("1", [.command, .shift])),
            Entry("Needs You", "/needs-you", Shortcut("2", [.command, .shift])),
            Entry("Office", "/office", Shortcut("7", [.command, .shift])),
        ]),
        Section(title: "Tasks", entries: [
            Entry("All Tasks", "/tasks", Shortcut("t", [.command])),
        ]),
        Section(title: "Projects", entries: [
            Entry("All Projects", "/projects", Shortcut("7", [.command, .option])),
        ]),
        Section(title: "Bots", entries: [
            Entry("All Bots", "/bots", Shortcut("b", [.command])),
        ]),
        Section(title: "Automations", entries: [
            Entry("All Automations", "/loops", Shortcut("1", [.command])),
            Entry("Issues", "/loops/issue-loop", Shortcut("2", [.command])),
            Entry("Topic Monitor", "/loops/topic-loop", Shortcut("3", [.command])),
            Entry("Inbox Triage", "/loops/inbox-triage-loop", Shortcut("4", [.command])),
        ]),
        Section(title: "Insights", entries: [
            Entry("Runs", "/runs", Shortcut("1", [.command, .option])),
            Entry("History", "/runs?view=history", Shortcut("2", [.command, .option])),
            Entry("Logs", "/runs?view=logs", Shortcut("3", [.command, .option])),
            Entry("Analytics", "/insights", Shortcut("4", [.command, .option])),
            Entry("Cost", "/insights?view=cost", Shortcut("5", [.command, .option])),
            Entry("Budget", "/insights?view=budget", Shortcut("6", [.command, .option])),
            Entry("Harness", "/harness", Shortcut("8", [.command, .option])),
            Entry("Terminal", "/terminal", Shortcut("9", [.command, .option])),
        ]),
        Section(title: "Settings", entries: [
            Entry("Connectors", "/connectors", Shortcut("1", [.command, .control])),
            Entry("Appearance", "/settings", Shortcut("2", [.command, .control])),
            Entry("Daemons", "/settings?view=daemons", Shortcut("3", [.command, .control])),
            Entry("Skills", "/settings?view=skills", Shortcut("4", [.command, .control])),
            Entry("Chat Tools", "/settings?view=chat", Shortcut("5", [.command, .control])),
            Entry("Update", "/update", Shortcut("6", [.command, .control])),
        ]),
    ]

    /// The sections with the Automations section built like the sidebar: All Automations (⌘1), then `sidebar` (⌘2...⌘9 for the
    /// first eight, the rest without a shortcut). An older backend sends no `sidebar`: the enabled loops are listed
    /// instead, and with neither the built-in loops stay.
    public static func sections(enabled: [LoopRef], sidebar: [LoopRef]? = nil) -> [Section] {
        let listed: [LoopRef]
        if let sidebar { listed = sidebar } else if !enabled.isEmpty { listed = enabled } else { return sections }
        var entries = [Entry("All Automations", "/loops", Shortcut("1"))]
        for (i, l) in listed.enumerated() {
            let key = i < 8 ? String(i + 2) : ""
            entries.append(Entry(l.label, "/loops/\(l.name)", Shortcut(key)))
        }
        return sections.map { $0.title == "Automations" ? Section(title: "Automations", entries: entries) : $0 }
    }

    public enum GoItem: Equatable, Sendable {
        case page(Entry)
        case submenu(String, [Entry])
        case separator
    }

    /// The Go menu: every page but the automations, which have their own menu. Home's pages and the
    /// one-page views are plain items; Insights and Settings are submenus.
    public static let go: [GoItem] = {
        func pages(_ title: String) -> [Entry] { sections.first { $0.title == title }?.entries ?? [] }
        func named(_ title: String) -> [GoItem] { pages(title).map { .page(Entry(title, $0.path, $0.shortcut)) } }
        return pages("Home").map { .page($0) } + [.separator]
            + named("Tasks") + named("Projects") + named("Bots") + [.separator]
            + [.submenu("Insights", pages("Insights")), .submenu("Dashboard Settings", pages("Settings"))]
    }()

    /// The main views for the menu bar icon's menu, one entry each. Settings is left out: that menu has "Settings…".
    public static let views: [Entry] = sections.filter { $0.title != "Settings" }.compactMap { s in
        s.entries.first.map { Entry(s.title, $0.path, $0.shortcut) }
    }

    /// External links shown in the app's menus; they open in the default browser.
    public static let links: [(title: String, url: URL, shortcut: Shortcut)] = [
        ("GitHub Repository", URL(string: "https://github.com/encoreshao/loop-x")!, Shortcut("g", [.command, .option])),
        ("Releases", URL(string: "https://github.com/encoreshao/loop-x/releases")!, Shortcut("l", [.command, .option])),
        ("Report an Issue", URL(string: "https://github.com/encoreshao/loop-x/issues")!, Shortcut("i", [.command, .option])),
    ]

    /// Shortcuts for the app menus' own actions (the page-navigation ones are ⌘[ ⌘] ⌘R).
    public static let developer: [String: Shortcut] = [
        "Open in Browser": Shortcut("b", [.command, .shift]),
        "Copy Dashboard URL": Shortcut("c", [.command, .shift]),
        "Reveal ~/.loopx in Finder": Shortcut("r", [.command, .shift]),
        "Install Command Line Tool…": Shortcut("i", [.command, .shift]),
    ]

    public static func url(for path: String, base: URL) -> URL? {
        URL(string: path, relativeTo: base)?.absoluteURL
    }
}
