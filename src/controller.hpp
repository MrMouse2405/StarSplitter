#pragma once

#include <QString>

namespace splitter {
    void installController(const QString &executable, const QString &settings);
    void shutdownController();
    QString pipeName();
#ifdef STARSPLITTER_TEST
    void simulateTrackEnd();
#endif
}
