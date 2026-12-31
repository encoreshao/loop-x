import Foundation

private func webURL(_ s: String?) -> URL? {
    guard let s, let url = URL(string: s), ["https", "http"].contains(url.scheme?.lowercased() ?? "") else { return nil }
    return url
}

private let iso = ISO8601DateFormatter()

/// A meeting from Meeting Prep's agenda (`snapshot.meetings`).
public struct Meeting: Codable, Equatable, Sendable {
    public var key: String
    public var title: String
    public var start: Date
    public var end: Date
    public var joinURL: URL?
    public var eventURL: URL?
    public var location: String
    public var invited: Int

    enum CodingKeys: String, CodingKey {
        case key, title, start, end, invited, location
        case joinURL = "join_url", eventURL = "html_link"
    }

    public init(key: String, title: String, start: Date, end: Date, joinURL: URL? = nil,
                eventURL: URL? = nil, location: String = "", invited: Int = 0) {
        self.key = key; self.title = title; self.start = start; self.end = end
        self.joinURL = joinURL; self.eventURL = eventURL; self.location = location; self.invited = invited
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        key = try c.decode(String.self, forKey: .key)
        guard let s = Timestamps.parse(try c.decode(String.self, forKey: .start)),
              let e = Timestamps.parse(try c.decode(String.self, forKey: .end))
        else { throw DecodingError.dataCorruptedError(forKey: .start, in: c, debugDescription: "not a timed meeting") }
        start = s; end = e
        title = (try? c.decodeIfPresent(String.self, forKey: .title)) ?? ""
        joinURL = webURL(try? c.decodeIfPresent(String.self, forKey: .joinURL))
        eventURL = webURL(try? c.decodeIfPresent(String.self, forKey: .eventURL))
        location = (try? c.decodeIfPresent(String.self, forKey: .location)) ?? ""
        invited = (try? c.decodeIfPresent(Int.self, forKey: .invited)) ?? 0
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(key, forKey: .key); try c.encode(title, forKey: .title)
        try c.encode(iso.string(from: start), forKey: .start); try c.encode(iso.string(from: end), forKey: .end)
        try c.encodeIfPresent(joinURL?.absoluteString, forKey: .joinURL)
        try c.encodeIfPresent(eventURL?.absoluteString, forKey: .eventURL)
        try c.encode(location, forKey: .location); try c.encode(invited, forKey: .invited)
    }

    /// "10:00–10:30", or with AM/PM where the Mac's clock says so.
    public func timeRange(locale: Locale = .current, timeZone: TimeZone = .current) -> String {
        let f = DateFormatter()
        f.locale = locale; f.timeZone = timeZone; f.timeStyle = .short; f.dateStyle = .none
        return "\(f.string(from: start))–\(f.string(from: end))"
    }

    /// "Join Google Meet", "Join Zoom", "Join Teams", else "Join meeting".
    public var joinLabel: String {
        let host = joinURL?.host?.lowercased() ?? ""
        if host.hasSuffix("meet.google.com") { return "Join Google Meet" }
        if host.hasSuffix("zoom.us") { return "Join Zoom" }
        if host.hasSuffix("teams.microsoft.com") || host.hasSuffix("teams.live.com") { return "Join Teams" }
        return "Join meeting"
    }
}

/// A reminder set from chat (`timer.remind`), from `snapshot.reminders`.
public struct NoteReminder: Codable, Equatable, Sendable {
    public var id: String
    public var note: String
    public var due: Date

    enum CodingKeys: String, CodingKey { case id, note, due = "due_at" }

    public init(id: String, note: String, due: Date) { self.id = id; self.note = note; self.due = due }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        note = try c.decode(String.self, forKey: .note)
        guard let d = Timestamps.parse(try c.decode(String.self, forKey: .due))
        else { throw DecodingError.dataCorruptedError(forKey: .due, in: c, debugDescription: "bad due_at") }
        due = d
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id); try c.encode(note, forKey: .note)
        try c.encode(iso.string(from: due), forKey: .due)
    }
}

/// What the floating reminder card shows.
public struct ReminderCard: Equatable, Sendable, Identifiable {
    public enum Action: Equatable, Sendable { case open(URL), approve(String), openDashboard, done, snooze }
    public struct Button: Equatable, Sendable {
        public var label: String
        public var symbol: String
        public var action: Action
    }
    public var id: String
    public var title: String
    public var subtitle: String
    public var primary: Button?
    public var secondary: Button?
}

/// Decides which reminder card to show: an approval about to expire, then a meeting about to
/// start, then a chat reminder that came due. One at a time; closing it brings up the next.
public struct ReminderBoard: Sendable {
    public static let meetingLead: TimeInterval = 60
    public static let meetingGrace: TimeInterval = 10 * 60
    public static let approvalWarning: TimeInterval = 15 * 60
    public static let snoozeFor: TimeInterval = 10 * 60
    /// A chat reminder older than this when the app first sees it due is left to Slack.
    public static let noteMaxAge: TimeInterval = 60 * 60

    private var closed = Set<String>()
    private var snoozed: [String: Date] = [:]
    /// Chat reminders seen due: the scheduler deletes a timer once it fires, the card stays.
    private var dueNotes: [String: NoteReminder] = [:]

    public init() {}

    public mutating func current(_ s: Snapshot, now: Date) -> ReminderCard? {
        for r in s.reminders where r.due <= now && now.timeIntervalSince(r.due) < Self.noteMaxAge {
            dueNotes[r.id] = r
        }
        return approvalCard(s, now: now) ?? meetingCard(s, now: now) ?? noteCard(now: now)
    }

    public mutating func close(_ id: String) {
        closed.insert(id)
        snoozed[id] = nil
    }

    public mutating func snooze(_ id: String, now: Date) { snoozed[id] = now.addingTimeInterval(Self.snoozeFor) }

    private func open(_ id: String, now: Date) -> Bool {
        !closed.contains(id) && (snoozed[id].map { now >= $0 } ?? true)
    }

    private func approvalCard(_ s: Snapshot, now: Date) -> ReminderCard? {
        let a = s.approvals.pending
            .compactMap { a in a.expiry.map { (a, $0.timeIntervalSince(now)) } }
            .filter { $0.1 > 0 && $0.1 <= Self.approvalWarning && open("approval:\($0.0.id)", now: now) }
            .min { $0.1 < $1.1 }
        guard let (a, left) = a else { return nil }
        let mins = max(1, Int((left / 60).rounded(.up)))
        let subtitle = ["Expires in \(mins) min", a.project].compactMap { $0 }.joined(separator: " · ")
        return ReminderCard(id: "approval:\(a.id)", title: a.title ?? a.prompt, subtitle: subtitle,
                            primary: .init(label: "Approve", symbol: "checkmark", action: .approve(a.id)),
                            secondary: .init(label: "Open", symbol: "arrow.up.right", action: .openDashboard))
    }

    private func meetingCard(_ s: Snapshot, now: Date) -> ReminderCard? {
        let m = s.meetings
            .filter { now >= $0.start.addingTimeInterval(-Self.meetingLead)
                && now < min($0.end, $0.start.addingTimeInterval(Self.meetingGrace))
                && open("meeting:\($0.key)", now: now) }
            .min { $0.start < $1.start }
        guard let m else { return nil }
        let mins = Int((m.start.timeIntervalSince(now) / 60).rounded(.up))
        var parts = [mins <= 0 ? "Now" : "In \(mins) min", m.timeRange()]
        if !m.location.isEmpty && m.joinURL == nil { parts.append(m.location) }
        if m.invited > 0 { parts.append(m.invited == 1 ? "1 person invited" : "\(m.invited) people invited") }
        let primary: ReminderCard.Button? = m.joinURL.map { .init(label: m.joinLabel, symbol: "video.fill", action: .open($0)) }
            ?? m.eventURL.map { .init(label: "Open event", symbol: "calendar", action: .open($0)) }
        return ReminderCard(id: "meeting:\(m.key)", title: m.title.isEmpty ? "Meeting" : m.title,
                            subtitle: parts.joined(separator: " · "), primary: primary, secondary: nil)
    }

    private func noteCard(now: Date) -> ReminderCard? {
        guard let r = dueNotes.values.filter({ open("note:\($0.id)", now: now) }).min(by: { $0.due < $1.due })
        else { return nil }
        let f = DateFormatter(); f.timeStyle = .short; f.dateStyle = .none
        return ReminderCard(id: "note:\(r.id)", title: r.note, subtitle: "Reminder · \(f.string(from: r.due))",
                            primary: .init(label: "Done", symbol: "checkmark", action: .done),
                            secondary: .init(label: "Snooze 10 min", symbol: "zzz", action: .snooze))
    }
}
