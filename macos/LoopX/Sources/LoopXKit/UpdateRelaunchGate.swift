import Foundation

/// Holds a downloaded update back while something is running, because relaunching LoopX stops every
/// automation and orchestration (`AppLifecycle.quit`). Feed it every snapshot.
public final class UpdateRelaunchGate {
    private var install: (() -> Void)?

    public init() {}

    public var isWaiting: Bool { install != nil }

    /// What a relaunch would stop right now, by name.
    public static func running(in snapshot: Snapshot?) -> [String] {
        guard let snapshot else { return [] }
        return TaskNotifications.tasks(in: snapshot).filter { $0.state == .running }.map(\.title) + snapshot.orchestrations
    }

    public static func question(_ running: [String]) -> String {
        let names: String
        switch running.count {
        case 0...1: names = running.first ?? "nothing"
        case 2: names = "\(running[0]) and \(running[1])"
        default: names = "\(running[0]), \(running[1]) and \(running.count - 2) more"
        }
        return "Still running: \(names). Restarting now stops \(running.count > 1 ? "them" : "it")."
    }

    public func wait(_ install: @escaping () -> Void) { self.install = install }

    public func update(_ snapshot: Snapshot) {
        if isWaiting, Self.running(in: snapshot).isEmpty { installNow() }
    }

    public func installNow() {
        let run = install
        install = nil
        run?()
    }
}
