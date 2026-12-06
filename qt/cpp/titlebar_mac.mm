// macOS: an empty unified toolbar makes the title bar as tall as a toolbar, with the traffic lights
// centred in it; the QML header (Qt::ExpandedClientAreaHint) draws its buttons in that band. Where the
// lights really are goes to the window's `lightsBand` (twice their centre's depth: the header's height)
// `lightsInset` (the zoom button's right edge) and `lightsEdge` (the close button's left one, the header's
// margin on the right too), so the header fits them on any macOS.
#include <AppKit/AppKit.h>
#include <QtCore/QPointer>
#include <QtCore/QVariant>
#include <QtGui/QWindow>

void rv_unified_titlebar(QWindow *window) {
    NSWindow *ns = [reinterpret_cast<NSView *>(window->winId()) window];
    if (!ns || ns.toolbar) return;
    ns.toolbar = [[NSToolbar alloc] initWithIdentifier:@"RawVibes"];
    ns.toolbarStyle = NSWindowToolbarStyleUnified;
    // The header shows the title, centred: the window keeps it for the Window menu and Mission Control.
    ns.titleVisibility = NSWindowTitleHidden;
    // Once AppKit has laid the title bar out; the window may be gone by then.
    QPointer<QWindow> guard(window);
    dispatch_async(dispatch_get_main_queue(), ^{
        NSButton *close = [ns standardWindowButton:NSWindowCloseButton];
        NSButton *zoom = [ns standardWindowButton:NSWindowZoomButton];
        NSView *frame = ns.contentView.superview;
        if (!guard || !close || !zoom || !frame) return;
        const NSRect c = [close convertRect:close.bounds toView:frame];
        const NSRect z = [zoom convertRect:zoom.bounds toView:frame];
        const CGFloat depth = frame.isFlipped ? NSMidY(c) : NSHeight(frame.bounds) - NSMidY(c);
        guard->setProperty("lightsBand", QVariant(qRound(2 * depth)));
        guard->setProperty("lightsInset", QVariant(qRound(NSMaxX(z))));
        guard->setProperty("lightsEdge", QVariant(qRound(NSMinX(c))));
    });
}
