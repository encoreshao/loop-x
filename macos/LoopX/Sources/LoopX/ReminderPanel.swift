import AppKit
import SwiftUI
import Combine
import LoopXKit

/// A floating card in the screen's top-right corner for something due now: a meeting
/// starting (one-click Join), a chat reminder, an approval about to expire.
@MainActor
final class ReminderPanelController {
    static let width: CGFloat = 356
    private let model: AppModel
    private let panel: NSPanel
    private var cancellable: AnyCancellable?

    init(model: AppModel) {
        self.model = model
        panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: Self.width, height: 140),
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
        cancellable = model.$reminder.removeDuplicates().sink { [weak self] in self?.show($0) }
    }

    private func show(_ card: ReminderCard?) {
        guard let card else { panel.orderOut(nil); return }
        let host = NSHostingView(rootView: ReminderCardView(
            card: card,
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

private struct Material: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let v = NSVisualEffectView()
        v.material = .popover; v.blendingMode = .behindWindow; v.state = .active
        return v
    }
    func updateNSView(_ v: NSVisualEffectView, context: Context) {}
}

struct ReminderCardView: View {
    let card: ReminderCard
    let act: (ReminderCard.Action) -> Void
    let close: () -> Void
    @State private var closeHover = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 8) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(card.title)
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(MD.onSurface)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(card.subtitle)
                        .font(.system(size: 12))
                        .foregroundStyle(MD.onSurfaceVariant)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                Button(action: close) {
                    Image(systemName: "xmark")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(MD.onSurfaceVariant)
                        .frame(width: 24, height: 24)
                        .background(Circle().fill(MD.onSurface.opacity(closeHover ? 0.1 : 0)))
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .onHover { h in withAnimation(.easeOut(duration: 0.2)) { closeHover = h } }
                .help("Dismiss")
                .accessibilityLabel("Dismiss reminder")
            }
            if card.primary != nil || card.secondary != nil {
                HStack(spacing: 8) {
                    if let b = card.secondary { button(b, filled: false) }
                    if let b = card.primary { button(b, filled: true) }
                }
            }
        }
        .padding(16)
        .frame(width: ReminderPanelController.width - 16, alignment: .leading)
        .background(Material())
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(MD.outlineVariant.opacity(0.6), lineWidth: 0.5))
        .padding(8)
    }

    private func button(_ b: ReminderCard.Button, filled: Bool) -> some View {
        Button { act(b.action) } label: {
            Label(b.label, systemImage: b.symbol)
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
                .foregroundStyle(filled ? Color.white : MD.onSurface)
                .frame(maxWidth: .infinity)
                .frame(height: 34)
                .background(Capsule().fill(filled ? Color.accentColor : MD.onSurface.opacity(0.08)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
    }
}
