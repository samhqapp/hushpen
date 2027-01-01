import os

/// Correlate with the input event and displayed frame in Instruments.
/// View callbacks alone cannot tell when the system presented the keys.
enum PhoneTrace {
    static let points = OSSignposter(subsystem: "com.mandalsuraj.hushpen", category: .pointsOfInterest)
}
