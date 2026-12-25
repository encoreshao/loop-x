import Foundation
import Testing
@testable import LoopXKit

/// Records what the controller asks the OS for, so the tests assert on holds, not on IOKit.
final class FakePower: PowerAssertion, @unchecked Sendable {
    var begun: [String] = []
    var ended: [UInt32] = []
    var refuse = false
    private var next: UInt32 = 1
    func begin(reason: String) -> UInt32? {
        guard !refuse else { return nil }
        begun.append(reason); defer { next += 1 }
        return next
    }
    func end(_ id: UInt32) { ended.append(id) }
}

@Suite struct KeepAwakeTests {
    func snap(loops: [String: String] = [:], topics: [String: String] = [:]) -> Snapshot {
        Snapshot(loops: loops.mapValues { LoopStatus(state: $0) }, topics: topics.mapValues { TopicStatus(state: $0) })
    }

    @Test func holdsOnceWhileALoopRunsNoMatterHowManySnapshotsArrive() {
        let power = FakePower(); let k = KeepAwake(power: power)
        for _ in 0..<3 { k.update(snapshot: snap(loops: ["issue-loop": "running"]), enabled: true, hot: false) }
        #expect(power.begun.count == 1)
        #expect(k.isHolding)
    }

    @Test func releasesWhenEverythingIsIdle() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, hot: false)
        k.update(snapshot: snap(loops: ["a": "idle"]), enabled: true, hot: false)
        #expect(power.ended == [1])
        #expect(!k.isHolding)
    }

    @Test func aRunningTopicAlsoHoldsButAFailedOrStaleTaskDoesNot() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["a": "failed", "b": "stale"]), enabled: true, hot: false)
        #expect(!k.isHolding)
        k.update(snapshot: snap(topics: ["news": "running"]), enabled: true, hot: false)
        #expect(k.isHolding)
    }

    @Test func turningTheSettingOffReleasesARunningHold() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, hot: false)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: false, hot: false)
        #expect(power.ended == [1])
        #expect(!k.isHolding)
    }

    @Test func noSnapshotYetHoldsNothing() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: nil, enabled: true, hot: false)
        #expect(power.begun.isEmpty)
    }

    @Test func aRefusedAssertionIsRetriedOnTheNextSnapshot() {
        let power = FakePower(); power.refuse = true
        let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, hot: false)
        #expect(!k.isHolding)
        power.refuse = false
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, hot: false)
        #expect(k.isHolding)
    }

    @Test func releaseDropsTheHoldAtQuit() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, hot: false)
        k.release()
        #expect(power.ended == [1])
        k.release()   // idempotent
        #expect(power.ended == [1])
    }

    @Test func theReasonNamesTheRunningTask() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: snap(loops: ["issue-loop": "running"]), enabled: true, hot: false)
        #expect(power.begun.first?.contains("issue-loop") == true)
    }

    @Test func alwaysHoldsWithNothingRunningAndKeepsOneHoldWhenALoopStarts() {
        let power = FakePower(); let k = KeepAwake(power: power)
        k.update(snapshot: nil, enabled: true, always: true, hot: false)
        #expect(k.isHolding)
        k.update(snapshot: snap(loops: ["a": "running"]), enabled: true, always: true, hot: false)
        k.update(snapshot: snap(loops: ["a": "idle"]), enabled: true, always: true, hot: false)
        #expect(power.begun.count == 1 && power.ended.isEmpty)
        k.update(snapshot: snap(loops: ["a": "idle"]), enabled: true, always: false, hot: false)
        #expect(power.ended == [1])
    }

    @Test func seriousHeatReleasesBothKindsOfHold() {
        for always in [false, true] {
            let power = FakePower(); let k = KeepAwake(power: power)
            let s = snap(loops: ["a": always ? "idle" : "running"])
            k.update(snapshot: s, enabled: true, always: always, hot: false, now: 0)
            #expect(k.isHolding)
            k.update(snapshot: s, enabled: true, always: always, hot: true, now: 5)
            #expect(!k.isHolding)
            #expect(power.ended == [1])
        }
    }

    @Test func holdsAgainOnlyAfterFiveCoolMinutes() {
        let power = FakePower(); let k = KeepAwake(power: power)
        func at(_ now: TimeInterval, hot: Bool) -> Bool {
            k.update(snapshot: nil, enabled: true, always: true, hot: hot, now: now); return k.isHolding
        }
        #expect(at(0, hot: false))
        #expect(!at(10, hot: true))
        #expect(!at(20, hot: false))
        #expect(!at(319, hot: false))
        #expect(at(320, hot: false))
    }

    @Test func aNewSpikeRestartsTheCoolDown() {
        var gate = HeatGate()
        func mayHold(hot: Bool, now: TimeInterval) -> Bool { gate.mayHold(hot: hot, now: now) }
        #expect(!mayHold(hot: true, now: 0))
        #expect(!mayHold(hot: false, now: 10))
        #expect(!mayHold(hot: true, now: 200))
        #expect(!mayHold(hot: false, now: 210))
        #expect(!mayHold(hot: false, now: 320))
        #expect(mayHold(hot: false, now: 510))
    }

    @Test func onlySeriousHeatOrWorseCounts() {
        #expect(!HeatGate.isHot(.nominal) && !HeatGate.isHot(.fair))
        #expect(HeatGate.isHot(.serious) && HeatGate.isHot(.critical))
    }

    @Test func stayAwakeOnPowerDefaultsOffAndPersists() {
        let name = "stay-\(UUID().uuidString)"
        let d = UserDefaults(suiteName: name)!
        #expect(!SettingsStore(defaults: d).stayAwakeOnPower)
        SettingsStore(defaults: d).stayAwakeOnPower = true
        #expect(SettingsStore(defaults: d).stayAwakeOnPower)
        d.removePersistentDomain(forName: name)
    }

    @Test func keepAwakeSettingDefaultsOnAndPersists() {
        let name = "awake-\(UUID().uuidString)"
        let d = UserDefaults(suiteName: name)!
        #expect(SettingsStore(defaults: d).keepAwakeWhileRunning)
        SettingsStore(defaults: d).keepAwakeWhileRunning = false
        #expect(!SettingsStore(defaults: d).keepAwakeWhileRunning)
        d.removePersistentDomain(forName: name)
    }
}
