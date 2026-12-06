// A window whose swapchain is HDR (extended linear sRGB, scRGB): the photo's HDR rendition is
// shown in it, embedded in the editor with QML's WindowContainer. Qt Quick does not colour-manage
// 2D content, so only the photo lives here; the rest of the interface stays on an SDR surface.
#pragma once

#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtGui/QColorSpace>
#include <QtGui/QGuiApplication>
#include <QtQuick/QQuickWindow>
#include <rhi/qrhi.h>
#include <atomic>

class RvHdrWindow : public QQuickWindow {
    Q_OBJECT
    // The swapchain really is HDR (an SDR screen gets an SDR one), and what 1.0 means on it,
    // in units of SDR white: scene-referred scRGB is 80 nits, display-referred (macOS EDR) is SDR white.
    Q_PROPERTY(bool hdr READ hdr NOTIFY hdrChanged FINAL)
    Q_PROPERTY(double white READ white NOTIFY hdrChanged FINAL)
    // HDR10 (Rec.2020 PQ, `white` in cd/m²) rather than scRGB (`white` a multiplier).
    Q_PROPERTY(bool pq READ pq NOTIFY hdrChanged FINAL)
public:
    explicit RvHdrWindow(QWindow *parent = nullptr) : QQuickWindow(parent) {
        // Read by the Qt Quick renderer when it creates the swapchain. HDR10 is what Vulkan drivers on
        // Wayland offer (NVIDIA has no extended sRGB) and D3D too; macOS EDR takes scRGB.
#ifdef Q_OS_MACOS
        setProperty("_qt_sg_hdr_format", QByteArrayLiteral("scrgb"));
#else
        setProperty("_qt_sg_hdr_format", QByteArrayLiteral("hdr10"));
#endif
        connect(this, &QQuickWindow::afterRendering, this, &RvHdrWindow::check, Qt::DirectConnection);
#ifdef Q_OS_LINUX
        // NVIDIA's Vulkan driver gives Wayland an HDR10 swapchain but never tags the surface PQ, so the
        // compositor reads the codes as sRGB (washed out); Qt tags it from the format's colour space.
        // shortcut: only on NVIDIA's own driver driving every monitor, since Mesa tags the surface itself and a
        // second tag is a protocol error; drop it once NVIDIA's driver tags its HDR10 swapchains.
        if (QGuiApplication::platformName() == QLatin1String("wayland") && onlyNvidia()) {
            QSurfaceFormat f = requestedFormat();
            f.setColorSpace(QColorSpace(QColorSpace::Primaries::Bt2020, QColorSpace::TransferFunction::St2084));
            setFormat(f);
        }
#endif
        // On Wayland this window is a subsurface its parent commits: a new frame shows once the parent draws too.
        if (QGuiApplication::platformName() == QLatin1String("wayland"))
            connect(this, &QQuickWindow::frameSwapped, this, [this] {
                if (auto *p = qobject_cast<QQuickWindow *>(QWindow::parent())) p->update();
            }, Qt::QueuedConnection);
    }
#ifdef Q_OS_LINUX
    // NVIDIA's own driver (not nouveau/NVK, which tag themselves) drives every connected monitor: the
    // compositor's GPU, which Qt renders on too. A hybrid laptop's panel on the iGPU fails this.
    static bool onlyNvidia() {
        if (!QFile::exists(QStringLiteral("/proc/driver/nvidia/version"))) return false;
        const QString drm = QStringLiteral("/sys/class/drm/");
        bool any = false;
        // Connectors are cardN-<name>; their card's PCI vendor is in cardN/device/vendor.
        for (const QString &c : QDir(drm).entryList({QStringLiteral("card*-*")}, QDir::Dirs)) {
            QFile status(drm + c + QStringLiteral("/status"));
            if (!status.open(QIODevice::ReadOnly) || status.readAll().trimmed() != "connected") continue;
            QFile vendor(drm + c.section(QLatin1Char('-'), 0, 0) + QStringLiteral("/device/vendor"));
            if (!vendor.open(QIODevice::ReadOnly) || vendor.readAll().trimmed() != "0x10de") return false;
            any = true;
        }
        return any;
    }
#endif
    bool hdr() const { return m_hdr; }
    double white() const { return m_white; }
    // Tells hdrChanged again after the next frame, changed or not: the preview was switched on, or
    // the window moved to another screen.
    Q_INVOKABLE void reprobe() { m_reprobe.store(true); update(); }
    bool pq() const { return m_pq; }
signals:
    void hdrChanged();

private:
    // On the render thread, after each frame: what the swapchain turned out to be. Compared with
    // the render thread's own copy; the GUI thread's (read by QML) is set through the event queue.
    void check() {
        QRhiSwapChain *sc = swapChain();
        if (!sc) return;
        const bool hdr = sc->format() != QRhiSwapChain::SDR;
        const bool pq = sc->format() == QRhiSwapChain::HDR10;
        // The format every frame (cheap); the screen's HDR info (a system query on some backends)
        // only when asked to, or when the format changed.
        if (!m_reprobe.exchange(false) && hdr == m_rtHdr) return;
        const QRhiSwapChainHdrInfo info = sc->hdrInfo();
        const bool scene = info.luminanceBehavior == QRhiSwapChainHdrInfo::SceneReferred;
        // SDR white in cd/m² as the system sets it, else BT.2408's 203 (core's SDR_WHITE).
        const double nits = scene && info.sdrWhiteLevel > 0 ? info.sdrWhiteLevel : 203.0;
        const double white = pq ? nits : scene ? nits / 80.0 : 1.0;
        m_rtHdr = hdr;
        QMetaObject::invokeMethod(this, [this, hdr, pq, white] {
            m_pq = pq;
            m_hdr = hdr;
            m_white = white;
            emit hdrChanged();
        }, Qt::QueuedConnection);
    }
    bool m_hdr = false;
    bool m_pq = false;
    double m_white = 203.0 / 80.0;
    // Set from the GUI thread, taken by the render thread's next frame.
    std::atomic<bool> m_reprobe{true};
    // Render thread only.
    bool m_rtHdr = false;
};
