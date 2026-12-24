import Foundation

/// A JSON schema in the few shapes Apple's guided generation can hold a reply to
/// (`DynamicGenerationSchema`; the app's adapter turns this into one). Read from the schema
/// the core sends with a request, so the core stays the one place that says what an action
/// looks like.
public indirect enum GuidedSchema: Sendable, Equatable {
    /// Exactly this text.
    case constant(String)
    /// One of these texts.
    case oneOf([String])
    case text
    case integer(minimum: Int?, maximum: Int?)
    case number(minimum: Double?, maximum: Double?)
    case boolean
    case object([Property])
    /// One of these objects.
    case anyOf([GuidedSchema])

    public struct Property: Sendable, Equatable {
        public let name: String
        public let schema: GuidedSchema
        public let isOptional: Bool
        /// Told to the model with the property.
        public let note: String?

        public init(name: String, schema: GuidedSchema, isOptional: Bool, note: String? = nil) {
            self.name = name
            self.schema = schema
            self.isOptional = isOptional
            self.note = note
        }
    }

    /// Something in the schema has no counterpart: the reply is then free text, which the
    /// core's tolerant parser reads.
    public struct NotExpressible: Error, Equatable, CustomStringConvertible {
        public let description: String
    }

    /// The schema in `text`, or `NotExpressible`.
    ///
    /// Two things are said more loosely than the core says them, and neither can let a reply
    /// through that means something else, because the core reads every reply again: a longest
    /// length is left out (it only keeps thoughts short), and an object of any shape (a
    /// tool's arguments) becomes a text that holds the JSON object, a form the core's parser
    /// accepts.
    public init(jsonSchema text: String) throws {
        let json: JSONValue
        do {
            json = try JSONValue(parsing: text)
        } catch {
            throw ModelError.invalidSchema(String(describing: error))
        }
        self = try Self.read(json, at: "the schema")
    }

    /// Keywords that say nothing about the reply's shape, or that are left out (see above).
    private static let passedOver: Set<String> = ["$schema", "title", "description", "maxLength"]

    private static func read(_ json: JSONValue, at place: String) throws -> GuidedSchema {
        guard case .object(let all) = json else { throw NotExpressible(description: "\(place) is not an object") }
        let fields = all.filter { !passedOver.contains($0.key) }
        func only(_ known: Set<String>) throws {
            if let other = fields.keys.filter({ !known.contains($0) }).min() {
                throw NotExpressible(description: "\(place) uses \"\(other)\"")
            }
        }
        if let choices = fields["oneOf"] ?? fields["anyOf"] {
            try only(["oneOf", "anyOf"])
            guard fields.count == 1, let list = choices.arrayValue, !list.isEmpty else {
                throw NotExpressible(description: "\(place) has no list of choices")
            }
            return .anyOf(try list.enumerated().map { try read($1, at: "choice \($0 + 1)") })
        }
        if let constant = fields["const"] {
            try only(["const", "type"])
            guard let text = constant.stringValue else { throw NotExpressible(description: "\(place) is a constant that is not a text") }
            return .constant(text)
        }
        switch fields["type"]?.stringValue {
        case "string":
            try only(["type", "enum"])
            guard let list = fields["enum"] else { return .text }
            let texts = list.arrayValue?.compactMap(\.stringValue) ?? []
            guard !texts.isEmpty, texts.count == list.arrayValue?.count else {
                throw NotExpressible(description: "\(place) lists values that are not texts")
            }
            return .oneOf(texts)
        case "integer":
            try only(["type", "minimum", "maximum"])
            return .integer(minimum: fields["minimum"]?.numberValue.map(\.clampedInt), maximum: fields["maximum"]?.numberValue.map(\.clampedInt))
        case "number":
            try only(["type", "minimum", "maximum"])
            return .number(minimum: fields["minimum"]?.numberValue, maximum: fields["maximum"]?.numberValue)
        case "boolean":
            try only(["type"])
            return .boolean
        case "object":
            try only(["type", "properties", "required", "additionalProperties"])
            guard case .object(let properties)? = fields["properties"] else {
                throw NotExpressible(description: "\(place) is an object of any shape")
            }
            // Apple's objects are closed: that is what the core asks for.
            guard fields["additionalProperties"] == .bool(false) else {
                throw NotExpressible(description: "\(place) is an object that may hold more than it names")
            }
            let required = fields["required"]?.arrayValue?.compactMap(\.stringValue) ?? []
            guard Set(required).count == required.count, required.allSatisfy({ properties[$0] != nil }) else {
                throw NotExpressible(description: "\(place) requires something that it does not describe")
            }
            // The order the model writes them in, which is the order it decides in: a thought is
            // worth nothing after the decision, and a text needs its field first. The core lists
            // the required ones in that order and puts the optional ones after them. A JSON
            // object has no order of its own; no action has two optional ones.
            let names = required + properties.keys.filter { !required.contains($0) }.sorted()
            return .object(try names.map { name in
                let value = properties[name] ?? .null
                if isAnyObject(value) {
                    return Property(name: name, schema: .text, isOptional: !required.contains(name), note: "A JSON object, written as text")
                }
                return Property(name: name, schema: try read(value, at: "\"\(name)\""), isOptional: !required.contains(name))
            })
        default:
            throw NotExpressible(description: "\(place) has no type Jarvis can express")
        }
    }

    private static func isAnyObject(_ json: JSONValue) -> Bool {
        guard case .object(let fields) = json else { return false }
        return fields.filter { !passedOver.contains($0.key) } == ["type": "object"]
    }
}
