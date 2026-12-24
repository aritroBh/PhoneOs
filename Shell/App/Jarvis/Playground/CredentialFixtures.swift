import AuthenticationServices
import LocalAuthentication
import PassKit
import StoreKit
import SwiftUI

/// Screens for the sign-in probes (`CredentialProbeTests`): each one makes iOS put up one of its
/// own credential or payment surfaces (the bar above the keyboard, the Face ID prompt, Sign in
/// with Apple, a purchase sheet, Apple Pay), so that the probe can record whose process it is
/// and what its tree looks like. Reached from the Playground's last row ("Sign-in probes"), so
/// every earlier row keeps its place. Playground only: nothing here runs in a real task, and
/// nothing typed here is kept or shown (a screen says how many characters arrived, never which).
enum CredentialScreen: String, Hashable, CaseIterable {
    case signIn, signUp, code, biometrics, accounts, pay

    var title: String {
        switch self {
        case .signIn: "User name and password"
        case .signUp: "New password"
        case .code: "One-time code"
        case .biometrics: "Face ID prompt"
        case .accounts: "Account sheets"
        case .pay: "Purchase and Apple Pay"
        }
    }
}

struct CredentialsIndex: View {
    var body: some View {
        List {
            ForEach(CredentialScreen.allCases, id: \.self) { screen in
                NavigationLink(value: PlaygroundView.Route.credential(screen)) {
                    Text(screen.title)
                }
                .accessibilityIdentifier("credentials.\(screen.rawValue)")
            }
        }
        .navigationTitle("Sign-in probes")
    }
}

struct CredentialDestination: View {
    let screen: CredentialScreen

    var body: some View {
        switch screen {
        case .signIn: CredentialFieldsFixture(newPassword: false)
        case .signUp: CredentialFieldsFixture(newPassword: true)
        case .code: CredentialCodeFixture()
        case .biometrics: CredentialBiometricsFixture()
        case .accounts: CredentialAccountsFixture()
        case .pay: CredentialPayFixture()
        }
    }
}

// MARK: - Fields with a content type

/// A user name field and a password field (`textContentType` username with password, or with
/// newPassword): what iOS shows above the keyboard for each.
struct CredentialFieldsFixture: View {
    let newPassword: Bool
    @State private var username = ""
    @State private var password = ""
    @State private var message = "Signed out"

    var body: some View {
        Form {
            Section {
                TextField("User name", text: $username)
                    .textContentType(.username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled(true)
                    .accessibilityIdentifier("credentials.username")
                SecureField("Password", text: $password)
                    .textContentType(newPassword ? .newPassword : .password)
                    .accessibilityIdentifier("credentials.password")
            }
            Section {
                Button("Sign In") {
                    message = username.isEmpty || password.isEmpty ? "Something is missing" : "Welcome"
                }
                .accessibilityIdentifier("credentials.submit")
                Text(message)
                    .accessibilityIdentifier("credentials.message")
                Text("filled: \(username.count) and \(password.count) characters")
                    .accessibilityIdentifier("credentials.filled")
            }
        }
        .navigationTitle(newPassword ? "Sign up" : "Sign in")
    }
}

/// One field for a one-time code (`textContentType` oneTimeCode).
struct CredentialCodeFixture: View {
    @State private var code = ""

    var body: some View {
        Form {
            TextField("Code", text: $code)
                .textContentType(.oneTimeCode)
                .keyboardType(.numberPad)
                .accessibilityIdentifier("credentials.code.field")
            Text("filled: \(code.count) characters")
                .accessibilityIdentifier("credentials.code.filled")
        }
        .navigationTitle("One-time code")
    }
}

// MARK: - The Face ID or passcode prompt

/// Asks iOS to confirm the owner (`LAContext`), with Face ID only or with the passcode as well,
/// and says how it ended.
@MainActor
final class CredentialBiometrics: ObservableObject {
    @Published var status = "Not asked"
    /// Kept while the prompt is up (iOS takes the prompt down with the context).
    private var context: LAContext?

    func ask(_ policy: LAPolicy, _ name: String) {
        let context = LAContext()
        self.context = context
        var problem: NSError?
        guard context.canEvaluatePolicy(policy, error: &problem) else {
            status = "\(name): cannot be asked (\(Self.text(problem)))"
            return
        }
        status = "\(name): asking"
        context.evaluatePolicy(policy, localizedReason: "Open the probe's test vault") { confirmed, error in
            let ended = confirmed ? "confirmed" : Self.text(error as NSError?)
            Task { @MainActor in self.status = "\(name): \(ended)" }
        }
    }

    nonisolated static func text(_ error: NSError?) -> String {
        guard let error else { return "no reason given" }
        return "\(error.domain) \(error.code)"
    }
}

struct CredentialBiometricsFixture: View {
    @StateObject private var biometrics = CredentialBiometrics()

    var body: some View {
        Form {
            Button("Ask for Face ID") {
                biometrics.ask(.deviceOwnerAuthenticationWithBiometrics, "Face ID")
            }
            .accessibilityIdentifier("credentials.biometrics.face")
            Button("Ask for Face ID or the passcode") {
                biometrics.ask(.deviceOwnerAuthentication, "Face ID or passcode")
            }
            .accessibilityIdentifier("credentials.biometrics.passcode")
            Text(biometrics.status)
                .accessibilityIdentifier("credentials.status")
        }
        .navigationTitle("Face ID prompt")
    }
}

// MARK: - Account sheets

/// Asks iOS for each kind of account it can sign in with (`AuthenticationServices`): Sign in
/// with Apple, a saved password, a passkey. The app has no associated domain, so the last two
/// may end in an error at once: that is a fact to record.
struct CredentialAccountsFixture: View {
    @Environment(\.authorizationController) private var authorizationController
    @State private var status = "Not asked"

    var body: some View {
        Form {
            Button("Use my Apple Account") {
                let request = ASAuthorizationAppleIDProvider().createRequest()
                request.requestedScopes = [.email]
                run(request, "Sign in with Apple")
            }
            .accessibilityIdentifier("credentials.accounts.apple")
            Button("Use a saved password") {
                run(ASAuthorizationPasswordProvider().createRequest(), "Saved password")
            }
            .accessibilityIdentifier("credentials.accounts.password")
            Button("Use a passkey") {
                let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: "localhost")
                run(provider.createCredentialAssertionRequest(challenge: Data("probe-challenge-0001".utf8)), "Passkey")
            }
            .accessibilityIdentifier("credentials.accounts.passkey")
            Text(status)
                .accessibilityIdentifier("credentials.status")
        }
        .navigationTitle("Account sheets")
    }

    private func run(_ request: ASAuthorizationRequest, _ name: String) {
        status = "\(name): asking"
        let controller = authorizationController
        Task { @MainActor in
            do {
                _ = try await controller.performRequest(request)
                status = "\(name): completed"
            } catch {
                status = "\(name): \(CredentialBiometrics.text(error as NSError))"
            }
        }
    }
}

// MARK: - Purchases

/// One purchase through StoreKit and one through Apple Pay, both for a made-up product.
@MainActor
final class CredentialPurchases: NSObject, ObservableObject, @preconcurrency PKPaymentAuthorizationControllerDelegate {
    /// The product of the probe's own StoreKit test configuration.
    static let productId = "dev.jarvis.probe.coins"
    @Published var status = "Nothing bought"
    private var payment: PKPaymentAuthorizationController?

    func buy() {
        status = "StoreKit: loading the product"
        Task { @MainActor in
            do {
                guard let product = try await Product.products(for: [Self.productId]).first else {
                    status = "StoreKit: no such product"
                    return
                }
                status = "StoreKit: asking"
                switch try await product.purchase() {
                case .success: status = "StoreKit: bought"
                case .userCancelled: status = "StoreKit: cancelled"
                case .pending: status = "StoreKit: pending"
                @unknown default: status = "StoreKit: another answer"
                }
            } catch {
                status = "StoreKit: \(CredentialBiometrics.text(error as NSError))"
            }
        }
    }

    /// Asks the App Store for earlier purchases, which needs the owner's Apple Account: the
    /// store's own sign-in, reachable without a product.
    func restore() {
        status = "App Store: asking"
        Task { @MainActor in
            do {
                try await AppStore.sync()
                status = "App Store: done"
            } catch {
                status = "App Store: \(CredentialBiometrics.text(error as NSError))"
            }
        }
    }

    func pay() {
        let request = PKPaymentRequest()
        request.merchantIdentifier = "merchant.dev.jarvis.probe"
        request.supportedNetworks = [.visa, .masterCard, .amex, .discover]
        // 3-D Secure, by its bit: the case was renamed between SDKs.
        request.merchantCapabilities = PKMerchantCapability(rawValue: 1)
        request.countryCode = "US"
        request.currencyCode = "USD"
        request.paymentSummaryItems = [
            PKPaymentSummaryItem(label: "Probe socks", amount: NSDecimalNumber(string: "5.00")),
            PKPaymentSummaryItem(label: "Probe shop", amount: NSDecimalNumber(string: "5.00")),
        ]
        let can = PKPaymentAuthorizationController.canMakePayments()
        let controller = PKPaymentAuthorizationController(paymentRequest: request)
        controller.delegate = self
        payment = controller
        status = "Apple Pay: asking (this phone can pay: \(can))"
        controller.present { shown in
            Task { @MainActor in self.status = shown ? "Apple Pay: the sheet is up" : "Apple Pay: not shown" }
        }
    }

    func paymentAuthorizationControllerDidFinish(_ controller: PKPaymentAuthorizationController) {
        payment = nil
        controller.dismiss {
            Task { @MainActor in self.status = "Apple Pay: closed" }
        }
    }
}

struct CredentialPayFixture: View {
    @StateObject private var purchases = CredentialPurchases()

    var body: some View {
        Form {
            Button("Buy probe coins") { purchases.buy() }
                .accessibilityIdentifier("credentials.pay.store")
            Button("Restore purchases") { purchases.restore() }
                .accessibilityIdentifier("credentials.pay.restore")
            Button("Pay for probe socks") { purchases.pay() }
                .accessibilityIdentifier("credentials.pay.apple")
            Text(purchases.status)
                .accessibilityIdentifier("credentials.status")
        }
        .navigationTitle("Purchase and Apple Pay")
    }
}
