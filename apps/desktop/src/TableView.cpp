#include "TableView.h"

#include <QAbstractTextDocumentLayout>
#include <QApplication>
#include <QClipboard>
#include <QContextMenuEvent>
#include <QInputDialog>
#include <QKeyEvent>
#include <QMenu>
#include <QMimeData>
#include <QPainter>
#include <QScrollBar>
#include <QTextBlock>
#include <QTextLayout>
#include <algorithm>
#include "NoteEdit.h"
#include "Text.h"

namespace {
constexpr int Handle = 8, HandleGap = 3, TopPad = 4, BottomPad = 6, Edge = 4, MaxSize = 2000, Step = 10;
constexpr int GridLeft = Handle + HandleGap, GridTop = TopPad + Handle + HandleGap;
QRect toRect(const QRectF& r) { return r.toAlignedRect(); }
}

TableView::TableView(NoteEdit* note, int at) : QWidget(note->viewport()), m_note(note), m_at(at), m_clip(new QWidget(this)) {
    setFocusPolicy(Qt::StrongFocus);
    setMouseTracking(true);
    setCursor(Qt::ArrowCursor);
    m_clip->hide();
    // The only widget a cell holds is a paste.
    m_objects = new ObjectRenderer([](int) { return tr("Paste"); }, [] { return 40.0; }, this);
    // (The line's height rather than the font's pixel size, which a font may not say.)
    const qreal size = QFontMetricsF(note->noteFont()).height() * 0.75;
    m_padX = std::round(size * 0.45);
    m_padY = std::max(2.0, std::round(size * 0.2));
    m_minWidth = std::round(size * 3);
    m_maxWidth = std::round(size * 16);
    refresh(at);
}

TableView::~TableView() = default;

// MARK: What it holds

void TableView::refresh(int at) {
    m_at = at;
    m_info = m_note->core().table(uint32_t(at));
    const QString key = qstr(m_info.key);
    if (key != m_key || m_cells.empty()) {
        m_key = key;
        std::vector<Drawn> next(m_info.cells.size());
        for (size_t k = 0; k < next.size(); ++k) {
            const auto& cell = m_info.cells[k];
            next[k].key = qstr(cell.key);
            // A cell that's as it was keeps what's drawn.
            if (k < m_cells.size() && m_cells[k].key == next[k].key) { next[k] = std::move(m_cells[k]); continue; }
            auto doc = std::make_unique<QTextDocument>();
            doc->setDocumentMargin(0);
            doc->setUndoRedoEnabled(false);
            doc->documentLayout()->registerHandler(objects::ObjectType, m_objects);
            doc->setDefaultFont(m_note->noteFont());
            notetext::apply(doc.get(), cell.whole, {m_note->noteFont(), palette().color(QPalette::PlaceholderText), true});
            next[k].style = notetext::styleOf(doc->begin());
            next[k].doc = std::move(doc);
            next[k].image = qstr(cell.image);
        }
        m_cells = std::move(next);
        layOut();
    }
    if (m_active) {
        m_active->row = std::min(m_active->row, rows() - 1);
        m_active->column = std::min(m_active->column, columns() - 1);
        // Undo, or a change to the whole table, put something else in the cell being edited.
        const QString now = m_cells[size_t(m_active->row * columns() + m_active->column)].key;
        if (!m_fromEditor && now != m_editorKey && m_editor) {
            m_editor->setCore(m_note->core().cell_editor(uint32_t(m_at), uint32_t(m_active->row), uint32_t(m_active->column)));
            m_editor->moveCursor(QTextCursor::End);
        }
        m_editorKey = now;
    }
    // The other cursors stay in their cells' text, where there still is any.
    m_more.removeIf([this](const Cursor& c) { return c.cell.row >= rows() || c.cell.column >= columns(); });
    for (Cursor& c : m_more) {
        const int length = doc(c.cell)->characterCount() - 1;
        c.anchor = std::min(c.anchor, length);
        c.head = std::min(c.head, length);
    }
    if (m_selecting) {
        for (Cell* c : {&m_anchor, &m_head}) { c->row = std::min(c->row, rows() - 1); c->column = std::min(c->column, columns() - 1); }
    }
    layOutEditor();
    update();
}

QString TableView::cellText(int row, int column) const {
    return m_cells[size_t(row * columns() + column)].doc->toRawText().replace(notetext::ParagraphSeparator, QChar('\n'));
}

void TableView::layOut() {
    m_x = {0};
    m_y = {0};
    for (int c = 0; c < columns(); ++c) {
        qreal widest = 0;
        for (int r = 0; r < rows(); ++r) {
            const Drawn& cell = m_cells[size_t(r * columns() + c)];
            cell.doc->setTextWidth(-1);
            widest = std::max(widest, cell.image.isEmpty() ? cell.doc->idealWidth() : double(MaxSize));
        }
        const qreal limit = m_info.widths[size_t(c)] >= 0 ? m_info.widths[size_t(c)] : m_maxWidth;
        m_x << m_x.last() + std::round(std::max(m_minWidth, std::min(std::ceil(widest) + 2 * m_padX + 1, std::max(limit, m_minWidth))));
    }
    const qreal line = QFontMetricsF(m_note->noteFont()).height();
    for (int r = 0; r < rows(); ++r) {
        qreal height = line;
        for (int c = 0; c < columns(); ++c) {
            const Drawn& cell = m_cells[size_t(r * columns() + c)];
            cell.doc->setTextWidth(m_x[c + 1] - m_x[c] - 2 * m_padX);
            height = std::max(height, cell.doc->size().height());
        }
        height += 2 * m_padY;
        const qreal limit = m_info.heights[size_t(r)];
        m_y << m_y.last() + std::round(limit >= 0 ? std::min(height, std::max(limit, line + 2 * m_padY)) : height);
    }
}

QSizeF TableView::fullSize() const { return QSizeF(GridLeft + m_x.last() + 1, GridTop + m_y.last() + 1 + BottomPad); }

void TableView::place(const QRect& rect) {
    setGeometry(rect);
    setScroll(m_scroll);
    layOutEditor();
    update();
}

// MARK: Geometry

// How far the frozen rows are down from their place, to stay at the top of the note as the table scrolls past it.
qreal TableView::sticky() const {
    if (m_info.frozen_rows == 0) return 0;
    const qreal room = m_y.last() - m_y[int(m_info.frozen_rows)];
    return std::clamp(qreal(-y() - GridTop), 0.0, room);
}

QRectF TableView::cellRect(int row, int column) const {
    const qreal x = GridLeft + m_x[column] - (column < int(m_info.frozen_columns) ? 0 : m_scroll);
    const qreal y = GridTop + m_y[row] + (row < int(m_info.frozen_rows) ? sticky() : 0);
    return QRectF(x, y, m_x[column + 1] - m_x[column], m_y[row + 1] - m_y[row]);
}

QRectF TableView::innerRect(int row, int column) const { return cellRect(row, column).adjusted(m_padX, m_padY, -m_padX, -m_padY); }

QRectF TableView::handleRect(bool column, int index) const {
    if (column) {
        const QRectF cell = cellRect(0, index);
        return QRectF(cell.left(), TopPad + (m_info.frozen_rows > 0 ? sticky() : 0), cell.width(), Handle);
    }
    const QRectF cell = cellRect(index, 0);
    return QRectF(0, cell.top(), Handle, cell.height());
}

void TableView::setScroll(qreal x) {
    m_scroll = std::clamp(x, 0.0, std::max(0.0, fullSize().width() - width()));
}

void TableView::reveal(Cell cell) {
    if (cell.column >= int(m_info.frozen_columns)) {
        const qreal left = m_x[cell.column], right = m_x[cell.column + 1] + 1, frozen = m_x[int(m_info.frozen_columns)];
        qreal x = m_scroll;
        if (GridLeft + right - x > width()) x = GridLeft + right - width();
        if (left - x < frozen) x = left - frozen;
        setScroll(x);
    }
    m_note->reveal(QRectF(cellRect(cell.row, cell.column)).translated(pos()));
}

TableView::Hit TableView::hit(const QPointF& point) const {
    const int c = lineAt(true, point), r = lineAt(false, point);
    const qreal top = m_info.frozen_rows > 0 ? sticky() : 0;
    if (point.y() < GridTop + top && point.y() >= top && point.x() >= GridLeft && c >= 0) {
        const QRectF h = handleRect(true, c);
        if (point.x() > h.right() - Edge) return {Hit::ColumnEdge, {0, c}};
        // The start of a handle is also the end of the one before it.
        if (c > 0 && point.x() < h.left() + Edge / 2.0) return {Hit::ColumnEdge, {0, c - 1}};
        return {Hit::Column, {0, c}};
    }
    if (point.x() < GridLeft && r >= 0) {
        const QRectF h = handleRect(false, r);
        return {point.y() > h.bottom() - Edge ? Hit::RowEdge : Hit::Row, {r, 0}};
    }
    if (r >= 0 && c >= 0 && point.x() >= GridLeft) return {Hit::InCell, {r, c}};
    return {};
}

// The row or column drawn at `point` (the frozen ones are over the rest), or -1.
int TableView::lineAt(bool column, const QPointF& point) const {
    const int n = column ? columns() : rows();
    for (int k = 0; k < n; ++k) {
        const QRectF r = column ? cellRect(0, k) : cellRect(k, 0);
        if (column ? point.x() >= r.left() && point.x() < r.right() : point.y() >= r.top() && point.y() < r.bottom()) return k;
    }
    return -1;
}

// MARK: Drawing

void TableView::drawCell(QPainter& p, int row, int column) {
    const QRectF r = cellRect(row, column);
    if (!r.intersects(rect())) return;
    const QColor ink = palette().color(QPalette::Text);
    const QColor line(ink.red(), ink.green(), ink.blue(), 60), faint(ink.red(), ink.green(), ink.blue(), 115);
    p.fillRect(r, palette().color(QPalette::Base));
    if (m_selecting) {
        const Range s = selection();
        QColor tint = palette().color(QPalette::Highlight);
        tint.setAlpha(70);
        if (row >= s.top && row <= s.bottom && column >= s.left && column <= s.right) p.fillRect(r, tint);
    }
    const Drawn& cell = m_cells[size_t(row * columns() + column)];
    const bool editing = m_active && *m_active == Cell{row, column} && m_editor;
    if (!editing || !cell.image.isEmpty()) {
        const QRectF inner = innerRect(row, column);
        p.save();
        p.setClipRect(r, Qt::IntersectClip);
        if (!cell.image.isEmpty()) {
            // shortcut: an image in a cell is its file's name until images are drawn.
            p.setPen(faint);
            p.setFont(m_note->noteFont());
            p.drawText(inner, Qt::AlignLeft | Qt::AlignTop, QFontMetricsF(m_note->noteFont()).elidedText(tr("Image: %1").arg(cell.image), Qt::ElideMiddle, inner.width()));
        } else {
            drawCursors(p, row, column, inner.topLeft());
            p.translate(inner.topLeft());
            cell.doc->drawContents(&p);
            if (notetext::hasMarker(notetext::styleName(cell.style))) {
                const qreal height = cell.doc->begin().layout()->lineAt(0).height();
                p.setRenderHint(QPainter::Antialiasing);
                notetext::drawMarker(p, cell.style, QRectF(6, 0, notetext::MarkerWidth - 10, height), cell.doc->size().height(), ink, faint);
            }
        }
        p.restore();
    }
    p.setPen(QPen(line, 1));
    p.drawRect(r);
}

void TableView::paintEvent(QPaintEvent*) {
    QPainter p(this);
    p.fillRect(rect(), palette().color(QPalette::Base));
    const int frozenRows = int(m_info.frozen_rows), frozenColumns = int(m_info.frozen_columns);
    const QColor ink = palette().color(QPalette::Text);
    const qreal left = GridLeft + m_x[frozenColumns], top = frozenRows > 0 ? GridTop + sticky() + m_y[frozenRows] : 0;
    // The frozen cells last, over what scrolls under them.
    const auto draw = [&](int r0, int r1, int c0, int c1) {
        p.save();
        p.setClipRect(QRectF(c0 >= frozenColumns ? left : 0, r0 >= frozenRows ? top : 0, width(), height()));
        for (int r = r0; r < r1; ++r) for (int c = c0; c < c1; ++c) drawCell(p, r, c);
        p.restore();
    };
    draw(frozenRows, rows(), frozenColumns, columns());
    draw(frozenRows, rows(), 0, frozenColumns);
    if (frozenRows > 0 && sticky() > 0) p.fillRect(QRectF(0, sticky(), width(), GridTop), palette().color(QPalette::Base));
    draw(0, frozenRows, frozenColumns, columns());
    draw(0, frozenRows, 0, frozenColumns);
    // Handles: darker over the cell being edited and the lines selected, and where Return goes back to.
    p.setRenderHint(QPainter::Antialiasing);
    p.setPen(Qt::NoPen);
    const auto handle = [&](bool column, int k) {
        const Range s = m_selecting ? selection() : Range{-1, -1, -1, -1};
        const bool on = column ? (m_active && m_active->column == k) || (m_selecting && k >= s.left && k <= s.right)
                               : (m_active && m_active->row == k) || (m_selecting && k >= s.top && k <= s.bottom);
        const bool start = column && m_active && m_startColumn == k;
        p.setBrush(QColor(ink.red(), ink.green(), ink.blue(), on ? 110 : start ? 65 : 30));
        p.drawRoundedRect(handleRect(column, k).adjusted(1, 1, -1, -1), 3, 3);
    };
    for (int r = 0; r < frozenRows; ++r) handle(false, r);
    p.save();
    p.setClipRect(QRectF(0, top, width(), height()));
    for (int r = frozenRows; r < rows(); ++r) handle(false, r);
    p.restore();
    for (int c = 0; c < frozenColumns; ++c) handle(true, c);
    p.save();
    p.setClipRect(QRectF(left, 0, width(), height()));
    for (int c = frozenColumns; c < columns(); ++c) handle(true, c);
    p.restore();
    // Frozen edges are drawn a little heavier.
    p.setPen(QPen(QColor(ink.red(), ink.green(), ink.blue(), 130), 1.5));
    if (frozenColumns > 0) p.drawLine(QPointF(left, GridTop), QPointF(left, GridTop + m_y.last()));
    if (frozenRows > 0) {
        const qreal y = GridTop + sticky() + m_y[frozenRows];
        p.drawLine(QPointF(GridLeft, y), QPointF(std::min(qreal(width()), GridLeft + m_x.last() - m_scroll), y));
    }
    const QColor accent = palette().color(QPalette::Accent);
    p.setBrush(Qt::NoBrush);
    if (m_active) { p.setPen(QPen(accent, 1.5)); p.drawRect(cellRect(m_active->row, m_active->column)); }
    for (const Cursor& c : m_more) p.drawRect(cellRect(c.cell.row, c.cell.column));
    // Where what's dragged would go.
    p.setPen(QPen(accent, 2));
    const bool column = m_pressed.kind == Hit::Column || m_pressed.kind == Hit::ColumnEdge;
    if (m_dragged && m_dropAt >= 0) {
        const bool after = m_dropAt > (column ? m_pressed.cell.column : m_pressed.cell.row);
        const QRectF r = column ? cellRect(0, m_dropAt) : cellRect(m_dropAt, 0);
        if (column) { const qreal x = after ? r.right() : r.left(); p.drawLine(QPointF(x, TopPad), QPointF(x, GridTop + m_y.last())); }
        else { const qreal y = after ? r.bottom() : r.top(); p.drawLine(QPointF(0, y), QPointF(width(), y)); }
    }
    if (m_dragged && m_newSize >= 0) {
        const QRectF r = cellRect(m_pressed.cell.row, m_pressed.cell.column);
        if (column) p.drawLine(QPointF(r.left() + m_newSize, TopPad), QPointF(r.left() + m_newSize, GridTop + m_y.last()));
        else p.drawLine(QPointF(0, r.top() + m_newSize), QPointF(width(), r.top() + m_newSize));
    }
    if (m_note->hasTableSelected(m_at)) {
        QColor tint = palette().color(QPalette::Highlight);
        tint.setAlpha(70);
        p.fillRect(QRectF(GridLeft, GridTop, m_x.last() - m_scroll, m_y.last()), tint);
    }
}

// MARK: Editing a cell

void TableView::layOutEditor() {
    if (!m_active || !m_editor) { m_clip->hide(); return; }
    const QRectF cell = cellRect(m_active->row, m_active->column), inner = innerRect(m_active->row, m_active->column);
    const bool frozen = m_active->column < int(m_info.frozen_columns);
    const qreal top = m_active->row < int(m_info.frozen_rows) ? 0 : GridTop + sticky() + m_y[int(m_info.frozen_rows)];
    // Cut off where the frozen cells are over it; taller than its row when that was made shorter than its text.
    const QRectF clip = QRectF(QPointF(frozen ? 0 : GridLeft + m_x[int(m_info.frozen_columns)], top), QPointF(width(), height()));
    m_editor->document()->setTextWidth(inner.width());
    const qreal needed = std::max(inner.height(), m_editor->document()->size().height());
    const QRectF area = QRectF(inner.topLeft(), QSizeF(inner.width() + m_padX - 1, needed)) & clip;
    const bool shows = m_cells[size_t(m_active->row * columns() + m_active->column)].image.isEmpty() && cell.intersects(clip);
    m_clip->setGeometry(toRect(area));
    m_editor->setGeometry(QRect(QPoint(qRound(inner.left()) - m_clip->x(), qRound(inner.top()) - m_clip->y()), QSize(qCeil(inner.width() + m_padX - 1), qCeil(needed))));
    // (Hidden, it would lose the keyboard: over an image it's there, with no size.)
    if (!shows) m_editor->resize(1, 1);
    m_clip->show();
}

void TableView::activate(Cell cell, Caret caret, bool keepStart) {
    cell.row = std::clamp(cell.row, 0, rows() - 1);
    cell.column = std::clamp(cell.column, 0, columns() - 1);
    const int kept = m_editor ? m_editor->textCursor().position() : 0;
    if (!keepStart || !m_active) m_startColumn = cell.column;
    m_note->tableActivated(this);
    m_selecting = false;
    m_active.reset();
    // Each cell's edit is an undo step of its own.
    m_note->core().break_run();
    int keepRow = cell.row, keepColumn = cell.column;
    for (const Cursor& c : m_more) { keepRow = std::max(keepRow, c.cell.row); keepColumn = std::max(keepColumn, c.cell.column); }
    m_note->applyTable(m_note->core().prune_table(uint32_t(m_at), keepRow, keepColumn));
    m_active = cell;
    auto core = m_note->core().cell_editor(uint32_t(m_at), uint32_t(cell.row), uint32_t(cell.column));
    m_editorKey = m_cells[size_t(cell.row * columns() + cell.column)].key;
    if (m_editor) {
        m_editor->setCore(std::move(core));
    } else {
        m_editor = new NoteEdit(std::move(core), m_note, m_clip);
        m_editor->onKey = [this](QKeyEvent* e) { return editorKey(e); };
        m_editor->onPaste = [this](const QMimeData* data) { return m_active && m_more.isEmpty() && pasteCells(data, *m_active); };
        m_editor->onMenu = [this](QMenu& menu) { if (m_active) { menu.addSeparator(); fillMenu(menu, {Hit::InCell, *m_active}); } };
        m_editor->onText = [this](const QString& text) { if (m_more.isEmpty()) return false; inputAtAll(NoteEdit::input(stickler::InputKind::Type, text)); return true; };
        m_editor->onAltMouse = [this](QMouseEvent* e) { return addCursor(e, mapFromGlobal(e->globalPosition())); };
        connect(m_editor, &NoteEdit::edited, this, &TableView::editorChanged);
        m_editor->show();
    }
    reveal(cell);
    layOutEditor();
    m_editor->setFocus();
    const int length = m_editor->document()->characterCount() - 1;
    QTextCursor c(m_editor->document());
    if (caret == Caret::All) c.select(QTextCursor::Document);
    else c.setPosition(caret == Caret::Start ? 0 : caret == Caret::Keep ? std::min(kept, length) : length);
    m_editor->setTextCursor(c);
    update();
}

void TableView::deactivate() {
    const bool was = m_active || m_selecting;
    m_more.clear();
    m_active.reset();
    m_selecting = false;
    if (m_editor) { m_editor->hide(); m_editor->deleteLater(); m_editor = nullptr; }
    m_clip->hide();
    if (!was) return;
    m_note->core().break_run();
    m_note->applyTable(m_note->core().prune_table(uint32_t(m_at), -1, -1));
    update();
}

void TableView::editorChanged() {
    if (!m_active) return;
    m_fromEditor = true;
    m_note->applyTable(m_note->core().set_cell(uint32_t(m_at), uint32_t(m_active->row), uint32_t(m_active->column), m_editor->core(), m_note->spans()));
    m_fromEditor = false;
    reveal(*m_active);
    layOutEditor();
}

void TableView::change(stickler::TableKind kind, int first, int last, double size) {
    m_note->applyTable(m_note->core().change_table(uint32_t(m_at), {kind, uint32_t(first), uint32_t(last), size}, m_note->spans()));
}

void TableView::format(stickler::InputKind kind, const QString& text, Range r) {
    const stickler::Input input{kind, rstr(text), rust::Vec<rust::String>(), false, rust::String(), -1};
    m_note->applyTable(m_note->core().format_cells(uint32_t(m_at), {uint32_t(r.top), uint32_t(r.left), uint32_t(r.bottom), uint32_t(r.right)}, input, m_note->spans()));
}

void TableView::clearCells(Range r) {
    m_note->applyTable(m_note->core().clear_cells(uint32_t(m_at), {uint32_t(r.top), uint32_t(r.left), uint32_t(r.bottom), uint32_t(r.right)}, m_note->spans()));
}

void TableView::insertLine(bool column, int index) {
    const Cell from = m_active.value_or(Cell{});
    change(column ? stickler::TableKind::InsertColumn : stickler::TableKind::InsertRow, index);
    activate(column ? Cell{from.row, index} : Cell{index, from.column});
}

// The keys a cell takes before its text does. False for the rest.
bool TableView::editorKey(QKeyEvent* e) {
    if (!m_active) return false;
    if (!m_more.isEmpty() && keyAtAll(e)) return true;
    if (e == QKeySequence::Undo) { m_note->undo(); return true; }
    if (e == QKeySequence::Redo || (e->key() == Qt::Key_Z && e->modifiers() == (Qt::ControlModifier | Qt::ShiftModifier))) { m_note->redo(); return true; }
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const bool one = m_editor->cursorRanges().size() == 1;
    const auto arrow = [&]() -> std::optional<Direction> {
        switch (e->key()) {
        case Qt::Key_Left: return Left;
        case Qt::Key_Right: return Right;
        case Qt::Key_Up: return Up;
        case Qt::Key_Down: return Down;
        default: return std::nullopt;
        }
    }();
    switch (e->key()) {
    case Qt::Key_Tab: if (mods & ~Qt::ShiftModifier) return false; navigate(mods ? Left : Right, false, true); return true;
    case Qt::Key_Backtab: navigate(Left, false, true); return true;
    case Qt::Key_Return:
    case Qt::Key_Enter:
        if (mods == Qt::NoModifier) { navigate(Down, true, false); return true; }
        if (mods == Qt::AltModifier) { const int row = m_active->row + 1; m_active->column = m_startColumn; insertLine(false, row); return true; }
        if (mods == (Qt::AltModifier | Qt::ShiftModifier)) { insertLine(true, m_active->column + 1); return true; }
        if (mods == (Qt::ControlModifier | Qt::ShiftModifier)) { m_note->leaveTable(this, true, false); return true; }
        return false;
    case Qt::Key_Escape:
        if (!one) return false;
        m_note->selectTable(this);
        return true;
    case Qt::Key_Backspace:
    case Qt::Key_Delete: {
        const Drawn& cell = m_cells[size_t(m_active->row * columns() + m_active->column)];
        const Range here{m_active->row, m_active->column, m_active->row, m_active->column};
        if (!cell.image.isEmpty()) { clearCells(here); return true; }
        if (rows() * columns() == 1 && cell.style.isEmpty() && m_editor->document()->isEmpty() && e->key() == Qt::Key_Backspace) { m_note->deleteTable(this); return true; }
        return false;
    }
    default: break;
    }
    if (!arrow || !one) return false;
    if (mods == Qt::NoModifier) return arrowOut(*arrow);
    if (mods == Qt::ControlModifier) { navigate(*arrow, false, false); return true; }
    if (mods == (Qt::AltModifier | Qt::ShiftModifier)) { moveLine(*arrow); return true; }
    if (mods == Qt::ShiftModifier) {
        // The cell's text until it can go no further that way (or it's all selected), then on into cells.
        QTextCursor c = m_editor->textCursor();
        const int length = m_editor->document()->characterCount() - 1;
        const bool all = c.selectionStart() == 0 && c.selectionEnd() == length;
        static const QTextCursor::MoveOperation moves[] = {QTextCursor::Left, QTextCursor::Right, QTextCursor::Up, QTextCursor::Down};
        if (!all && c.movePosition(moves[*arrow], QTextCursor::KeepAnchor)) return false;
        const Cell cell = *m_active;
        selectCells(cell, cell);
        extend(*arrow);
        return true;
    }
    return false;
}

void TableView::navigate(Direction to, bool byReturn, bool byTab) {
    Cell cell = *m_active;
    switch (to) {
    case Left:
        if (cell.column == 0) return QApplication::beep();
        --cell.column;
        break;
    case Right:
        if (cell.column + 1 == columns()) {
            if (!byTab) return QApplication::beep();
            change(stickler::TableKind::InsertColumn, columns());
        }
        ++cell.column;
        break;
    case Up:
        if (cell.row == 0) return m_note->leaveTable(this, false, true);
        --cell.row;
        break;
    case Down:
        if (byReturn) cell.column = m_startColumn;
        if (cell.row + 1 == rows()) {
            if (!byReturn) return m_note->leaveTable(this, true, true);
            change(stickler::TableKind::InsertRow, rows());
        }
        ++cell.row;
        break;
    }
    activate(cell, Caret::All, byTab || byReturn);
}

// A plain arrow at the edge of a cell's text carries on into the next cell, in reading order, or out of the table.
bool TableView::arrowOut(Direction to) {
    QTextCursor c = m_editor->textCursor();
    if (c.hasSelection() && !m_cells[size_t(m_active->row * columns() + m_active->column)].image.size()) return false;
    static const QTextCursor::MoveOperation moves[] = {QTextCursor::Left, QTextCursor::Right, QTextCursor::Up, QTextCursor::Down};
    if (c.movePosition(moves[to])) return false;
    Cell cell = *m_active;
    const bool back = to == Left || to == Up;
    if (to == Left && --cell.column < 0) { cell.column = columns() - 1; --cell.row; }
    else if (to == Right && ++cell.column == columns()) { cell.column = 0; ++cell.row; }
    else if (to == Up) --cell.row;
    else if (to == Down) ++cell.row;
    if (cell.row < 0 || cell.row >= rows()) m_note->leaveTable(this, !back, true);
    else activate(cell, back ? Caret::End : Caret::Start);
    return true;
}

void TableView::moveLine(Direction to) {
    const bool column = to == Left || to == Right;
    Cell cell = *m_active;
    int& k = column ? cell.column : cell.row;
    const int from = k;
    k += to == Left || to == Up ? -1 : 1;
    if (k < 0 || k >= (column ? columns() : rows())) return QApplication::beep();
    change(column ? stickler::TableKind::MoveColumn : stickler::TableKind::MoveRow, from, k);
    activate(cell, Caret::Keep);
}

// MARK: Several cursors

stickler::CellCursor TableView::span(const Cursor& c) {
    return {uint32_t(c.cell.row), uint32_t(c.cell.column), uint32_t(std::min(c.anchor, c.head)), uint32_t(std::abs(c.head - c.anchor))};
}

std::vector<stickler::CellCursor> TableView::spans(const QVector<Cursor>& cursors) const {
    std::vector<stickler::CellCursor> out;
    for (const Cursor& c : cursors) out.push_back(span(c));
    return out;
}

QVector<TableView::Cursor> TableView::cursors() const {
    if (!m_active || !m_editor) return {};
    const QTextCursor c = m_editor->textCursor();
    return QVector<Cursor>{{*m_active, c.anchor(), c.position()}} + m_more;
}

void TableView::setCursors(const QVector<Cursor>& wanted) {
    if (wanted.isEmpty()) return;
    // Those that meet in a cell are made one; the first cell's is the main one's, and its first the main one.
    QVector<Cell> cells;
    for (const Cursor& c : wanted) if (!cells.contains(c.cell)) cells << c.cell;
    QVector<Cursor> next;
    for (const Cell& cell : cells) {
        std::vector<stickler::Span> in;
        for (const Cursor& c : wanted) if (c.cell == cell) in.push_back({span(c).location, span(c).length});
        for (const auto& m : stickler::merge_cursors({in.data(), in.size()})) {
            const int start = int(m.location), end = start + int(m.length);
            const bool backwards = std::any_of(wanted.begin(), wanted.end(), [&](const Cursor& c) { return c.cell == cell && c.head == start && c.anchor > c.head; });
            next << Cursor{cell, backwards ? end : start, backwards ? start : end};
        }
    }
    const Cursor main = next.takeFirst();
    // (Set first, so that the cells they're in aren't dropped as empty edges.)
    m_more = next;
    if (!m_active || !(*m_active == main.cell) || !m_editor) activate(main.cell, Caret::Keep, true);
    m_more = next;
    QVector<QTextCursor> shown;
    for (const Cursor& c : QVector<Cursor>{main} + next) {
        if (!(c.cell == main.cell)) continue;
        QTextCursor t(m_editor->document());
        const int length = m_editor->document()->characterCount() - 1;
        t.setPosition(std::min(c.anchor, length));
        t.setPosition(std::min(c.head, length), QTextCursor::KeepAnchor);
        shown << t;
    }
    m_editor->showCursors(shown);
    reveal(main.cell);
    layOutEditor();
    update();
}

void TableView::putCursors(const rust::Vec<stickler::CellCursor>& cursors) {
    QVector<Cursor> next;
    for (const auto& c : cursors) next << Cursor{{int(c.row), int(c.column)}, int(c.location), int(c.location + c.length)};
    m_many.reset();
    setCursors(next);
}

void TableView::inputAtAll(const stickler::Input& input) {
    const QVector<Cursor> all = cursors();
    QVector<Cell> cells;
    for (const Cursor& c : all) if (!cells.contains(c.cell)) cells << c.cell;
    const auto at = spans(all);
    if (!m_many || cells != m_manyCells) {
        m_many = m_note->core().cell_cursors(uint32_t(m_at), {at.data(), at.size()});
        m_manyCells = cells;
        m_note->core().break_run();
    }
    const auto result = m_note->core().input_at_cells(**m_many, input, {at.data(), at.size()}, m_note->spans());
    m_note->applyTable(result.edit);
    QVector<Cursor> next;
    for (const auto& c : result.cursors) next << Cursor{{int(c.row), int(c.column)}, int(c.location), int(c.location + c.length)};
    setCursors(next);
}

void TableView::moveAll(QKeyEvent* e) {
    const bool extend = e->modifiers() & Qt::ShiftModifier, ctrl = e->modifiers() & Qt::ControlModifier;
    QVector<Cursor> all = cursors();
    for (Cursor& c : all) {
        const int key = e->key();
        // Ctrl and an arrow go to the next cell, its text selected; one at the table's edge stays.
        if (ctrl && !extend && key != Qt::Key_Home && key != Qt::Key_End) {
            Cell to = c.cell;
            if (key == Qt::Key_Left) --to.column; else if (key == Qt::Key_Right) ++to.column; else if (key == Qt::Key_Up) --to.row; else ++to.row;
            if (to.row >= 0 && to.row < rows() && to.column >= 0 && to.column < columns()) c = {to, 0, doc(to)->characterCount() - 1};
            continue;
        }
        QTextCursor t(doc(c.cell));
        t.setPosition(c.anchor);
        t.setPosition(c.head, QTextCursor::KeepAnchor);
        using M = QTextCursor;
        const M::MoveOperation move = key == Qt::Key_Left ? (ctrl ? M::PreviousWord : M::Left) : key == Qt::Key_Right ? (ctrl ? M::NextWord : M::Right)
            : key == Qt::Key_Up ? M::Up : key == Qt::Key_Down ? M::Down : key == Qt::Key_Home ? (ctrl ? M::Start : M::StartOfLine) : (ctrl ? M::End : M::EndOfLine);
        if (t.movePosition(move, extend ? M::KeepAnchor : M::MoveAnchor)) { c.anchor = t.anchor(); c.head = t.position(); continue; }
        if (extend || key == Qt::Key_Home || key == Qt::Key_End) { if (!extend) c.anchor = c.head; continue; }
        // From the edge of a cell's text on into the next, as one cursor does, but never out of the table.
        const bool back = key == Qt::Key_Left || key == Qt::Key_Up, sideways = key == Qt::Key_Left || key == Qt::Key_Right;
        const int index = c.cell.row * columns() + c.cell.column + (back ? -1 : 1) * (sideways ? 1 : columns());
        c.anchor = c.head;
        if (index < 0 || index >= rows() * columns()) continue;
        const Cell to{index / columns(), index % columns()};
        const int end = doc(to)->characterCount() - 1;
        c = {to, back ? end : 0, back ? end : 0};
    }
    m_note->core().break_run();
    setCursors(all);
}

// The keys while there are several cursors: all of them, so none reaches just the main one's text.
bool TableView::keyAtAll(QKeyEvent* e) {
    using K = stickler::InputKind;
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const bool ctrl = mods & Qt::ControlModifier, alt = mods & Qt::AltModifier, shift = mods & Qt::ShiftModifier;
    const auto input = [this](K kind, const QString& text = {}) { inputAtAll(NoteEdit::input(kind, text)); return true; };
    const auto copy = [this] {
        const auto at = spans(cursors());
        if (std::none_of(at.begin(), at.end(), [](const auto& c) { return c.length > 0; })) return false;
        const auto many = m_note->core().cell_cursors(uint32_t(m_at), {at.data(), at.size()});
        const auto copied = m_note->core().copy_at_cells(*many, {at.data(), at.size()});
        auto* data = new QMimeData;
        data->setData(NoteEdit::FragmentType, QByteArray(copied.note.data(), qsizetype(copied.note.size())));
        data->setText(qstr(copied.plain));
        QApplication::clipboard()->setMimeData(data);
        return true;
    };
    if (e == QKeySequence::Undo || e == QKeySequence::Redo) return false;
    if (e == QKeySequence::Copy) { copy(); return true; }
    if (e == QKeySequence::Cut) { if (copy()) input(K::DeleteSelection); return true; }
    if (e == QKeySequence::Paste) {
        const QMimeData* data = QApplication::clipboard()->mimeData();
        if (!data) return true;
        if (!data->hasFormat(NoteEdit::FragmentType)) return input(K::Paste, data->text());
        stickler::Input note = NoteEdit::input(K::PasteNote);
        note.json = rstr(QString::fromUtf8(data->data(NoteEdit::FragmentType)));
        inputAtAll(note);
        return true;
    }
    const auto next = [&](int key) { QKeyEvent arrow(QEvent::KeyPress, key, Qt::ControlModifier); moveAll(&arrow); return true; };
    switch (e->key()) {
    case Qt::Key_Escape: m_more.clear(); m_editor->showCursors({m_editor->textCursor()}); update(); return true;
    case Qt::Key_Tab: return next(shift ? Qt::Key_Left : Qt::Key_Right);
    case Qt::Key_Backtab: return next(Qt::Key_Left);
    case Qt::Key_Return:
    case Qt::Key_Enter:
        if (mods == Qt::ShiftModifier) return input(K::LineBreak);
        if (mods == Qt::ControlModifier) return input(K::ToggleChecked);
        if (mods == Qt::NoModifier) return next(Qt::Key_Down);
        break;
    case Qt::Key_Backspace: if (!alt) return input(ctrl ? K::DeleteWordBackward : K::Backspace); break;
    case Qt::Key_Delete: if (!alt && !shift) return input(ctrl ? K::DeleteWordForward : K::Delete); break;
    case Qt::Key_Left: case Qt::Key_Right: case Qt::Key_Up: case Qt::Key_Down: case Qt::Key_Home: case Qt::Key_End:
        if (!alt) { moveAll(e); return true; }
        break;
    case Qt::Key_Control: case Qt::Key_Shift: case Qt::Key_Alt: case Qt::Key_Meta: return true;
    default: break;
    }
    if (const auto f = NoteEdit::formatFor(e)) return input(f->first, f->second);
    if (!e->text().isEmpty() && e->text().at(0).isPrint() && (!ctrl || alt)) return input(K::Type, e->text());
    // Anything else makes no sense at several: back to one.
    m_more.clear();
    m_editor->showCursors({m_editor->textCursor()});
    update();
    return false;
}

int TableView::positionAt(Cell cell, const QPointF& point) const {
    const QPointF p = point - innerRect(cell.row, cell.column).topLeft();
    return std::clamp(doc(cell)->documentLayout()->hitTest(p, Qt::FuzzyHit), 0, doc(cell)->characterCount() - 1);
}

bool TableView::addCursor(QMouseEvent* e, const QPointF& point) {
    if (e->type() == QEvent::MouseMove) {
        if (!m_adding) return false;
        const int head = positionAt(m_adding->cell, point);
        m_addDragged = m_addDragged || (point - m_pressedAt).manhattanLength() >= QApplication::startDragDistance();
        if (m_addDragged) setCursors(QVector<Cursor>{{m_adding->cell, m_adding->anchor, head}} + m_before);
        return true;
    }
    if (e->type() == QEvent::MouseButtonRelease) {
        if (!m_adding) return false;
        // A click on a caret that was already there, when there are others, takes it away.
        const auto same = [&](const Cursor& c) { return c.cell == m_adding->cell && c.anchor == c.head && c.head == m_adding->head; };
        if (!m_addDragged && m_before.size() > 1 && std::any_of(m_before.begin(), m_before.end(), same)) {
            if (same(m_before.first())) m_before.prepend(m_before.takeLast());
            m_before.removeIf(same);
            setCursors(m_before);
        }
        m_adding.reset();
        m_before.clear();
        return true;
    }
    const Hit h = hit(point);
    if (h.kind != Hit::InCell || !m_cells[size_t(h.cell.row * columns() + h.cell.column)].image.isEmpty()) return false;
    if (m_selecting) { m_selecting = false; m_more.clear(); }
    const int at = positionAt(h.cell, point);
    m_before = cursors();
    if (e->type() == QEvent::MouseButtonDblClick) {
        // The word, in place of what the first click added.
        QTextCursor word(doc(h.cell));
        word.setPosition(at);
        word.select(QTextCursor::WordUnderCursor);
        if (!m_before.isEmpty() && m_before.first().cell == h.cell) m_before.removeFirst();
        setCursors(QVector<Cursor>{{h.cell, word.anchor(), word.position()}} + m_before);
        return true;
    }
    const bool isNew = std::none_of(m_before.begin(), m_before.end(), [&](const Cursor& c) { return c.cell == h.cell; });
    // A click in a selection puts a caret there in its place.
    m_before.removeIf([&](const Cursor& c) { return c.cell == h.cell && c.anchor != c.head && at >= std::min(c.anchor, c.head) && at <= std::max(c.anchor, c.head); });
    m_adding = Cursor{h.cell, at, at};
    m_pressedAt = point;
    m_addDragged = false;
    // In a cell without one, all its text, as a click into it selects.
    setCursors(QVector<Cursor>{isNew ? Cursor{h.cell, 0, doc(h.cell)->characterCount() - 1} : *m_adding} + m_before);
    return true;
}

void TableView::drawCursors(QPainter& p, int row, int column, const QPointF& origin) {
    for (const Cursor& c : m_more) {
        if (!(c.cell == Cell{row, column})) continue;
        const QTextBlock block = doc(c.cell)->begin();
        const QPointF top = origin + doc(c.cell)->documentLayout()->blockBoundingRect(block).topLeft();
        const auto x = [&](const QTextLine& line, int position) { return top.x() + line.cursorToX(position); };
        const int from = std::min(c.anchor, c.head), to = std::max(c.anchor, c.head);
        for (int k = 0; k < block.layout()->lineCount(); ++k) {
            const QTextLine line = block.layout()->lineAt(k);
            const int start = line.textStart(), end = start + line.textLength();
            const bool last = k + 1 == block.layout()->lineCount();
            if (from == to) {
                if (from < start || from > end || (from == end && !last)) continue;
                p.fillRect(QRectF(x(line, from), top.y() + line.y(), 1.5, line.height()), palette().color(QPalette::Text));
            } else if (to > start && from < end) {
                const qreal a = x(line, std::max(from, start)), b = x(line, std::min(to, end));
                p.fillRect(QRectF(a, top.y() + line.y(), b - a, line.height()), palette().color(QPalette::Highlight).lighter(150));
            }
        }
    }
}

// MARK: Selecting cells

TableView::Range TableView::selection() const {
    return {std::min(m_anchor.row, m_head.row), std::min(m_anchor.column, m_head.column), std::max(m_anchor.row, m_head.row), std::max(m_anchor.column, m_head.column)};
}

void TableView::selectCells(Cell anchor, Cell head) {
    m_note->tableActivated(this);
    const auto clamped = [&](Cell c) { return Cell{std::clamp(c.row, 0, rows() - 1), std::clamp(c.column, 0, columns() - 1)}; };
    m_anchor = clamped(anchor);
    m_head = clamped(head);
    m_more.clear();
    m_selecting = true;
    m_active.reset();
    setFocus();
    if (m_editor) { m_editor->hide(); m_editor->deleteLater(); m_editor = nullptr; }
    m_clip->hide();
    m_note->core().break_run();
    reveal(m_head);
    update();
}

void TableView::extend(Direction to) {
    Cell head = m_head;
    if (to == Left) --head.column; else if (to == Right) ++head.column; else if (to == Up) --head.row; else ++head.row;
    if (head.row < 0 || head.row >= rows() || head.column < 0 || head.column >= columns()) return QApplication::beep();
    selectCells(m_anchor, head);
}

void TableView::removeLines() {
    const Range s = selection();
    const bool wholeRows = s.left == 0 && s.right == columns() - 1, wholeColumns = s.top == 0 && s.bottom == rows() - 1;
    if (wholeRows && wholeColumns) return m_note->deleteTable(this);
    if (wholeRows) { change(stickler::TableKind::RemoveRows, s.top, s.bottom); activate({s.top, 0}, Caret::End); }
    else if (wholeColumns) { change(stickler::TableKind::RemoveColumns, s.left, s.right); activate({0, s.left}, Caret::End); }
    else clearCells(s);
}

void TableView::copyCells() {
    const Range s = selection();
    const auto copied = m_note->core().copy_cells(uint32_t(m_at), {uint32_t(s.top), uint32_t(s.left), uint32_t(s.bottom), uint32_t(s.right)});
    auto* data = new QMimeData;
    data->setData(NoteEdit::FragmentType, QByteArray(copied.note.data(), qsizetype(copied.note.size())));
    data->setText(qstr(copied.plain));
    QApplication::clipboard()->setMimeData(data);
}

// Puts what's more than one cell's worth in from `cell` on. False for the rest, which goes into that cell.
bool TableView::pasteCells(const QMimeData* data, Cell cell) {
    const QString note = QString::fromUtf8(data->data(NoteEdit::FragmentType));
    const auto found = m_note->core().clipboard_cells(rstr(note), rstr(data->text()));
    if (found.empty()) return false;
    const auto size = m_note->core().paste_cells(uint32_t(m_at), uint32_t(cell.row), uint32_t(cell.column), found, m_note->spans());
    m_note->applyTable(size.edit);
    selectCells(cell, {cell.row + int(size.rows) - 1, cell.column + int(size.columns) - 1});
    return true;
}

void TableView::keyPressEvent(QKeyEvent* e) {
    if (!m_selecting) return QWidget::keyPressEvent(e);
    const auto mods = e->modifiers() & ~Qt::KeypadModifier;
    const Range s = selection();
    if (e == QKeySequence::Undo) return m_note->undo();
    if (e == QKeySequence::Redo) return m_note->redo();
    if (e == QKeySequence::Copy) return copyCells();
    if (e == QKeySequence::Cut) { copyCells(); return clearCells(s); }
    if (e == QKeySequence::SelectAll) return selectCells({0, 0}, {rows() - 1, columns() - 1});
    if (e == QKeySequence::Paste) {
        const QMimeData* data = QApplication::clipboard()->mimeData();
        if (!data || pasteCells(data, {s.top, s.left})) return;
        activate({s.top, s.left});
        m_editor->paste();
        return;
    }
    static const QHash<int, Direction> arrows{{Qt::Key_Left, Left}, {Qt::Key_Right, Right}, {Qt::Key_Up, Up}, {Qt::Key_Down, Down}};
    if (arrows.contains(e->key())) {
        const Direction to = arrows[e->key()];
        if (mods == Qt::ShiftModifier) return extend(to);
        // On its own it goes to the cell beside the selection's end.
        Cell c = m_head;
        if (to == Left) --c.column; else if (to == Right) ++c.column; else if (to == Up) --c.row; else ++c.row;
        return activate(c);
    }
    switch (e->key()) {
    case Qt::Key_Delete:
        if (mods == (Qt::ControlModifier | Qt::ShiftModifier)) return removeLines();
        [[fallthrough]];
    case Qt::Key_Backspace: return clearCells(s);
    case Qt::Key_Escape: return m_note->selectTable(this);
    case Qt::Key_Tab:
    case Qt::Key_Return:
    case Qt::Key_Enter:
        if (mods == Qt::ControlModifier) return format(stickler::InputKind::ToggleChecked, {}, s);
        return activate({s.top, s.left});
    default: break;
    }
    if (const auto f = NoteEdit::formatFor(e)) return format(f->first, f->second, s);
    // Typing replaces the first cell's text.
    if (!e->text().isEmpty() && e->text().at(0).isPrint() && (!(mods & Qt::ControlModifier) || (mods & Qt::AltModifier))) {
        activate({s.top, s.left});
        QApplication::sendEvent(m_editor, e);
        return;
    }
    QWidget::keyPressEvent(e);
}

// MARK: Mouse

void TableView::mousePressEvent(QMouseEvent* e) {
    if (e->button() != Qt::LeftButton) return;
    if ((e->modifiers() & Qt::AltModifier) && addCursor(e, e->position())) return;
    m_pressed = hit(e->position());
    m_pressedAt = e->position();
    m_dragged = false;
    m_dropAt = -1;
    m_newSize = -1;
    if (m_pressed.kind != Hit::InCell) return;
    const Cell cell = m_pressed.cell;
    const Drawn& drawn = m_cells[size_t(cell.row * columns() + cell.column)];
    const QRectF inner = innerRect(cell.row, cell.column);
    // A checkbox ticks, wherever the cursor is.
    if (notetext::styleName(drawn.style) == "checklist" && QRectF(inner.left(), inner.top(), notetext::MarkerWidth - 2, drawn.doc->begin().layout()->lineAt(0).height()).contains(e->position())) {
        m_pressed = {};
        format(stickler::InputKind::ToggleChecked, {}, {cell.row, cell.column, cell.row, cell.column});
        return;
    }
    if (e->modifiers() & Qt::ShiftModifier) {
        const Cell from = m_selecting ? m_anchor : m_active.value_or(cell);
        m_pressed = {};
        selectCells(from, cell);
    }
}

void TableView::mouseMoveEvent(QMouseEvent* e) {
    if (m_adding) { addCursor(e, e->position()); return; }
    if (!(e->buttons() & Qt::LeftButton)) {
        const Hit::Kind kind = hit(e->position()).kind;
        setCursor(kind == Hit::ColumnEdge ? Qt::SplitHCursor : kind == Hit::RowEdge ? Qt::SplitVCursor : kind == Hit::InCell ? Qt::IBeamCursor : Qt::ArrowCursor);
        return;
    }
    if (m_pressed.kind == Hit::None) return;
    if (!m_dragged && (e->position() - m_pressedAt).manhattanLength() < QApplication::startDragDistance()) return;
    m_dragged = true;
    const QRectF cell = cellRect(m_pressed.cell.row, m_pressed.cell.column);
    const auto nearest = [&](bool column) {
        const int k = lineAt(column, e->position());
        const qreal p = column ? e->position().x() : e->position().y();
        return k >= 0 ? k : p < (column ? GridLeft : GridTop) ? 0 : (column ? columns() : rows()) - 1;
    };
    switch (m_pressed.kind) {
    case Hit::InCell: selectCells(m_pressed.cell, {nearest(false), nearest(true)}); break;
    case Hit::Column: m_dropAt = nearest(true); break;
    case Hit::Row: m_dropAt = nearest(false); break;
    case Hit::ColumnEdge: m_newSize = std::clamp(e->position().x() - cell.left(), m_minWidth, qreal(MaxSize)); break;
    case Hit::RowEdge: m_newSize = std::clamp(e->position().y() - cell.top(), QFontMetricsF(m_note->noteFont()).height() + 2 * m_padY, qreal(MaxSize)); break;
    default: break;
    }
    update();
}

void TableView::mouseReleaseEvent(QMouseEvent* e) {
    if (e->button() != Qt::LeftButton) return;
    if (m_adding) { addCursor(e, e->position()); return; }
    const Hit was = m_pressed;
    const int to = m_dropAt;
    const qreal size = m_newSize;
    const bool dragged = m_dragged, extends = e->modifiers() & Qt::ShiftModifier;
    m_pressed = {};
    m_dragged = false;
    m_dropAt = -1;
    m_newSize = -1;
    using K = stickler::TableKind;
    const int c = was.cell.column, r = was.cell.row;
    switch (was.kind) {
    case Hit::InCell: if (!dragged) { m_more.clear(); activate(was.cell); } break;
    case Hit::Column:
        if (!dragged) selectCells({0, extends && m_selecting ? m_anchor.column : c}, {rows() - 1, c});
        else if (to >= 0 && to != c) { change(K::MoveColumn, c, to); selectCells({0, to}, {rows() - 1, to}); }
        break;
    case Hit::Row:
        if (!dragged) selectCells({extends && m_selecting ? m_anchor.row : r, 0}, {r, columns() - 1});
        else if (to >= 0 && to != r) { change(K::MoveRow, r, to); selectCells({to, 0}, {to, columns() - 1}); }
        break;
    case Hit::ColumnEdge: if (size >= 0) change(K::SetWidths, c, c, size); break;
    case Hit::RowEdge: if (size >= 0) change(K::SetHeights, r, r, size); break;
    default: break;
    }
    update();
}

void TableView::mouseDoubleClickEvent(QMouseEvent* e) {
    if ((e->modifiers() & Qt::AltModifier) && addCursor(e, e->position())) return;
    const Hit h = hit(e->position());
    if (h.kind == Hit::ColumnEdge) change(stickler::TableKind::SetWidths, h.cell.column, h.cell.column);
    else if (h.kind == Hit::RowEdge) change(stickler::TableKind::SetHeights, h.cell.row, h.cell.row);
    else mousePressEvent(e);
}

void TableView::wheelEvent(QWheelEvent* e) {
    const QPoint by = e->pixelDelta().isNull() ? e->angleDelta() / 2 : e->pixelDelta();
    const qreal x = by.x() != 0 ? by.x() : (e->modifiers() & Qt::ShiftModifier) ? by.y() : 0;
    if (x == 0) { e->ignore(); return; }
    setScroll(m_scroll - x);
    layOutEditor();
    update();
}

void TableView::contextMenuEvent(QContextMenuEvent* e) {
    const Hit h = hit(e->pos());
    if (h.kind == Hit::None) return;
    if (h.kind == Hit::InCell && !m_selecting && m_active != h.cell) activate(h.cell);
    QMenu menu(this);
    fillMenu(menu, h);
    menu.exec(e->globalPos());
}

void TableView::fillMenu(QMenu& menu, const Hit& h) {
    using K = stickler::TableKind;
    const int c = h.cell.column, r = h.cell.row;
    const bool ofColumn = h.kind == Hit::Column || h.kind == Hit::ColumnEdge, ofRow = h.kind == Hit::Row || h.kind == Hit::RowEdge;
    // Every row or column selected whole, when this is one of them.
    const Range s = m_selecting ? selection() : Range{r, c, r, c};
    const bool columnsToo = m_selecting && s.top == 0 && s.bottom == rows() - 1 && c >= s.left && c <= s.right;
    const bool rowsToo = m_selecting && s.left == 0 && s.right == columns() - 1 && r >= s.top && r <= s.bottom;
    const int c0 = columnsToo ? s.left : c, c1 = columnsToo ? s.right : c, r0 = rowsToo ? s.top : r, r1 = rowsToo ? s.bottom : r;
    const auto size = [this](const QString& title, K kind, int first, int last, double now, int least) {
        bool ok = false;
        const int value = QInputDialog::getInt(this, title, tr("Size:"), qRound(now), least, MaxSize, Step, &ok);
        if (ok) change(kind, first, last, value);
    };
    if (!ofColumn) {
        menu.addAction(tr("Insert Row Above"), this, [this, r] { insertLine(false, r); });
        menu.addAction(tr("Insert Row Below"), this, [this, r] { insertLine(false, r + 1); });
        menu.addAction(r1 > r0 ? tr("Delete Rows") : tr("Delete Row"), this, [this, r0, r1] { deactivate(); change(K::RemoveRows, r0, r1); })->setEnabled(rows() > 1);
        menu.addSeparator();
    }
    if (!ofRow) {
        menu.addAction(tr("Insert Column Left"), this, [this, c] { insertLine(true, c); });
        menu.addAction(tr("Insert Column Right"), this, [this, c] { insertLine(true, c + 1); });
        menu.addAction(c1 > c0 ? tr("Delete Columns") : tr("Delete Column"), this, [this, c0, c1] { deactivate(); change(K::RemoveColumns, c0, c1); })->setEnabled(columns() > 1);
        menu.addSeparator();
    }
    if (ofColumn) {
        QAction* freeze = menu.addAction(tr("Freeze Up to This Column"), this, [this, c] { change(K::FreezeColumns, int(m_info.frozen_columns) == c + 1 ? 0 : c + 1); });
        freeze->setCheckable(true);
        freeze->setChecked(int(m_info.frozen_columns) == c + 1);
        freeze->setEnabled(c < 3);
        menu.addAction(tr("Maximum Width…"), this, [=, this] { size(tr("Maximum Width"), K::SetWidths, c0, c1, m_info.widths[size_t(c)] >= 0 ? m_info.widths[size_t(c)] : m_maxWidth, qRound(m_minWidth)); });
        menu.addAction(tr("Reset Maximum Width"), this, [=, this] { change(K::SetWidths, c0, c1); })->setEnabled(m_info.widths[size_t(c)] >= 0);
        menu.addSeparator();
    }
    if (ofRow) {
        QAction* freeze = menu.addAction(tr("Freeze Up to This Row"), this, [this, r] { change(K::FreezeRows, int(m_info.frozen_rows) == r + 1 ? 0 : r + 1); });
        freeze->setCheckable(true);
        freeze->setChecked(int(m_info.frozen_rows) == r + 1);
        freeze->setEnabled(r < 3);
        menu.addAction(tr("Maximum Height…"), this, [=, this] { size(tr("Maximum Height"), K::SetHeights, r0, r1, m_y[r + 1] - m_y[r], 10); });
        menu.addAction(tr("Reset Maximum Height"), this, [=, this] { change(K::SetHeights, r0, r1); })->setEnabled(m_info.heights[size_t(r)] >= 0);
        menu.addSeparator();
    }
    menu.addAction(tr("Delete Table"), this, [this] { m_note->deleteTable(this); });
}
