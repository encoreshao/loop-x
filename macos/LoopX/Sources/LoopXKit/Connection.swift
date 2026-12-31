import Foundation

/// How the app stands with its backend. The event stream decides whether it is connected; finding or
/// starting a backend only says that one is there to connect to.
public enum Connection: Equatable, Sendable {
    case starting
    case connected
    case reconnecting(String)
    case failed(String)

    public var text: String {
        switch self {
        case .starting: return "Starting LoopX…"
        case .connected: return "Connected"
        case .reconnecting(let r): return "Reconnecting (\(r))"
        case .failed(let m): return m
        }
    }

    /// What to tell the user in the panel and the menu; nil while all is well.
    public var notice: String? {
        switch self {
        case .connected: return nil
        case .reconnecting: return "Reconnecting…"
        case .starting, .failed: return text
        }
    }

    public mutating func streamConnected() { self = .connected }

    /// A recovery can finish after the stream has reconnected on its own: that stays connected.
    public mutating func backendReady() { if self != .connected { self = .starting } }
}
