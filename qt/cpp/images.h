// The QML image provider: Rust hands it frames by key ("photo", "roll/3"…), QML reads them as image://rv/<key>/<generation>.
#pragma once

#include <QtGui/QImage>
#include <QtQml/QQmlApplicationEngine>
#include <QtQuick/QQuickImageProvider>
#include <QtCore/QHash>
#include <QtCore/QMutex>
#include "rust/cxx.h"

class RvImages : public QQuickImageProvider {
public:
    RvImages() : QQuickImageProvider(QQuickImageProvider::Image) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override;
};

// Stores an RGBA8 (or RGBA16F when `half`) frame under `key`, taking `pixels` over without copying them.
void rv_set_image(rust::Str key, rust::Vec<uint8_t> pixels, uint32_t width, uint32_t height, bool half);
// Forgets the frame under `key` (a photo that left the filmstrip).
void rv_drop(rust::Str key);
// Makes the frame under `key` a third the size: a filmstrip photo out of sight.
void rv_shrink(rust::Str key);
void rv_install_images(QQmlApplicationEngine &engine);
#ifdef Q_OS_MACOS
class QWindow;
// titlebar_mac.mm: the main window's title bar as tall as a toolbar, the traffic lights centred in it.
void rv_unified_titlebar(QWindow *window);
#endif
