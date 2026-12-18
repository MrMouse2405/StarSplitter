#pragma once

#include <QString>

namespace splitter {
    void installController(const QString &executable, const QString &settings);
    void shutdownController();
    QString pipeName();
}
