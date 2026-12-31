import CoreGraphics
import Foundation
import Testing
@testable import LoopXKit

private let now = Date(timeIntervalSince1970: 1_800_000_000)
private func ago(_ s: TimeInterval) -> String { ISO8601DateFormatter().string(from: now.addingTimeInterval(-s)) }

@Suite struct ConnectionTests {
    @Test func aBackendFoundAfterTheStreamIsBackDoesNotHideThatItIsConnected() {
        var c = Connection.starting
        c.streamConnected()
        c.backendReady()   // the recovery finishes after the stream reconnected on its own
        #expect(c == .connected)
    }

    @Test func aReadyBackendIsStartingUntilTheStreamConnects() {
        var c = Connection.failed("no backend")
        c.backendReady()
        #expect(c == .starting)
        c.streamConnected()
        #expect(c == .connected)
        #expect(c.notice == nil)
    }

    @Test func aProblemReadsAsASentence() {
        #expect(Connection.starting.notice == "Starting LoopX…")
        #expect(Connection.reconnecting("timed out").notice == "Reconnecting…")
        #expect(Connection.failed("port in use").notice == "port in use")
    }
}

@Suite struct GoMenuTests {
    private var pages: [DashboardMenu.Entry] {
        DashboardMenu.go.flatMap { item -> [DashboardMenu.Entry] in
            switch item {
            case .page(let e): return [e]
            case .submenu(_, let es): return es
            case .separator: return []
            }
        }
    }

    @Test func everyPageOutsideAutomationsIsInTheGoMenuOnceWithItsShortcut() {
        let expected = DashboardMenu.sections.filter { $0.title != "Automations" }.flatMap(\.entries)
        #expect(pages.map(\.path) == expected.map(\.path))
        #expect(pages.map(\.shortcut) == expected.map(\.shortcut))
    }

    @Test func aViewWithOnePageIsAPlainItemNamedAfterTheView() {
        let titles = DashboardMenu.go.compactMap { if case .page(let e) = $0 { return e.title } else { return nil } }
        #expect(titles == ["Home", "Activity", "Needs You", "Office", "Tasks", "Projects", "Bots"])
        let subs = DashboardMenu.go.compactMap { if case .submenu(let t, _) = $0 { return t } else { return nil } }
        #expect(subs == ["Insights", "Dashboard Settings"])
    }

    @Test func theMenuBarIconListsEachMainViewOnce() {
        #expect(DashboardMenu.views.map(\.title) == ["Home", "Tasks", "Projects", "Bots", "Automations", "Insights"])
        #expect(DashboardMenu.views.map(\.path) == ["/?view=overview", "/tasks", "/projects", "/bots", "/loops", "/runs"])
    }
}

@Suite struct StatusRowsTests {
    @Test func rowsUseNamesAndOpenTheirPage() {
        let s = Snapshot(loops: ["meeting-prep-loop": LoopStatus(state: "idle", updatedAt: ago(20)),
                                 "mr-review-loop": LoopStatus(state: "failed", updatedAt: ago(960))])
        let rows = LastRuns.rows(in: s, now: now)
        #expect(rows.map(\.title) == ["MR Review", "Meeting Prep"], "a failure comes first")
        #expect(rows.map(\.when) == ["Failed 16m ago", "Ran just now"])
        #expect(rows.map(\.path) == ["/needs-you?log=mr-review-loop", "/loops/meeting-prep-loop"])
    }

    @Test func aJobOpensTheRunsPage() {
        let s = Snapshot(loops: ["release-mr": LoopStatus(state: "idle", updatedAt: ago(60))])
        #expect(LastRuns.rows(in: s, now: now).map(\.path) == ["/runs"])
    }

    @Test func aFailureIsNotPushedOutByNewerRuns() {
        var loops = ["old-loop": LoopStatus(state: "failed", updatedAt: ago(90_000))]
        for i in 0..<6 { loops["l\(i)"] = LoopStatus(state: "idle", updatedAt: ago(TimeInterval(60 * (i + 1)))) }
        let rows = LastRuns.rows(in: Snapshot(loops: loops), now: now)
        #expect(rows.count == LastRuns.maxLines)
        #expect(rows.first?.title == "Old")
    }
}

@Suite struct PanelWordingTests {
    @Test func aFailureNamesTheAutomationAndOffersTheReason() {
        let s = Snapshot(appState: .failed, loops: ["mr-review-loop": LoopStatus(state: "failed", updatedAt: ago(960))])
        let n = NotchState.make(from: s, now: now)
        #expect(n.title == "MR Review failed")
        #expect(n.subtitle == "16m ago")
        #expect(n.actions == [.seeFailure(loop: "mr-review-loop"), .openDashboard])
    }

    @Test func severalFailuresAreCountedAndNamed() {
        let s = Snapshot(loops: ["mr-review-loop": LoopStatus(state: "failed"), "issue-loop": LoopStatus(state: "stale")])
        let n = NotchState.make(from: s, now: now)
        #expect(n.title == "2 automations failed")
        #expect(n.subtitle == "Issues, MR Review")
    }

    @Test func aFailureWithoutANameStillReads() {
        let n = NotchState.make(from: Snapshot(appState: .failed), now: now)
        #expect(n.title == "An automation failed")
        #expect(n.actions == [.openDashboard])
    }

    @Test func idleSaysWhatRanLast() {
        let s = Snapshot(loops: ["meeting-prep-loop": LoopStatus(state: "idle", updatedAt: ago(20)),
                                 "issue-loop": LoopStatus(state: "idle", updatedAt: ago(7200))])
        let n = NotchState.make(from: s, now: now)
        #expect(n.title == "Nothing running")
        #expect(n.subtitle == "Meeting Prep ran just now")
        #expect(NotchState.make(from: Snapshot(), now: now).subtitle == nil)
    }

    @Test func aTileSaysWhenItLastRan() {
        let s = Snapshot(loops: ["a": LoopStatus(state: "idle", updatedAt: ago(720)), "b": LoopStatus(state: "idle"),
                                 "c": LoopStatus(state: "failed", updatedAt: ago(960)),
                                 "d": LoopStatus(state: "running", currentIssue: "web #7")],
                         topics: ["t": TopicStatus(state: "idle", updatedAt: ago(3600))])
        let status = Dictionary(uniqueKeysWithValues: TaskNotifications.tasks(in: s).map { ($0.name, $0.status(now: now)) })
        #expect(status == ["a": "Ran 12m ago", "b": "Not run yet", "c": "Failed 16m ago", "d": "web #7", "t": "Ran 1h ago"])
    }
}

@Suite struct PanelHeightTests {
    @Test func theHoverPanelIsAsTallAsItsTiles() {
        let h = { NotchLayout.contentHeight(tiles: $0, notice: false) }
        #expect(h(1) == h(2))
        #expect(h(4) - h(2) == NotchLayout.tileHeight + NotchLayout.tileSpacing)
        #expect(h(NotchLayout.maxTiles) == h(NotchLayout.maxTiles + 7), "extra tiles are counted, not drawn")
        #expect(h(0) < h(3))
        #expect(NotchLayout.contentHeight(tiles: 4, notice: true) > h(4))
    }
}
