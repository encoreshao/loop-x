import Foundation
import Testing
@testable import LoopXKit

@Suite struct RemindersTests {
    let t0 = Date(timeIntervalSince1970: 1_800_000_000)
    let fmt = ISO8601DateFormatter()

    func meeting(_ key: String, startIn: TimeInterval, minutes: TimeInterval = 45,
                 join: String? = "https://meet.google.com/abc", location: String = "") -> Meeting {
        Meeting(key: key, title: key, start: t0.addingTimeInterval(startIn), end: t0.addingTimeInterval(startIn + minutes * 60),
                joinURL: join.flatMap(URL.init(string:)), eventURL: URL(string: "https://calendar.google.com/e"),
                location: location, invited: 9)
    }

    func snap(meetings: [Meeting] = [], reminders: [NoteReminder] = [], approvals: [Approval] = []) -> Snapshot {
        var s = Snapshot(approvals: .init(pending: approvals))
        s.meetings = meetings; s.reminders = reminders
        return s
    }

    /// What the 45 minute meetings starting at t0 say on this machine's clock.
    var range: String { meeting("a", startIn: 0).timeRange() }

    @Test func aMeetingsTimeFollowsTheClockOfTheMac() {
        let utc = TimeZone(identifier: "UTC")!
        #expect(meeting("a", startIn: 0).timeRange(locale: Locale(identifier: "en_GB"), timeZone: utc) == "08:00–08:45")
    }

    @Test func aMeetingShowsFromOneMinuteBeforeUntilTenMinutesInWithAJoinButton() {
        var b = ReminderBoard()
        let s = snap(meetings: [meeting("a", startIn: 0)])
        #expect(b.current(s, now: t0.addingTimeInterval(-61)) == nil)
        let card = b.current(s, now: t0.addingTimeInterval(-60))
        #expect(card?.subtitle == "In 1 min · \(range) · 9 people invited")
        #expect(card?.primary?.label == "Join Google Meet")
        #expect(card?.primary?.action == .open(URL(string: "https://meet.google.com/abc")!))
        #expect(b.current(s, now: t0.addingTimeInterval(599))?.subtitle == "Now · \(range) · 9 people invited")
        #expect(b.current(s, now: t0.addingTimeInterval(600)) == nil)
    }

    @Test func aMeetingWithoutALinkShowsItsPlaceAndOpensTheEvent() {
        var b = ReminderBoard()
        let card = b.current(snap(meetings: [meeting("room", startIn: 0, join: nil, location: "Room 3")]), now: t0)
        #expect(card?.subtitle == "Now · \(range) · Room 3 · 9 people invited")
        #expect(card?.primary?.label == "Open event")
    }

    @Test func closingShowsTheNextAndAShortMeetingStopsAtItsEnd() {
        var b = ReminderBoard()
        let s = snap(meetings: [meeting("later", startIn: 30), meeting("now", startIn: 0)])
        #expect(b.current(s, now: t0)?.id == "meeting:now")
        b.close("meeting:now")
        #expect(b.current(s, now: t0)?.id == "meeting:later")
        #expect(b.current(snap(meetings: [meeting("s", startIn: 0, minutes: 5)]), now: t0.addingTimeInterval(300)) == nil)
    }

    @Test func aChatReminderStaysAfterItsTimerIsGoneUntilDoneAndSnoozeBringsItBack() {
        var b = ReminderBoard()
        let r = NoteReminder(id: "t1", note: "Call Ann", due: t0)
        #expect(b.current(snap(reminders: [r]), now: t0.addingTimeInterval(-1)) == nil)
        #expect(b.current(snap(reminders: [r]), now: t0)?.title == "Call Ann")
        #expect(b.current(snap(), now: t0.addingTimeInterval(120))?.id == "note:t1")
        b.snooze("note:t1", now: t0.addingTimeInterval(120))
        #expect(b.current(snap(), now: t0.addingTimeInterval(300)) == nil)
        #expect(b.current(snap(), now: t0.addingTimeInterval(720))?.id == "note:t1")
        b.close("note:t1")
        #expect(b.current(snap(), now: t0.addingTimeInterval(800)) == nil)
    }

    @Test func aChatReminderLongOverdueWhenFirstSeenIsLeftToSlack() {
        var b = ReminderBoard()
        let r = NoteReminder(id: "old", note: "x", due: t0)
        #expect(b.current(snap(reminders: [r]), now: t0.addingTimeInterval(3601)) == nil)
    }

    @Test func anApprovalAboutToExpireComesFirst() {
        var b = ReminderBoard()
        let soon = Approval(id: "ap", project: "g/web", title: "Fix login", expiresAt: fmt.string(from: t0.addingTimeInterval(14 * 60)))
        let far = Approval(id: "far", title: "Later", expiresAt: fmt.string(from: t0.addingTimeInterval(3600)))
        let card = b.current(snap(meetings: [meeting("a", startIn: 0)], approvals: [soon, far]), now: t0)
        #expect(card?.id == "approval:ap")
        #expect(card?.subtitle == "Expires in 14 min · g/web")
        #expect(card?.primary?.action == .approve("ap"))
        #expect(b.current(snap(approvals: [far]), now: t0) == nil)
    }

    @Test func theSnapshotDecodesMeetingsAndRemindersAndSkipsBadOnes() throws {
        let json = #"""
        {"meetings": [
          {"key": "k", "title": "Kickoff", "start": "2026-12-11T10:30:00+08:00", "end": "2026-12-11T11:15:00+08:00",
           "join_url": "https://meet.google.com/abc", "invited": 9, "location": ""},
          {"key": "allday", "title": "x", "start": "2026-12-11", "end": "2026-12-12"},
          {"key": "js", "title": "x", "start": "2026-12-11T10:30:00Z", "end": "2026-12-11T11:00:00Z", "join_url": "javascript:alert(1)"}
         ],
         "reminders": [{"id": "t1", "note": "Call Ann", "due_at": "2026-12-11T07:00:00+00:00"}, {"id": "bad"}]}
        """#
        let s = try Snapshot.decode(Data(json.utf8))
        #expect(s.meetings.map(\.key) == ["k", "js"])
        #expect(s.meetings.last?.joinURL == nil)
        #expect(s.reminders.map(\.note) == ["Call Ann"])
    }
}
