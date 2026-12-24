import Foundation
import Testing
@testable import LoopXKit

@Suite struct UpdateRelaunchGateTests {
    final class Count { var n = 0 }

    func snap(_ loops: [String: String] = [:], orchestrations: [String] = []) -> Snapshot {
        var s = Snapshot(loops: loops.mapValues { LoopStatus(state: $0) })
        s.orchestrations = orchestrations
        return s
    }

    @Test func onlyRunningWorkIsInterrupted() {
        #expect(UpdateRelaunchGate.running(in: nil).isEmpty)
        #expect(UpdateRelaunchGate.running(in: snap(["issue-loop": "idle", "topic-loop": "failed"])).isEmpty)
        #expect(UpdateRelaunchGate.running(in: snap(["issue-loop": "running"])) == [LoopNames.display("issue-loop")])
        #expect(UpdateRelaunchGate.running(in: snap(orchestrations: ["Port the parser"])) == ["Port the parser"])
    }

    @Test func installsOnceWhenTheLastRunFinishes() {
        let gate = UpdateRelaunchGate(); let c = Count()
        gate.wait { c.n += 1 }
        gate.update(snap(["a": "running"], orchestrations: ["x"]))
        gate.update(snap(["a": "idle"], orchestrations: ["x"]))
        #expect(c.n == 0 && gate.isWaiting)
        gate.update(snap(["a": "idle"]))
        gate.update(snap(["a": "idle"]))
        #expect(c.n == 1 && !gate.isWaiting)
    }

    @Test func installNowDoesNotWaitAndDoesNotRepeat() {
        let gate = UpdateRelaunchGate(); let c = Count()
        gate.wait { c.n += 1 }
        gate.installNow(); gate.installNow()
        gate.update(snap())
        #expect(c.n == 1)
    }

    @Test func nothingHappensWhenNoUpdateIsWaiting() {
        let gate = UpdateRelaunchGate()
        gate.update(snap()); gate.installNow()
        #expect(!gate.isWaiting)
    }

    @Test func theQuestionNamesTheWorkAndShortensALongList() {
        #expect(UpdateRelaunchGate.question(["GitLab"]) == "Still running: GitLab. Restarting now stops it.")
        #expect(UpdateRelaunchGate.question(["A", "B"]) == "Still running: A and B. Restarting now stops them.")
        #expect(UpdateRelaunchGate.question(["A", "B", "C", "D"]) == "Still running: A, B and 2 more. Restarting now stops them.")
    }

    @Test func theSnapshotCarriesRunningOrchestrationsAndOlderBackendsOmitThem() throws {
        let s = try Snapshot.decode(Data(#"{"orchestrations":[{"id":"x","title":"Port the parser"},{"id":"y"}]}"#.utf8))
        #expect(s.orchestrations == ["Port the parser", "y"])
        #expect(try Snapshot.decode(Data("{}".utf8)).orchestrations.isEmpty)
    }
}
