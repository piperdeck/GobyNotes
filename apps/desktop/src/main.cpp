// Goby for Windows: one note's editor window on the core, the note in the core's library (specs/apps/windows.md).
// The library is `%LOCALAPPDATA%\Goby\Notes` (or GOBY_NOTES_DIR); each edit is written into it as it's made.
#include <QApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMessageBox>
#include <QSettings>
#include <QStandardPaths>
#include <QUuid>
#include "NoteEdit.h"

static QString notesFolder() {
    const QString given = qEnvironmentVariable("GOBY_NOTES_DIR");
    if (!given.isEmpty()) { QDir().mkpath(given); return given; }
    const QString data = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
    const QString folder = data + "/Goby";
    // The folder from before the rename to Goby, moved once.
    if (!QFileInfo::exists(folder) && QFileInfo::exists(data + "/Stickler")) QDir().rename(data + "/Stickler", folder);
    QDir().mkpath(folder + "/Notes");
    // The scratch note from before the library goes in as a note file from before, which the library takes in (and
    // backs up unchanged), and stays the note that opens.
    QFile scratch(folder + "/scratch.json");
    if (scratch.open(QIODevice::ReadOnly)) {
        const QString id = QJsonDocument::fromJson(scratch.readAll()).object().value("id").toString().toUpper();
        scratch.close();
        if (!id.isEmpty() && QFile::rename(scratch.fileName(), folder + "/Notes/" + id + ".json")) QSettings().setValue("note", id);
    }
    return folder + "/Notes";
}

int main(int argc, char* argv[]) {
    QApplication app(argc, argv);
    QApplication::setOrganizationName("Goby");
    QApplication::setApplicationName("Goby");
    const QString folder = notesFolder();
    rust::Box<goby::Library> library = goby::open_library(rstr(QDir::toNativeSeparators(folder)));
    for (const rust::String& id : library->unreadable()) qWarning("Goby: can't read the note %s, left as it is", qPrintable(qstr(id)));

    // The note given (its id), or the one last open, or a new one.
    const QStringList args = QApplication::arguments();
    QString id = args.size() > 1 ? args[1] : QSettings().value("note").toString();
    if (id.isEmpty() || library->note(rstr(id)).empty()) {
        id = QUuid::createUuid().toString(QUuid::WithoutBraces).toUpper();
        library->save(rstr(QString(R"({"id":"%1","formatVersion":2,"text":""})").arg(id)));
    }
    QSettings().setValue("note", id);

    NoteEdit* edit = nullptr;
    try {
        edit = new NoteEdit(*library, id);
    } catch (const rust::Error& e) {
        QMessageBox::critical(nullptr, "Goby", QString("Can't open the note %1: %2").arg(id, e.what()));
        return 1;
    }
    edit->setWindowTitle("Goby");
    edit->resize(420, 520);
    edit->show();
    const int code = app.exec();
    // The editor first: closing it writes what's still to be written, which needs the library.
    delete edit;
    return code;
}
