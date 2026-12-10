import SwiftUI

/// The HDR rendition (RGBA16F, extended linear sRGB, SDR white at 1) on a layer that shows values above 1 on an
/// EDR screen, as the Qt interface's HDR swapchain does: a SwiftUI `Image` would tone-map it back to SDR.
struct HdrLayer {
    let image: CGImage

    @MainActor static func configure(_ layer: CALayer) {
        layer.preferredDynamicRange = .high
        layer.contentsFormat = .RGBA16Float
        // The SDR frame's place may be the next photo's while this is still the last one's.
        layer.contentsGravity = .resizeAspect
    }
}

#if os(macOS)
extension HdrLayer: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        v.wantsLayer = true
        if let layer = v.layer { Self.configure(layer) }
        return v
    }

    func updateNSView(_ v: NSView, context: Context) {
        if v.layer?.contents as AnyObject? !== image { v.layer?.contents = image }
    }
}
#else
extension HdrLayer: UIViewRepresentable {
    func makeUIView(context: Context) -> UIView {
        let v = UIView()
        v.isUserInteractionEnabled = false
        Self.configure(v.layer)
        return v
    }

    func updateUIView(_ v: UIView, context: Context) {
        if v.layer.contents as AnyObject? !== image { v.layer.contents = image }
    }
}
#endif
