// Checks of the Qt editor's adapter (specs/old/edit-api.md, "Testing"): that keys and input methods reach the
// core, and that the document shows exactly what the core holds. The rules themselves are the core's tests.
#include <QtTest>
#include <QClipboard>
#include <QInputMethodEvent>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTemporaryDir>
#include "NoteEdit.h"
#include "TableView.h"

static QString note(const QString& text, const QString& extra = {}) {
    return QString(R"({"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","formatVersion":2,"text":"%1"%2})").arg(text, extra);
}

class EditorChecks : public QObject {
    Q_OBJECT

    // The view and the core agree, character for character.
    static void agree(NoteEdit& e) { QCOMPARE(e.documentText(), qstr(e.core().text())); }

private slots:
    // Typing into the library's note writes it into the note's documents, with the table's cells too.
    void aLibrarysNoteKeepsWhatsTyped() {
        QTemporaryDir folder;
        QFile old(folder.filePath("6F9619FF-8B86-D011-B42D-00C04FC964FF.json"));
        QVERIFY(old.open(QIODevice::WriteOnly));
        old.write(note("one").toUtf8());
        old.close();
        {
            rust::Box<goby::Library> library = goby::open_library(rstr(folder.path()));
            NoteEdit e(*library, "6f9619ff-8b86-d011-b42d-00c04fc964ff");
            e.show();
            QTest::keyClick(&e, Qt::Key_End, Qt::ControlModifier);
            QTest::keyClicks(&e, " two");
            agree(e);
        }
        QVERIFY(QFile::exists(folder.filePath("json-backup/6F9619FF-8B86-D011-B42D-00C04FC964FF.json")));
        rust::Box<goby::Library> library = goby::open_library(rstr(folder.path()));
        const QJsonObject n = QJsonDocument::fromJson(qstr(library->note("6F9619FF-8B86-D011-B42D-00C04FC964FF")).toUtf8()).object();
        QCOMPARE(n["text"].toString(), QString("one two"));
    }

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

    void formattingKeys() {
        NoteEdit e(note("hello world"));
        e.show();
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(0); c.setPosition(5, QTextCursor::KeepAnchor); return c; }());
        QTest::keyClick(&e, Qt::Key_B, Qt::ControlModifier);
        QVERIFY(e.hasKind(0, "bold") && e.hasKind(4, "bold") && !e.hasKind(5, "bold"));
        QTest::keyClick(&e, Qt::Key_H, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(e.hasKind(2, "highlight-yellow"));
        QTest::keyClick(&e, Qt::Key_Backslash, Qt::ControlModifier);
        QVERIFY(!e.hasKind(2, "bold") && !e.hasKind(2, "highlight-yellow"));
        // With nothing selected, for what's typed next.
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(11); return c; }());
        QTest::keyClick(&e, Qt::Key_I, Qt::ControlModifier);
        QTest::keyClicks(&e, "!");
        QVERIFY(e.hasKind(11, "italic"));
        agree(e);
    }

    void textStylesAndChecking() {
        NoteEdit e(note("task"));
        e.show();
        QTest::keyClick(&e, Qt::Key_2, Qt::ControlModifier);
        QVERIFY(e.lineStyle(0).contains("\"level\":2"));
        QTest::keyClick(&e, Qt::Key_L, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(e.lineStyle(0).contains("bullet"));
        QTest::keyClick(&e, Qt::Key_N, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(e.lineStyle(0).isEmpty());
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(0); return c; }());
        QTest::keyClicks(&e, "-[");
        QVERIFY(e.lineStyle(0).contains("\"checked\":false"));
        QTest::keyClick(&e, Qt::Key_Return, Qt::ControlModifier);
        QVERIFY(e.lineStyle(0).contains("\"checked\":true"));
        agree(e);
    }

    void numberedItemsShowTheCoresLabels() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "1. one");
        QTest::keyClick(&e, Qt::Key_Return);
        QTest::keyClicks(&e, "two");
        QCOMPARE(e.numberLabel(0), QString("1."));
        QCOMPARE(e.numberLabel(4), QString("2."));
    }

    void deletingWords() {
        NoteEdit e(note("hello world"));
        e.show();
        e.setTextCursor([&] { QTextCursor c(e.document()); c.movePosition(QTextCursor::End); return c; }());
        QTest::keyClick(&e, Qt::Key_Backspace, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("hello "));
        agree(e);
    }

    void foldingHidesAndTheCaretSkipsIt() {
        NoteEdit e(note("A\\n\\ta1\\nB", R"(,"styles":[{"line":0,"style":"bullet"},{"line":1,"style":"bullet"},{"line":2,"style":"bullet"}])"));
        e.show();
        e.toggleFoldAt(0);
        QVERIFY(e.isShown(0) && !e.isShown(3) && e.isShown(6));
        QVERIFY(e.file().contains("\"collapsed\""));
        // → from the end of the folded line stops past its ⋯ (the end of what's hidden), then goes on to the next line.
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(1); return c; }());
        QTest::keyClick(&e, Qt::Key_Right);
        QCOMPARE(e.textCursor().position(), 5);
        QTest::keyClick(&e, Qt::Key_Right);
        QCOMPARE(e.textCursor().position(), 6);
        QTest::keyClick(&e, Qt::Key_Left);
        QCOMPARE(e.textCursor().position(), 5);
        QTest::keyClick(&e, Qt::Key_Left);
        QCOMPARE(e.textCursor().position(), 1);
        // Return at the folded line starts a line after what it hides, still folded.
        QTest::keyClick(&e, Qt::Key_Return);
        QCOMPARE(e.documentText(), QString("A\n\ta1\n\nB"));
        QVERIFY(!e.isShown(3));
        QCOMPARE(e.textCursor().position(), 6);
        agree(e);
        // Typing past the ⋯ unfolds it and goes on from the end of what it hid.
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(5); return c; }());
        QTest::keyClicks(&e, "!");
        QCOMPARE(e.documentText(), QString("A\n\ta1!\n\nB"));
        QVERIFY(e.isShown(3));
        agree(e);
    }

    void theCaretKeepsItsSizeAfterDeleting() {
        NoteEdit e(note(""));
        e.show();
        const int empty = e.cursorRect().height();
        QTest::keyClicks(&e, "a");
        const int typed = e.cursorRect().height();
        QTest::keyClick(&e, Qt::Key_Backspace);
        QCOMPARE(e.cursorRect().height(), typed);
        QCOMPARE(empty, typed);
    }

    void typedNamesMakeWidgetsAndStamps() {
        NoteEdit e(note("3\\n4\\n"));
        e.show();
        e.setTextCursor([&] { QTextCursor c(e.document()); c.movePosition(QTextCursor::End); return c; }());
        QTest::keyClicks(&e, ";su");
        QCOMPARE(e.listRows(), QStringList{";sum"});
        QTest::keyClicks(&e, "m ");
        QCOMPARE(e.objectLabel(4), QString("Sum  7"));
        QVERIFY(e.listRows().isEmpty());
        agree(e);
        QTest::keyClicks(&e, "Due ;today ");
        QVERIFY(!e.objectLabel(10).isEmpty());
        agree(e);
    }

    void tagsAreChosenFromTheList() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "a #pl");
        QCOMPARE(e.listRows(), QStringList{QString::fromUtf8("Create \u201Cpl\u201D")});
        QTest::keyClick(&e, Qt::Key_Return);
        QCOMPARE(e.objectLabel(2), QString("#pl"));
        QCOMPARE(e.textCursor().position(), 3);
        agree(e);
        // Escape puts the list away until what's typed changes.
        QTest::keyClicks(&e, " #p");
        QCOMPARE(e.listRows(), (QStringList{QString::fromUtf8("Create \u201Cp\u201D"), "#pl"}));
        QTest::keyClick(&e, Qt::Key_Escape);
        QVERIFY(e.listRows().isEmpty());
        QTest::keyClicks(&e, "l");
        QCOMPARE(e.listRows(), QStringList{"#pl"});
    }

    void dashesMakeARule() {
        NoteEdit e(note(""));
        e.show();
        QTest::keyClicks(&e, "---");
        QTest::keyClick(&e, Qt::Key_Return);
        QCOMPARE(e.documentText(), QString(QChar(0xFFFC)) + "\n");
        agree(e);
    }

    void copyingGivesMarkdownAndPastingMakesStructure() {
        NoteEdit e(note(""));
        e.show();
        QApplication::clipboard()->setText("# Trip\n- [x] book cabin\n- call sam");
        QTest::keyClick(&e, Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("Trip\nbook cabin\ncall sam"));
        QVERIFY(e.lineStyle(0).contains("heading") && e.lineStyle(5).contains("checklist") && e.lineStyle(16).contains("bullet"));
        agree(e);
        e.selectAll();
        QTest::keyClick(&e, Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("# Trip\n- [x] book cabin\n- call sam"));
        QVERIFY(QApplication::clipboard()->mimeData()->hasFormat("application/x-goby-note"));
        QTest::keyClick(&e, Qt::Key_C, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("Trip\nbook cabin\ncall sam"));
        // Plain Paste: exactly the text.
        e.setTextCursor([&] { QTextCursor c(e.document()); c.movePosition(QTextCursor::End); return c; }());
        QApplication::clipboard()->setText("\n- not a bullet");
        QTest::keyClick(&e, Qt::Key_V, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(e.documentText().endsWith("\n- not a bullet"));
        agree(e);
    }

    void smartChecklistsPutCheckedItemsAway() {
        NoteEdit e(note("a\\nb\\nc\\nafter", R"(,"smartChecklists":true,"styles":[{"line":0,"style":"checklist","checked":false},
            {"line":1,"style":"checklist","checked":false},{"line":2,"style":"checklist","checked":false}])"));
        e.resize(420, 520);
        e.show();
        auto caretTo = [&](int at) { QTextCursor c(e.document()); c.setPosition(at); e.setTextCursor(c); };
        // A circle clicked, the caret staying on its own line.
        caretTo(5);
        const QRect line = e.cursorRect([&] { QTextCursor c(e.document()); c.setPosition(0); return c; }());
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, QPoint(line.left() - 12, line.center().y()));
        const QString done = QString("b\nc\n") + QChar(0xFFFC) + "\na\nafter";
        QCOMPARE(e.documentText(), done);
        QCOMPARE(e.textCursor().position(), 3);
        QCOMPARE(e.objectLabel(4), QString("Done  1"));
        QVERIFY(!e.isShown(6));
        agree(e);
        // Unfolded, the caret goes past its items, or back to the end of the header.
        e.toggleFoldAt(4);
        QVERIFY(e.isShown(6));
        caretTo(5);
        QTest::keyClick(&e, Qt::Key_Right);
        QCOMPARE(e.textCursor().position(), 8);
        QTest::keyClick(&e, Qt::Key_Left);
        QCOMPARE(e.textCursor().position(), 5);
        // A click on one leaves the caret be, and nothing's typed there.
        const QRect item = e.cursorRect([&] { QTextCursor c(e.document()); c.setPosition(7); return c; }());
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, item.center());
        QCOMPARE(e.textCursor().position(), 5);
        QTest::keyClicks(&e, "z");
        QCOMPARE(e.documentText(), done);
        // Its ✕, under the pointer, deletes it.
        QTest::mouseMove(e.viewport(), item.center());
        QMouseEvent over(QEvent::MouseMove, item.center(), e.viewport()->mapToGlobal(item.center()), Qt::NoButton, Qt::NoButton, {});
        QApplication::sendEvent(e.viewport(), &over);
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, e.deleteRect(6).center().toPoint());
        QCOMPARE(e.documentText(), QString("b\nc\nafter"));
        e.undo();
        QCOMPARE(e.documentText(), done);
        agree(e);
        // The section's menu, and turning it off for the note.
        e.uncheckDone(4);
        QCOMPARE(e.documentText(), QString("b\nc\na\nafter"));
        e.undo();
        e.setSmartChoice(goby::SmartChoice::Off);
        QCOMPARE(e.documentText(), QString("b\nc\na\nafter"));
        QVERIFY(e.lineStyle(4).contains("true"));
        QVERIFY(e.file().contains("smartChecklists"));
        agree(e);
    }

    void onlyCheckedCirclesAreFilled() {
        NoteEdit e(note("a\\nb", R"(,"styles":[{"line":0,"style":"checklist","checked":false},{"line":1,"style":"checklist","checked":true}])"));
        e.resize(420, 520);
        e.show();
        const QImage image = e.viewport()->grab().toImage();
        auto middle = [&](int at) {
            QTextCursor c(e.document());
            c.setPosition(at);
            const QRect line = e.cursorRect(c);
            return image.pixelColor(QPoint(line.left() - 12, line.center().y()) * image.devicePixelRatio());
        };
        QCOMPARE(middle(0), e.palette().color(QPalette::Base));
        QVERIFY(middle(2) != e.palette().color(QPalette::Base));
    }

    // Where a caret at `at` is, to click at.
    static QPoint spot(NoteEdit& e, int at) {
        QTextCursor c(e.document());
        c.setPosition(at);
        return e.cursorRect(c).center();
    }

    void severalCursors() {
        using Ranges = QVector<QPair<int, int>>;
        NoteEdit e(note("one two\\nthree\\nfour"));
        e.resize(420, 520);
        e.show();
        auto click = [&](int at, Qt::KeyboardModifiers m = Qt::AltModifier) { QTest::mouseClick(e.viewport(), Qt::LeftButton, m, spot(e, at)); };
        click(3, {});
        click(13);
        click(18);
        QCOMPARE(e.cursorRanges(), (Ranges{{3, 0}, {13, 0}, {18, 0}}));
        QTest::keyClicks(&e, "ab");
        QCOMPARE(e.documentText(), QString("oneab two\nthreeab\nfourab"));
        agree(e);
        // Moving and extending every cursor, and one undo for the typing.
        QTest::keyClick(&e, Qt::Key_Left, Qt::ShiftModifier);
        QTest::keyClick(&e, Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(e.cursorRanges(), (Ranges{{3, 2}, {15, 2}, {22, 2}}));
        QTest::keyClick(&e, Qt::Key_B, Qt::ControlModifier);
        QVERIFY(e.hasKind(3, "bold") && e.hasKind(15, "bold") && e.hasKind(22, "bold") && !e.hasKind(5, "bold"));
        QTest::keyClick(&e, Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("**ab**\n**ab**\n**ab**"));
        e.undo();
        e.undo();
        QCOMPARE(e.documentText(), QString("one two\nthree\nfour"));
        QCOMPARE(e.cursorRanges(), (Ranges{{3, 0}, {13, 0}, {18, 0}}));
        agree(e);
        // A click on one takes it away, and Escape leaves the main one.
        click(13);
        QCOMPARE(e.cursorRanges(), (Ranges{{3, 0}, {18, 0}}));
        QTest::keyClick(&e, Qt::Key_Escape);
        QCOMPARE(e.cursorRanges(), (Ranges{{18, 0}}));
        // Dragged, double-clicked, and a plain click going back to one.
        QTest::mousePress(e.viewport(), Qt::LeftButton, Qt::AltModifier, spot(e, 8));
        QMouseEvent move(QEvent::MouseMove, spot(e, 11), e.viewport()->mapToGlobal(spot(e, 11)), Qt::LeftButton, Qt::LeftButton, Qt::AltModifier);
        QApplication::sendEvent(e.viewport(), &move);
        QTest::mouseRelease(e.viewport(), Qt::LeftButton, Qt::AltModifier, spot(e, 11));
        QCOMPARE(e.cursorRanges(), (Ranges{{8, 3}, {18, 0}}));
        QTest::mouseDClick(e.viewport(), Qt::LeftButton, Qt::AltModifier, spot(e, 5));
        QCOMPARE(e.cursorRanges(), (Ranges{{4, 3}, {8, 3}, {18, 0}}));
        // A click elsewhere straight after isn't a triple-click.
        click(1);
        QCOMPARE(e.cursorRanges(), (Ranges{{1, 0}, {4, 3}, {8, 3}, {18, 0}}));
        click(1);
        // Cut takes the selections, pasted back a line each.
        QTest::keyClick(&e, Qt::Key_X, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("one \nee\nfour"));
        QCOMPARE(QApplication::clipboard()->text(), QString("two\nthr"));
        agree(e);
        QTest::keyClick(&e, Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(e.documentText(), QString("one two\nthree\nfour"));
        click(1, {});
        QCOMPARE(e.cursorRanges(), (Ranges{{1, 0}}));
    }

    void mathIsEditedAndAnswered() {
        NoteEdit e(note("\\uFFFC\\n", R"(,"widgets":[{"location":0,"kind":"math","direction":"both"}])"));
        e.resize(420, 520);
        e.show();
        auto caretTo = [&](int at) { QTextCursor c(e.document()); c.setPosition(at); e.setTextCursor(c); };
        caretTo(2);
        // A box for each value, filled in with Tab or a comma between them, and the answer drawn.
        QTest::keyClicks(&e, "a, b :=");
        QCOMPARE(e.documentText().mid(2), QString::fromUtf8("a, b := □, □"));
        QCOMPARE(e.textCursor().selectedText(), QString::fromUtf8("□"));
        QTest::keyClicks(&e, "3");
        QTest::keyClick(&e, Qt::Key_Tab);
        QTest::keyClicks(&e, "4");
        QTest::keyClick(&e, Qt::Key_Return);
        QTest::keyClicks(&e, "a * b =");
        QCOMPARE(e.documentText().mid(2), QString("a, b := 3, 4\na * b ="));
        QCOMPARE(e.answer(21), QString("12"));
        agree(e);
        // Clicked, an answer is copied, and Backspace only lets go of it.
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, e.answerRect(21).center().toPoint());
        QTest::keyClick(&e, Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("12"));
        QTest::keyClick(&e, Qt::Key_Backspace);
        QVERIFY(e.documentText().endsWith("a * b ="));
        // A number clicked is selected whole, and a second click puts the caret in it.
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, spot(e, 10) + QPoint(3, 0));
        QCOMPARE(e.cursorRanges(), (QVector<QPair<int, int>>{{10, 1}}));
        QTest::qWait(QApplication::doubleClickInterval() + 50);
        QTest::mouseClick(e.viewport(), Qt::LeftButton, {}, spot(e, 10) + QPoint(2, 0));
        QCOMPARE(e.textCursor().hasSelection(), false);
        // The name where it's set, selected, has a cursor at every use: typing renames it.
        QTest::qWait(QApplication::doubleClickInterval() + 50);
        QTest::mouseDClick(e.viewport(), Qt::LeftButton, {}, spot(e, 2) + QPoint(3, 0));
        QTest::mouseRelease(e.viewport(), Qt::LeftButton, {}, spot(e, 2) + QPoint(3, 0));
        QCOMPARE(e.cursorRanges(), (QVector<QPair<int, int>>{{2, 1}, {15, 1}}));
        QTest::keyClicks(&e, "cats");
        QCOMPARE(e.documentText().mid(2), QString("cats, b := 3, 4\ncats * b ="));
        agree(e);
    }

    void mathOffersOperationsAndVariables() {
        NoteEdit e(note("\\uFFFC\\ncarrots := 4\\n", R"(,"widgets":[{"location":0,"kind":"math","direction":"both"}])"));
        e.show();
        e.setTextCursor([&] { QTextCursor c(e.document()); c.movePosition(QTextCursor::End); return c; }());
        QTest::keyClicks(&e, "ca");
        QCOMPARE(e.listRows(), QStringList{"carrots   = 4"});
        QTest::keyClick(&e, Qt::Key_Return);
        QTest::keyClicks(&e, " @root");
        QCOMPARE(e.listRows(), QStringList{QString::fromUtf8("sqrt(□)   Square root")});
        QTest::keyClick(&e, Qt::Key_Return);
        QVERIFY(e.documentText().endsWith(QString::fromUtf8("\ncarrots × sqrt(□) =")));
        QTest::keyClicks(&e, "9");
        // Ctrl+. puts one around what's selected, its list narrowed by typing that stays out of the note.
        QTest::keyClick(&e, Qt::Key_Left, Qt::ShiftModifier);
        QTest::keyClick(&e, Qt::Key_Period, Qt::ControlModifier);
        QCOMPARE(e.listRows().size(), 21);
        QTest::keyClicks(&e, "squa");
        QCOMPARE(e.listRows().size(), 2);
        QTest::keyClick(&e, Qt::Key_Return);
        QVERIFY(e.documentText().endsWith(QString::fromUtf8("\ncarrots × sqrt(9^2) =")));
        QCOMPARE(e.answer(int(e.documentText().size()) - 1), QString("36"));
        QVERIFY(e.listRows().isEmpty());
        agree(e);
    }

    // The first table's cells, a line per row.
    static QString cells(NoteEdit& e) {
        QStringList rows;
        const TableView* t = e.tables().value(0);
        for (int r = 0; t && r < t->rows(); ++r) {
            QStringList row;
            for (int c = 0; c < t->columns(); ++c) row << t->cellText(r, c);
            rows << row.join("|");
        }
        return rows.join("/");
    }
    static QString tableNote(const QString& above, const QString& table, const QString& below) {
        return note(above + "\\uFFFC" + below, QString(R"(,"tables":[{"location":%1,%2}])").arg(QString(above).replace("\\n", "\n").size()).arg(table));
    }

    void tablesAreTypedIn() {
        NoteEdit e(note(""));
        e.resize(420, 520);
        e.show();
        QTest::keyClicks(&e, ";table ");
        QCOMPARE(e.tables().size(), 1);
        TableView* t = e.tables()[0];
        QVERIFY(t->active() && t->editor());
        const auto type = [&](const char* keys) { QTest::keyClicks(t->editor(), keys); };
        const auto press = [&](int key, Qt::KeyboardModifiers m = Qt::NoModifier) { QTest::keyClick(t->editor(), Qt::Key(key), m); };
        // Tab adds a column, and Return a row, under the column Tab started from.
        type("Item");
        press(Qt::Key_Tab);
        type("Cost");
        press(Qt::Key_Return);
        QCOMPARE(cells(e), QString("Item|Cost/|"));
        QCOMPARE(*t->active(), (TableView::Cell{1, 0}));
        // A cell takes the note's typing: pairs, triggers for its styles, formatting.
        type("-[tea (hot)");
        press(Qt::Key_Return, Qt::ControlModifier);
        press(Qt::Key_Tab);
        type("3");
        press(Qt::Key_A, Qt::ControlModifier);
        press(Qt::Key_B, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("Item|Cost/tea (hot)|3"));
        QVERIFY(e.file().contains("\"checked\" : true"));
        QVERIFY(e.file().contains("\"bold\" : ["));
        agree(e);
        // Undo takes back a cell's whole edit, then the one before.
        press(Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("Item|Cost/tea (hot)|"));
        press(Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("Item|Cost/|"));
        press(Qt::Key_Y, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("Item|Cost/tea (hot)|"));
        agree(e);
    }

    void tablesAreMovedThroughAndLeft() {
        NoteEdit e(tableNote("above\\n", R"("cells":[["ab","cd"],["ef","gh"]])", "\\nbelow"));
        e.resize(420, 520);
        e.show();
        TableView* t = e.tables()[0];
        const auto press = [&](int key, Qt::KeyboardModifiers m = Qt::NoModifier) {
            QTest::keyClick(t->editor() ? static_cast<QWidget*>(t->editor()) : t->hasSelection() ? static_cast<QWidget*>(t) : &e, Qt::Key(key), m);
        };
        const auto at = [&](int r, int c) { return t->active() && *t->active() == TableView::Cell{r, c}; };
        e.setTextCursor([&] { QTextCursor c(e.document()); c.setPosition(5); return c; }());
        press(Qt::Key_Right);
        QVERIFY(at(0, 0));
        // Through the cells as one text, wrapping between rows, and out of the last.
        for (int k = 0; k < 3; ++k) press(Qt::Key_Right);
        QVERIFY(at(0, 1));
        for (int k = 0; k < 3; ++k) press(Qt::Key_Right);
        QVERIFY(at(1, 0));
        press(Qt::Key_Up);
        QVERIFY(at(0, 0));
        press(Qt::Key_Down, Qt::ControlModifier);
        press(Qt::Key_Down, Qt::ControlModifier);
        QVERIFY(!t->active());
        QCOMPARE(e.textCursor().position(), 8);
        press(Qt::Key_Up);
        QVERIFY(at(1, 0));
        // Lines moved, added and deleted.
        press(Qt::Key_Up, Qt::AltModifier | Qt::ShiftModifier);
        QCOMPARE(cells(e), QString("ef|gh/ab|cd"));
        QVERIFY(at(0, 0));
        press(Qt::Key_Return, Qt::AltModifier | Qt::ShiftModifier);
        QCOMPARE(cells(e), QString("ef||gh/ab||cd"));
        QTest::keyClicks(t->editor(), "x");
        QCOMPARE(cells(e), QString("ef|x|gh/ab||cd"));
        // Shift and an arrow go on from a cell's text into cells.
        press(Qt::Key_A, Qt::ControlModifier);
        press(Qt::Key_Down, Qt::ShiftModifier);
        QVERIFY(t->hasSelection());
        press(Qt::Key_B, Qt::ControlModifier);
        QTest::keyClick(t, Qt::Key_Delete, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(cells(e), QString("ef|gh/ab|cd"));
        agree(e);
        // Escape selects the table, and Backspace deletes it.
        press(Qt::Key_Escape);
        QVERIFY(e.hasTableSelected(6));
        QTest::keyClick(&e, Qt::Key_Backspace);
        QCOMPARE(e.tables().size(), 0);
        agree(e);
        e.undo();
        QCOMPARE(e.tables().size(), 1);
        QCOMPARE(cells(e), QString("ef|gh/ab|cd"));
    }

    void tablesAreSelectedCopiedAndDragged() {
        NoteEdit e(tableNote("", R"("cells":[["a","b","c"],["d","e","f"],["g","h","i"]],"styles":[[{},{},{}],[{"style":"checklist","checked":false},{},{}],[{},{},{}]])", "\\n"));
        e.resize(420, 520);
        e.show();
        TableView* t = e.tables()[0];
        const auto middle = [&](int r, int c) { return t->cellRect(r, c).center().toPoint(); };
        const auto drag = [&](QPoint from, QPoint to) {
            QTest::mousePress(t, Qt::LeftButton, {}, from);
            for (const QPoint& p : {(from + to) / 2, to}) {
                QMouseEvent move(QEvent::MouseMove, p, t->mapToGlobal(p), Qt::NoButton, Qt::LeftButton, {});
                QApplication::sendEvent(t, &move);
            }
            QTest::mouseRelease(t, Qt::LeftButton, {}, to);
        };
        // A click goes into a cell, its text selected; a drag selects cells.
        QTest::mouseClick(t, Qt::LeftButton, {}, middle(0, 1));
        QCOMPARE(t->editor()->textCursor().selectedText(), QString("b"));
        drag(middle(0, 1), middle(1, 2));
        QVERIFY(t->hasSelection());
        QTest::keyClick(t, Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("b\tc\ne\tf"));
        // Put in at the last cell, adding a row and a column.
        QTest::mouseClick(t, Qt::LeftButton, {}, middle(2, 2));
        QTest::keyClick(t->editor(), Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("a|b|c|/d|e|f|/g|h|b|c/||e|f"));
        QTest::keyClick(t, Qt::Key_Delete);
        QCOMPARE(cells(e), QString("a|b|c|/d|e|f|/g|h||/|||"));
        agree(e);
        // A checkbox ticks with a click, without going into its cell.
        t->deactivate();
        QCOMPARE(cells(e), QString("a|b|c/d|e|f/g|h|"));
        QTest::mouseClick(t, Qt::LeftButton, {}, (t->cellRect(1, 0).topLeft() + QPointF(16, 12)).toPoint());
        QVERIFY(!t->active());
        QVERIFY(e.file().contains("\"checked\" : true"));
        // A column dragged by its handle, and its edge to make it wider.
        drag(t->handleRect(true, 0).center().toPoint(), t->handleRect(true, 2).center().toPoint());
        QCOMPARE(cells(e), QString("b|c|a/e|f|d/h||g"));
        e.undo();
        QCOMPARE(cells(e), QString("a|b|c/d|e|f/g|h|"));
        const QPoint edge(qRound(t->handleRect(true, 1).right()) - 2, qRound(t->handleRect(true, 1).center().y()));
        drag(edge, edge + QPoint(60, 0));
        QVERIFY(e.file().contains("columnWidths"));
        agree(e);
    }

    void severalCursorsInATable() {
        NoteEdit e(tableNote("", R"("cells":[["one","two"],["three","four"]])", "\\nafter"));
        e.resize(420, 520);
        e.show();
        TableView* t = e.tables()[0];
        const auto places = [&] {
            QStringList out;
            for (const auto& c : t->cursors()) out << QString("%1,%2@%3+%4").arg(c.cell.row).arg(c.cell.column).arg(std::min(c.anchor, c.head)).arg(std::abs(c.head - c.anchor));
            out.sort();
            return out.join(" ");
        };
        const auto middle = [&](int r, int c) { return t->cellRect(r, c).center().toPoint(); };
        const auto press = [&](int key, Qt::KeyboardModifiers m = Qt::NoModifier) { QTest::keyClick(t->editor(), Qt::Key(key), m); };
        // Alt+click in another cell selects its text, and again puts a caret there.
        QTest::mouseClick(t, Qt::LeftButton, {}, middle(0, 0));
        press(Qt::Key_End);
        QTest::mouseClick(t, Qt::LeftButton, Qt::AltModifier, middle(1, 1));
        QCOMPARE(places(), QString("0,0@3+0 1,1@0+4"));
        press(Qt::Key_End);
        QTest::keyClicks(t->editor(), "(x");
        QCOMPARE(cells(e), QString("one(x)|two/three|four(x)"));
        QCOMPARE(places(), QString("0,0@5+0 1,1@6+0"));
        agree(e);
        // One undo takes the typing back and puts the cursors back; redo does it again.
        press(Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("one|two/three|four"));
        QCOMPARE(places(), QString("0,0@3+0 1,1@4+0"));
        press(Qt::Key_Y, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("one(x)|two/three|four(x)"));
        press(Qt::Key_Z, Qt::ControlModifier);
        // The arrows go from cell to cell, none leaving the table; Tab takes every cursor along.
        press(Qt::Key_Right);
        QCOMPARE(places(), QString("0,1@0+0 1,1@4+0"));
        press(Qt::Key_Tab, Qt::ShiftModifier);
        QCOMPARE(places(), QString("0,0@0+3 1,0@0+5"));
        press(Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QApplication::clipboard()->text(), QString("one\nthree"));
        press(Qt::Key_Tab);
        press(Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(cells(e), QString("one|one/three|three"));
        press(Qt::Key_B, Qt::ControlModifier);
        press(Qt::Key_Escape);
        QCOMPARE(t->cursors().size(), 1);
        QTest::keyClicks(t->editor(), "!");
        QCOMPARE(cells(e).count("!"), 1);
        agree(e);
        // Several in the cell being edited, and gone with a plain click.
        QTest::mouseClick(t->editor()->viewport(), Qt::LeftButton, Qt::AltModifier, QPoint(1, 5));
        QCOMPARE(t->cursors().size(), 2);
        QTest::keyClicks(t->editor(), "-");
        QCOMPARE(cells(e).count("-"), 2);
        QTest::mouseClick(t, Qt::LeftButton, {}, middle(0, 0));
        QCOMPARE(t->cursors().size(), 1);
        agree(e);
    }

    void changesFromAnotherDevice() {
        QString lines = "one";
        for (int k = 0; k < 60; ++k) lines += "\\nline";
        NoteEdit e(note(lines));
        e.resize(420, 300);
        e.show();
        QSignalSpy edited(&e, &NoteEdit::edited);
        e.moveCursor(QTextCursor::End);
        QTest::keyClicks(&e, "!");
        QTest::keyClick(&e, Qt::Key_Left, Qt::ShiftModifier);
        edited.clear();
        // Lines put in above: the selection stays on its text, and what's in view where it was.
        const int caret = e.cursorRect().top();
        QVERIFY(e.receive(e.file().replace("\"one", "\"zero\\n\\none")));
        QVERIFY(e.documentText().startsWith("zero\n\none\nline"));
        QCOMPARE(e.textCursor().selectedText(), QString("!"));
        QVERIFY(e.textCursor().position() < e.textCursor().anchor());
        QCOMPARE(e.cursorRect().top(), caret);
        QCOMPARE(edited.size(), 0);
        agree(e);
        // Undo takes back only what was typed here.
        e.undo();
        QVERIFY(e.documentText().startsWith("zero\n\none"));
        QVERIFY(e.documentText().endsWith("line"));
        agree(e);
        // Not while something's being composed.
        QInputMethodEvent composing("e", {});
        QApplication::sendEvent(&e, &composing);
        QVERIFY(!e.receive(e.file().replace("zero", "0")));
        QInputMethodEvent done;
        done.setCommitString("e");
        QApplication::sendEvent(&e, &done);
        QVERIFY(e.receive(e.file().replace("zero", "0")));
        QVERIFY(e.documentText().startsWith("0\n") && e.documentText().endsWith("linee"));
        agree(e);
    }

    void changesFromAnotherDeviceInATable() {
        NoteEdit e(tableNote("", R"("cells":[["one","two"],["three","four"]])", "\\nafter"));
        e.resize(420, 520);
        e.show();
        TableView* t = e.tables()[0];
        t->activate({1, 1}, TableView::Caret::End);
        QTest::keyClicks(t->editor(), "!");
        // What the note is once something's done to it on another device.
        const auto elsewhere = [&](auto act) { NoteEdit other(e.file()); act(other.tables()[0]); return other.file(); };
        // A row put in above the cell being edited, which is gone on with.
        QVERIFY(e.receive(elsewhere([](TableView* o) {
            o->activate({0, 0}, TableView::Caret::Start);
            QTest::keyClicks(o->editor(), "x");
            QTest::keyClick(o->editor(), Qt::Key_Return, Qt::ControlModifier);
        })));
        agree(e);
        t = e.tables()[0];
        QVERIFY(t->active().has_value());
        QCOMPARE(t->cellText(t->active()->row, t->active()->column), QString("four!"));
        QTest::keyClicks(t->editor(), "?");
        QCOMPARE(t->cellText(t->active()->row, t->active()->column), QString("four!?"));
        QVERIFY(cells(e).startsWith("xone|two"));
        // The table deleted: back in the note's text.
        QVERIFY(e.receive(note("after")));
        QVERIFY(e.tables().isEmpty());
        QCOMPARE(e.documentText(), QString("after"));
        QTest::keyClicks(&e, "y");
        QCOMPARE(e.documentText(), QString("yafter"));
        agree(e);
    }
};

QTEST_MAIN(EditorChecks)
#include "EditorChecks.moc"
