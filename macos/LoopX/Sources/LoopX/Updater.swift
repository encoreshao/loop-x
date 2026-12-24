import AppKit
import LoopXKit
import Sparkle

/// Sparkle, started only when Info.plist carries a feed URL and an EdDSA public key
/// (see `UpdateConfig`; `build_loopx_app.sh` writes both). Without them there is no updater
/// and the menu items are hidden.
@MainActor
final class Updater: NSObject, @preconcurrency SPUUpdaterDelegate {
    private var controller: SPUStandardUpdaterController?
    private let gate = UpdateRelaunchGate()
    /// The latest snapshot, for what a relaunch would interrupt.
    var snapshot: () -> Snapshot? = { nil }

    var isEnabled: Bool { controller != nil }

    init(bundle: Bundle = .main) {
        super.init()
        if let info = bundle.infoDictionary, UpdateConfig(info: info) != nil {
            controller = SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: self, userDriverDelegate: nil)
        }
    }

    /// While a downloaded update waits for automations to finish, asks again instead of checking.
    func checkForUpdates() {
        guard gate.isWaiting else { controller?.checkForUpdates(nil); return }
        let running = UpdateRelaunchGate.running(in: snapshot())
        if running.isEmpty || askRestartNow(running) { gate.installNow() }
    }

    func snapshotChanged(_ s: Snapshot) { gate.update(s) }

    func updater(_ updater: SPUUpdater, shouldPostponeRelaunchForUpdate item: SUAppcastItem,
                 untilInvokingBlock installHandler: @escaping () -> Void) -> Bool {
        let running = UpdateRelaunchGate.running(in: snapshot())
        if running.isEmpty || askRestartNow(running) { return false }
        gate.wait(installHandler)
        // Sparkle leaves its "Install and Relaunch" window up, with no close button and a button that
        // no longer does anything. Checking for updates again is how to restart early.
        for w in NSApp.windows where w.windowController.map({ String(describing: type(of: $0)) }) == "SUStatusController" {
            w.orderOut(nil)
        }
        // They may have finished while the question was open.
        DispatchQueue.main.async { [weak self] in
            if let self, let s = self.snapshot() { self.gate.update(s) }
        }
        return true
    }

    private func askRestartNow(_ running: [String]) -> Bool {
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = "Restart LoopX to finish updating?"
        a.informativeText = UpdateRelaunchGate.question(running)
            + " LoopX can restart on its own once everything has finished."
        a.addButton(withTitle: "When Automations Finish")
        a.addButton(withTitle: "Restart Now")
        return a.runModal() == .alertSecondButtonReturn
    }
}
