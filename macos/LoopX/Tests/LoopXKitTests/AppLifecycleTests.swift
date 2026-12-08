import Foundation
import Testing
@testable import LoopXKit

@Suite struct AppLifecycleTests {
    @Test func quitStopsRunsThenUnregistersAndTerminatesTheBackend() {
        let r = Recorder<String>(); let service = FakeService(.enabled)
        let me = ProcessInfo.processInfo.processIdentifier
        AppLifecycle(runLoopx: { r.add($0.joined(separator: " ")) }, backend: service,
                     terminate: { r.add("kill \($0)") }).quit(backendPid: me)
        #expect(r.all == ["app quit", "kill \(me)"])
        #expect(service.calls == ["unregister"])
    }

    @Test func quitLeavesAnUnregisteredAgentAndADeadPidAlone() {
        let r = Recorder<String>(); let service = FakeService(.notRegistered)
        AppLifecycle(runLoopx: { r.add($0.joined(separator: " ")) }, backend: service,
                     terminate: { r.add("kill \($0)") }).quit(backendPid: 999_999)
        #expect(r.all == ["app quit"])
        #expect(service.calls.isEmpty)
    }

    @Test func launchResumesWhatQuitPaused() {
        let r = Recorder<String>()
        AppLifecycle(runLoopx: { r.add($0.joined(separator: " ")) }, backend: nil).launched()
        #expect(r.all == ["app launched"])
    }
}
