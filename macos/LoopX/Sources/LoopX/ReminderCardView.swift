import SwiftUI
import LoopXKit

struct ReminderCardView: View {
    static let width: CGFloat = 356
    let card: ReminderCard
    let accent: Accent
    let act: (ReminderCard.Action) -> Void
    let close: () -> Void
    @State private var closeHover = false

    private var text: Color { accent.reminder.map { MD.color($0.text) } ?? MD.onSurface }
    private var subtext: Color { accent.reminder.map { MD.color($0.text).opacity(0.8) } ?? MD.onSurfaceVariant }
    private var mainButton: Color { accent.reminder.map { MD.color($0.button) } ?? .accentColor }
    @ViewBuilder private var background: some View {
        if let c = accent.reminder { MD.color(c.background) } else { MDVisualEffect(material: .popover) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top, spacing: 8) {
                    Text(card.title)
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(text)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                    Spacer(minLength: 0)
                    Button(action: close) {
                        Image(systemName: "xmark")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(subtext)
                            .frame(width: 24, height: 24)
                            .background(Circle().fill(text.opacity(closeHover ? 0.1 : 0)))
                            .contentShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .onHover { h in withAnimation(.easeOut(duration: 0.2)) { closeHover = h } }
                    .help("Dismiss")
                    .accessibilityLabel("Dismiss reminder")
                }
                Text(card.subtitle)
                    .font(.system(size: 12))
                    .foregroundStyle(subtext)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if card.primary != nil || card.secondary != nil {
                HStack(spacing: 8) {
                    if let b = card.secondary { button(b, filled: false) }
                    if let b = card.primary { button(b, filled: true) }
                }
            }
        }
        .padding(16)
        .frame(width: Self.width - 16, alignment: .leading)
        .background(background)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(MD.outlineVariant.opacity(0.6), lineWidth: 0.5))
        .padding(8)
    }

    private func button(_ b: ReminderCard.Button, filled: Bool) -> some View {
        Button { act(b.action) } label: {
            Label(b.label, systemImage: b.symbol)
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
                .foregroundStyle(filled ? Color.white : text)
                .frame(maxWidth: .infinity)
                .frame(height: 34)
                .background(Capsule().fill(filled ? mainButton : text.opacity(0.08)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
    }
}
