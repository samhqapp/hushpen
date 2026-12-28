import Foundation

/// Whether the field has text, which decides if the return key can act. iOS shows a keyboard only the words around the
/// cursor, and some fields never tell them. In such a field the text that the keyboard typed itself counts.
struct FieldText: Equatable {
    private var document: UUID?
    /// The field has told some of its text, so it also says when it is empty.
    private var tells = false
    /// The characters that the keyboard has added to the field, less the ones it has deleted.
    private var typed = 0

    /// The app told its text again.
    mutating func heard(hasText: Bool, in document: UUID?) {
        move(to: document)
        if hasText { tells = true } else if tells { typed = 0 }
    }

    /// The keyboard has changed the text.
    mutating func edited(added: Int, removed: Int, in document: UUID?) {
        move(to: document)
        typed = max(0, typed + added - removed)
    }

    /// `told` is what iOS says at this moment.
    func hasText(told: Bool) -> Bool { told || typed > 0 }

    /// iOS can have no name for a field while it changes.
    private mutating func move(to document: UUID?) {
        guard let document, document != self.document else { return }
        self = FieldText()
        self.document = document
    }
}
