import Foundation
import JarvisCore

/// The core's reason for refusing a skill or a workflow, as a sentence for the owner.
///
/// The core names the field first, in its own words: `triggers[2]: at most 120 characters`.
/// Here a field has the name it has on the form. The core decides and this only words it: a
/// message it does not know keeps the core's words, so nothing is hidden or guessed.
public enum FormProblem {
    /// One message of a refused skill or workflow.
    public static func text(_ message: String) -> String {
        if let quoted = Quoted(message, after: "trigger ") { return phraseProblem(quoted) }
        if let quoted = Quoted(message, after: "parameter ") { return blankProblem("{\(quoted.text)}") }
        if message.hasPrefix("invalid id \"\"") { return "Choose a skill for each step that runs one." }
        if message.hasPrefix("no item with id") { return "It is not there any more." }
        if message.hasPrefix("no learned flow") { return "Jarvis has not learned this task yet." }
        if let max = number(in: message, between: "the store is full (", and: " items)") {
            return "There is no room for another one: \(max) is the most."
        }
        if let quoted = Quoted(message, after: "skill "), quoted.rest == " already replays this flow" {
            return "There is already a skill for this task."
        }
        if let field = Field(message) { return fieldProblem(field) }
        return sentence(message)
    }

    /// One line of `WorkflowLibrary.warnings`: what will make a step fail when it runs.
    /// `skillName` gives the name of the skill with an id, `nil` when there is none.
    public static func warning(_ line: String, skillName: (String) -> String?) -> String {
        guard line.hasPrefix("step "), let colon = line.range(of: ": "),
              let step = Int(line[line.index(line.startIndex, offsetBy: 5)..<colon.lowerBound]) else { return sentence(line) }
        let problem = String(line[colon.upperBound...])
        if problem.hasPrefix("there is no skill \"\"") { return "Step \(step): choose a skill." }
        if problem.hasPrefix("there is no skill ") { return "Step \(step): this skill is not there any more. Choose another one." }
        if let quoted = Quoted(problem, after: "the skill ") {
            let skill = "“\(skillName(quoted.text) ?? quoted.text)”"
            if quoted.rest == " is disabled" { return "Step \(step): the skill \(skill) is switched off." }
            if quoted.rest.hasPrefix(" needs ") {
                let missing = quoted.rest.dropFirst(" needs ".count).components(separatedBy: ", ").map { "“\($0)”" }
                return "Step \(step): fill in \(missing.joined(separator: " and ")) for the skill \(skill)."
            }
            if let value = Quoted(quoted.rest, after: " has no parameter ") {
                return "Step \(step): the skill \(skill) no longer asks for “\(value.text)”. Edit this workflow and save it: that leaves it out."
            }
        }
        if let quoted = Quoted(problem, after: "the value of "),
           let max = number(in: quoted.rest, between: " is longer than ", and: " characters") {
            return "Step \(step): “\(quoted.text)” is too long: at most \(max) characters."
        }
        if problem.hasPrefix("no condition looks at the answer") {
            let next = problem.hasSuffix(" question") ? "Jarvis asks the next question" : "the next task runs"
            return "Step \(step): \(next) also when you answer No. "
                + "Add “\(StepDraft.Kind.stopUnless.title)” with “\(StepDraft.ConditionKind.ownerSaidYes.title)” below this question."
        }
        return "Step \(step): \(sentence(problem))"
    }

    /// What keeps a skill that asks for `params` from starting with these values; `nil` when
    /// nothing does. For a form on another device, which has the parameters and not the skill.
    public static func values(_ values: [String: String], for params: [SkillParam]) -> String? {
        func title(_ name: String) -> String { "“\(params.first { $0.name == name }?.title ?? name)”" }
        switch try? skillValuesProblem(params: params, values: values) {
        case .missing(let names)?: return "Fill in \(names.map(title).joined(separator: " and "))."
        case .tooLong(let name, let limit)?: return "\(title(name)) is too long: at most \(limit) characters."
        case nil: return nil
        }
    }

    /// "x y" → "X y."
    static func sentence(_ text: String) -> String {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = trimmed.first else { return trimmed }
        let ended = trimmed.last.map { ".!?".contains($0) } ?? false
        return first.uppercased() + trimmed.dropFirst() + (ended ? "" : ".")
    }

    // MARK: - A field and what is wrong with it

    /// `steps[2].text: must not be empty`, taken apart.
    private struct Field {
        /// `steps`
        var name: String
        /// 2, counted from 0
        var index: Int?
        /// `text`; empty when the message is about the field itself.
        var part: String
        /// `must not be empty`
        var reason: String

        init?(_ message: String) {
            guard let colon = message.range(of: ": ") else { return nil }
            var path = String(message[..<colon.lowerBound])
            guard !path.isEmpty, !path.contains(" ") else { return nil }
            reason = String(message[colon.upperBound...])
            part = ""
            if let dot = path.firstIndex(of: ".") {
                part = String(path[path.index(after: dot)...])
                path = String(path[..<dot])
            }
            if let open = path.firstIndex(of: "["), path.hasSuffix("]") {
                index = Int(path[path.index(after: open)...].dropLast())
                path = String(path[..<open])
            }
            name = path
        }

        /// What the form calls it; `nil` for a field that no form has.
        var title: String? {
            switch (name, part) {
            case ("name", _): return "The name"
            case ("summary", _): return "“What it is for”"
            case ("instructions", _): return "“How to do it”"
            case ("triggers", _): return index.map { "Phrase \($0 + 1)" }
            case ("trigger", "text"): return "The phrase"
            case ("trigger", "key"): return "The word for Shortcuts"
            case ("steps", _):
                guard let index else { return nil }
                guard part.hasPrefix("args.") else { return "Step \(index + 1)" }
                return "“\(part.dropFirst("args.".count))” in step \(index + 1)"
            default: return nil
            }
        }

        /// What a list on the form holds, for "at most 12 phrases".
        var entries: String? {
            switch name {
            case "triggers": "phrases"
            case "params": "different values in braces"
            case "apps": "apps"
            case "steps" where part.isEmpty: "steps"
            default: nil
            }
        }
    }

    private static func fieldProblem(_ field: Field) -> String {
        if let max = number(in: field.reason, between: "at most ", and: " entries"), let entries = field.entries {
            return "There can be at most \(max) \(entries)."
        }
        if field.name == "confine_to_apps" {
            return "To stay inside these apps, Jarvis needs at least one: choose an app, or switch that off."
        }
        if field.name == "trigger", field.part == "days" { return "Choose at least one day." }
        if field.name == "steps", field.index == nil { return "Add at least one step." }
        guard let title = field.title else { return sentence(field.reason) }
        if field.reason == "must not be empty" { return "\(title) is still empty." }
        if let max = number(in: field.reason, between: "at most ", and: " characters") {
            return "\(title) is too long: at most \(max) characters."
        }
        if field.reason.hasPrefix("must be one line") { return "\(title) must be one line, without invisible characters." }
        if field.reason == "needs a word besides filler words" {
            return "\(title) needs a word of its own, not only words like “please” and “the”."
        }
        if field.part == "key" { return "\(title) can have small letters, digits, dots, - and _, and at most 64 of them." }
        return "\(title): \(field.reason)."
    }

    // MARK: - Phrases with values in braces

    private static func phraseProblem(_ phrase: Quoted) -> String {
        let reason = phrase.rest.hasPrefix(": ") ? String(phrase.rest.dropFirst(2)) : phrase.rest.trimmingCharacters(in: .whitespaces)
        let title = "“\(phrase.text)”"
        switch reason {
        case "a { without a matching }": return "\(title): a { has no } after it."
        case "a } without a matching {": return "\(title): a } has no { before it."
        case "nested {": return "\(title): there is a { inside another one."
        case "needs at least one word besides slots and filler words":
            return "\(title) needs a word of its own besides the values in braces and words like “please”."
        default: break
        }
        if let max = number(in: reason, between: "at most ", and: " slots") {
            return "\(title) can have at most \(max) values in braces."
        }
        if reason.hasPrefix("{"), let close = reason.lastIndex(of: "}") {
            let blank = String(reason[...close])
            if reason.hasSuffix(" is not a valid parameter name") { return blankProblem(blank) }
            if reason.hasSuffix(" appears twice") { return "\(title): \(blank) is there twice. Give each value its own name." }
        }
        return "\(title): \(sentence(reason))"
    }

    private static func blankProblem(_ blank: String) -> String {
        "The name in \(blank) can have small letters, digits and _, starts with a letter, and has at most 24 of them."
    }

    // MARK: - Reading a message

    /// `trigger "say \"hi\"": …`: what stands in the quotes after `prefix`, and the rest. The
    /// core writes such texts with escapes.
    private struct Quoted {
        var text: String
        var rest: String

        init?(_ message: String, after prefix: String) {
            guard message.hasPrefix(prefix + "\"") else { return nil }
            var text = ""
            var scalars = message.unicodeScalars.dropFirst(prefix.unicodeScalars.count + 1)
            while let c = scalars.popFirst() {
                switch c {
                case "\"":
                    self.text = text
                    self.rest = String(String.UnicodeScalarView(scalars))
                    return
                case "\\":
                    guard let escaped = scalars.popFirst() else { return nil }
                    switch escaped {
                    case "n", "r", "t", "0": text.append(" ")
                    case "u":
                        // `\u{200b}`: a character that cannot be seen; it is left out.
                        while let digit = scalars.popFirst(), digit != "}" {}
                    default: text.unicodeScalars.append(escaped)
                    }
                default: text.unicodeScalars.append(c)
                }
            }
            return nil
        }
    }

    /// The whole number between two texts of a message.
    private static func number(in message: String, between start: String, and end: String) -> Int? {
        guard message.hasPrefix(start), let stop = message.range(of: end) else { return nil }
        let from = message.index(message.startIndex, offsetBy: start.count)
        return from <= stop.lowerBound ? Int(message[from..<stop.lowerBound]) : nil
    }
}

extension SkillParam {
    /// What the form calls it: what the owner said it is, else its name.
    public var title: String {
        guard description.isEmpty else { return description }
        let words = name.replacingOccurrences(of: "_", with: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }
}

extension SkillLibraryError {
    /// What the form and the lists show (`description` keeps the core's words, for the log).
    public var ownerText: String {
        switch self {
        case .invalidSkill(let m), .core(let m): FormProblem.text(m)
        case .io(let m): "This was not saved. \(FormProblem.sentence(m))"
        case .notLookedAt: "Its words are from a file. Look at them before you switch it on."
        }
    }
}

extension WorkflowLibraryError {
    /// What the form and the lists show (`description` keeps the core's words, for the log).
    public var ownerText: String {
        switch self {
        case .invalidWorkflow(let m), .core(let m): FormProblem.text(m)
        case .io(let m): "This was not saved. \(FormProblem.sentence(m))"
        case .notLookedAt: "Its words are from a file. Look at them before you switch it on."
        }
    }
}

extension OwnerText {
    /// Why something the owner asked for did not work.
    public static func problem(_ error: any Error) -> String {
        switch error {
        case let error as SkillLibraryError: error.ownerText
        case let error as WorkflowLibraryError: error.ownerText
        default: String(describing: error)
        }
    }
}
