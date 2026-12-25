import Foundation
import IOKit.pwr_mgt

/// The OS power assertion, behind a seam so tests never touch IOKit.
public protocol PowerAssertion: Sendable {
    /// Returns an id to hand back to `end`, or nil when the system refused.
    func begin(reason: String) -> UInt32?
    func end(_ id: UInt32)
}

/// Stops system sleep on AC power only, lid closed included; on battery macOS ignores it. The display may
/// still sleep. The OS drops it when the app exits.
public struct IOKitPowerAssertion: PowerAssertion {
    public init() {}

    public func begin(reason: String) -> UInt32? {
        var id = IOPMAssertionID(0)
        let r = IOPMAssertionCreateWithName(kIOPMAssertionTypePreventSystemSleep as CFString,
                                            IOPMAssertionLevel(kIOPMAssertionLevelOn), reason as CFString, &id)
        return r == kIOReturnSuccess ? id : nil
    }

    public func end(_ id: UInt32) { IOPMAssertionRelease(IOPMAssertionID(id)) }
}

/// Lets go as soon as the Mac is hot, and allows a hold again only after it has been cool for a while.
/// The same rule as `HeatGate` in `crates/core/src/power.rs`.
public struct HeatGate {
    private let coolFor: TimeInterval
    private var wasHot = false
    private var coolSince: TimeInterval?

    public init(coolFor: TimeInterval = 300) { self.coolFor = coolFor }

    public static func isHot(_ state: ProcessInfo.ThermalState) -> Bool { state.rawValue >= ProcessInfo.ThermalState.serious.rawValue }

    /// `now` is `systemUptime`, which stands still during sleep, so sleep alone never counts as cooling down.
    public mutating func mayHold(hot: Bool, now: TimeInterval) -> Bool {
        if hot {
            wasHot = true; coolSince = nil
        } else if wasHot {
            let since = coolSince ?? now
            coolSince = since
            wasHot = now - since < coolFor
        }
        return !wasHot
    }
}

/// Keeps the Mac awake on power while a loop or topic is running, or the whole time with `always`, but never
/// while it is too hot. Feed it every snapshot; it holds at most one assertion and drops it as soon as neither applies.
public final class KeepAwake {
    private let power: PowerAssertion
    private var held: UInt32?
    private var heat = HeatGate()

    public init(power: PowerAssertion = IOKitPowerAssertion()) { self.power = power }

    public var isHolding: Bool { held != nil }

    public func update(snapshot: Snapshot?, enabled: Bool, always: Bool = false,
                       hot: Bool = HeatGate.isHot(ProcessInfo.processInfo.thermalState),
                       now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        guard heat.mayHold(hot: hot, now: now) else { release(); return }
        let running = enabled ? snapshot.flatMap { TaskNotifications.tasks(in: $0).first { $0.state == .running } } : nil
        guard running != nil || always else { release(); return }
        if held == nil { held = power.begin(reason: running.map { "LoopX: \($0.name) is running" } ?? "LoopX: stay awake on power") }
    }

    public func release() {
        guard let id = held else { return }
        held = nil
        power.end(id)
    }

    deinit { release() }
}
