// Checks of the Qt editor's adapter (specs/initiatives/edit-api.md, "Testing"): that keys and input methods reach the
// core, and that the document shows exactly what the core holds. The rules themselves are the core's tests.
#include <QtTest>
#include <QClipboard>
#include <QInputMethodEvent>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include "NoteEdit.h"

static QString note(const QString& text, const QString& extra = {}) {
    return QString(R"({"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","formatVersion":2,"text":"%1"%2})").arg(text, extra);
}

class EditorChecks : public QObject {
    Q_OBJECT

    // The view and the core agree, character for character.
    static void agree(NoteEdit& e) { QCOMPARE(e.documentText(), qstr(e.core().text())); }

private slots:
    void typingGoesThroughTheCore() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "- milk");
        QTest::keyClick(&e, Qt::Key_Return);
        QTest::keyClicks(&e, "eggs");
        QCOMPARE(e.documentText(), QString("milk\neggs"));
        agree(e);
        QVERIFY(e.lineStyle(0).contains("bullet"));
        QVERIFY(e.lineStyle(6).contains("bullet"));
        QCOMPARE(e.textCursor().position(), 9);
    }

    void undoAndRedoAreTheCores() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "# Title");
        QVERIFY(e.lineStyle(0).contains("heading"));
        // The typing after the trigger first, then the trigger, giving back what was typed.
        QTest::keyClick(&e, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString());
        QVERIFY(e.lineStyle(0).contains("heading"));
        QTest::keyClick(&e, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("# "));
        QVERIFY(e.lineStyle(0).isEmpty());
        agree(e);
        while (e.core().can_undo()) e.undo();
        QCOMPARE(e.documentText(), QString());
        QTest::keyClick(&e, Qt::Key_Y, Qt::ControlModifier);
        agree(e);
    }

    void pairsCloseAndStepOver() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "f(x)");
        QCOMPARE(e.documentText(), QString("f(x)"));
        QCOMPARE(e.textCursor().position(), 4);
        agree(e);
    }

    void returnTabAndLineBreaks() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "- a");
        QTest::keyClick(&e, Qt::Key_Return);
        QTest::keyClick(&e, Qt::Key_Tab);
        QTest::keyClicks(&e, "b");
        QTest::keyClick(&e, Qt::Key_Return, Qt::ShiftModifier);
        QTest::keyClicks(&e, "c");
        QCOMPARE(e.documentText(), QString("a\n\tb") + QChar(0x2028) + "c");
        agree(e);
        QTest::keyClick(&e, Qt::Key_Up, Qt::AltModifier);
        QCOMPARE(e.documentText(), QString("\tb") + QChar(0x2028) + "c\na");
        agree(e);
    }

    void inputMethodsComposeInTheView() {
        NoteEdit e(note("ab"));
        e.show();
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(1); return c; }());
        QInputMethodEvent composing("e", {});
        QApplication::sendEvent(&e, &composing);
        QCOMPARE(e.documentText(), QString("ab"));
        QCOMPARE(qstr(e.core().text()), QString("ab"));
        QInputMethodEvent done;
        done.setCommitString(QString::fromUtf8("é"));
        QApplication::sendEvent(&e, &done);
        QCOMPARE(e.documentText(), QString::fromUtf8("aéb"));
        agree(e);
        QCOMPARE(e.textCursor().position(), 2);
    }

    void formattingComesFromTheNote() {
        NoteEdit e(note("bold text", R"(,"bold":[[0,4]])"));
        e.show();
        QVERIFY(e.hasKind(0, "bold"));
        QVERIFY(!e.hasKind(5, "bold"));
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(2); return c; }());
        QTest::keyClicks(&e, "x");
        QVERIFY(e.hasKind(2, "bold"));
        QCOMPARE(QJsonDocument::fromJson(e.file().toUtf8()).object()["bold"].toArray()[0].toArray()[1].toInt(), 5);
    }

    void changesFromElsewhereAreTakenBack() {
        NoteEdit e(note("keep"));
        e.show();
        QTextCursor(e.document()).insertText("stray ");
        QTRY_COMPARE(e.documentText(), QString("keep"));
    }

    void pastingIsTyping() {
        NoteEdit e(note(""));
        e.show();
        QApplication::clipboard()->setText("one\r\ntwo");
        QTest::keyClick(&e, Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("one\ntwo"));
        agree(e);
    }
};

QTEST_MAIN(EditorChecks)
#include "EditorChecks.moc"
