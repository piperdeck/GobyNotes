import AppKit
import SticklerCore

/// Declaring variables in a math area: `a, b := 1, 2`. The names and values are kept one for
/// one as they're typed: `:=` puts in an empty slot (`□`) for each name's value, and a comma
/// typed or deleted among the names adds or takes away a value to match.
extension NoteTextView {
    /// The math line the caret (or a selection on one line) is in, when it's in a math area
    /// and not in code.
    private func mathLine(at sel: NSRange) -> (prefix: LinePrefix, line: MathLine)? {
        guard isEditable, !hasMarkedText(), !hasExtraCursors, selectedRanges.count == 1 else { return nil }
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
        guard sel.location >= prefix.contentStart, NSMaxRange(sel) <= prefix.contentEnd, !isInCodeBlock(prefix),
              mathArea(containing: sel.location) != nil else { return nil }
        return (prefix, MathLine(ns, prefix))
    }

    /// Typing in a declaration. Returns whether it was taken care of here.
    func typeInMathDeclaration(_ typed: String) -> Bool {
        let sel = selectedRange()
        switch typed {
        case "=": return completeAssignment(sel)
        case ",": return typeComma(sel)
        case " ":
            // A space typed with an empty slot selected (`, □`) is the space before it, which
            // is already there: the slot stays selected for what comes next.
            guard sel.length == 1, ns.character(at: sel.location) == MathArea.placeholderCharacter,
                  sel.location > 0, MathLine.isSpace(ns.character(at: sel.location - 1)),
                  mathLine(at: sel) != nil else { return false }
            return true
        default: return false
        }
    }

    /// `=` typed after `:`, at the end of the line: an empty slot for each name's value, the
    /// first selected.
    private func completeAssignment(_ sel: NSRange) -> Bool {
        guard sel.length == 0, sel.location > 0, ns.character(at: sel.location - 1) == 0x3A,
              let (prefix, _) = mathLine(at: sel) else { return false }
        let rest = NSRange(location: sel.location, length: prefix.contentEnd - sel.location)
        guard MathLine.trimmed(ns, rest).length == 0 else { return false }
        var start = prefix.contentStart
        if let marks = HeadingParser.marksRange(ns, prefix) { start = max(start, NSMaxRange(marks)) }
        let left = NSRange(location: start, length: sel.location - 1 - start)
        let names = MathLine.split(ns, left, digitGrouping: false)
        guard names.contains(where: { $0.length > 0 }) else { return false }
        let slots = Array(repeating: MathArea.placeholder, count: names.count).joined(separator: ", ")
        return applyEdits([(rest, "= " + slots)], selection: NSRange(location: sel.location + 2, length: 1), actionName: "Typing")
    }

    /// A comma among the names adds a name (an empty slot, selected, unless it splits one) and
    /// a value slot after the matching value. Among the values, a comma typed just before the
    /// one that's there goes on past it, to the next value.
    private func typeComma(_ sel: NSRange) -> Bool {
        guard let (_, line) = mathLine(at: sel), line.isDeclaration else { return false }
        if NSMaxRange(sel) <= line.assignment.location {
            guard sel.length == 0 else { return false }
            let index = line.nameIndex(at: sel.location)
            let name = line.names[index]
            // Nothing typed after the caret in its name: the new name is a slot to fill.
            let restOfName = sel.location >= NSMaxRange(name)
            var edits: [(NSRange, String)] = [(sel, restOfName ? ", " + MathArea.placeholder : ", ")]
            if index < line.values.count {
                edits.append((NSRange(location: NSMaxRange(line.values[index]), length: 0), ", " + MathArea.placeholder))
            } else if let last = line.values.last {
                edits.append((NSRange(location: NSMaxRange(last), length: 0), ", " + MathArea.placeholder))
            }
            let selection = NSRange(location: sel.location + 2, length: restOfName ? 1 : 0)
            return applyEdits(edits, selection: selection, actionName: "Typing")
        }
        guard sel.length == 0, sel.location >= NSMaxRange(line.assignment),
              let next = line.values.firstIndex(where: { $0.location > sel.location }), next > 0,
              NSMaxRange(line.values[next - 1]) <= sel.location else { return false }
        let between = NSRange(location: sel.location, length: line.values[next].location - sel.location)
        guard ns.substring(with: between).trimmingCharacters(in: .whitespaces) == "," else { return false }
        let value = line.values[next]
        let isSlot = value.length == 1 && ns.character(at: value.location) == MathArea.placeholderCharacter
        setSelectedRange(isSlot ? value : NSRange(location: value.location, length: 0))
        return true
    }

    /// Deleting a comma among the names (or an empty name slot, with the comma before it) puts
    /// the names on either side together, and takes away an empty value slot to match. When
    /// both values are filled in, both stay, and the line shows `err` until one goes.
    /// Returns whether it was taken care of here.
    func deleteInMathDeclaration(forward: Bool) -> Bool {
        let sel = selectedRange()
        var range = sel.length > 0 ? sel : forward ? NSRange(location: sel.location, length: 1)
            : NSRange(location: sel.location - 1, length: 1)
        guard range.location >= 0, NSMaxRange(range) <= ns.length, let (_, line) = mathLine(at: range), line.isDeclaration,
              NSMaxRange(range) <= line.assignment.location else { return false }
        // An empty name slot goes with the comma before it.
        if let slot = line.names.firstIndex(where: { $0 == range }), slot > 0,
           range.length == 1, ns.character(at: range.location) == MathArea.placeholderCharacter {
            let before = line.names[slot - 1]
            range = NSRange(location: NSMaxRange(before), length: NSMaxRange(range) - NSMaxRange(before))
        }
        let commas = (ns.substring(with: range) as NSString).components(separatedBy: ",").count - 1
        guard commas > 0 else { return false }
        let first = line.nameIndex(at: range.location)
        // The values of the names put together, of which as many as there were commas go,
        // if they're empty slots.
        // (There may be fewer values than names, or none yet.)
        let joined = (first...(first + commas)).filter { $0 < line.values.count }
        var dropped = Set<Int>()
        for index in joined.reversed() where dropped.count < commas && joined.count - dropped.count > 1 {
            let value = line.values[index]
            let isEmpty = value.length == 0 || (value.length == 1 && ns.character(at: value.location) == MathArea.placeholderCharacter)
            if isEmpty { dropped.insert(index) }
        }
        var edits: [(NSRange, String)] = [(range, "")]
        if !dropped.isEmpty, let firstValue = line.values.first, let lastValue = line.values.last {
            let kept = line.values.indices.filter { !dropped.contains($0) }.map { ns.substring(with: line.values[$0]) }
            edits.append((NSRange(location: firstValue.location, length: NSMaxRange(lastValue) - firstValue.location),
                          kept.joined(separator: ", ")))
        }
        return applyEdits(edits, selection: NSRange(location: range.location, length: 0), actionName: "Delete")
    }
}
