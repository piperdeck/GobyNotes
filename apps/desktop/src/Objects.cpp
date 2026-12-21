#include "Objects.h"

#include <QApplication>
#include <QDateTime>
#include <QFontMetricsF>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocale>
#include <QPainter>
#include <QPalette>
#include <QTextCharFormat>

using namespace objects;

namespace {
QJsonObject json(const QTextFormat& f) { return QJsonDocument::fromJson(f.property(JsonProperty).toString().toUtf8()).object(); }
// A Done header or a copy: text drawn faded, not a chip.
bool isFaded(const QString& list) { return list == "checklist"; }
bool isRule(const QString& list, const QJsonObject& j) { return list == "widgets" && j.value("kind").toString() == "hr"; }
}

ObjectRenderer::ObjectRenderer(std::function<QString(int)> widgetText, std::function<qreal()> lineWidth, QObject* parent)
    : QObject(parent), m_widgetText(std::move(widgetText)), m_lineWidth(std::move(lineWidth)) {}

QString ObjectRenderer::label(int position, const QString& list, const QJsonObject& j) const {
    if (list == "tags") return "#" + j.value("name").toString();
    if (list == "stamps") {
        const QDateTime date = QDateTime::fromString(j.value("date").toString(), Qt::ISODate).toLocalTime();
        return j.value("kind").toString() == "today" ? QLocale().toString(date.date(), QLocale::ShortFormat)
                                                     : QLocale().toString(date, QLocale::ShortFormat);
    }
    if (list == "links") {
        const QString title = j.value("title").toString();
        return title.isEmpty() ? j.value("url").toString() : title;
    }
    if (list == "widgets") return m_widgetText(position);
    if (list == "tables") {
        const QJsonArray rows = j.value("cells").toArray();
        return QString("Table %1×%2").arg(rows.isEmpty() ? 0 : rows.first().toArray().size()).arg(rows.size());
    }
    if (list == "images") return "Image: " + j.value("file").toString();
    if (list == "checklist") return j.value("kind").toString() == "done" ? m_widgetText(position) : j.value("text").toString();
    return "?";
}

QSizeF ObjectRenderer::intrinsicSize(QTextDocument*, int position, const QTextFormat& format) {
    const QTextCharFormat f = format.toCharFormat();
    const QFontMetricsF fm(f.font());
    const QString list = f.property(ListProperty).toString();
    const QJsonObject j = json(f);
    if (isRule(list, j)) return QSizeF(std::max(40.0, m_lineWidth()), fm.height());
    // shortcut: a copy's text is one line, cut short where it doesn't fit; wrap it when long items need it.
    if (isFaded(list)) return QSizeF(std::min(fm.horizontalAdvance(label(position, list, j)) + 2, std::max(40.0, m_lineWidth() - 40)), fm.height());
    if (list == "tables" && tableSize) {
        // One wider than the note scrolls sideways in its view.
        const QSizeF size = tableSize(position);
        return QSizeF(std::min(size.width(), std::max(40.0, m_lineWidth())), size.height());
    }
    // shortcut: images are a chip with their file until they're drawn.
    return QSizeF(fm.horizontalAdvance(label(position, list, j)) + 14, fm.height());
}

void ObjectRenderer::drawObject(QPainter* p, const QRectF& rect, QTextDocument*, int position, const QTextFormat& format) {
    const QTextCharFormat f = format.toCharFormat();
    const QString list = f.property(ListProperty).toString();
    const QJsonObject j = json(f);
    const QColor ink = QApplication::palette().color(QPalette::Text);
    p->save();
    p->setRenderHint(QPainter::Antialiasing);
    if (isRule(list, j)) {
        p->setPen(QPen(QColor(ink.red(), ink.green(), ink.blue(), 70), 1));
        p->drawLine(QPointF(rect.left(), rect.center().y()), QPointF(rect.right(), rect.center().y()));
        p->restore();
        return;
    }
    if (isFaded(list)) {
        p->setPen(QApplication::palette().color(QPalette::PlaceholderText));
        p->setFont(f.font());
        p->drawText(rect, Qt::AlignVCenter | Qt::AlignLeft,
                    QFontMetricsF(f.font()).elidedText(label(position, list, j), Qt::ElideRight, rect.width()));
        p->restore();
        return;
    }
    if (list == "tables" && tableSize) { p->restore(); return; }
    QColor fill = QColor(0x7a, 0x86, 0x99, 40);
    if (list == "tags") fill = QColor(0x3d, 0x7d, 0xd8, 40);
    else if (list == "links") fill = QColor(0x2f, 0x9e, 0x8f, 40);
    else if (list == "widgets") fill = QColor(0xc9, 0x8a, 0x16, 45);
    const QRectF chip = rect.adjusted(1, 1, -1, -1);
    p->setPen(Qt::NoPen);
    p->setBrush(fill);
    p->drawRoundedRect(chip, chip.height() / 2.6, chip.height() / 2.6);
    p->setPen(ink);
    p->setFont(f.font());
    p->drawText(chip, Qt::AlignCenter, label(position, list, j));
    p->restore();
}
