// A note's text, edited through the core's edit API (specs/old/edit-api.md). The core owns the note: this view
// sends it what the person typed or pressed, with the selection, and applies the changes it gives back. Nothing else
// changes the document; if something does (a Qt default this view doesn't catch), the view is reloaded from the core.
// Text being composed in an input method stays the view's until it's committed.
#pragma once

#include <QElapsedTimer>
#include <QHash>
#include <QSet>
#include <QTextBlock>
#include <QVector>
#include <QTimer>
#include <QTextEdit>
#include <vector>
#include "Bridge.h"
#include "Objects.h"

#include <functional>
#include <optional>

class QListWidget;
class TableView;

class NoteEdit : public QTextEdit {
    Q_OBJECT
public:
    // The note in `file` (its JSON). Throws `rust::Error` when it isn't a note.
    explicit NoteEdit(const QString& file, QWidget* parent = nullptr);
    // The library's note `id`, each edit written into it as it's made. Throws `rust::Error` when there's no such note.
    NoteEdit(const goby::Library& library, const QString& id, QWidget* parent = nullptr);

    // The editor for a table's cell, in the note `note`: the core's for that cell, with no margins or scroll bars.
    NoteEdit(rust::Box<goby::NoteEditor> cell, NoteEdit* note, QWidget* parent);
    ~NoteEdit() override;

    // Goby's own format on the clipboard: a note holding what was copied.
    static const QString FragmentType;
    // The formatting or text style a key gives (none for any other key).
    static std::optional<std::pair<goby::InputKind, QString>> formatFor(const QKeyEvent* event);

    // In a cell, the table's say first: keys, what's pasted, and more for the right-click menu.
    std::function<bool(QKeyEvent*)> onKey;
    std::function<bool(const QMimeData*)> onPaste;
    std::function<void(QMenu&)> onMenu;
    // Text an input method finished, and the mouse with Alt held (for several cursors).
    std::function<bool(const QString&)> onText;
    std::function<bool(QMouseEvent*)> onAltMouse;
    // An input for the core with nothing but its kind and text.
    static goby::Input input(goby::InputKind kind, const QString& text = {});
    // Shows another cell.
    void setCore(rust::Box<goby::NoteEditor> core);

    // For the note's tables (TableView).
    QFont noteFont() const { return m_font; }
    QVector<TableView*> tables() const { return m_tables; }
    rust::Slice<const goby::Span> spans();
    // Applies a change to a table, the note's own cursor and scrolling left alone.
    void applyTable(const goby::EditResult& result);
    void tableActivated(TableView* table);
    // Leaves a table for the line after or before it, made if there's none; by an arrow, into a table that's there.
    void leaveTable(TableView* table, bool below, bool byArrow);
    void selectTable(TableView* table);
    void deleteTable(TableView* table);
    bool hasTableSelected(int at) const;
    // Shows these as a cell's cursors (the main one first).
    void showCursors(const QVector<QTextCursor>& cursors) { setCursors(cursors); }
    // Scrolls so that `rect` (in the viewport) shows.
    void reveal(const QRectF& rect);

    goby::NoteEditor& core() { return *m_core; }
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
    // Shows the note as it now is, in `file`, with changes from another device or someone else in it: put in where they
    // happened, the cursors, the scrolling and undo staying. Save first, since `file` has to hold what was done here
    // too. False, with nothing done, while an input method is composing: save and try again once it's finished. Throws
    // `rust::Error` when `file` isn't a note.
    bool receive(const QString& file);
    bool isComposing() const;
    // Folds or unfolds the line holding `position`, as its chevron does.
    void toggleFoldAt(int position, bool recursive = false) { toggleFold(document()->findBlock(position), recursive); }
    // The text the object at `position` shows (empty if there's none).
    QString objectLabel(int position) const;
    // The rows of the list under the caret (empty when it's hidden).
    QStringList listRows() const;
    // Where the Done section after its header's ⋯ opens its menu, for the header line holding `position`.
    QRectF doneMenuRect(int position) const { return ellipsisRect(document()->findBlock(position)); }
    // The ✕ beside the checked item (in a Done section) on the line holding `position`.
    QRectF deleteRect(int position) const { return deleteRect(document()->findBlock(position)); }
    // Unchecks, or deletes, everything in the Done section whose header line holds `position`.
    void uncheckDone(int position) { sendAt(goby::InputKind::UncheckDone, position); }
    void deleteDone(int position) { sendAt(goby::InputKind::DeleteDone, position); }
    void setSmartChoice(goby::SmartChoice choice);
    // The answer drawn after the character at `position` (empty for none), and where.
    QString answer(int position) const { return m_answers.value(position).text; }
    QRectF answerRect(int position) const;
    // Every cursor's range (where it starts, how long it is), in the text's order.
    QVector<QPair<int, int>> cursorRanges() const;
    // Whether the line holding `position` is shown (not hidden by a fold).
    bool isShown(int position) const { return document()->findBlock(position).isVisible(); }

signals:
    // The note changed; save it.
    void edited();

protected:
    void keyPressEvent(QKeyEvent* event) override;
    void inputMethodEvent(QInputMethodEvent* event) override;
    void insertFromMimeData(const QMimeData* source) override;
    // What copying (and dragging out) gives: Goby's own format, and Markdown as plain text.
    QMimeData* createMimeDataFromSelection() const override;
    void contextMenuEvent(QContextMenuEvent* event) override;
    void paintEvent(QPaintEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void leaveEvent(QEvent* event) override;
    void mouseDoubleClickEvent(QMouseEvent* event) override;
    void dropEvent(QDropEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    void scrollContentsBy(int dx, int dy) override;
    void focusInEvent(QFocusEvent* event) override;
    void focusOutEvent(QFocusEvent* event) override;

private:
    bool send(goby::InputKind kind, const QString& text = {}, const goby::Span* selection = nullptr);
    // Sends an input about the line holding `at`, the selection staying where it is.
    void sendAt(goby::InputKind kind, int at);
    QRectF deleteRect(const QTextBlock& block) const;
    // The Done section `position` is in (its index in m_done), or -1; and whether it's on one of its items.
    int doneSection(int position) const;
    bool onDoneItem(int position) const;
    bool isDoneHeader(const QTextBlock& block) const;
    void setHovered(int line);
    // Keeps the caret off Done sections' items after the view moved it from `from`.
    void keepOffDone(int from);
    // Where a line's marker is drawn, in the viewport; empty for a line without one.
    QRectF markerBox(const QTextBlock& block) const;
    // Numbered labels and folds, from the core, after each change.
    void refreshStructure();
    void refreshFolds();
    // The folded section hiding `position` (its index in m_folded), or -1.
    int sectionHiding(int position) const;
    // Where the caret past a folded section's ⋯ is: the end of its last hidden line.
    int pastEllipsis(const goby::Span& hidden) const;
    // The ⋯ after a folded line, in the viewport.
    QRectF ellipsisRect(const QTextBlock& block) const;
    // Keeps the caret out of hidden lines after the view moved it from `from` (it may stop past a ⋯).
    void skipHidden(int from);
    void toggleFold(const QTextBlock& block, bool recursive);
    // The widgets' text, from the core after each change.
    void refreshWidgets();
    // Math's answers and outlined terms, from the core after each change.
    void refreshMath();
    void drawMath(QPainter& p, const QColor& faint);
    // A term's outline in the viewport; empty for one that's hidden or wraps onto a second line.
    QRectF termRect(const goby::Span& term) const;
    // The list of operations opened with Ctrl+., which what's typed narrows down. True when it took the key.
    bool pickOperation(QKeyEvent* event);
    void closeList();
    void showList(const QStringList& rows);
    // Shows, updates or hides the list of widgets or tags for what's typed at the caret.
    void updateList();
    void chooseFromList();
    // Ctrl+Shift+C and Ctrl+Shift+V: the selection as plain text, and the clipboard's text exactly as it is.
    void plainCopy();
    void plainPaste();
    // Ctrl+K: a link chip in place of the selection.
    void insertLink();
    // What a widget shows: its kind, what it counts, its value.
    QString widgetText(const goby::WidgetChip& chip) const;
    // The caret is the editor's own (Qt's only restarts its blink for keys it handles itself): shown steadily while
    // typing or moving, blinking after a pause.
    void wakeCaret();
    void apply(const goby::EditResult& result);
    void applyChange(const goby::Change& change);
    void setUp();
    // A view over each of the note's tables, and where they go.
    void refreshTables();
    void placeTables();
    TableView* tableAt(int position) const;
    // After the caret moved onto a table's line from `from`: into the table, at the side it came from.
    bool enterTable(int from, int key);
    void reload();
    goby::Span selection() const;
    // Several cursors: the view's own is the main one, and m_extra the others. All of them, the main one first.
    QVector<QTextCursor> cursors() const { return QVector<QTextCursor>{textCursor()} + m_extra; }
    std::vector<goby::Span> selections() const;
    bool hasSelections() const;
    // Makes these the cursors (the main one first), those that meet made one.
    void setCursors(const QVector<QTextCursor>& cursors);
    void showExtraSelections();
    // Moves every cursor as `event` moves one.
    void moveCursors(QKeyEvent* event);
    // Alt+click and Alt+drag, from the click to the release. True when the event was theirs.
    bool addCursorPress(QMouseEvent* event);
    void copySelections();
    void cutSelections();
    void select(const goby::Span& span);

    rust::Box<goby::NoteEditor> m_core;
    // The note a cell's editor is in (none: this is the note's).
    NoteEdit* m_note = nullptr;
    QVector<TableView*> m_tables;
    std::vector<goby::Span> m_spans;
    bool m_applying = false;
    // Numbered items' labels from the core, by where their lines start.
    QHash<int, QString> m_labels;
    // The lines that can fold, by where they start; and the folded ones, with what they hide.
    QSet<int> m_foldable;
    QVector<QPair<int, goby::Span>> m_folded;
    // Smart checklists' Done sections, from the core after each change.
    QVector<goby::DoneSection> m_done;
    // Where the checked item under the pointer starts (its ✕ shows), or -1; and the caret before a click.
    int m_hovered = -1;
    int m_caretBeforeClick = 0;
    QFont m_font;
    ObjectRenderer* m_objects = nullptr;
    QHash<int, QString> m_widgets;
    struct Answer { QString text; bool error = false; bool operator==(const Answer&) const = default; };
    QHash<int, Answer> m_answers;
    QVector<goby::Span> m_terms;
    // The answer selected by a click (the character it's drawn after), or -1. Any key but Copy lets go of it.
    int m_selectedAnswer = -1;
    // The term a click landed on, which it selects unless that was selected already; -1 for none.
    int m_clickedTerm = -1;
    goby::Span m_beforeClick{0, 0};
    bool m_picking = false;
    QString m_filter;
    // The list under the caret: its rows' names (what choosing one sends), and the completion it was shown for, so
    // Escape keeps it away until what's typed changes.
    QListWidget* m_list = nullptr;
    QStringList m_listNames;
    QString m_dismissed;
    QVector<QTextCursor> m_extra;
    // While a cursor's being added with the mouse: where from, the cursors there were, and whether it's a selection.
    bool m_adding = false;
    int m_addedAt = -1;
    bool m_addDragged = false;
    QVector<QTextCursor> m_before;
    QElapsedTimer m_sinceDoubleClick;
    QPoint m_doubleClickAt;
    QTimer m_blink;
    bool m_caretOn = true;
};
