import SwiftUI
import JarvisKit

/// About: which build this is, and the open-source parts inside it with their licences.
struct AboutView: View {
    private let build = JarvisBuild(info: Bundle.main.infoDictionary)
    @State private var parts: [OpenSourcePart] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "About", identifier: "about.title")
                TextAndTrailing {
                    Text("Version").font(Theme.body).foregroundStyle(Theme.textPrimary)
                } trailing: {
                    Text(build.words).font(Theme.meta).foregroundStyle(Theme.textSecondary).textSelection(.enabled)
                }
                .padding(.horizontal, Theme.gutter)
                .padding(.vertical, 10)
                .frame(minHeight: 52)
                .card()
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("about.version")
                VStack(alignment: .leading, spacing: 10) {
                    SectionLabel(text: "Open source")
                    Text("Jarvis contains the work of others. Tap a part to read its licence.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.horizontal, 4)
                    LazyVStack(spacing: 0) {
                        ForEach(parts) { part in
                            if part.id != parts.first?.id { Divider().overlay(Theme.bezel) }
                            NavigationLink {
                                LicenceView(part: part)
                            } label: {
                                row(part)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("about.part.\(part.name)")
                        }
                    }
                    .card()
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            guard parts.isEmpty, let url = Bundle.main.url(forResource: "open-source", withExtension: "json") else { return }
            parts = (try? OpenSourcePart.list(from: Data(contentsOf: url))) ?? []
        }
    }

    private func row(_ part: OpenSourcePart) -> some View {
        HStack(spacing: Theme.gap) {
            TextAndTrailing {
                Text(part.name).font(Theme.body).foregroundStyle(Theme.textPrimary)
            } trailing: {
                Text(part.licence).font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
            Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// One part's licence, word for word.
private struct LicenceView: View {
    var part: OpenSourcePart

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: part.name, subtitle: "\(part.version) · \(part.licence)", identifier: "about.licence.title")
                if let source = URL(string: part.source) {
                    Link(destination: source) {
                        Text(part.source)
                            .font(Theme.meta)
                            .underline()
                            .foregroundStyle(Theme.textSoft)
                            .multilineTextAlignment(.leading)
                            .frame(minHeight: Theme.minTarget, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .accessibilityIdentifier("about.licence.source")
                }
                Text(part.text)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("about.licence.text")
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
    }
}
