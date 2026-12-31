import Foundation

public enum NotchKind: String, Equatable, Sendable, CaseIterable {
    case idle, running, escalate, mrOpened, failed, awaitingApproval
}

public enum NotchAccent: String, Equatable, Sendable { case neutral, blue, orange, green, red, purple }

public struct NotchStyle: Equatable, Sendable {
    public var accent: NotchAccent
    /// SF Symbol name, shared by the notch and the menu bar item.
    public var symbol: String
    public var pulses: Bool
    /// Alert states pop the notch open on their own; the rest wait for a hover.
    public var autoExpands: Bool
    /// Seconds before an auto-expanded alert folds back; nil = stays until acted on.
    public var autoCollapseAfter: TimeInterval?

    public init(accent: NotchAccent, symbol: String, pulses: Bool, autoExpands: Bool, autoCollapseAfter: TimeInterval?) {
        self.accent = accent; self.symbol = symbol; self.pulses = pulses
        self.autoExpands = autoExpands; self.autoCollapseAfter = autoCollapseAfter
    }
}

public enum NotchAction: Equatable, Sendable {
    case approve(id: String)
    case deny(id: String)
    /// Asks for review notes, then sends the work back to the agent.
    case requestChanges(id: String)
    case openMergeRequest(URL)
    case openDashboard
    /// Opens the failed automation in Needs you, with its log.
    case seeFailure(loop: String)
    case dismiss(alertKey: String)
    /// Resumes the escalated issue's agent conversation in Terminal (a Needs you item id).
    case continueInTerminal(id: String)
}

public struct NotchState: Equatable, Sendable {
    public var kind: NotchKind
    public var title: String
    public var subtitle: String?
    public var style: NotchStyle
    public var actions: [NotchAction]
    public var approvals: [Approval]
    /// Identity of the alert shown (for dismiss), nil for non-alert states.
    public var alertKey: String?
    /// Every loop and topic with its status and current message, running first.
    public var tasks: [NotchTask] = []
    /// How many things wait on the user (the backend's `needs_you.count`).
    public var needsYou: Int = 0
    /// Loops turned off in the registry; the island's start buttons and the Automations menu leave them out.
    public var disabledLoops: Set<String> = []
    /// The enabled loops in the sidebar's order; the Mac Automations menu lists exactly these.
    public var enabledLoops: [LoopRef] = []
    /// The sidebar's loop list, when the backend sends one; the Automations menu follows it.
    public var sidebarLoops: [LoopRef]?

    public static let alertWindow: TimeInterval = 120

    public static let idle = NotchState.make(from: Snapshot(), now: Date())

    /// Maps a snapshot to what the notch shows. Priority: pending approval, fresh attention,
    /// failure, running, idle. `attention` lingers for 15 minutes on the backend; the notch only
    /// pops for `alertWindow` seconds and never again once dismissed.
    public static func make(from s: Snapshot, now: Date, dismissed: Set<String> = [],
                            alertWindow: TimeInterval = NotchState.alertWindow) -> NotchState {
        var state = headline(from: s, now: now, dismissed: dismissed, alertWindow: alertWindow)
        state.tasks = TaskNotifications.tasks(in: s)
        state.needsYou = s.needsYou.count
        state.disabledLoops = s.disabledLoops
        state.enabledLoops = s.enabledLoops
        state.sidebarLoops = s.sidebarLoops
        return state
    }

    private static func headline(from s: Snapshot, now: Date, dismissed: Set<String>,
                                 alertWindow: TimeInterval) -> NotchState {
        // Stable: a run waiting on its merge request comes before any profile or guide proposal.
        let open = s.approvals.pending.filter(\.isPending)
        let pending = open.filter { !$0.isProposal } + open.filter(\.isProposal)
        if s.appState == .awaitingApproval || !pending.isEmpty {
            let first = pending.first
            let sub: String?
            if pending.count > 1 { sub = "\(pending.count) approvals waiting" }
            else { sub = first.map { describe(project: $0.project, iid: $0.issueIid, fallback: $0.title) } }
            var actions: [NotchAction] = []
            if let first { actions = [.approve(id: first.id), .deny(id: first.id)] }
            return NotchState(kind: .awaitingApproval, title: first?.prompt ?? "Approve merge request?", subtitle: sub,
                              style: NotchStyle(accent: .purple, symbol: "hand.raised.fill", pulses: true,
                                                autoExpands: true, autoCollapseAfter: nil),
                              actions: actions, approvals: pending, alertKey: nil)
        }

        if let a = s.attention, !dismissed.contains(a.key), isFresh(a, now: now, window: alertWindow) {
            let who = describe(project: a.project, iid: a.issueIid, fallback: nil)
            switch a.kind {
            case .escalated:
                let resume = NeedsYouItem.resumable(in: s.needsYou.items, project: a.project, iid: a.issueIid)
                return alert(.escalate, "Needs your attention", a.summary ?? who, .orange,
                             "exclamationmark.triangle.fill", key: a.key,
                             extra: (resume.map { [NotchAction.continueInTerminal(id: $0)] } ?? []) + [.openDashboard])
            case .mrOpened:
                var extra: [NotchAction] = []
                if let url = a.mrURL.flatMap(URL.init(string:)), ["http", "https"].contains(url.scheme?.lowercased()) {
                    extra.append(.openMergeRequest(url))
                }
                extra.append(.openDashboard)
                return alert(.mrOpened, "Merge request opened", who, .green, "checkmark.circle.fill",
                             key: a.key, extra: extra)
            case .failed:
                return alert(.failed, "Run failed", a.summary ?? who, .red, "xmark.octagon.fill",
                             key: a.key, extra: [.openDashboard])
            }
        }

        if s.appState == .failed || s.loops.values.contains(where: \.isFailure) {
            let failed = s.loops.filter { $0.value.isFailure }.sorted { $0.key < $1.key }
            let title: String, sub: String?
            if failed.count > 1 {
                title = "\(failed.count) automations failed"
                sub = failed.map { LoopNames.display($0.key) }.joined(separator: ", ")
            } else if let one = failed.first {
                title = "\(LoopNames.display(one.key)) failed"
                sub = one.value.updatedAt.flatMap(Timestamps.parse).map { LastRuns.relative(from: $0, to: now) }
            } else {
                title = "An automation failed"
                sub = nil
            }
            let see = failed.first { !LoopNames.isJob($0.key) }.map { [NotchAction.seeFailure(loop: $0.key)] } ?? []
            return NotchState(kind: .failed, title: title, subtitle: sub,
                              style: NotchStyle(accent: .red, symbol: "xmark.octagon.fill", pulses: false,
                                                autoExpands: false, autoCollapseAfter: nil),
                              actions: see + [.openDashboard], approvals: [], alertKey: nil)
        }

        let all = TaskNotifications.tasks(in: s)
        let running = all.filter { $0.state == .running }
        let waiting = all.filter { $0.state == .queued }
        if s.appState == .running || !running.isEmpty || !waiting.isEmpty {
            var title: String, sub: String?
            if running.count > 1 {
                title = "\(running.count) tasks running"
                sub = running.map(\.title).joined(separator: ", ")
            } else if let one = running.first {
                title = "\(one.title) running"
                sub = one.detail
            } else if let next = waiting.first {
                title = "\(waiting.count) queued"
                sub = next.title
            } else {
                title = "Running"
                sub = nil
            }
            if !running.isEmpty, !waiting.isEmpty {
                sub = [sub, "\(waiting.count) queued"].compactMap { $0 }.joined(separator: " · ")
            }
            return NotchState(kind: .running, title: title, subtitle: sub,
                              style: NotchStyle(accent: .blue, symbol: "arrow.triangle.2.circlepath", pulses: true,
                                                autoExpands: false, autoCollapseAfter: nil),
                              actions: [.openDashboard], approvals: [], alertKey: nil)
        }

        let last = all.filter { $0.updatedAt != nil }.max { $0.updatedAt! < $1.updatedAt! }
        let ran = last.map { "\($0.title) ran \(LastRuns.relative(from: $0.updatedAt!, to: now))" }
        return NotchState(kind: .idle, title: "Nothing running", subtitle: ran,
                          style: NotchStyle(accent: .neutral, symbol: "circle.dotted", pulses: false,
                                            autoExpands: false, autoCollapseAfter: nil),
                          actions: [.openDashboard], approvals: [], alertKey: nil)
    }

    private static func alert(_ kind: NotchKind, _ title: String, _ sub: String?, _ accent: NotchAccent,
                              _ symbol: String, key: String, extra: [NotchAction]) -> NotchState {
        NotchState(kind: kind, title: title, subtitle: sub,
                   style: NotchStyle(accent: accent, symbol: symbol, pulses: false, autoExpands: true,
                                     autoCollapseAfter: 8),
                   actions: extra + [.dismiss(alertKey: key)], approvals: [], alertKey: key)
    }

    private static func isFresh(_ a: Attention, now: Date, window: TimeInterval) -> Bool {
        guard let d = a.date else { return true }  // unparseable timestamp: show rather than hide
        return now.timeIntervalSince(d) <= window
    }

    static func describe(project: String?, iid: Int?, fallback: String?) -> String {
        switch (project, iid) {
        case let (p?, i?): return "\(p) #\(i)"
        case let (p?, nil): return p
        case let (nil, i?): return "#\(i)"
        default: return fallback ?? ""
        }
    }
}
