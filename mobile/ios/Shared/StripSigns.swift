import CoreGraphics

/// Whether the app that is typed in has loaded Apple's keyboard, as far as a keyboard can see. iOS then puts its empty
/// strip over ours, and tells neither about the strip nor which app this is. See `KeyMetrics.hasStrip`.
struct StripSigns {
    /// The height iOS opens the keyboard with: the last one it had in this app, or Apple's in an app that has not shown it.
    private(set) var openedAt: CGFloat?
    private(set) var loaded = false

    /// `switched`: the user went to another keyboard before, so ours comes back in an app that has loaded that one.
    mutating func opened(at height: CGFloat, switched: Bool) {
        openedAt = height
        loaded = loaded || switched
    }

    /// The app says that it is in front. iOS loads Apple's keyboard in an app that goes to the background with a keyboard
    /// open, and brings that keyboard back before the app is in front. A field that the app itself opens on the way back,
    /// as a search app does, gets its keyboard only after that, and has no strip.
    /// `paused`: this keyboard was open all along, as under Control Center.
    mutating func appCameToFront(paused: Bool) {
        if !paused, openedAt != nil { loaded = true }
    }
}
