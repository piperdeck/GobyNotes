// A note's text, edited through the core's edit API (specs/initiatives/edit-api.md). The core owns the note: this view
// sends it what the person typed or pressed, with the selection, and applies the changes it gives back. Nothing else
// changes the document; if something does (a Qt default this view doesn't catch), the view is reloaded from the core.
// Text being composed in an input method stays the view's until it's committed.
#pragma once

#include <QHash>
#include <QSet>
#include <QTextBlock>
#include <QVector>
#include <QTimer>
#include <QTextEdit>
#include "Bridge.h"
#include "Objects.h"

class QListWidget;

class NoteEdit : public QTextEdit {
    Q_OBJECT
public:
    // The note in `file` (its JSON). Throws `rust::Error` when it isn't a note.
    explicit NoteEdit(const QString& file, QWidget* parent = nullptr);

    stickler::NoteEditor& core() { return *m_core; }
    // The note as its file, to save.
    QString file() const;
    // The document's text as the core counts it: lines separated by \n, line breaks as U+2028.
    QString documentText() const;
    // The style JSON of the line holding `position` (empty: body).
    QString lineStyle(int position) const;
    // The label the core gives the numbered item whose line starts at `position` (empty for none).
    QString numberLabel(int position) const { return m_labels.value(position); }
    // Whether the character at `position` has the formatting `kind`.
    bool hasKind(int position, const QString& kind) const;

    void undo();
    void redo();
    // Folds or unfolds the line holding `position`, as its chevron does.
    void toggleFoldAt(int position, bool recursive = false) { toggleFold(document()->findBlock(position), recursive); }
    // The text the object at `position` shows (empty if there's none).
    QString objectLabel(int position) const;
    // The rows of the list under the caret (empty when it's hidden).
    QStringList listRows() const;
    // Whether the line holding `position` is shown (not hidden by a fold).
    bool isShown(int position) const { return document()->findBlock(position).isVisible(); }

signals:
    // The note changed; save it.
    void edited();

protected:
    void keyPressEvent(QKeyEvent* event) override;
    void inputMethodEvent(QInputMethodEvent* event) override;
    void insertFromMimeData(const QMimeData* source) override;
    // What copying (and dragging out) gives: Stickler's own format, and Markdown as plain text.
    QMimeData* createMimeDataFromSelection() const override;
    void contextMenuEvent(QContextMenuEvent* event) override;
    void paintEvent(QPaintEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void focusInEvent(QFocusEvent* event) override;
    void focusOutEvent(QFocusEvent* event) override;

private:
    bool send(stickler::InputKind kind, const QString& text = {}, const stickler::Span* selection = nullptr);
    // Where a line's marker is drawn, in the viewport; empty for a line without one.
    QRectF markerBox(const QTextBlock& block) const;
    // Numbered labels and folds, from the core, after each change.
    void refreshStructure();
    void refreshFolds();
    // The folded section hiding `position` (its index in m_folded), or -1.
    int sectionHiding(int position) const;
    // Where the caret past a folded section's ⋯ is: the end of its last hidden line.
    int pastEllipsis(const stickler::Span& hidden) const;
    // The ⋯ after a folded line, in the viewport.
    QRectF ellipsisRect(const QTextBlock& block) const;
    // Keeps the caret out of hidden lines after the view moved it from `from` (it may stop past a ⋯).
    void skipHidden(int from);
    void toggleFold(const QTextBlock& block, bool recursive);
    // The widgets' text, from the core after each change.
    void refreshWidgets();
    // Shows, updates or hides the list of widgets or tags for what's typed at the caret.
    void updateList();
    void chooseFromList();
    // Ctrl+Shift+C and Ctrl+Shift+V: the selection as plain text, and the clipboard's text exactly as it is.
    void plainCopy();
    void plainPaste();
    // Ctrl+K: a link chip in place of the selection.
    void insertLink();
    // What a widget shows: its kind, what it counts, its value.
    QString widgetText(const stickler::WidgetChip& chip) const;
    // The caret is the editor's own (Qt's only restarts its blink for keys it handles itself): shown steadily while
    // typing or moving, blinking after a pause.
    void wakeCaret();
    void apply(const stickler::EditResult& result);
    void applyChange(const stickler::Change& change);
    void styleLine(QTextBlock block, const stickler::Line& line);
    void reload();
    stickler::Span selection() const;
    void select(const stickler::Span& span);

    rust::Box<stickler::NoteEditor> m_core;
    bool m_applying = false;
    // Numbered items' labels from the core, by where their lines start.
    QHash<int, QString> m_labels;
    // The lines that can fold, by where they start; and the folded ones, with what they hide.
    QSet<int> m_foldable;
    QVector<QPair<int, stickler::Span>> m_folded;
    QFont m_font;
    ObjectRenderer* m_objects = nullptr;
    QHash<int, QString> m_widgets;
    // The list under the caret: its rows' names (what choosing one sends), and the completion it was shown for, so
    // Escape keeps it away until what's typed changes.
    QListWidget* m_list = nullptr;
    QStringList m_listNames;
    QString m_dismissed;
    QTimer m_blink;
    bool m_caretOn = true;
};
