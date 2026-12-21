import os

/// Intervals around the editor's work after each edit, for Instruments: profile Goby with the
/// Points of Interest (or os_signpost) instrument and type, and each step shows how long it took.
/// Costs next to nothing when nothing is recording.
let editorSignposter = OSSignposter(subsystem: "app.gobynotes", category: .pointsOfInterest)

func signpost<T>(_ name: StaticString, _ body: () throws -> T) rethrows -> T {
    try editorSignposter.withIntervalSignpost(name, around: body)
}
