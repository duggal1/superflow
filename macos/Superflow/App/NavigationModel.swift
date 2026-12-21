import Foundation
import Observation

@MainActor
@Observable
final class NavigationModel {
    enum Screen: String, CaseIterable, Identifiable {
        case dashboard, history, settings

        var id: String { rawValue }
        var title: String { rawValue.capitalized }
        var glyph: PixelGlyph {
            switch self {
            case .dashboard: .home
            case .history: .clock
            case .settings: .gear
            }
        }
    }

    var screen: Screen = .dashboard
    var searchFocusToken = 0

    func select(_ screen: Screen) {
        self.screen = screen
    }

    func focusSearch() {
        screen = .history
        searchFocusToken += 1
    }
}

extension Notification.Name {
    static let superflowNavigate = Notification.Name("superflow.navigate")
    static let superflowFocusSearch = Notification.Name("superflow.focusSearch")
}
