import AppKit
import SwiftUI
import Combine
import LoopXKit

/// A floating card in the screen's top-right corner for something due now: a meeting
/// starting (one-click Join), a chat reminder, an approval about to expire.
@MainActor
final class ReminderPanelController {
    private let model: AppModel
    private let panel: NSPanel
    private let settings: SettingsModel
    private var cancellables = Set<AnyCancellable>()

    init(model: AppModel, settings: SettingsModel) {
        self.model = model; self.settings = settings
        panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: ReminderCardView.width, height: 140),
                        styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.animationBehavior = .utilityWindow
        model.$reminder.removeDuplicates().sink { [weak self] in self?.show($0) }.store(in: &cancellables)
        settings.$colorMode.sink { [weak self] in self?.panel.appearance = $0.appearance }.store(in: &cancellables)
    }

    private func show(_ card: ReminderCard?) {
        guard let card else { panel.orderOut(nil); return }
        let host = NSHostingView(rootView: ThemedReminderCard(
            settings: settings, card: card,
            act: { [weak self] a in self?.model.perform(a, on: card) },
            close: { [weak self] in self?.model.closeReminder(card) }))
        let size = host.fittingSize
        panel.contentView = host
        if let screen = NSScreen.main {
            let f = screen.visibleFrame
            panel.setFrame(NSRect(x: f.maxX - size.width - 8, y: f.maxY - size.height - 4,
                                  width: size.width, height: size.height), display: true)
        }
        panel.orderFrontRegardless()
    }
}

/// The card in the dashboard's accent; an open one follows a change of theme.
private struct ThemedReminderCard: View {
    @ObservedObject var settings: SettingsModel
    let card: ReminderCard
    let act: (ReminderCard.Action) -> Void
    let close: () -> Void
    var body: some View { ReminderCardView(card: card, accent: settings.accent, act: act, close: close) }
}
