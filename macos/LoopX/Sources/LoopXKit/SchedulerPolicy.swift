import Foundation

/// What the app tells `loopx scheduler`, which decides itself whether the Mac is too hot or too low on power
/// to start automations nobody is waiting for.
public enum SchedulerPolicy {
    public static func environment(_ base: [String: String], skipLowPower: Bool) -> [String: String] {
        base.merging(["LOOPX_SKIP_LOW_POWER": skipLowPower ? "1" : "0"]) { $1 }
    }
}
