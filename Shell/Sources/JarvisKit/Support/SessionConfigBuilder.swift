import Foundation
import JarvisCore

/// Builds the core's `SessionConfig` from its own defaults.
///
/// Never construct `Policy` or `SessionConfig` with the generated memberwise initialisers:
/// the core's policy types gain fields, and starting from `defaultSessionConfig()` keeps
/// this code compiling and the new fields at their defaults.
public enum SessionConfigBuilder {
    /// `catalog`: further apps `open_app` can name, which appear in no prompt.
    /// The default config with the model profile from `capabilities`, the given tools,
    /// known apps, the agent's own bundle ids (`JarvisOwnBundles.ids(main:)`; matched
    /// exactly by the core, exempt from first-use approval; empty: none), the skill
    /// the session runs under (`nil`: none; it can only narrow the policy), and
    /// `adjustPolicy` applied to the default policy (deny list, budgets). `driveOwnApp`
    /// (sixteenth review): whether the run drives Jarvis's own app (`agentBundleIds`); off,
    /// the model gets a one-line stub for Jarvis's own screens and cannot act there. Only
    /// the simulator UI tests (the Playground) turn it on. `frontAppByChance`: the task need not
    /// mean the app that is in front when it begins (`Entrance.meansFrontApp`).
    public static func make(
        capabilities: ModelCapabilities,
        tools: [ToolSpec] = [],
        knownApps: [AppInfo] = [],
        catalog: [CatalogApp] = [],
        agentBundleIds: [String] = [],
        frontAppByChance: Bool = false,
        skill: SkillContext? = nil,
        driveOwnApp: Bool = false,
        adjustPolicy: (inout Policy) -> Void = { _ in }
    ) throws -> SessionConfig {
        var config = try defaultSessionConfig()
        config.model = try capabilities.modelProfile()
        config.tools = tools
        config.knownApps = knownApps
        config.catalog = catalog
        config.agentBundleIds = agentBundleIds
        config.driveOwnApp = driveOwnApp
        config.frontAppByChance = frontAppByChance
        config.skill = skill
        adjustPolicy(&config.policy)
        return config
    }
}
