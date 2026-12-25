// The objects in a note's text (tags, date stamps, link chips, widgets, tables, images, old Done sections' marks), each
// a U+FFFC drawn by `ObjectRenderer` from its JSON, which the editor keeps on the character's format.
#pragma once

#include <QJsonObject>
#include <QObject>
#include <QTextObjectInterface>
#include <functional>

namespace objects {
constexpr int ObjectType = QTextFormat::UserObject + 1;
// The object's list (`tags`, `stamps`, `links`, `widgets`, `tables`, `images`, `checklist`) and its JSON.
constexpr int ListProperty = QTextFormat::UserProperty + 10;
constexpr int JsonProperty = QTextFormat::UserProperty + 11;
}

class ObjectRenderer : public QObject, public QTextObjectInterface {
    Q_OBJECT
    Q_INTERFACES(QTextObjectInterface)
public:
    // `widgetText(position)`: what the widget at `position` shows; `lineWidth()`: how wide a rule is drawn.
    ObjectRenderer(std::function<QString(int)> widgetText, std::function<qreal()> lineWidth, QObject* parent);

    QSizeF intrinsicSize(QTextDocument* doc, int position, const QTextFormat& format) override;
    void drawObject(QPainter* painter, const QRectF& rect, QTextDocument* doc, int position, const QTextFormat& format) override;

    // How big the table at a position is drawn; its own view draws it.
    std::function<QSizeF(int)> tableSize;

    // What an object shows, as text: a tag's `#name`, a stamp's date, a link's title…
    QString label(int position, const QString& list, const QJsonObject& json) const;

private:
    std::function<QString(int)> m_widgetText;
    std::function<qreal()> m_lineWidth;
};
