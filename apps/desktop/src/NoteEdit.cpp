#include "NoteEdit.h"

#include <QApplication>
#include <QClipboard>
#include <QContextMenuEvent>
#include <QInputMethodEvent>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QMenu>
#include <QMimeData>
#include <QPainter>
#include <QTextBlock>
#include <QTimer>

namespace {

// What the view keeps beside the text, for drawing and for checks: each character's formatting kinds, and each line's
// data as the core gave it.
constexpr int KindsProperty = QTextFormat::UserProperty + 1;
constexpr int StyleProperty = QTextFormat::UserProperty + 2;
constexpr int AnchorProperty = QTextFormat::UserProperty + 3;
constexpr int FoldedProperty = QTextFormat::UserProperty + 4;

constexpr QChar ParagraphSeparator(0x2029);
constexpr int MarkerWidth = 26;

QJsonObject styleObject(const QString& json) { return QJsonDocument::fromJson(json.toUtf8()).object(); }

QString styleName(const QJsonObject& style) { return style.value("style").toString("body"); }

int headingLevel(const QJsonObject& style) {
    return styleName(style) == "heading" ? std::clamp(style.value("level").toInt(1), 1, 6) : 0;
}

bool hasMarker(const QString& name) { return name == "bullet" || name == "checklist" || name == "quote" || name == "numbered"; }

QColor highlight(const QString& color) {
    if (color == "green") return QColor(0xc8, 0xf2, 0xc0);
    if (color == "blue") return QColor(0xcd, 0xe4, 0xff);
    if (color == "pink") return QColor(0xff, 0xd3, 0xe6);
    if (color == "purple") return QColor(0xe5, 0xd4, 0xff);
    return QColor(0xff, 0xf3, 0xa0);
}

// How a character looks: the line's heading level, then its formatting kinds. Kinds this version doesn't draw are kept
// on it all the same.
QTextCharFormat charFormat(const QFont& base, int level, const QStringList& kinds) {
    static const double scale[] = {1.8, 1.5, 1.3, 1.15, 1.05, 1.0};
    QFont font = base;
    if (level > 0) {
        font.setPointSizeF(base.pointSizeF() * scale[level - 1]);
        font.setBold(true);
    }
    if (kinds.contains("bold")) font.setBold(true);
    font.setItalic(kinds.contains("italic"));
    font.setStrikeOut(kinds.contains("strikethrough"));
    QTextCharFormat f;
    f.setFont(font);
    for (const QString& kind : kinds)
        if (kind.startsWith("highlight-")) f.setBackground(highlight(kind.mid(10)));
    f.setProperty(KindsProperty, kinds);
    return f;
}

stickler::EditSettings settings() {
    // shortcut: the defaults until Settings exists (decision 19's smart quotes, the pairs turned off one by one).
    return stickler::EditSettings{rust::String("([{<\"'`"), rust::String(), false};
}

} // namespace

NoteEdit::NoteEdit(const QString& file, QWidget* parent)
    : QTextEdit(parent), m_core(stickler::open_editor(rstr(file), settings())) {
    setUndoRedoEnabled(false);
    setAcceptRichText(false);
    m_font = QFont("Segoe UI Variable Text", 11);
    setFont(m_font);
    document()->setDefaultFont(m_font);
    document()->setDocumentMargin(16);
    setTabStopDistance(24);
    reload();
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

void NoteEdit::select(const stickler::Span& span) {
    QTextCursor c(document());
    const int end = std::min(int(span.location + span.length), document()->characterCount() - 1);
    c.setPosition(std::min(int(span.location), end));
    c.setPosition(end, QTextCursor::KeepAnchor);
    setTextCursor(c);
}

bool NoteEdit::send(stickler::InputKind kind, const QString& text, const stickler::Span* at) {
    const stickler::Span sel = at ? *at : selection();
    const stickler::Input input{kind, rstr(text), rust::Vec<rust::String>(), false};
    const auto result = m_core->input(input, rust::Slice<const stickler::Span>(&sel, 1));
    if (result.changes.empty() && result.selection.empty() && !result.beep) return false;
    apply(result);
    return true;
}

void NoteEdit::undo() { apply(m_core->undo()); }
void NoteEdit::redo() { apply(m_core->redo()); }

void NoteEdit::keyPressEvent(QKeyEvent* e) {
    using K = stickler::InputKind;
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const bool ctrl = mods & Qt::ControlModifier, alt = mods & Qt::AltModifier, shift = mods & Qt::ShiftModifier;
    if (e == QKeySequence::Undo) return undo();
    if (e == QKeySequence::Redo || (ctrl && shift && e->key() == Qt::Key_Z)) return redo();
    if (e == QKeySequence::Cut) {
        if (textCursor().hasSelection()) { copy(); send(K::Backspace); }
        return;
    }
    switch (e->key()) {
    case Qt::Key_Return:
    case Qt::Key_Enter:
        if (ctrl || alt) return; // Ctrl+Enter checks an item: phase 3
        send(shift ? K::LineBreak : K::Return);
        return;
    case Qt::Key_Tab:
        if (!ctrl && !alt) send(K::Tab);
        return;
    case Qt::Key_Backtab:
        send(K::Backtab);
        return;
    case Qt::Key_Backspace:
        if (!ctrl && !alt) send(K::Backspace); // deleting a word: phase 3
        return;
    case Qt::Key_Delete:
        if (!ctrl && !alt) send(K::Delete);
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
    // Typed text; Ctrl+Alt is AltGr, which types on European keyboards.
    const QString text = e->text();
    if (!text.isEmpty() && text.at(0).isPrint() && (!ctrl || alt)) {
        send(K::Type, text);
        return;
    }
    // Moving the caret, selecting, copying: the view's own.
    QTextEdit::keyPressEvent(e);
}

void NoteEdit::inputMethodEvent(QInputMethodEvent* e) {
    if (e->commitString().isEmpty() && e->replacementLength() == 0) return QTextEdit::inputMethodEvent(e);
    // The finished text goes to the core as typing, replacing what the input method says it replaces.
    stickler::Span sel = selection();
    if (e->replacementLength() > 0) sel = {uint32_t(textCursor().position() + e->replacementStart()), uint32_t(e->replacementLength())};
    send(stickler::InputKind::Type, e->commitString(), &sel);
    // What's still being composed stays the view's.
    QInputMethodEvent rest(e->preeditString(), e->attributes());
    QTextEdit::inputMethodEvent(&rest);
}

void NoteEdit::insertFromMimeData(const QMimeData* source) {
    // shortcut: plain text only, until the core's paste (phase 3).
    if (source->hasText()) send(stickler::InputKind::Type, source->text().replace("\r\n", "\n").replace('\r', '\n'));
}

void NoteEdit::contextMenuEvent(QContextMenuEvent* e) {
    QMenu menu(this);
    menu.addAction(tr("Undo"), QKeySequence::Undo, this, &NoteEdit::undo)->setEnabled(m_core->can_undo());
    menu.addAction(tr("Redo"), QKeySequence::Redo, this, &NoteEdit::redo)->setEnabled(m_core->can_redo());
    menu.addSeparator();
    const bool selected = textCursor().hasSelection();
    menu.addAction(tr("Cut"), QKeySequence::Cut, this, [this] { copy(); send(stickler::InputKind::Backspace); })->setEnabled(selected);
    menu.addAction(tr("Copy"), QKeySequence::Copy, this, &QTextEdit::copy)->setEnabled(selected);
    menu.addAction(tr("Paste"), QKeySequence::Paste, this, &QTextEdit::paste)->setEnabled(canPaste());
    menu.addSeparator();
    menu.addAction(tr("Select All"), QKeySequence::SelectAll, this, &QTextEdit::selectAll);
    menu.exec(e->globalPos());
}

// MARK: Applying changes

void NoteEdit::apply(const stickler::EditResult& result) {
    m_applying = true;
    for (const auto& change : result.changes) applyChange(change);
    m_applying = false;
    if (!result.selection.empty()) select(result.selection[0]);
    if (result.beep) QApplication::beep();
    if (!result.changes.empty()) emit edited();
    ensureCursorVisible();
    viewport()->update();
}

void NoteEdit::applyChange(const stickler::Change& change) {
    const int at = int(change.location);
    QTextCursor c(document());
    c.setPosition(at);
    c.setPosition(at + int(change.length), QTextCursor::KeepAnchor);
    c.removeSelectedText();
    // The text in runs of the same formatting, as the core gives it.
    const QString text = qstr(change.text);
    std::vector<QStringList> kinds(size_t(text.size()));
    for (const auto& mark : change.marks)
        for (uint32_t k = mark.location; k < mark.location + mark.length && k < kinds.size(); ++k) kinds[k] << qstr(mark.kind);
    for (qsizetype start = 0; start < text.size();) {
        qsizetype end = start + 1;
        while (end < text.size() && kinds[size_t(end)] == kinds[size_t(start)]) ++end;
        c.insertText(text.mid(start, end - start), charFormat(m_font, 0, kinds[size_t(start)]));
        start = end;
    }
    // shortcut: objects are U+FFFC with no drawing of their own until phase 3; the core keeps them.
    QTextBlock block = document()->findBlock(at);
    for (const auto& line : change.lines) {
        if (!block.isValid()) break;
        styleLine(block, line);
        block = block.next();
    }
}

void NoteEdit::styleLine(QTextBlock block, const stickler::Line& line) {
    const QString json = qstr(line.style);
    const QJsonObject style = styleObject(json);
    const int level = headingLevel(style);
    QTextBlockFormat bf = block.blockFormat();
    bf.setProperty(StyleProperty, json);
    bf.setProperty(AnchorProperty, qstr(line.anchor));
    bf.setProperty(FoldedProperty, line.folded);
    bf.setLeftMargin(hasMarker(styleName(style)) ? MarkerWidth : 0);
    bf.setTopMargin(level > 0 ? 6 : 0);
    QTextCursor c(block);
    c.setBlockFormat(bf);
    c.setBlockCharFormat(charFormat(m_font, level, {}));
    // Its characters take the line's size, keeping their own formatting.
    std::vector<std::pair<int, int>> runs;
    std::vector<QStringList> runKinds;
    for (auto it = block.begin(); !it.atEnd(); ++it) {
        const QTextFragment f = it.fragment();
        runs.emplace_back(f.position(), f.length());
        runKinds.push_back(f.charFormat().property(KindsProperty).toStringList());
    }
    for (size_t k = 0; k < runs.size(); ++k) {
        QTextCursor r(document());
        r.setPosition(runs[k].first);
        r.setPosition(runs[k].first + runs[k].second, QTextCursor::KeepAnchor);
        r.setCharFormat(charFormat(m_font, level, runKinds[k]));
    }
}

void NoteEdit::reload() {
    const stickler::Span sel = selection();
    m_applying = true;
    document()->clear();
    applyChange(m_core->whole());
    m_applying = false;
    select(sel);
    viewport()->update();
}

// MARK: Drawing

void NoteEdit::paintEvent(QPaintEvent* e) {
    QTextEdit::paintEvent(e);
    QPainter p(viewport());
    p.setRenderHint(QPainter::Antialiasing);
    const QColor ink = palette().color(QPalette::Text);
    for (QTextBlock block = document()->begin(); block.isValid(); block = block.next()) {
        const QJsonObject style = styleObject(block.blockFormat().property(StyleProperty).toString());
        const QString name = styleName(style);
        if (!hasMarker(name)) continue;
        // The marker goes just before the line's text, after its tabs.
        int start = block.position();
        const QString text = block.text();
        while (start - block.position() < text.size() && text.at(start - block.position()) == QChar('\t')) ++start;
        QTextCursor c(document());
        c.setPosition(start);
        const QRect caret = cursorRect(c);
        if (caret.bottom() < 0 || caret.top() > viewport()->height()) continue;
        const QRectF box(caret.left() - MarkerWidth + 6, caret.top(), MarkerWidth - 10, caret.height());
        p.setPen(QPen(ink, 1.3));
        if (name == "bullet") {
            p.setBrush(ink);
            p.drawEllipse(box.center(), 2.6, 2.6);
        } else if (name == "checklist") {
            const bool checked = style.value("checked").toBool();
            p.setBrush(checked ? ink : Qt::NoBrush);
            p.drawEllipse(box.center(), 6.5, 6.5);
        } else if (name == "quote") {
            c.setPosition(block.position() + block.length() - 1);
            const int bottom = cursorRect(c).bottom();
            p.fillRect(QRectF(box.center().x() - 1.5, caret.top(), 3, bottom - caret.top()), ink.lighter(250));
        } else {
            // shortcut: numbered items' labels come with the core's numbering (phase 3).
            p.drawText(box, Qt::AlignVCenter | Qt::AlignRight, QStringLiteral("#"));
        }
    }
}
