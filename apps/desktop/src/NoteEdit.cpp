#include "NoteEdit.h"
#include "TableView.h"
#include "Text.h"

#include <QAbstractTextDocumentLayout>
#include <QApplication>
#include <QDateTime>
#include <QClipboard>
#include <QContextMenuEvent>
#include <QInputMethodEvent>
#include <QJsonDocument>
#include <QJsonObject>
#include <QInputDialog>
#include <QKeyEvent>
#include <QListWidget>
#include <QMenu>
#include <QMimeData>
#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>
#include <QTextBlock>
#include <QScrollBar>
#include <QTimer>

using namespace notetext;

namespace {

stickler::EditSettings settings() {
    // shortcut: the defaults until Settings exists (decision 19's smart quotes, the pairs turned off one by one).
    return stickler::EditSettings{rust::String("([{<\"'`"), rust::String(), false, rust::String(),
                                  QDateTime::currentDateTime().offsetFromUtc() / 60, false};
}

// What the list was put away for: the word for math's lists, which stay away while it's typed on, and for the rest
// exactly what's typed.
QString completionKey(const stickler::CompletionInfo& info) {
    const QString kind = qstr(info.kind);
    const bool word = kind == "operations" || kind == "variables";
    return QString("%1:%2").arg(info.range.location).arg(word ? kind : qstr(info.query));
}

rust::Slice<const stickler::Span> slice(const std::vector<stickler::Span>& s) { return {s.data(), s.size()}; }

// The keys that move the caret or extend its selection.
bool isMove(const QKeyEvent* e) {
    for (int key = QKeySequence::MoveToNextChar; key <= QKeySequence::SelectEndOfDocument; ++key)
        if (e->matches(QKeySequence::StandardKey(key))) return true;
    return false;
}

} // namespace

NoteEdit::NoteEdit(const QString& file, QWidget* parent)
    : QTextEdit(parent), m_core(stickler::open_editor(rstr(file), settings())) {
    m_font = QFont("Segoe UI Variable Text", 11);
    document()->setDocumentMargin(16);
    setUp();
}

NoteEdit::NoteEdit(rust::Box<stickler::NoteEditor> cell, NoteEdit* note, QWidget* parent)
    : QTextEdit(parent), m_core(std::move(cell)), m_note(note) {
    m_font = note->m_font;
    setFrameShape(QFrame::NoFrame);
    setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    document()->setDocumentMargin(0);
    setUp();
}

NoteEdit::~NoteEdit() {
    // (A cell's list is the note's child, so that it isn't cut off by the cell.)
    if (m_note) delete m_list;
    for (TableView* table : m_tables) { table->blockSignals(true); delete table; }
    m_tables.clear();
}

void NoteEdit::setUp() {
    setUndoRedoEnabled(false);
    setAcceptRichText(false);
    setFont(m_font);
    document()->setDefaultFont(m_font);
    setTabStopDistance(24);
    m_objects = new ObjectRenderer([this](int at) { return m_widgets.value(at); },
                                   [this] { return viewport()->width() - 2 * document()->documentMargin() - 8; }, this);
    m_objects->tableSize = [this](int at) {
        const TableView* table = tableAt(at);
        return table ? table->fullSize() : QSizeF(40, 20);
    };
    document()->documentLayout()->registerHandler(objects::ObjectType, m_objects);
    connect(document()->documentLayout(), &QAbstractTextDocumentLayout::documentSizeChanged, this, &NoteEdit::placeTables, Qt::QueuedConnection);
    connect(this, &QTextEdit::selectionChanged, this, [this] { for (TableView* table : m_tables) table->update(); });
    viewport()->setMouseTracking(true);
    m_list = new QListWidget(m_note ? m_note->viewport() : viewport());
    m_list->setFocusPolicy(Qt::NoFocus);
    m_list->hide();
    connect(m_list, &QListWidget::itemClicked, this, [this] { chooseFromList(); });
    reload();
    setCursorWidth(0);
    const int flash = QApplication::cursorFlashTime();
    m_blink.setInterval(flash > 0 ? flash / 2 : 500);
    connect(&m_blink, &QTimer::timeout, this, [this] {
        m_caretOn = !m_caretOn;
        if (m_extra.isEmpty()) viewport()->update(cursorRect().adjusted(-2, 0, 2, 0)); else viewport()->update();
    });
    connect(this, &QTextEdit::cursorPositionChanged, this, &NoteEdit::wakeCaret);
    connect(this, &QTextEdit::selectionChanged, this, &NoteEdit::wakeCaret);
    connect(document(), &QTextDocument::contentsChange, this, [this](int, int removed, int added) {
        // Something other than the core changed the text: the core's note is the truth, so show it again.
        if (!m_applying && (removed > 0 || added > 0)) QTimer::singleShot(0, this, &NoteEdit::reload);
    });
}

QString NoteEdit::file() const { return qstr(m_core->file()); }

QString NoteEdit::documentText() const { return document()->toRawText().replace(ParagraphSeparator, QChar('\n')); }

QString NoteEdit::lineStyle(int position) const {
    return document()->findBlock(position).blockFormat().property(StyleProperty).toString();
}

bool NoteEdit::hasKind(int position, const QString& kind) const {
    QTextCursor c(document());
    c.setPosition(position + 1);
    return c.charFormat().property(KindsProperty).toStringList().contains(kind);
}

// MARK: Sending input

stickler::Span NoteEdit::selection() const {
    const QTextCursor c = textCursor();
    return stickler::Span{uint32_t(c.selectionStart()), uint32_t(c.selectionEnd() - c.selectionStart())};
}

std::vector<stickler::Span> NoteEdit::selections() const {
    std::vector<stickler::Span> out;
    for (const QTextCursor& c : cursors())
        out.push_back({uint32_t(c.selectionStart()), uint32_t(c.selectionEnd() - c.selectionStart())});
    return out;
}

bool NoteEdit::hasSelections() const {
    const auto all = cursors();
    return std::any_of(all.begin(), all.end(), [](const QTextCursor& c) { return c.hasSelection(); });
}

QVector<QPair<int, int>> NoteEdit::cursorRanges() const {
    QVector<QPair<int, int>> out;
    for (const auto& s : selections()) out.append({int(s.location), int(s.length)});
    std::sort(out.begin(), out.end());
    return out;
}

void NoteEdit::setCursors(const QVector<QTextCursor>& cursors) {
    std::vector<stickler::Span> spans;
    for (const QTextCursor& c : cursors) spans.push_back({uint32_t(c.selectionStart()), uint32_t(c.selectionEnd() - c.selectionStart())});
    QVector<QTextCursor> next;
    for (const auto& span : stickler::merge_cursors(slice(spans))) {
        const int start = int(span.location), end = start + int(span.length);
        // The cursor this was, as it is (which way it goes, the column it keeps to), stretched over any that met it.
        QTextCursor c = *std::find_if(cursors.begin(), cursors.end(), [&](const QTextCursor& c) { return c.selectionStart() >= start && c.selectionEnd() <= end; });
        if (c.selectionStart() != start || c.selectionEnd() != end) {
            const bool backwards = c.position() < c.anchor();
            c.setPosition(backwards ? end : start);
            c.setPosition(backwards ? start : end, QTextCursor::KeepAnchor);
        }
        next.append(c);
    }
    if (next.isEmpty()) return;
    setTextCursor(next.takeFirst());
    m_extra = next;
    showExtraSelections();
}

void NoteEdit::showExtraSelections() {
    QList<ExtraSelection> shown;
    for (const QTextCursor& c : m_extra) {
        if (!c.hasSelection()) continue;
        ExtraSelection s;
        s.cursor = c;
        s.format.setBackground(palette().brush(QPalette::Highlight));
        s.format.setForeground(palette().brush(QPalette::HighlightedText));
        shown.append(s);
    }
    setExtraSelections(shown);
    viewport()->update();
}

void NoteEdit::moveCursors(QKeyEvent* e) {
    QVector<QTextCursor> all = cursors();
    for (QTextCursor& c : all) {
        const int from = c.position();
        setTextCursor(c);
        QTextEdit::keyPressEvent(e);
        skipHidden(from);
        keepOffDone(from);
        c = textCursor();
    }
    setCursors(all);
    ensureCursorVisible();
}

void NoteEdit::setSmartChoice(stickler::SmartChoice choice) { apply(m_core->set_smart_choice(choice, slice(selections()))); }

void NoteEdit::select(const stickler::Span& span) {
    QTextCursor c(document());
    const int end = std::min(int(span.location + span.length), document()->characterCount() - 1);
    c.setPosition(std::min(int(span.location), end));
    c.setPosition(end, QTextCursor::KeepAnchor);
    setTextCursor(c);
}

stickler::Input NoteEdit::input(stickler::InputKind kind, const QString& text) {
    return {kind, rstr(text), rust::Vec<rust::String>(), false, rust::String(), -1};
}

bool NoteEdit::send(stickler::InputKind kind, const QString& text, const stickler::Span* at) {
    const auto sel = at ? std::vector<stickler::Span>{*at} : selections();
    const auto result = m_core->input(input(kind, text), slice(sel));
    if (result.changes.empty() && result.selection.empty() && !result.beep) return false;
    apply(result);
    // A table just made is gone into.
    if (kind == stickler::InputKind::Type || kind == stickler::InputKind::Complete)
        for (const auto& change : result.changes) for (const auto& object : change.objects)
            if (qstr(object.list) == "tables") if (TableView* table = tableAt(int(change.location + object.location))) table->activate({0, 0});
    return true;
}

void NoteEdit::sendAt(stickler::InputKind kind, int at) {
    const auto sel = selections();
    const stickler::Input input{kind, rust::String(), rust::Vec<rust::String>(), false, rust::String(), at};
    apply(m_core->input(input, slice(sel)));
}

void NoteEdit::undo() { if (m_note) m_note->undo(); else apply(m_core->undo()); }
void NoteEdit::redo() { if (m_note) m_note->redo(); else apply(m_core->redo()); }

void NoteEdit::keyPressEvent(QKeyEvent* e) {
    using K = stickler::InputKind;
    if (onKey && !m_list->isVisible() && onKey(e)) return;
    const bool modifier = e->key() == Qt::Key_Control || e->key() == Qt::Key_Shift || e->key() == Qt::Key_Alt || e->key() == Qt::Key_Meta;
    if (m_selectedAnswer >= 0 && !modifier) {
        // A selected answer isn't text: Copy copies it, and Backspace and Delete only let go of it.
        const QString text = answer(m_selectedAnswer);
        if (e == QKeySequence::Copy) { QApplication::clipboard()->setText(text); return; }
        m_selectedAnswer = -1;
        viewport()->update();
        if (e->key() == Qt::Key_Backspace || e->key() == Qt::Key_Delete || e->key() == Qt::Key_Escape) return;
    }
    if (m_picking && !modifier && pickOperation(e)) return;
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const bool ctrl = mods & Qt::ControlModifier, alt = mods & Qt::AltModifier, shift = mods & Qt::ShiftModifier;
    if (e == QKeySequence::Undo) return undo();
    if (e == QKeySequence::Redo || (ctrl && shift && e->key() == Qt::Key_Z)) return redo();
    if (e == QKeySequence::Cut) {
        cutSelections();
        return;
    }
    if (e == QKeySequence::Copy) return copySelections();
    if (!m_extra.isEmpty() && (e->key() == Qt::Key_Escape || e == QKeySequence::SelectAll)) {
        setCursors({textCursor()});
        if (e->key() == Qt::Key_Escape) return;
    }
    // While the list is up, it takes the arrows, Return, Tab and Escape.
    if (m_list->isVisible() && !ctrl && !alt) {
        switch (e->key()) {
        case Qt::Key_Up:
        case Qt::Key_Down: {
            const int n = m_list->count();
            m_list->setCurrentRow((m_list->currentRow() + (e->key() == Qt::Key_Down ? 1 : n - 1)) % n);
            return;
        }
        case Qt::Key_Return:
        case Qt::Key_Enter:
        case Qt::Key_Tab:
            chooseFromList();
            return;
        case Qt::Key_Escape: {
            m_dismissed = completionKey(m_core->completion(uint32_t(textCursor().position())));
            closeList();
            return;
        }
        default:
            break;
        }
    }
    switch (e->key()) {
    case Qt::Key_Return:
    case Qt::Key_Enter:
        if (ctrl && !alt) { send(shift ? K::ToggleCheckedNested : K::ToggleChecked); return; }
        if (alt) return;
        send(shift ? K::LineBreak : K::Return);
        return;
    case Qt::Key_Tab:
        if (!ctrl && !alt) send(K::Tab);
        return;
    case Qt::Key_Backtab:
        send(K::Backtab);
        return;
    case Qt::Key_Backspace:
        if (!alt) send(ctrl ? K::DeleteWordBackward : K::Backspace);
        return;
    case Qt::Key_Delete:
        if (!alt) send(ctrl ? K::DeleteWordForward : K::Delete);
        return;
    case Qt::Key_Up:
    case Qt::Key_Down:
        if (alt && !ctrl) { send(e->key() == Qt::Key_Up ? K::MoveLinesUp : K::MoveLinesDown); return; }
        break;
    case Qt::Key_K:
        if (ctrl && shift) { send(K::DeleteLines); return; }
        break;
    case Qt::Key_BracketRight:
    case Qt::Key_BracketLeft:
        if (ctrl && !alt) { send(e->key() == Qt::Key_BracketRight ? K::Indent : K::Outdent); return; }
        break;
    default:
        break;
    }
    if (const auto format = formatFor(e)) { send(format->first, format->second); return; }
    if (ctrl && !alt) {
        const int key = e->key();
        if (!shift && key == Qt::Key_K) { insertLink(); return; }
        if (!shift && key == Qt::Key_Period) {
            if (!m_extra.isEmpty() || !m_core->takes_operation(selection())) { QApplication::beep(); return; }
            m_picking = true;
            m_filter.clear();
            updateList();
            return;
        }
        if (shift && key == Qt::Key_C) { plainCopy(); return; }
        if (shift && key == Qt::Key_V) { plainPaste(); return; }
    }
    // Typed text; Ctrl+Alt is AltGr, which types on European keyboards.
    const QString text = e->text();
    if (!text.isEmpty() && text.at(0).isPrint() && (!ctrl || alt)) {
        send(K::Type, text);
        return;
    }
    // Moving the caret, selecting, copying: the view's own, kept out of folded lines.
    if (!m_extra.isEmpty() && isMove(e)) return moveCursors(e);
    const int from = textCursor().position();
    QTextEdit::keyPressEvent(e);
    skipHidden(from);
    keepOffDone(from);
    if (enterTable(from, e->key())) return;
    // The list is about what's typed at the caret, so moving away from it puts it away.
    if (textCursor().position() != from) closeList();
}

// Formatting and text styles (specs/apps/windows.md: Formatting, Highlights, Headings, Lists, Quotes, Code).
std::optional<std::pair<stickler::InputKind, QString>> NoteEdit::formatFor(const QKeyEvent* e) {
    using K = stickler::InputKind;
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const int key = e->key();
    if (mods == Qt::ControlModifier) {
        if (key == Qt::Key_B) return {{K::ToggleFormat, "bold"}};
        if (key == Qt::Key_I) return {{K::ToggleFormat, "italic"}};
        if (key == Qt::Key_Backslash) return {{K::ClearFormatting, ""}};
        if (key >= Qt::Key_1 && key <= Qt::Key_6) return {{K::SetHeading, QString::number(key - Qt::Key_0)}};
    } else if (mods == (Qt::ControlModifier | Qt::ShiftModifier)) {
        if (key == Qt::Key_X) return {{K::ToggleFormat, "strikethrough"}};
        if (key == Qt::Key_H) return {{K::ToggleFormat, "highlight-yellow"}};
        if (key == Qt::Key_E) return {{K::ToggleCode, ""}};
        if (key == Qt::Key_N) return {{K::SetTextStyle, "body"}};
        if (key == Qt::Key_L) return {{K::ToggleList, "bullet"}};
        if (key == Qt::Key_O) return {{K::ToggleList, "numbered"}};
        if (key == Qt::Key_Q) return {{K::ToggleList, "quote"}};
    }
    return std::nullopt;
}

void NoteEdit::inputMethodEvent(QInputMethodEvent* e) {
    if (e->commitString().isEmpty() && e->replacementLength() == 0) return QTextEdit::inputMethodEvent(e);
    if (onText && e->replacementLength() == 0 && onText(e->commitString())) {
        QInputMethodEvent rest(e->preeditString(), e->attributes());
        return QTextEdit::inputMethodEvent(&rest);
    }
    // The finished text goes to the core as typing, replacing what the input method says it replaces.
    stickler::Span sel = selection();
    if (e->replacementLength() > 0) sel = {uint32_t(textCursor().position() + e->replacementStart()), uint32_t(e->replacementLength())};
    send(stickler::InputKind::Type, e->commitString(), &sel);
    // What's still being composed stays the view's.
    QInputMethodEvent rest(e->preeditString(), e->attributes());
    QTextEdit::inputMethodEvent(&rest);
}

const QString NoteEdit::FragmentType = "application/x-stickler-note";

void NoteEdit::insertFromMimeData(const QMimeData* source) {
    // shortcut: images aren't pasted yet (they need the note's Images folder, which comes with All Notes).
    if (onPaste && onPaste(source)) return;
    const auto sel = selections();
    if (source->hasFormat(FragmentType)) {
        const stickler::Input input{stickler::InputKind::PasteNote, rust::String(), rust::Vec<rust::String>(), false,
                                    rstr(QString::fromUtf8(source->data(FragmentType))), -1};
        apply(m_core->input(input, slice(sel)));
    } else if (source->hasText()) {
        send(stickler::InputKind::Paste, source->text());
    }
}

QMimeData* NoteEdit::createMimeDataFromSelection() const {
    auto* data = new QMimeData;
    const auto copied = m_core->copy(slice(selections()));
    data->setData(FragmentType, QByteArray(copied.note.data(), qsizetype(copied.note.size())));
    data->setText(qstr(copied.markdown));
    return data;
}

void NoteEdit::copySelections() {
    if (hasSelections()) QApplication::clipboard()->setMimeData(createMimeDataFromSelection());
}

void NoteEdit::cutSelections() {
    if (!hasSelections()) return;
    copySelections();
    send(stickler::InputKind::DeleteSelection);
}

void NoteEdit::plainCopy() {
    if (!hasSelections()) { QApplication::beep(); return; }
    QApplication::clipboard()->setText(qstr(m_core->copy(slice(selections())).plain));
}

void NoteEdit::plainPaste() {
    const QString text = QApplication::clipboard()->text();
    if (!text.isEmpty()) send(stickler::InputKind::PastePlain, text);
}

void NoteEdit::contextMenuEvent(QContextMenuEvent* e) {
    QMenu menu(this);
    menu.addAction(tr("Undo"), QKeySequence::Undo, this, &NoteEdit::undo)->setEnabled(m_core->can_undo());
    menu.addAction(tr("Redo"), QKeySequence::Redo, this, &NoteEdit::redo)->setEnabled(m_core->can_redo());
    menu.addSeparator();
    const bool selected = hasSelections();
    menu.addAction(tr("Cut"), QKeySequence::Cut, this, &NoteEdit::cutSelections)->setEnabled(selected);
    menu.addAction(tr("Copy"), QKeySequence::Copy, this, &NoteEdit::copySelections)->setEnabled(selected);
    menu.addAction(tr("Paste"), QKeySequence::Paste, this, &QTextEdit::paste)->setEnabled(canPaste());
    menu.addSeparator();
    if (m_note) {
        menu.addAction(tr("Select All"), QKeySequence::SelectAll, this, &QTextEdit::selectAll);
        if (onMenu) onMenu(menu);
        menu.exec(e->globalPos());
        return;
    }
    // This note's own choice (shortcut: here until the note window's ⋯ menu exists).
    QMenu* smart = menu.addMenu(tr("Smart Checklists"));
    for (const auto& [title, choice] : {std::pair{tr("Use Setting"), stickler::SmartChoice::UseSetting},
                                        std::pair{tr("On"), stickler::SmartChoice::On}, std::pair{tr("Off"), stickler::SmartChoice::Off}}) {
        QAction* action = smart->addAction(title, this, [this, choice = choice] { setSmartChoice(choice); });
        action->setCheckable(true);
        action->setChecked(m_core->smart_choice() == choice);
    }
    menu.addSeparator();
    menu.addAction(tr("Select All"), QKeySequence::SelectAll, this, [this] { setCursors({textCursor()}); selectAll(); });
    menu.exec(e->globalPos());
}

// MARK: Applying changes

void NoteEdit::apply(const stickler::EditResult& result) {
    m_applying = true;
    for (const auto& change : result.changes) applyChange(change);
    m_applying = false;
    m_picking = false;
    if (!result.selection.empty()) {
        QVector<QTextCursor> next;
        for (const auto& span : result.selection) { select(span); next.append(textCursor()); }
        setCursors(next);
    }
    // Undo of an edit at several of a table's cells puts their cursors back.
    if (!result.cells.empty() && !result.selection.empty())
        if (TableView* table = m_note ? nullptr : tableAt(int(result.selection[0].location))) { refreshStructure(); table->putCursors(result.cells); }
    if (result.beep) QApplication::beep();
    if (!result.changes.empty()) { refreshStructure(); emit edited(); }
    updateList();
    wakeCaret();
    ensureCursorVisible();
    viewport()->update();
}

bool NoteEdit::isComposing() const {
    for (const TableView* table : m_tables) if (table->editor() && table->editor()->isComposing()) return true;
    return !textCursor().block().layout()->preeditAreaText().isEmpty();
}

bool NoteEdit::receive(const QString& file) {
    if (isComposing()) return false;
    const auto found = std::find_if(m_tables.begin(), m_tables.end(), [](TableView* t) { return t->active().has_value(); });
    TableView* table = found == m_tables.end() ? nullptr : *found;
    const auto cells = table ? table->cellCursors() : std::vector<stickler::CellCursor>();
    const QString key = table ? table->key() : QString();
    const QVector<QTextCursor> was = cursors();
    const auto result = m_core->receive(rstr(file), slice(selections()), table ? uint32_t(table->at()) : 0, {cells.data(), cells.size()});
    if (result.changes.empty()) return true;
    // The first line in view stays where it is, whatever changed above it.
    const QTextCursor top = cursorForPosition(QPoint(0, 0));
    const int y = cursorRect(top).top();
    QVector<bool> backwards;
    for (const QTextCursor& c : was) backwards << (c.position() < c.anchor());
    m_applying = true;
    for (const auto& change : result.changes) applyChange(change);
    m_applying = false;
    QVector<QTextCursor> next;
    for (const auto& span : result.selection) {
        const int start = int(span.location), end = start + int(span.length);
        const bool back = result.selection.size() == size_t(backwards.size()) && backwards[next.size()];
        QTextCursor c(document());
        c.setPosition(back ? end : start);
        c.setPosition(back ? start : end, QTextCursor::KeepAnchor);
        next.append(c);
    }
    setCursors(next);
    refreshStructure();
    if (table) {
        TableView* now = result.cells.empty() ? nullptr : tableAt(int(result.selection[0].location));
        if (now != table && m_tables.contains(table)) table->deactivate();
        if (!now) setFocus();
        else if (now != table || now->key() != key) now->putCursors(result.cells);
    }
    updateList();
    verticalScrollBar()->setValue(verticalScrollBar()->value() + cursorRect(top).top() - y);
    viewport()->update();
    return true;
}

void NoteEdit::applyChange(const stickler::Change& change) {
    notetext::apply(document(), change, {m_font, palette().color(QPalette::PlaceholderText), m_note != nullptr});
}

void NoteEdit::reload() {
    const stickler::Span sel = selection();
    m_applying = true;
    document()->clear();
    applyChange(m_core->whole());
    m_applying = false;
    select(sel);
    setCursors({textCursor()});
    refreshStructure();
    viewport()->update();
}

void NoteEdit::refreshStructure() {
    refreshFolds();
    refreshTables();
    m_done.clear();
    for (const auto& s : m_core->done_sections()) m_done.append(s);
    m_hovered = -1;
    refreshWidgets();
    refreshMath();
    m_labels.clear();
    for (const auto& label : m_core->numbering()) m_labels.insert(int(label.location), qstr(label.label));
}

// MARK: Drawing

void NoteEdit::wakeCaret() {
    m_caretOn = true;
    if (hasFocus() && QApplication::cursorFlashTime() > 0) m_blink.start(); else m_blink.stop();
    viewport()->update();
}

void NoteEdit::focusInEvent(QFocusEvent* e) {
    QTextEdit::focusInEvent(e);
    // Back in the note's text: no cell's being edited.
    if (e->reason() != Qt::ActiveWindowFocusReason && e->reason() != Qt::PopupFocusReason) for (TableView* table : m_tables) table->deactivate();
    wakeCaret();
}
void NoteEdit::focusOutEvent(QFocusEvent* e) { QTextEdit::focusOutEvent(e); m_blink.stop(); viewport()->update(); }

void NoteEdit::paintEvent(QPaintEvent* e) {
    QTextEdit::paintEvent(e);
    QPainter p(viewport());
    p.setRenderHint(QPainter::Antialiasing);
    const QColor ink = palette().color(QPalette::Text);
    // Folds: a chevron beside each line that can fold, and a ⋯ after each folded one.
    const QColor faint(ink.red(), ink.green(), ink.blue(), 115);
    for (QTextBlock block = document()->begin(); block.isValid(); block = block.next()) {
        if (!block.isVisible() || !m_foldable.contains(block.position())) continue;
        QTextCursor c(document());
        c.setPosition(block.position());
        const QRect line = cursorRect(c);
        if (line.bottom() < 0 || line.top() > viewport()->height()) continue;
        const bool folded = std::any_of(m_folded.begin(), m_folded.end(), [&](const auto& f) { return f.first == block.position(); });
        const QPointF mid(8, line.center().y());
        QPainterPath chevron;
        if (folded) { chevron.moveTo(mid + QPointF(-2, -4)); chevron.lineTo(mid + QPointF(2, 0)); chevron.lineTo(mid + QPointF(-2, 4)); }
        else { chevron.moveTo(mid + QPointF(-4, -2)); chevron.lineTo(mid + QPointF(0, 2)); chevron.lineTo(mid + QPointF(4, -2)); }
        p.setPen(QPen(faint, 1.4, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        p.setBrush(Qt::NoBrush);
        p.drawPath(chevron);
        // A Done header's ⋯ is its menu, folded or not.
        if (folded || isDoneHeader(block)) {
            const QRectF r = ellipsisRect(block);
            p.setPen(Qt::NoPen);
            p.setBrush(QColor(ink.red(), ink.green(), ink.blue(), 20));
            p.drawRoundedRect(r, r.height() / 2, r.height() / 2);
            p.setBrush(QColor(ink.red(), ink.green(), ink.blue(), 115));
            for (int i = 0; i < 3; ++i) p.drawEllipse(QPointF(r.left() + r.width() * (i + 1) / 4, r.center().y()), 1.3, 1.3);
        }
    }
    if (const QRectF cross = m_hovered < 0 ? QRectF() : deleteRect(document()->findBlock(m_hovered)); !cross.isEmpty()) {
        const QRectF x = cross.adjusted(3, 3, -3, -3);
        p.setPen(QPen(faint, 1.5, Qt::SolidLine, Qt::RoundCap));
        p.drawLine(x.topLeft(), x.bottomRight());
        p.drawLine(x.topRight(), x.bottomLeft());
    }
    drawMath(p, faint);
    for (const QTextCursor& cursor : cursors()) {
        if (m_selectedAnswer >= 0 || !hasFocus() || !m_caretOn || cursor.hasSelection() || onDoneItem(cursor.position())) continue;
        QRectF caret = cursorRect(cursor);
        // Past a folded line's ⋯: drawn after it.
        const int section = sectionHiding(cursor.position());
        if (section >= 0) {
            const QTextBlock owner = document()->findBlock(m_folded[section].first);
            QTextCursor c(document());
            c.setPosition(owner.position() + owner.length() - 1);
            caret = QRectF(ellipsisRect(owner).right() + 3, cursorRect(c).top(), 1, cursorRect(c).height());
        }
        p.fillRect(QRectF(caret.left(), caret.top(), 1.5, caret.height()), ink);
    }
    for (QTextBlock block = document()->begin(); block.isValid(); block = block.next()) {
        const QJsonObject style = styleObject(block.blockFormat().property(StyleProperty).toString());
        const QString name = styleName(style);
        if (!hasMarker(name)) continue;
        const QRectF box = markerBox(block);
        if (box.isEmpty() || box.bottom() < 0 || box.top() > viewport()->height()) continue;
        if (name != "numbered") {
            QTextCursor c(document());
            c.setPosition(block.position() + block.length() - 1);
            drawMarker(p, style, box, name == "quote" ? cursorRect(c).bottom() : 0, ink, faint);
        } else {
            p.setPen(ink);
            p.drawText(box.adjusted(-20, 0, 0, 0), Qt::AlignVCenter | Qt::AlignRight, m_labels.value(block.position()));
        }
    }
}

QRectF NoteEdit::markerBox(const QTextBlock& block) const {
    if (!hasMarker(styleName(styleObject(block.blockFormat().property(StyleProperty).toString())))) return {};
    // Just before the line's text, after its tabs.
    int start = block.position();
    const QString text = block.text();
    while (start - block.position() < text.size() && text.at(start - block.position()) == QChar('\t')) ++start;
    QTextCursor c(document());
    c.setPosition(start);
    const QRect caret = cursorRect(c);
    return QRectF(caret.left() - MarkerWidth + 6, caret.top(), MarkerWidth - 10, caret.height());
}

void NoteEdit::toggleFold(const QTextBlock& block, bool recursive) {
    const stickler::Span caret = selection();
    const QVector<QTextCursor> extra = m_extra;
    const stickler::Span line{uint32_t(block.position()), 0};
    send(recursive ? stickler::InputKind::ToggleFoldRecursive : stickler::InputKind::ToggleFold, {}, &line);
    // The caret stays where it was, unless that's hidden now: then it's at the end of the folded line.
    if (sectionHiding(int(caret.location)) >= 0 || sectionHiding(int(caret.location + caret.length)) >= 0) {
        select(stickler::Span{uint32_t(block.position() + block.length() - 1), 0});
    } else {
        select(caret);
    }
    // So do the others, less any it hides.
    QVector<QTextCursor> all{textCursor()};
    for (const QTextCursor& c : extra) if (sectionHiding(c.position()) < 0 && sectionHiding(c.anchor()) < 0) all.append(c);
    setCursors(all);
}

// MARK: Math

namespace { constexpr int AnswerGap = 6, AnswerPad = 4; }

void NoteEdit::refreshMath() {
    const auto math = m_core->math();
    m_selectedAnswer = -1;
    m_terms.clear();
    for (const auto& t : math.terms) m_terms.append(t);
    QHash<int, Answer> next;
    for (const auto& a : math.answers) next.insert(int(a.location), {qstr(a.text), a.error});
    if (next.isEmpty() && m_answers.isEmpty()) return;
    m_answers = next;
    // A line keeps room at its right for its answer, so it wraps before it.
    QHash<int, qreal> room;
    for (auto it = m_answers.begin(); it != m_answers.end(); ++it) {
        const QTextBlock block = document()->findBlock(it.key());
        const qreal width = QFontMetricsF(block.charFormat().font()).horizontalAdvance(it->text) + AnswerGap + 2 * AnswerPad;
        room.insert(block.position(), std::min(width, viewport()->width() / 2.0));
    }
    const bool wasApplying = m_applying;
    m_applying = true;
    for (QTextBlock block = document()->begin(); block.isValid(); block = block.next()) {
        QTextBlockFormat f = block.blockFormat();
        const qreal margin = room.value(block.position(), 0);
        if (f.rightMargin() == margin) continue;
        f.setRightMargin(margin);
        QTextCursor(block).setBlockFormat(f);
    }
    m_applying = wasApplying;
}

QRectF NoteEdit::answerRect(int position) const {
    const QTextBlock block = document()->findBlock(position);
    if (!m_answers.contains(position) || !block.isVisible()) return {};
    QTextCursor c(document());
    c.setPosition(position + 1);
    const QRectF caret = cursorRect(c);
    const qreal width = QFontMetricsF(block.charFormat().font()).horizontalAdvance(m_answers.value(position).text) + 2 * AnswerPad;
    return QRectF(caret.left() + AnswerGap, caret.top(), std::min(width, viewport()->width() / 2.0 - AnswerGap), caret.height());
}

QRectF NoteEdit::termRect(const stickler::Span& term) const {
    if (!document()->findBlock(int(term.location)).isVisible()) return {};
    QTextCursor c(document());
    c.setPosition(int(term.location));
    const QRectF a = cursorRect(c);
    c.setPosition(int(term.location + term.length));
    const QRectF b = cursorRect(c);
    return a.top() == b.top() ? QRectF(QPointF(a.left() - 1.5, a.top() + 0.5), QPointF(b.left() + 2.5, a.bottom())) : QRectF();
}

void NoteEdit::drawMath(QPainter& p, const QColor& faint) {
    const QRectF view = viewport()->rect();
    p.setBrush(Qt::NoBrush);
    p.setPen(QPen(QColor(faint.red(), faint.green(), faint.blue(), 60), 1));
    for (const auto& term : m_terms) {
        const QRectF r = termRect(term);
        if (!r.isEmpty() && r.intersects(view)) p.drawRoundedRect(r, 3, 3);
    }
    const QColor accent = palette().color(QPalette::Accent);
    for (auto it = m_answers.begin(); it != m_answers.end(); ++it) {
        const QRectF r = answerRect(it.key());
        if (r.isEmpty() || !r.intersects(view)) continue;
        const bool selected = it.key() == m_selectedAnswer;
        if (selected) {
            p.setPen(Qt::NoPen);
            p.setBrush(palette().brush(QPalette::Highlight));
            p.drawRoundedRect(r, 3, 3);
        }
        const QFont font = document()->findBlock(it.key()).charFormat().font();
        p.setFont(font);
        p.setPen(selected ? palette().color(QPalette::HighlightedText) : accent);
        p.drawText(r, Qt::AlignCenter, QFontMetricsF(font).elidedText(it->text, Qt::ElideRight, r.width() - AnswerPad));
    }
}

bool NoteEdit::pickOperation(QKeyEvent* e) {
    const QString text = e->text();
    const bool backspace = e->key() == Qt::Key_Backspace && !m_filter.isEmpty();
    // Names start with a letter: a number or a space typed first goes into the note.
    const bool types = !text.isEmpty() && !(e->modifiers() & (Qt::ControlModifier | Qt::AltModifier))
        && (text.at(0).isLetter() || (!m_filter.isEmpty() && (text.at(0).isDigit() || text.at(0) == ' ')));
    if (backspace || types) {
        const QString next = backspace ? m_filter.chopped(1) : m_filter + text;
        if (stickler::operations(rstr(next)).empty()) { QApplication::beep(); return true; }
        m_filter = next;
        updateList();
        return true;
    }
    const int key = e->key();
    if (key != Qt::Key_Up && key != Qt::Key_Down && key != Qt::Key_Return && key != Qt::Key_Enter && key != Qt::Key_Tab && key != Qt::Key_Escape) closeList();
    return false;
}

// MARK: Tables

TableView* NoteEdit::tableAt(int position) const {
    for (TableView* table : m_tables) if (table->at() == position) return table;
    return nullptr;
}

void NoteEdit::refreshTables() {
    if (m_note) return;
    const auto places = m_core->tables();
    if (places.empty() && m_tables.isEmpty()) return;
    // Each table keeps its view: by its place among them while there are as many, else by what it holds.
    QVector<TableView*> old = m_tables, next(qsizetype(places.size()), nullptr);
    if (old.size() == next.size()) {
        next = old;
        old.clear();
    } else {
        for (qsizetype k = 0; k < next.size(); ++k) {
            const QString key = qstr(m_core->table(places[size_t(k)]).key);
            const auto same = std::find_if(old.begin(), old.end(), [&](TableView* t) { return t->key() == key; });
            if (same != old.end()) { next[k] = *same; old.erase(same); }
        }
    }
    m_tables = next;
    m_tables.removeAll(nullptr);
    for (TableView* gone : old) {
        if (gone->active() || gone->hasSelection()) setFocus();
        gone->hide();
        gone->deleteLater();
    }
    QVector<int> resized;
    for (qsizetype k = 0; k < next.size(); ++k) {
        const int at = int(places[size_t(k)]);
        const QSizeF was = next[k] ? next[k]->fullSize() : QSizeF();
        if (next[k]) next[k]->refresh(at); else next[k] = new TableView(this, at);
        if (next[k]->fullSize() != was) resized << at;
    }
    m_tables = next;
    const bool wasApplying = m_applying;
    m_applying = true;
    for (int at : resized) document()->markContentsDirty(at, 1);
    m_applying = wasApplying;
    placeTables();
}

void NoteEdit::placeTables() {
    const int scrolled = verticalScrollBar()->value();
    for (TableView* table : m_tables) {
        const QTextBlock block = document()->findBlock(table->at());
        if (!block.isValid() || !block.isVisible()) { table->hide(); continue; }
        const QRectF line = document()->documentLayout()->blockBoundingRect(block);
        const qreal left = document()->documentMargin();
        const QSizeF size = table->fullSize();
        table->place(QRect(qRound(left), qRound(line.top() - scrolled), qRound(std::min(size.width(), viewport()->width() - 2 * left - 8)), qCeil(size.height())));
        table->show();
    }
}

void NoteEdit::resizeEvent(QResizeEvent* e) { QTextEdit::resizeEvent(e); placeTables(); }
void NoteEdit::scrollContentsBy(int dx, int dy) { QTextEdit::scrollContentsBy(dx, dy); placeTables(); }

void NoteEdit::reveal(const QRectF& rect) {
    QScrollBar* bar = verticalScrollBar();
    if (rect.bottom() + 4 > viewport()->height()) bar->setValue(bar->value() + qCeil(rect.bottom() + 4 - viewport()->height()));
    else if (rect.top() - 4 < 0) bar->setValue(bar->value() + qFloor(rect.top() - 4));
}

rust::Slice<const stickler::Span> NoteEdit::spans() { m_spans = selections(); return slice(m_spans); }

void NoteEdit::setCore(rust::Box<stickler::NoteEditor> core) {
    m_core = std::move(core);
    closeList();
    m_dismissed.clear();
    reload();
}

void NoteEdit::applyTable(const stickler::EditResult& result) {
    if (result.beep) QApplication::beep();
    if (result.changes.empty()) return;
    m_applying = true;
    for (const auto& change : result.changes) applyChange(change);
    m_applying = false;
    if (!result.selection.empty()) {
        QVector<QTextCursor> next;
        for (const auto& span : result.selection) {
            QTextCursor c(document());
            c.setPosition(int(span.location));
            c.setPosition(int(span.location + span.length), QTextCursor::KeepAnchor);
            next.append(c);
        }
        const int scrolled = verticalScrollBar()->value();
        setCursors(next);
        verticalScrollBar()->setValue(scrolled);
    }
    refreshStructure();
    emit edited();
}

void NoteEdit::tableActivated(TableView* table) {
    closeList();
    for (TableView* other : m_tables) if (other != table) other->deactivate();
    // The note's own cursor waits at the table, where undo finds it.
    const int scrolled = verticalScrollBar()->value();
    QTextCursor c(document());
    c.setPosition(table->at());
    if (!m_extra.isEmpty() || textCursor() != c) setCursors({c});
    verticalScrollBar()->setValue(scrolled);
}

bool NoteEdit::hasTableSelected(int at) const {
    const QTextCursor c = textCursor();
    return c.selectionStart() <= at && c.selectionEnd() > at;
}

void NoteEdit::leaveTable(TableView* table, bool below, bool byArrow) {
    using K = stickler::InputKind;
    const int column = table->active() ? table->active()->column : 0;
    table->deactivate();
    setFocus();
    const int at = table->at();
    const QTextBlock block = document()->findBlock(at), beside = below ? block.next() : block.previous();
    const auto holds = [this](const QTextBlock& b) {
        const QTextCharFormat f = b.begin().atEnd() ? QTextCharFormat() : b.begin().fragment().charFormat();
        return b.text().startsWith(QChar(0xFFFC)) && QStringList{"tables", "images", "widgets"}.contains(f.property(objects::ListProperty).toString());
    };
    if (byArrow && beside.isValid()) if (TableView* next = tableAt(beside.position())) {
        next->activate({below ? 0 : next->rows() - 1, column}, below ? TableView::Caret::Start : TableView::Caret::End);
        return;
    }
    const stickler::Span after{uint32_t(at + 1), 0}, before{uint32_t(at), 0};
    if (below) {
        if (!beside.isValid() || holds(beside)) send(K::Return, {}, &after); else select({uint32_t(beside.position()), 0});
    } else {
        if (!beside.isValid() || holds(beside)) { send(K::Return, {}, &before); select({uint32_t(at), 0}); }
        else select({uint32_t(at - 1), 0});
    }
    ensureCursorVisible();
}

void NoteEdit::selectTable(TableView* table) {
    table->deactivate();
    setFocus();
    select({uint32_t(table->at()), 1});
}

void NoteEdit::deleteTable(TableView* table) {
    const int at = table->at();
    table->deactivate();
    setFocus();
    // Its line goes with it.
    const stickler::Span whole{uint32_t(at), uint32_t(document()->findBlock(at).next().isValid() ? 2 : 1)};
    send(stickler::InputKind::DeleteSelection, {}, &whole);
}

bool NoteEdit::enterTable(int from, int key) {
    const QTextCursor c = textCursor();
    if (m_tables.isEmpty() || !m_extra.isEmpty() || c.hasSelection() || c.position() == from) return false;
    const QTextBlock block = c.block();
    TableView* table = tableAt(block.position());
    if (!table || document()->findBlock(from) == block) return false;
    const bool down = from < block.position();
    const bool sideways = key == Qt::Key_Left || key == Qt::Key_Right;
    if (key != Qt::Key_Up && key != Qt::Key_Down && !sideways) return false;
    table->activate(down ? TableView::Cell{0, 0} : TableView::Cell{table->rows() - 1, sideways ? table->columns() - 1 : 0},
                    !sideways ? TableView::Caret::All : down ? TableView::Caret::Start : TableView::Caret::End);
    return true;
}

// MARK: Folds

void NoteEdit::refreshFolds() {
    const auto folds = m_core->folds();
    m_foldable.clear();
    for (uint32_t at : folds.foldable) m_foldable.insert(int(at));
    m_folded.clear();
    for (const auto& f : folds.folded) m_folded.append({int(f.location), f.hidden});
    // Hidden lines are invisible blocks; their layout is redone where that changes.
    bool changed = false;
    const bool wasApplying = m_applying;
    m_applying = true;
    for (QTextBlock block = document()->begin(); block.isValid(); block = block.next()) {
        const int at = block.position();
        const bool hidden = std::any_of(m_folded.begin(), m_folded.end(), [&](const auto& f) {
            return at >= int(f.second.location) && at < int(f.second.location + f.second.length);
        });
        if (block.isVisible() == hidden) { block.setVisible(!hidden); changed = true; }
    }
    if (changed) document()->markContentsDirty(0, document()->characterCount());
    m_applying = wasApplying;
    viewport()->update();
}

int NoteEdit::sectionHiding(int position) const {
    const int length = document()->characterCount() - 1;
    for (int k = 0; k < m_folded.size(); ++k) {
        const int start = int(m_folded[k].second.location), end = start + int(m_folded[k].second.length);
        if ((position >= start && position < end) || (position == end && end == length && end > start)) return k;
    }
    return -1;
}

int NoteEdit::pastEllipsis(const stickler::Span& hidden) const {
    const QTextBlock last = document()->findBlock(int(hidden.location + hidden.length) - 1);
    return last.position() + last.length() - 1;
}

QRectF NoteEdit::ellipsisRect(const QTextBlock& block) const {
    QTextCursor c(document());
    c.setPosition(block.position() + block.length() - 1);
    const QRect end = cursorRect(c);
    const qreal h = std::max(8.0, end.height() * 0.5), w = h * 1.9;
    return QRectF(end.left() + 5, end.center().y() - h / 2, w, h);
}

void NoteEdit::skipHidden(int from) {
    QTextCursor c = textCursor();
    const int at = c.position();
    const int k = sectionHiding(at);
    if (k < 0) return;
    const stickler::Span hidden = m_folded[k].second;
    const int past = pastEllipsis(hidden);
    if (at == past) return;
    const QTextBlock owner = document()->findBlock(m_folded[k].first);
    const int ownerEnd = owner.position() + owner.length() - 1;
    int to;
    if (at > from) to = from == ownerEnd ? past : std::min(int(hidden.location + hidden.length), document()->characterCount() - 1);
    else to = from == past ? ownerEnd : past;
    c.setPosition(to, c.hasSelection() ? QTextCursor::KeepAnchor : QTextCursor::MoveAnchor);
    setTextCursor(c);
}

// MARK: Smart checklists

int NoteEdit::doneSection(int position) const {
    for (int k = 0; k < m_done.size(); ++k)
        if (position >= int(m_done[k].range.location) && position < int(m_done[k].range.location + m_done[k].range.length)) return k;
    return -1;
}

bool NoteEdit::isDoneHeader(const QTextBlock& block) const {
    return std::any_of(m_done.begin(), m_done.end(), [&](const auto& s) { return int(s.range.location) == block.position(); });
}

bool NoteEdit::onDoneItem(int position) const {
    const int k = doneSection(position);
    return k >= 0 && document()->findBlock(position).position() != int(m_done[k].range.location);
}

QRectF NoteEdit::deleteRect(const QTextBlock& block) const {
    if (!block.isValid() || !block.isVisible() || !onDoneItem(block.position())) return {};
    const QRectF box = markerBox(block);
    const qreal side = 16;
    return QRectF(viewport()->width() - document()->documentMargin() / 2 - side, box.center().y() - side / 2, side, side);
}

void NoteEdit::setHovered(int line) {
    if (line == m_hovered) return;
    m_hovered = line;
    viewport()->update();
}

void NoteEdit::keepOffDone(int from) {
    QTextCursor c = textCursor();
    if (c.hasSelection()) return;
    const int to = int(m_core->off_done_items(uint32_t(c.position()), uint32_t(from)));
    if (to == c.position()) return;
    c.setPosition(to);
    setTextCursor(c);
}

// MARK: Several cursors

bool NoteEdit::addCursorPress(QMouseEvent* e) {
    if (e->button() != Qt::LeftButton || !(e->modifiers() & Qt::AltModifier)) return false;
    if (onAltMouse) { m_adding = onAltMouse(e); m_addedAt = -1; return true; }
    QTextCursor added = cursorForPosition(e->position().toPoint());
    const int at = added.position();
    m_adding = true;
    if (onDoneItem(at) || sectionHiding(at) >= 0) return true;
    const bool twice = e->type() == QEvent::MouseButtonDblClick;
    if (twice || (m_sinceDoubleClick.isValid() && m_sinceDoubleClick.elapsed() < QApplication::doubleClickInterval()
        && (e->position().toPoint() - m_doubleClickAt).manhattanLength() < QApplication::startDragDistance())) {
        // A double-click adds the word, and a triple-click the paragraph, in place of the caret the first click added.
        if (twice) { added.select(QTextCursor::WordUnderCursor); m_sinceDoubleClick.start(); m_doubleClickAt = e->position().toPoint(); }
        else {
            m_sinceDoubleClick.invalidate();
            added.setPosition(added.block().position());
            added.setPosition(std::min(added.block().position() + added.block().length(), document()->characterCount() - 1), QTextCursor::KeepAnchor);
        }
        setCursors(QVector<QTextCursor>{added} + cursors());
        return true;
    }
    // A click in a selection puts a caret there in its place.
    m_before = cursors();
    m_before.removeIf([&](const QTextCursor& c) { return c.hasSelection() && at >= c.selectionStart() && at <= c.selectionEnd(); });
    m_addedAt = at;
    m_addDragged = false;
    setCursors(QVector<QTextCursor>{added} + m_before);
    return true;
}

void NoteEdit::mouseDoubleClickEvent(QMouseEvent* e) {
    if (addCursorPress(e)) return;
    setCursors({textCursor()});
    QTextEdit::mouseDoubleClickEvent(e);
}

void NoteEdit::dropEvent(QDropEvent* e) {
    setCursors({textCursor()});
    QTextEdit::dropEvent(e);
}

void NoteEdit::mouseMoveEvent(QMouseEvent* e) {
    if (m_adding) {
        if (onAltMouse) onAltMouse(e);
        if (m_addedAt < 0) return;
        QTextCursor added(document());
        const int head = cursorForPosition(e->position().toPoint()).position();
        m_addDragged = m_addDragged || head != m_addedAt;
        added.setPosition(m_addedAt);
        added.setPosition(head, QTextCursor::KeepAnchor);
        setCursors(QVector<QTextCursor>{added} + m_before);
        return;
    }
    QTextEdit::mouseMoveEvent(e);
    const QTextBlock block = document()->findBlock(cursorForPosition(e->position().toPoint()).position());
    // A copy (its text an object) is unchecked, so it has no ✕.
    const QJsonObject style = styleObject(block.blockFormat().property(StyleProperty).toString());
    setHovered(onDoneItem(block.position()) && style.value("checked").toBool() ? block.position() : -1);
    viewport()->setCursor(m_hovered >= 0 && deleteRect(block).contains(e->position()) ? Qt::ArrowCursor : Qt::IBeamCursor);
}

void NoteEdit::leaveEvent(QEvent* e) { QTextEdit::leaveEvent(e); setHovered(-1); }

void NoteEdit::mouseReleaseEvent(QMouseEvent* e) {
    if (m_adding && onAltMouse) { onAltMouse(e); m_adding = false; return; }
    if (m_adding) {
        // A click on a caret that was already there, when there are others, takes it away.
        const auto was = std::find_if(m_before.begin(), m_before.end(), [&](const QTextCursor& c) { return !c.hasSelection() && c.position() == m_addedAt; });
        if (m_addedAt >= 0 && !m_addDragged && m_before.size() > 1 && was != m_before.end()) {
            if (was == m_before.begin()) m_before.prepend(m_before.takeLast());
            m_before.removeIf([&](const QTextCursor& c) { return !c.hasSelection() && c.position() == m_addedAt; });
            setCursors(m_before);
        }
        m_adding = false;
        m_addedAt = -1;
        m_before.clear();
        return;
    }
    QTextEdit::mouseReleaseEvent(e);
    if (e->button() == Qt::LeftButton && !isReadOnly()) {
        const stickler::Span now = selection();
        if (m_clickedTerm >= 0 && now.length == 0) {
            // A second click puts the caret in it.
            const stickler::Span term = m_terms.value(m_clickedTerm, {0, 0});
            if (!(m_beforeClick.location == term.location && m_beforeClick.length == term.length)) select(term);
        } else if (now.length > 0 && m_extra.isEmpty()) {
            // A variable's name selected where it's set: a cursor everywhere it is, to rename it.
            QVector<QTextCursor> uses;
            for (const auto& use : m_core->variable_uses(now)) { select(use); uses.append(textCursor()); }
            if (!uses.isEmpty()) setCursors(uses);
        }
        m_clickedTerm = -1;
    }
    // A click on a Done section's item leaves the caret where it was; its text can still be selected.
    QTextCursor c = textCursor();
    if (c.hasSelection() || !onDoneItem(c.position())) return;
    c.setPosition(std::min(m_caretBeforeClick, document()->characterCount() - 1));
    setTextCursor(c);
}

void NoteEdit::mousePressEvent(QMouseEvent* e) {
    closeList();
    m_selectedAnswer = -1;
    m_clickedTerm = -1;
    if (addCursorPress(e)) return;
    m_caretBeforeClick = textCursor().position();
    // A checklist item's circle checks it (Shift: with the items nested under it), leaving the caret where it was.
    if (e->button() == Qt::LeftButton) {
        const QTextBlock block = document()->findBlock(cursorForPosition(e->position().toPoint()).position());
        // A Done header's ⋯ is its menu, and a checked item's ✕ deletes it.
        if (isDoneHeader(block) && ellipsisRect(block).adjusted(-3, -3, 3, 3).contains(e->position())) {
            QMenu menu(this);
            const int at = block.position();
            menu.addAction(tr("Uncheck All Items"), this, [this, at] { uncheckDone(at); });
            menu.addAction(tr("Delete Checked Items"), this, [this, at] { deleteDone(at); });
            menu.exec(e->globalPosition().toPoint());
            return;
        }
        if (m_hovered == block.position() && deleteRect(block).contains(e->position())) {
            sendAt(stickler::InputKind::DeleteDoneItem, block.position());
            return;
        }
        // A chevron folds or unfolds its line (Shift: everything inside it too); a ⋯ unfolds it.
        const bool folded = std::any_of(m_folded.begin(), m_folded.end(), [&](const auto& f) { return f.first == block.position(); });
        if (m_foldable.contains(block.position())
            && (e->position().x() < 16 || (folded && ellipsisRect(block).adjusted(-3, -3, 3, 3).contains(e->position())))) {
            toggleFold(block, e->modifiers() & Qt::ShiftModifier);
            return;
        }
        const QJsonObject style = styleObject(block.blockFormat().property(StyleProperty).toString());
        if (styleName(style) == "checklist" && markerBox(block).adjusted(-4, -2, 4, 2).contains(e->position())) {
            sendAt(e->modifiers() & Qt::ShiftModifier ? stickler::InputKind::ToggleCheckedNested : stickler::InputKind::ToggleChecked, block.position());
            return;
        }
        setCursors({textCursor()});
        // An answer is selected as one piece, the caret waiting at the end of its line.
        for (auto it = m_answers.begin(); it != m_answers.end(); ++it) {
            if (!answerRect(it.key()).contains(e->position())) continue;
            select({uint32_t(it.key() + 1), 0});
            m_selectedAnswer = it.key();
            viewport()->update();
            return;
        }
        // A click on a number or name math works with selects it, to be typed over.
        for (int k = 0; k < m_terms.size() && e->modifiers() == Qt::NoModifier; ++k) if (termRect(m_terms[k]).contains(e->position())) m_clickedTerm = k;
        m_beforeClick = selection();
    }
    QTextEdit::mousePressEvent(e);
}

// MARK: Objects and the list

QString NoteEdit::widgetText(const stickler::WidgetChip& chip) const {
    const QString kind = qstr(chip.kind);
    if (!chip.known) return tr("Unknown Widget: %1").arg(kind);
    static const QHash<QString, QString> names{{"sum", tr("Sum")}, {"count", tr("Count")}, {"math", tr("Math")},
        {"end", tr("End")}, {"paste", tr("Paste")}, {"toc", tr("Contents")}, {"numlist", tr("Number")}};
    QString text = names.value(kind, kind);
    if (!chip.detail.empty()) text += " " + qstr(chip.detail);
    if (!chip.value.empty()) text += "  " + qstr(chip.value);
    const QString direction = qstr(chip.direction);
    if (direction == "up") text += "  ↑"; else if (direction == "down" && kind != "paste" && kind != "end" && kind != "toc") text += "  ↓";
    return text;
}

void NoteEdit::refreshWidgets() {
    QHash<int, QString> next;
    for (const auto& chip : m_core->widgets()) next.insert(int(chip.location), widgetText(chip));
    // A Done header's label is the core's too: how many items it holds.
    for (const auto& s : m_done) {
        int at = int(s.range.location);
        while (document()->characterAt(at) == QChar('\t')) ++at;
        next.insert(at, tr("Done") + "  " + QString::number(s.count));
    }
    if (next == m_widgets) return;
    // A chip whose text changed is laid out again, at its new size.
    QList<int> changed;
    for (auto it = next.begin(); it != next.end(); ++it) if (m_widgets.value(it.key()) != it.value()) changed << it.key();
    m_widgets = next;
    const bool wasApplying = m_applying;
    m_applying = true;
    for (int at : changed) document()->markContentsDirty(at, 1);
    m_applying = wasApplying;
}

QString NoteEdit::objectLabel(int position) const {
    QTextCursor c(document());
    c.setPosition(position + 1);
    const QTextCharFormat f = c.charFormat();
    if (f.objectType() != objects::ObjectType) return {};
    return m_objects->label(position, f.property(objects::ListProperty).toString(),
                            QJsonDocument::fromJson(f.property(objects::JsonProperty).toString().toUtf8()).object());
}

QStringList NoteEdit::listRows() const {
    QStringList rows;
    if (m_list->isVisible()) for (int k = 0; k < m_list->count(); ++k) rows << m_list->item(k)->text();
    return rows;
}

void NoteEdit::closeList() {
    m_picking = false;
    m_list->hide();
}

void NoteEdit::updateList() {
    const QTextCursor cursor = textCursor();
    const auto listed = [this](const rust::Vec<stickler::ListRow>& found, bool byTitle, const QString& between) {
        QStringList rows;
        m_listNames.clear();
        for (const auto& row : found) {
            rows << qstr(row.title) + between + qstr(row.detail);
            m_listNames << qstr(byTitle ? row.title : row.detail);
        }
        showList(rows);
    };
    if (m_picking) return listed(stickler::operations(rstr(m_filter)), false, "   ");
    const auto info = m_core->completion(uint32_t(cursor.position()));
    const QString kind = qstr(info.kind);
    const QString key = completionKey(info);
    if (!m_extra.isEmpty() || cursor.hasSelection() || kind.isEmpty() || key == m_dismissed) { m_list->hide(); return; }
    m_dismissed.clear();
    const QString query = qstr(info.query);
    if (kind == "operations") return listed(stickler::operations(rstr(query)), false, "   ");
    if (kind == "variables") return listed(m_core->variables(uint32_t(cursor.position())), true, "   = ");
    QStringList rows;
    m_listNames.clear();
    if (kind == "tags") {
        // Making a new one named what's typed, then this note's tags that start with it.
        QStringList tags;
        for (const auto& name : m_core->tag_names()) {
            const QString tag = qstr(name);
            if (tag.startsWith(query, Qt::CaseInsensitive)) tags << tag;
        }
        const bool exact = std::any_of(tags.begin(), tags.end(), [&](const QString& t) { return t.compare(query, Qt::CaseInsensitive) == 0; });
        if (!exact && std::any_of(query.begin(), query.end(), [](QChar ch) { return ch.isLetter(); })) {
            rows << tr("Create \u201C%1\u201D").arg(query);
            m_listNames << query;
        }
        for (const QString& t : tags) { rows << "#" + t; m_listNames << t; }
    } else {
        for (const auto& m : m_core->macros(rstr(query), kind == "stamps")) {
            rows << ";" + qstr(m.offered);
            m_listNames << qstr(m.name);
        }
    }
    showList(rows);
}

void NoteEdit::showList(const QStringList& rows) {
    if (rows.isEmpty()) { m_list->hide(); return; }
    m_list->clear();
    m_list->addItems(rows);
    m_list->setCurrentRow(0);
    QRect caret = cursorRect();
    if (m_note) caret.moveTopLeft(viewport()->mapTo(m_note->viewport(), caret.topLeft()));
    const int height = std::min(8, int(rows.size())) * (m_list->sizeHintForRow(0) + 1) + 6;
    m_list->setGeometry(caret.left(), caret.bottom() + 4, std::max(180, m_list->sizeHintForColumn(0) + 30), height);
    m_list->show();
    m_list->raise();
}

void NoteEdit::chooseFromList() {
    const int row = m_list->currentRow();
    if (row < 0 || row >= m_listNames.size()) return;
    const QString name = m_listNames[row];
    const bool picked = m_picking;
    closeList();
    send(picked ? stickler::InputKind::InsertOperation : stickler::InputKind::Complete, name);
}

void NoteEdit::insertLink() {
    // shortcut: an address only, its title the address, until link chips' titles and icons are fetched (decision 18)
    // and chips are edited in a flyout of their own.
    const auto sel = selections();
    bool ok = false;
    const QString url = QInputDialog::getText(this, tr("Insert Link"), tr("Address:"), QLineEdit::Normal, {}, &ok).trimmed();
    if (!ok || url.isEmpty()) return;
    QJsonObject json{{"url", url}, {"title", url}};
    const stickler::Input input{stickler::InputKind::InsertObject, rstr("links"), rust::Vec<rust::String>(), false,
                                rstr(QString::fromUtf8(QJsonDocument(json).toJson(QJsonDocument::Compact))), -1};
    apply(m_core->input(input, slice(sel)));
}
