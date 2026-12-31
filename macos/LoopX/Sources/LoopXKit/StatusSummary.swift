import Foundation

/// The menu bar item's number: how many approvals are waiting for the user.
public enum StatusBadge {
    /// Everything that needs the user; never fewer than the approvals waiting,
    /// so a backend without `needs_you` still shows those.
    public static func count(for state: NotchState) -> Int { max(state.needsYou, state.approvals.count) }

    public static func text(for state: NotchState) -> String? {
        let n = count(for: state)
        return n == 0 ? nil : (n > 9 ? "9+" : String(n))
    }

    public static func tooltip(count: Int) -> String { count == 1 ? "1 thing needs you" : "\(count) things need you" }
}

/// One row per automation that is not running, saying how it last ended, for the menu bar icon's menu.
public enum LastRuns {
    public static let maxLines = 4

    public struct Row: Equatable, Sendable {
        public var title: String
        /// "Failed 16m ago", "Ran 2h ago".
        public var when: String
        public var failed: Bool
        /// The dashboard page the row opens: the failure in Needs you, else the automation.
        public var path: String
    }

    /// Failures first, so newer runs never push one out; then the most recent.
    public static func rows(in s: Snapshot, now: Date) -> [Row] {
        let rows: [(at: Date, name: String, row: Row)] = s.loops.compactMap { name, l in
            guard l.state != "running", let at = l.updatedAt.flatMap(Timestamps.parse) else { return nil }
            let path = LoopNames.isJob(name) ? "/runs" : l.isFailure ? failurePath(name) : "/loops/\(name)"
            return (at, name, Row(title: LoopNames.display(name), when: when(failed: l.isFailure, at: at, now: now),
                                  failed: l.isFailure, path: path))
        }
        return rows.sorted {
            if $0.row.failed != $1.row.failed { return $0.row.failed }
            return ($1.at, $0.name) < ($0.at, $1.name)
        }.prefix(maxLines).map(\.row)
    }

    /// Where a failed automation's log and its answers are.
    public static func failurePath(_ loop: String) -> String { "/needs-you?log=\(loop)" }

    static func when(failed: Bool, at: Date, now: Date) -> String {
        (failed ? "Failed " : "Ran ") + relative(from: at, to: now)
    }

    public static func relative(from date: Date, to now: Date) -> String {
        let s = now.timeIntervalSince(date)
        switch s {
        case ..<60: return "just now"
        case ..<3600: return "\(Int(s / 60))m ago"
        case ..<86400: return "\(Int(s / 3600))h ago"
        default: return "\(Int(s / 86400))d ago"
        }
    }
}
