import Foundation

/// What LoopX starts and stops with itself, so nothing it runs outlives it: on quit, every loop run and
/// the Slack listener (`loopx app quit`), then the backend; on launch, the Slack listener again.
public struct AppLifecycle: Sendable {
    public typealias RunLoopx = @Sendable ([String]) -> Void
    let runLoopx: RunLoopx
    /// The bundled backend agent; nil for unbundled runs.
    let backend: ServiceRegistering?
    let terminate: @Sendable (Int32) -> Void

    public init(runLoopx: @escaping RunLoopx, backend: ServiceRegistering?,
                terminate: @escaping @Sendable (Int32) -> Void = { kill($0, SIGTERM) }) {
        self.runLoopx = runLoopx; self.backend = backend; self.terminate = terminate
    }

    public func launched() { runLoopx(["app", "launched"]) }

    /// Unregistering stops the agent and keeps launchd from starting it at the next login; the next
    /// launch registers it again. `backendPid` covers a backend the app spawned itself.
    public func quit(backendPid: Int32?) {
        runLoopx(["app", "quit"])
        if let backend, backend.status == .enabled || backend.status == .requiresApproval { try? backend.unregister() }
        if let backendPid, backendPid > 1, LockFile.isProcessAlive(backendPid) { terminate(backendPid) }
    }

    /// Runs `binary args...` to completion with the agent CLIs' PATH.
    public static func process(_ binary: URL) -> RunLoopx {
        { args in
            let p = Process()
            p.executableURL = binary
            p.arguments = args
            var env = ProcessInfo.processInfo.environment
            env["PATH"] = "/opt/homebrew/bin:/usr/local/bin:\(NSHomeDirectory())/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
            p.environment = env
            p.standardInput = FileHandle.nullDevice
            p.standardOutput = FileHandle.nullDevice; p.standardError = FileHandle.nullDevice
            guard (try? p.run()) != nil else { return }
            p.waitUntilExit()
        }
    }
}
