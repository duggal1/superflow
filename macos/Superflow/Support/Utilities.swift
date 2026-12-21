import Foundation

extension Bundle {
    /// Resources may be flattened at the bundle root or kept inside their source
    /// folder depending on how Xcode synchronizes the group. Try both so the app
    /// behaves the same either way.
    func anyResource(_ name: String, _ extension: String, subdirectories: [String] = []) -> URL? {
        if let url = url(forResource: name, withExtension: `extension`) {
            return url
        }
        for directory in subdirectories {
            if let url = url(forResource: name, withExtension: `extension`, subdirectory: directory) {
                return url
            }
        }
        return nil
    }
}
