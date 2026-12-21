// Between Qt's strings and the core's (cxx's rust::String, UTF-8). Positions are UTF-16 on both sides, as
// QString counts them.
#pragma once

#include <QString>
#include <QStringList>
#include "rust/cxx.h"
#include "stickler/core.h"

inline QString qstr(const rust::String& s) { return QString::fromUtf8(s.data(), qsizetype(s.size())); }
inline rust::String rstr(const QString& s) { const QByteArray u = s.toUtf8(); return rust::String(u.constData(), size_t(u.size())); }
