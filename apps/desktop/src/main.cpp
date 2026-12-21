// Goby for Windows, phase 2 of the edit API (specs/old/edit-api.md): one note's editor window on the core.
// Opens the note file given, or a scratch note in Goby's folder, and saves every edit to it.
#include <QApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QMessageBox>
#include <QSaveFile>
#include <QStandardPaths>
#include <QTimer>
#include <QUuid>
#include "NoteEdit.h"

static QString scratchNote() {
    const QString data = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
    const QString folder = data + "/Goby";
    // The folder from before the rename to Goby, moved once.
    if (!QFileInfo::exists(folder) && QFileInfo::exists(data + "/Stickler")) QDir().rename(data + "/Stickler", folder);
    QDir().mkpath(folder);
    const QString path = folder + "/scratch.json";
    if (!QFile::exists(path)) {
        QFile f(path);
        const QString id = QUuid::createUuid().toString(QUuid::WithoutBraces).toUpper();
        if (f.open(QIODevice::WriteOnly)) f.write(QString(R"({"id":"%1","formatVersion":2,"text":""})").arg(id).toUtf8());
    }
    return path;
}

int main(int argc, char* argv[]) {
    QApplication app(argc, argv);
    QApplication::setApplicationName("Goby");
    const QStringList args = QApplication::arguments();
    const QString path = args.size() > 1 ? args[1] : scratchNote();
    QFile in(path);
    if (!in.open(QIODevice::ReadOnly)) {
        QMessageBox::critical(nullptr, "Goby", QString("Can't read %1").arg(path));
        return 1;
    }
    const QString file = QString::fromUtf8(in.readAll());
    NoteEdit* edit = nullptr;
    try {
        edit = new NoteEdit(file);
    } catch (const rust::Error& e) {
        QMessageBox::critical(nullptr, "Goby", QString("%1 isn't a note: %2").arg(path, e.what()));
        return 1;
    }
    // Saved shortly after each edit, and on quitting; replaced whole, never half written.
    QTimer save;
    save.setSingleShot(true);
    save.setInterval(400);
    auto write = [edit, path] {
        QSaveFile out(path);
        if (out.open(QIODevice::WriteOnly)) { out.write(edit->file().toUtf8()); out.commit(); }
    };
    QObject::connect(&save, &QTimer::timeout, write);
    QObject::connect(edit, &NoteEdit::edited, &save, qOverload<>(&QTimer::start));
    QObject::connect(&app, &QApplication::aboutToQuit, [&] { if (save.isActive()) { save.stop(); write(); } });
    edit->setWindowTitle(QFileInfo(path).completeBaseName() + " - Goby");
    edit->resize(420, 520);
    edit->show();
    const int code = app.exec();
    delete edit;
    return code;
}
