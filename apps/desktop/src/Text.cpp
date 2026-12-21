#include "Text.h"

#include <QJsonDocument>
#include <QPainter>
#include <QTextCursor>
#include <algorithm>
#include <vector>
#include "Objects.h"

namespace notetext {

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

QJsonObject styleOf(const QTextBlock& block) { return styleObject(block.blockFormat().property(StyleProperty).toString()); }

static void styleLine(QTextDocument* doc, QTextBlock block, const stickler::Line& line, const Look& look) {
    const QString json = qstr(line.style);
    const QJsonObject style = styleObject(json);
    const int level = headingLevel(style);
    const bool checked = styleName(style) == "checklist" && style.value("checked").toBool();
    QTextBlockFormat bf = block.blockFormat();
    bf.setProperty(StyleProperty, json);
    bf.setProperty(AnchorProperty, qstr(line.anchor));
    bf.setProperty(FoldedProperty, line.folded);
    bf.setLeftMargin(hasMarker(styleName(style)) ? MarkerWidth : 0);
    bf.setTopMargin(level > 0 && !look.cell ? 6 : 0);
    QTextCursor c(block);
    c.setBlockFormat(bf);
    c.setBlockCharFormat(charFormat(look.font, level, {}));
    // Its characters take the line's size, keeping their own formatting.
    std::vector<std::pair<int, int>> runs;
    std::vector<QTextCharFormat> old;
    for (auto it = block.begin(); !it.atEnd(); ++it) {
        const QTextFragment f = it.fragment();
        runs.emplace_back(f.position(), f.length());
        old.push_back(f.charFormat());
    }
    for (size_t k = 0; k < runs.size(); ++k) {
        QTextCursor r(doc);
        r.setPosition(runs[k].first);
        r.setPosition(runs[k].first + runs[k].second, QTextCursor::KeepAnchor);
        QTextCharFormat f = charFormat(look.font, level, old[k].property(KindsProperty).toStringList());
        if (checked) f.setForeground(look.faded);
        // An object keeps what it is.
        if (old[k].objectType() == objects::ObjectType) {
            f.setObjectType(objects::ObjectType);
            f.setProperty(objects::ListProperty, old[k].property(objects::ListProperty));
            f.setProperty(objects::JsonProperty, old[k].property(objects::JsonProperty));
        }
        r.setCharFormat(f);
    }
}

void apply(QTextDocument* doc, const stickler::Change& change, const Look& look) {
    const int at = int(change.location);
    QTextCursor c(doc);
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
        c.insertText(text.mid(start, end - start), charFormat(look.font, 0, kinds[size_t(start)]));
        start = end;
    }
    // Each object's JSON on its character, which the renderer draws from.
    for (const auto& object : change.objects) {
        QTextCursor o(doc);
        o.setPosition(at + int(object.location));
        o.setPosition(at + int(object.location) + 1, QTextCursor::KeepAnchor);
        QTextCharFormat f;
        f.setObjectType(objects::ObjectType);
        f.setProperty(objects::ListProperty, qstr(object.list));
        f.setProperty(objects::JsonProperty, qstr(object.json));
        o.mergeCharFormat(f);
    }
    QTextBlock block = doc->findBlock(at);
    const int first = block.position();
    for (const auto& line : change.lines) {
        if (!block.isValid()) break;
        styleLine(doc, block, line, look);
        block = block.next();
    }
    // Lay the lines out again with their formats: an emptied line otherwise keeps a caret sized for no font.
    const int end = block.isValid() ? block.position() : doc->characterCount();
    doc->markContentsDirty(first, end - first);
}

void drawMarker(QPainter& p, const QJsonObject& style, const QRectF& box, qreal bottom, const QColor& ink, const QColor& faint) {
    const QString name = styleName(style);
    p.setPen(QPen(ink, 1.3));
    if (name == "bullet") {
        p.setBrush(ink);
        p.drawEllipse(box.center(), 2.6, 2.6);
    } else if (name == "checklist") {
        const bool checked = style.value("checked").toBool();
        if (checked) p.setPen(QPen(faint, 1.3));
        p.setBrush(checked ? QBrush(faint) : QBrush(Qt::NoBrush));
        p.drawEllipse(box.center(), 6.5, 6.5);
    } else if (name == "quote") {
        p.fillRect(QRectF(box.center().x() - 1.5, box.top(), 3, bottom - box.top()), faint);
    }
}

} // namespace notetext
