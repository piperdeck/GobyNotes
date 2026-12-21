// The note's text in a QTextDocument, as the core gives it: what the editor and a table's cells (which are drawn without
// an editor) share.
#pragma once

#include <QFont>
#include <QColor>
#include <QJsonObject>
#include <QTextBlock>
#include <QTextDocument>
#include "Bridge.h"

class QPainter;

namespace notetext {

// What's kept beside the text, for drawing and for checks: each character's formatting kinds, and each line's data as
// the core gave it.
constexpr int KindsProperty = QTextFormat::UserProperty + 1;
constexpr int StyleProperty = QTextFormat::UserProperty + 2;
constexpr int AnchorProperty = QTextFormat::UserProperty + 3;
constexpr int FoldedProperty = QTextFormat::UserProperty + 4;

constexpr QChar ParagraphSeparator(0x2029);
// The room before a line's text for its marker.
constexpr int MarkerWidth = 26;

struct Look {
    QFont font;
    // Checked items' text.
    QColor faded;
    // In a table's cell.
    bool cell = false;
};

QJsonObject styleObject(const QString& json);
QJsonObject styleOf(const QTextBlock& block);
QString styleName(const QJsonObject& style);
bool hasMarker(const QString& name);

// Makes one of the core's changes to `doc`.
void apply(QTextDocument* doc, const stickler::Change& change, const Look& look);

// Draws a bullet, checklist circle or quote bar in `box` (just before the line's text); a quote's bar runs to `bottom`.
void drawMarker(QPainter& p, const QJsonObject& style, const QRectF& box, qreal bottom, const QColor& ink, const QColor& faint);

} // namespace notetext
