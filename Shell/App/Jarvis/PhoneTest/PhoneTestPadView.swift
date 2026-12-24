import SwiftUI
import UIKit
import JarvisKit

/// Jarvis's own page that the runner touches and types on: the whole screen, so that a point of the
/// page is a point of the screen. It reports what arrives (`PhoneTestPad`) and decides nothing.
struct PhoneTestPadView: View {
    let pad: PhoneTestPad
    var mode: PhoneTestPad.Mode
    /// Changes when the field has to be empty.
    var emptied: Int

    /// Above the mark, near enough to be on the same screen and clear of the touch.
    private static let movingAbove = 90.0
    private static let fieldTop: CGFloat = 140

    var body: some View {
        ZStack(alignment: .top) {
            Theme.ground
            switch mode {
            case .hidden:
                EmptyView()
            case .mark(let x, let y, let moving):
                if moving {
                    ProgressView()
                        .controlSize(.large)
                        .tint(Theme.textSoft)
                        .position(x: x, y: y - Self.movingAbove)
                }
                Image.decorative(.plus, size: Theme.iconProminent)
                    .foregroundStyle(Theme.tally)
                    .position(x: x, y: y)
                TouchArea { pad.touched(x: Double($0.x), y: Double($0.y)) }
            case .field:
                PadField(pad: pad, emptied: emptied)
                    .frame(height: Theme.composerHeight)
                    .padding(.horizontal, Theme.gutter)
                    .modifier(Bezeled(fill: Theme.well, radius: Theme.radiusElement, stroke: Theme.fieldBezel))
                    .padding(.horizontal, 20)
                    .padding(.top, Self.fieldTop)
            }
        }
        // Not moved by the keyboard, and from edge to edge.
        .ignoresSafeArea(.all)
        .accessibilityIdentifier("phoneTest.pad")
    }
}

/// Says where on the screen a touch goes down.
private struct TouchArea: UIViewRepresentable {
    var touched: (CGPoint) -> Void

    final class Area: UIView {
        var touched: (CGPoint) -> Void = { _ in }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            // In the window, which fills the screen.
            for touch in touches { touched(touch.location(in: nil)) }
        }
    }

    func makeUIView(context: Context) -> Area {
        let area = Area()
        area.backgroundColor = .clear
        return area
    }

    func updateUIView(_ area: Area, context: Context) { area.touched = touched }
}

/// A plain text field of the system. Not SwiftUI's: what stands in it is what is measured, and a
/// binding that lags behind fast typing would lose characters of its own.
private struct PadField: UIViewRepresentable {
    let pad: PhoneTestPad
    var emptied: Int

    final class Field: UITextField {
        var placed: (CGPoint) -> Void = { _ in }

        override func layoutSubviews() {
            super.layoutSubviews()
            if window != nil { placed(convert(CGPoint(x: bounds.midX, y: bounds.midY), to: nil)) }
        }
    }

    @MainActor
    final class Coordinator: NSObject, UITextFieldDelegate {
        let pad: PhoneTestPad
        var emptied: Int

        init(pad: PhoneTestPad, emptied: Int) {
            self.pad = pad
            self.emptied = emptied
        }

        @objc func changed(_ field: UITextField) { pad.typed(field.text ?? "") }
        func textFieldDidBeginEditing(_ field: UITextField) { pad.isFocused = true }
        func textFieldDidEndEditing(_ field: UITextField) { pad.isFocused = false }
    }

    func makeCoordinator() -> Coordinator { Coordinator(pad: pad, emptied: emptied) }

    func makeUIView(context: Context) -> Field {
        let field = Field()
        field.textColor = UIColor(Theme.textPrimary)
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        // What a correction changed would count as lost in typing.
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartQuotesType = .no
        field.accessibilityIdentifier = "phoneTest.field"
        field.delegate = context.coordinator
        field.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .editingChanged)
        let pad = pad
        field.placed = { pad.fieldMiddle = (x: Double($0.x), y: Double($0.y)) }
        return field
    }

    func updateUIView(_ field: Field, context: Context) {
        guard context.coordinator.emptied != emptied else { return }
        context.coordinator.emptied = emptied
        field.text = ""
    }
}
