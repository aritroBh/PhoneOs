import Foundation
import Security
import JarvisKit

/// `SecRandomCopyBytes`. A failure is an error for the operation that asked; there is no
/// other source to fall back to.
struct SecureRandomSource: RandomSource {
    struct RandomError: Error, CustomStringConvertible {
        var status: OSStatus
        var description: String { "SecRandomCopyBytes failed (\(status))" }
    }

    func bytes(count: Int) throws -> Data {
        guard count > 0 else { return Data() }
        var data = Data(count: count)
        let status = data.withUnsafeMutableBytes { buffer -> OSStatus in
            guard let base = buffer.baseAddress else { return errSecAllocate }
            return SecRandomCopyBytes(kSecRandomDefault, count, base)
        }
        guard status == errSecSuccess else { throw RandomError(status: status) }
        return data
    }
}
