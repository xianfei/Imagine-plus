import SwiftUI

struct HDRMappingPicker: View {
    @Binding var vivid: Bool
    let l10n: L10n

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            Text(l10n.hdrMappingLabel).fontWeight(.medium)
            HStack(spacing: 12) {
                option(false)
                option(true)
            }
            Text(vivid ? l10n.hdrVividHint : l10n.hdrNaturalHint)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 4)
    }

    private func option(_ value: Bool) -> some View {
        let selected = vivid == value
        let title = value ? l10n.hdrVivid : l10n.hdrNatural
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)

        return Button {
            if !selected { vivid = value }
        } label: {
            VStack(spacing: 0) {
                if let sample = NSImage(named: value ? "hdr-vivid" : "hdr-natural") {
                    Image(nsImage: sample)
                        .resizable()
                        .aspectRatio(3, contentMode: .fit)
                        .accessibilityHidden(true)
                }
                HStack(spacing: 6) {
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(selected ? Color.accentColor : .secondary)
                    Text(title).fontWeight(.medium)
                }
                .padding(.vertical, 7)
            }
            .frame(maxWidth: .infinity)
            .background(Color.accentColor.opacity(selected ? 0.09 : 0))
            .clipShape(shape)
            .overlay {
                shape.strokeBorder(selected ? Color.accentColor : .secondary.opacity(0.3),
                                   lineWidth: selected ? 2 : 1)
            }
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityHint(value ? l10n.hdrVividHint : l10n.hdrNaturalHint)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
