import Foundation

/// Arbitrary JSON, for the free-form `data` of events.
public enum JSONValue: Codable, Equatable, Sendable {
    case null, bool(Bool), number(Double), string(String), array([JSONValue]), object([String: JSONValue])

    public init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let s = try? c.decode(String.self) { self = .string(s) }
        else if let a = try? c.decode([JSONValue].self) { self = .array(a) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let v): try c.encode(v)
        case .number(let v): try c.encode(v)
        case .string(let v): try c.encode(v)
        case .array(let v): try c.encode(v)
        case .object(let v): try c.encode(v)
        }
    }
}

public enum AppState: String, Codable, Equatable, Sendable {
    case idle, running, failed
    case awaitingApproval = "awaiting_approval"
}

public struct LoopStatus: Codable, Equatable, Sendable {
    public var state: String
    public var updatedAt: String?
    public var pid: Int?
    public var currentIssue: String?
    public var currentStep: String?
    public var lastExitCode: Int?
    /// A project profile job's fields (`profile:<alias>`, `profile-sync`): `build`, `refresh` or `sync`,
    /// the project, step `step` of `steps`, and the step's name. Absent for every other entry.
    public var kind: String?
    public var alias: String?
    public var step: Int?
    public var steps: Int?
    public var stepName: String?

    enum CodingKeys: String, CodingKey {
        case state, pid, kind, alias, step, steps
        case updatedAt = "updated_at"
        case currentIssue = "current_issue"
        case currentStep = "current_step"
        case lastExitCode = "last_exit_code"
        case stepName = "step_name"
    }

    public init(state: String, updatedAt: String? = nil, pid: Int? = nil, currentIssue: String? = nil,
                currentStep: String? = nil, lastExitCode: Int? = nil, kind: String? = nil, alias: String? = nil,
                step: Int? = nil, steps: Int? = nil, stepName: String? = nil) {
        self.state = state; self.updatedAt = updatedAt; self.pid = pid
        self.currentIssue = currentIssue; self.currentStep = currentStep; self.lastExitCode = lastExitCode
        self.kind = kind; self.alias = alias; self.step = step; self.steps = steps; self.stepName = stepName
    }

    // Tolerant: a field of the wrong type is dropped, never the whole entry (or snapshot).
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        state = try c.decode(String.self, forKey: .state)
        updatedAt = try? c.decodeIfPresent(String.self, forKey: .updatedAt)
        pid = try? c.decodeIfPresent(Int.self, forKey: .pid)
        currentIssue = try? c.decodeIfPresent(String.self, forKey: .currentIssue)
        currentStep = try? c.decodeIfPresent(String.self, forKey: .currentStep)
        lastExitCode = try? c.decodeIfPresent(Int.self, forKey: .lastExitCode)
        kind = try? c.decodeIfPresent(String.self, forKey: .kind)
        alias = try? c.decodeIfPresent(String.self, forKey: .alias)
        step = try? c.decodeIfPresent(Int.self, forKey: .step)
        steps = try? c.decodeIfPresent(Int.self, forKey: .steps)
        stepName = try? c.decodeIfPresent(String.self, forKey: .stepName)
    }

    /// A profile job's progress for the island: "3/5 Asking the AI" (a sync: "2/3 web").
    /// `nil` when the entry has no step fields, so older backends read as before.
    public var stepProgress: String? {
        guard let step, let steps, steps > 0, step > 0, let name = stepName, !name.isEmpty else { return nil }
        return "\(step)/\(steps) \(name)"
    }

    /// `stale` is the backend's name for a `running` status whose pid died; treat it like `failed`.
    public var isFailure: Bool { state == "failed" || state == "stale" }
}

public struct TopicStatus: Codable, Equatable, Sendable {
    public var state: String
    public var updatedAt: String?
    public var currentStep: String?
    enum CodingKeys: String, CodingKey {
        case state
        case updatedAt = "updated_at"
        case currentStep = "current_step"
    }
    public init(state: String, updatedAt: String? = nil, currentStep: String? = nil) {
        self.state = state; self.updatedAt = updatedAt; self.currentStep = currentStep
    }
}

public struct Approval: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var kind: String
    public var runId: String?
    public var project: String?
    public var issueIid: Int?
    public var title: String?
    public var branch: String?
    public var targetBranch: String?
    public var summary: String?
    public var status: String
    public var createdAt: String?
    public var expiresAt: String?
    public var decidedAt: String?
    public var decidedBy: String?
    /// What the reviewer asked to change (`changes_requested` only).
    public var notes: String?

    enum CodingKeys: String, CodingKey {
        case id, kind, project, title, branch, summary, status, notes
        case runId = "run_id", issueIid = "issue_iid", targetBranch = "target_branch"
        case createdAt = "created_at", expiresAt = "expires_at"
        case decidedAt = "decided_at", decidedBy = "decided_by"
    }

    public init(id: String, kind: String = "open_mr", runId: String? = nil, project: String? = nil,
                issueIid: Int? = nil, title: String? = nil, branch: String? = nil, targetBranch: String? = nil,
                summary: String? = nil, status: String = "pending", createdAt: String? = nil,
                expiresAt: String? = nil, decidedAt: String? = nil, decidedBy: String? = nil,
                notes: String? = nil) {
        self.id = id; self.kind = kind; self.runId = runId; self.project = project; self.issueIid = issueIid
        self.title = title; self.branch = branch; self.targetBranch = targetBranch; self.summary = summary
        self.status = status; self.createdAt = createdAt; self.expiresAt = expiresAt
        self.decidedAt = decidedAt; self.decidedBy = decidedBy; self.notes = notes
    }

    public var isPending: Bool { status == "pending" }
    /// "branch → target", or nil when the approval has no branch (a profile or guide proposal).
    public var branchLine: String? {
        guard let b = branch, !b.isEmpty else { return nil }
        let target = targetBranch.flatMap { $0.isEmpty ? nil : $0 } ?? "main"
        return "\(b) → \(target)"
    }
    /// A suggested profile or guide edit: nothing waits on it, unlike a run's merge request.
    public var isProposal: Bool { kind == "profile-section" || kind == "guide-page" }
    /// The question the island asks for this approval.
    public var prompt: String {
        switch kind {
        case "open_mr": return "Approve merge request?"
        case "profile-section": return "Approve profile update?"
        case "guide-page": return "Approve guide page?"
        case "todo_reply": return "Send this reply?"
        default: return "Approval needed"
        }
    }
    public var expiry: Date? { expiresAt.flatMap(Timestamps.parse) }
    /// Whether "Changes…" makes sense: profile and guide proposals have no agent run
    /// to send back, so they are only allowed or denied.
    public var offersChanges: Bool { kind != "profile-section" && kind != "guide-page" }
}

public struct Attention: Codable, Equatable, Sendable {
    public enum Kind: String, Codable, Sendable { case mrOpened = "mr_opened", escalated, failed }
    public var kind: Kind
    public var at: String
    public var project: String?
    public var issueIid: Int?
    public var reason: String?
    public var mrURL: String?
    /// What the AI CLI said when the agent's call failed.
    public var message: String?
    /// The agent's last steps before it failed ("Read: src/app.rs").
    public var steps: [String]?

    enum CodingKeys: String, CodingKey {
        case kind, at, project, reason, message, steps
        case issueIid = "issue_iid", mrURL = "mr_url"
    }

    public init(kind: Kind, at: String, project: String? = nil, issueIid: Int? = nil,
                reason: String? = nil, mrURL: String? = nil, message: String? = nil, steps: [String]? = nil) {
        self.kind = kind; self.at = at; self.project = project; self.issueIid = issueIid
        self.reason = reason; self.mrURL = mrURL; self.message = message; self.steps = steps
    }

    /// "usage limit — You've hit your 5-hour limit": the reason and what the CLI said.
    public var summary: String? {
        let parts = [reason?.replacingOccurrences(of: "_", with: " "), message]
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " — ")
    }

    public var date: Date? { Timestamps.parse(at) }
    /// Identity used to remember that the user dismissed this alert.
    public var key: String { "\(kind.rawValue)@\(at)" }
}

public struct RecentEvent: Codable, Equatable, Sendable {
    public var type: String
    public var at: String?
    public var runId: String?
    public var project: String?
    public var issueIid: Int?
    public var data: JSONValue?
    enum CodingKeys: String, CodingKey {
        case type, at, project, data
        case runId = "run_id", issueIid = "issue_iid"
    }
}

public struct ApprovalsBlock: Codable, Equatable, Sendable {
    public var pending: [Approval]
    public init(pending: [Approval] = []) { self.pending = pending }
}

/// What is waiting on the user (approvals, escalations, broken sign-ins, failed
/// loops): the backend's `needs_you` block.
public struct NeedsYouBlock: Codable, Equatable, Sendable {
    public var count: Int
    public var items: [NeedsYouItem]
    public init(count: Int = 0, items: [NeedsYouItem] = []) { self.count = count; self.items = items }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        items = (try? c.decode([NeedsYouItem].self, forKey: .items)) ?? []
        count = (try? c.decode(Int.self, forKey: .count)) ?? items.count
    }
}

public struct NeedsYouItem: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    /// `approval`, `escalated`, `sign_in` or `loop_failed`.
    public var kind: String
    public var title: String
    public var since: String?
    public var dismissable: Bool
    /// An escalated issue's command that resumes its agent's conversation, when one was recorded.
    public var resumeCommand: String?
    enum CodingKeys: String, CodingKey {
        case id, kind, title, since, dismissable
        case resumeCommand = "resume_command"
    }
    public init(id: String, kind: String, title: String, since: String? = nil, dismissable: Bool = false,
                resumeCommand: String? = nil) {
        self.id = id; self.kind = kind; self.title = title; self.since = since; self.dismissable = dismissable
        self.resumeCommand = resumeCommand
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        kind = (try? c.decode(String.self, forKey: .kind)) ?? ""
        title = (try? c.decode(String.self, forKey: .title)) ?? ""
        since = try? c.decodeIfPresent(String.self, forKey: .since)
        dismissable = (try? c.decode(Bool.self, forKey: .dismissable)) ?? false
        resumeCommand = (try? c.decodeIfPresent(String.self, forKey: .resumeCommand)).flatMap { $0 }
    }

    /// The id of the escalated item for `project` #`iid` when it can be continued in Terminal.
    public static func resumable(in items: [NeedsYouItem], project: String?, iid: Int?) -> String? {
        guard let project, let iid else { return nil }
        let id = "escalated:\(project)#\(iid)"
        return items.first { $0.id == id && !($0.resumeCommand ?? "").isEmpty }?.id
    }
}

/// One run in the backend's run queue (Mission Control).
public struct QueueEntry: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var loop: String
    /// `scheduled`, `manual`, `catch-up`, `event` or `approval`.
    public var reason: String
    /// `queued`, `running`, `done`, `failed`, `cancelled` or `skipped`.
    public var state: String
    public var enqueuedAt: String
    public var step: String?
    enum CodingKeys: String, CodingKey {
        case id, loop, reason, state, step
        case enqueuedAt = "enqueued_at"
    }
    public init(id: String, loop: String, reason: String = "scheduled", state: String = "queued",
                enqueuedAt: String = "", step: String? = nil) {
        self.id = id; self.loop = loop; self.reason = reason; self.state = state
        self.enqueuedAt = enqueuedAt; self.step = step
    }
}

/// What runs, what waits (in start order) and what just finished.
public struct QueueBlock: Codable, Equatable, Sendable {
    public var running: [QueueEntry]
    public var queued: [QueueEntry]
    public var recent: [QueueEntry]
    public init(running: [QueueEntry] = [], queued: [QueueEntry] = [], recent: [QueueEntry] = []) {
        self.running = running; self.queued = queued; self.recent = recent
    }
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        running = (try? c.decode([QueueEntry].self, forKey: .running)) ?? []
        queued = (try? c.decode([QueueEntry].self, forKey: .queued)) ?? []
        recent = (try? c.decode([QueueEntry].self, forKey: .recent)) ?? []
    }
}

/// An enabled loop as the sidebar lists it: its id and label.
public struct LoopRef: Codable, Equatable, Hashable, Sendable {
    public var name: String
    public var label: String
    public init(name: String, label: String) { self.name = name; self.label = label }
}

/// The whole-state document pushed on every `event: snapshot`.
public struct Snapshot: Codable, Equatable, Sendable {
    public var version: Int
    public var appState: AppState
    public var loops: [String: LoopStatus]
    public var topics: [String: TopicStatus]
    public var approvals: ApprovalsBlock
    public var attention: Attention?
    public var recentEvents: [RecentEvent]
    public var queue: QueueBlock
    public var needsYou: NeedsYouBlock = .init()
    /// Loops the user turned off in the registry: hidden from the island's start buttons and the Automations menu.
    public var disabledLoops: Set<String> = []
    /// The enabled loops in the sidebar's order, for the Automations menu.
    public var enabledLoops: [LoopRef] = []
    /// The loops the sidebar lists (pinned, then any needing attention); nil from an older backend.
    public var sidebarLoops: [LoopRef]?
    /// Today's meetings not over yet while Meeting Prep is on, for the reminder card.
    public var meetings: [Meeting] = []
    /// Chat reminders due within a day, for the reminder card.
    public var reminders: [NoteReminder] = []
    /// Titles of the orchestrations running right now; an app update waits for them.
    public var orchestrations: [String] = []

    enum CodingKeys: String, CodingKey {
        case version, loops, topics, approvals, attention, queue, meetings, reminders, orchestrations
        case disabledLoops = "disabled_loops", enabledLoops = "enabled_loops", sidebarLoops = "sidebar_loops"
        case appState = "app_state", recentEvents = "recent_events", needsYou = "needs_you"
    }

    public init(version: Int = 1, appState: AppState = .idle, loops: [String: LoopStatus] = [:],
                topics: [String: TopicStatus] = [:], approvals: ApprovalsBlock = .init(),
                attention: Attention? = nil, recentEvents: [RecentEvent] = [], queue: QueueBlock = .init()) {
        self.version = version; self.appState = appState; self.loops = loops; self.topics = topics
        self.approvals = approvals; self.attention = attention; self.recentEvents = recentEvents
        self.queue = queue
    }

    // Tolerant decoding: a field the backend adds or omits never breaks the whole stream.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        version = try c.decodeIfPresent(Int.self, forKey: .version) ?? 1
        appState = (try? c.decode(AppState.self, forKey: .appState)) ?? .idle
        loops = try c.decodeIfPresent([String: LoopStatus].self, forKey: .loops) ?? [:]
        topics = try c.decodeIfPresent([String: TopicStatus].self, forKey: .topics) ?? [:]
        approvals = try c.decodeIfPresent(ApprovalsBlock.self, forKey: .approvals) ?? .init()
        attention = try? c.decodeIfPresent(Attention.self, forKey: .attention)
        recentEvents = try c.decodeIfPresent([RecentEvent].self, forKey: .recentEvents) ?? []
        queue = (try? c.decodeIfPresent(QueueBlock.self, forKey: .queue)) ?? .init()
        needsYou = (try? c.decodeIfPresent(NeedsYouBlock.self, forKey: .needsYou)) ?? .init()
        disabledLoops = Set((try? c.decodeIfPresent([String].self, forKey: .disabledLoops)) ?? [])
        struct Raw: Decodable { var name: String?; var label: String? }
        enabledLoops = ((try? c.decodeIfPresent([Raw].self, forKey: .enabledLoops)) ?? []).compactMap {
            guard let name = $0.name, let label = $0.label else { return nil }
            return LoopRef(name: name, label: label)
        }
        sidebarLoops = (try? c.decodeIfPresent([Raw].self, forKey: .sidebarLoops))?.compactMap {
            guard let name = $0.name, let label = $0.label else { return nil }
            return LoopRef(name: name, label: label)
        }
        meetings = ((try? c.decodeIfPresent([Lenient<Meeting>].self, forKey: .meetings)) ?? []).compactMap(\.value)
        reminders = ((try? c.decodeIfPresent([Lenient<NoteReminder>].self, forKey: .reminders)) ?? []).compactMap(\.value)
        struct Orchestration: Codable { var id: String; var title: String? }
        orchestrations = ((try? c.decodeIfPresent([Orchestration].self, forKey: .orchestrations)) ?? [])
            .map { $0.title ?? $0.id }
    }

    public static func decode(_ data: Data) throws -> Snapshot { try JSONDecoder().decode(Snapshot.self, from: data) }

    /// The loop currently doing something worth naming, for the collapsed notch's subtitle.
    public var runningLoop: (name: String, status: LoopStatus)? {
        loops.filter { $0.value.state == "running" }.sorted { $0.key < $1.key }
            .first.map { ($0.key, $0.value) }
    }
}

/// One list element that is dropped, not fatal, when it does not decode.
private struct Lenient<T: Decodable>: Decodable {
    var value: T?
    init(from decoder: Decoder) throws { value = try? T(from: decoder) }
}

public enum Timestamps {
    public static func parse(_ s: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f.date(from: s) { return d }
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: s)
    }
}

/// `GET /api/version`
public struct VersionInfo: Codable, Equatable, Sendable {
    public var name: String
    public var version: String
    public var pid: Int32?
    public var startedAt: String?
    public var root: String?
    public var legacyDashboard: Bool?
    enum CodingKeys: String, CodingKey {
        case name, version, pid, root
        case startedAt = "started_at", legacyDashboard = "legacy_dashboard"
    }
    public init(name: String = "loopx", version: String, pid: Int32? = nil, startedAt: String? = nil,
                root: String? = nil, legacyDashboard: Bool? = nil) {
        self.name = name; self.version = version; self.pid = pid; self.startedAt = startedAt
        self.root = root; self.legacyDashboard = legacyDashboard
    }
}
