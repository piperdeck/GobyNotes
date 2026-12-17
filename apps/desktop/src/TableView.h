// A table in a note (specs/features/tables.md), laid over the room the note's text keeps for it. The table is the
// core's: this draws it, and sends what's done to it as changes to the note. The cell being edited has a `NoteEdit` of
// its own over the core's editor for that cell (specs/initiatives/edit-api.md, decision 5), put back after each edit.
#pragma once

#include <QElapsedTimer>
#include <QTextDocument>
#include <QWidget>
#include <memory>
#include <optional>
#include <vector>
#include "Bridge.h"
#include "Objects.h"

class NoteEdit;
class QMenu;

class TableView : public QWidget {
    Q_OBJECT
public:
    struct Cell {
        int row = 0, column = 0;
        bool operator==(const Cell&) const = default;
    };
    enum class Caret { All, Start, End, Keep };
    enum Direction { Left, Right, Up, Down };

    TableView(NoteEdit* note, int at);
    ~TableView() override;

    // Where the table is in the note, and what it holds, read from the core again.
    int at() const { return m_at; }
    void refresh(int at);
    QString key() const { return m_key; }
    // How big it is drawn in full, and where it goes: at `rect`, as wide as that, the rest scrolled to sideways.
    QSizeF fullSize() const;
    void place(const QRect& rect);

    int rows() const { return int(m_info.rows); }
    int columns() const { return int(m_info.columns); }
    QString cellText(int row, int column) const;
    // The cell being edited, and its editor.
    std::optional<Cell> active() const { return m_active; }
    NoteEdit* editor() const { return m_editor; }
    void activate(Cell cell, Caret caret = Caret::All, bool keepStart = false);
    void deactivate();
    // Cells selected whole: their corners.
    bool hasSelection() const { return m_selecting; }
    void selectCells(Cell anchor, Cell head);
    // Several cursors: the editor's own is the main one, and the rest are here, in any cell. All of them, the main first.
    struct Cursor {
        Cell cell;
        int anchor = 0, head = 0;
    };
    QVector<Cursor> cursors() const;
    void setCursors(const QVector<Cursor>& cursors);
    void putCursors(const rust::Vec<stickler::CellCursor>& cursors);
    // Every cursor, as the core has them.
    std::vector<stickler::CellCursor> cellCursors() const { return spans(cursors()); }
    // Where a cell, or a column's or row's handle, is drawn.
    QRectF cellRect(int row, int column) const;
    QRectF handleRect(bool column, int index) const;

protected:
    void paintEvent(QPaintEvent* event) override;
    void keyPressEvent(QKeyEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void mouseDoubleClickEvent(QMouseEvent* event) override;
    void contextMenuEvent(QContextMenuEvent* event) override;
    void wheelEvent(QWheelEvent* event) override;
    bool focusNextPrevChild(bool) override { return false; }

private:
    struct Range { int top, left, bottom, right; };
    struct Hit {
        enum Kind { None, InCell, Column, Row, ColumnEdge, RowEdge } kind = None;
        Cell cell;
    };
    // A cell as it's drawn when it isn't being edited.
    struct Drawn {
        QString key;
        std::unique_ptr<QTextDocument> doc;
        QString image;
        QJsonObject style;
    };

    void layOut();
    void layOutEditor();
    void drawCell(QPainter& p, int row, int column);
    qreal sticky() const;
    void reveal(Cell cell);
    void setScroll(qreal x);
    Hit hit(const QPointF& point) const;
    int lineAt(bool column, const QPointF& point) const;

    // Sends a change to the table; `first`…`last` are rows or columns.
    void change(stickler::TableKind kind, int first = 0, int last = 0, double size = -1);
    void format(stickler::InputKind kind, const QString& text, Range range);
    void clearCells(Range range);
    bool pasteCells(const QMimeData* data, Cell cell);
    void copyCells();
    void removeLines();
    void insertLine(bool column, int index);
    void editorChanged();
    bool editorKey(QKeyEvent* event);
    void navigate(Direction to, bool byReturn, bool byTab);
    bool arrowOut(Direction to);
    void moveLine(Direction to);
    void extend(Direction to);
    Range selection() const;
    static stickler::CellCursor span(const Cursor& c);
    std::vector<stickler::CellCursor> spans(const QVector<Cursor>& cursors) const;
    // Does an input at every cursor.
    void inputAtAll(const stickler::Input& input);
    bool keyAtAll(QKeyEvent* event);
    void moveAll(QKeyEvent* event);
    // Alt+click and Alt+drag, in table coordinates.
    bool addCursor(QMouseEvent* event, const QPointF& point);
    int positionAt(Cell cell, const QPointF& point) const;
    QTextDocument* doc(Cell cell) const { return m_cells[size_t(cell.row * columns() + cell.column)].doc.get(); }
    void drawCursors(QPainter& p, int row, int column, const QPointF& origin);
    void fillMenu(QMenu& menu, const Hit& hit);
    QRectF innerRect(int row, int column) const;

    NoteEdit* m_note;
    int m_at;
    stickler::TableInfo m_info;
    QString m_key;
    std::vector<Drawn> m_cells;
    ObjectRenderer* m_objects;
    QVector<qreal> m_x, m_y;
    qreal m_padX = 6, m_padY = 3, m_minWidth = 40, m_maxWidth = 220, m_scroll = 0;

    std::optional<Cell> m_active;
    // The column Tab started from, where Return goes back to.
    int m_startColumn = 0;
    QWidget* m_clip;
    NoteEdit* m_editor = nullptr;
    QString m_editorKey;
    bool m_fromEditor = false;

    QVector<Cursor> m_more;
    std::optional<rust::Box<stickler::CellCursors>> m_many;
    QVector<Cell> m_manyCells;
    // While a cursor's being added with the mouse.
    std::optional<Cursor> m_adding;
    QVector<Cursor> m_before;
    bool m_addDragged = false;

    bool m_selecting = false;
    Cell m_anchor, m_head;

    // What's being dragged, and where a row or column would go or how big it would be.
    Hit m_pressed;
    QPointF m_pressedAt;
    bool m_dragged = false;
    int m_dropAt = -1;
    qreal m_newSize = -1;
};
