import AppKit

final class CandidatePanelController {
    static let shared = CandidatePanelController()

    private let panel: NSPanel
    private let candidateView: CandidateContentView
    var onSelectCandidate: ((Int) -> Void)?

    private init() {
        candidateView = CandidateContentView(frame: NSRect(x: 0, y: 0, width: 220, height: 100))
        panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 220, height: 100),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.level = .popUpMenu
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.ignoresMouseEvents = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = candidateView

        candidateView.onClickRow = { [weak self] globalIndex in
            self?.onSelectCandidate?(globalIndex)
        }
    }

    func show(candidates: KinamociCandidates?, notice: String?, caretRect: NSRect) {
        let hasItems = !(candidates?.items.isEmpty ?? true)
        let hasNotice = !(notice?.isEmpty ?? true)
        guard hasItems || hasNotice else {
            hide()
            return
        }

        let size = candidateView.configure(candidates: candidates, notice: notice)
        if size.width <= 0 || size.height <= 0 {
            hide()
            return
        }
        let origin = computeOrigin(for: size, near: caretRect)
        panel.setFrame(NSRect(origin: origin, size: size), display: true)
        panel.orderFrontRegardless()
    }

    func hide() {
        panel.orderOut(nil)
    }

    private func computeOrigin(for size: NSSize, near caretRect: NSRect) -> NSPoint {
        let margin: CGFloat = 6
        let screen = NSScreen.screens.first { $0.frame.contains(caretRect.origin) }
            ?? NSScreen.main
            ?? NSScreen.screens.first
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)

        var x = caretRect.minX
        var y = caretRect.minY - size.height - margin

        if y < visible.minY + 4 {
            y = caretRect.maxY + margin
        }
        if y + size.height > visible.maxY - 4 {
            y = visible.maxY - size.height - 4
        }
        if y < visible.minY + 4 {
            y = visible.minY + 4
        }

        if x + size.width > visible.maxX - 4 {
            x = visible.maxX - size.width - 4
        }
        if x < visible.minX + 4 {
            x = visible.minX + 4
        }

        return NSPoint(x: floor(x), y: floor(y))
    }
}

private final class CandidateContentView: NSView {
    private var candidates: KinamociCandidates?
    private var footerText: String = ""
    private var pageStart: Int = 0
    private var pageItems: [String] = []
    private var rowHeight: CGFloat = 24
    private var headerPadding: CGFloat = 6
    private var footerHeight: CGFloat = 0
    private var cornerRadius: CGFloat = 8
    private var fontSize: CGFloat = 14
    private var accentColor: NSColor = .controlAccentColor
    private var isDark: Bool = false

    var onClickRow: ((Int) -> Void)?

    override var isFlipped: Bool { true }

    func configure(candidates: KinamociCandidates?, notice: String?) -> NSSize {
        self.candidates = candidates
        let look = candidates?.look ?? KinamociWindowLook()
        let pageSize = max(1, min(9, look.pageSize))
        self.fontSize = CGFloat(max(12, min(22, look.fontSize)))
        self.cornerRadius = CGFloat(max(0, min(16, look.cornerRadius)))
        self.accentColor = parseHexColor(look.accent) ?? .controlAccentColor
        self.isDark = resolveDarkMode(theme: look.theme)

        var parts: [String] = []
        if let candidates = candidates, !candidates.items.isEmpty {
            let total = candidates.items.count
            let clampedSelected = max(0, min(total - 1, candidates.selected))
            let pageIndex = clampedSelected / pageSize
            self.pageStart = pageIndex * pageSize
            let pageEnd = min(total, pageStart + pageSize)
            self.pageItems = Array(candidates.items[pageStart..<pageEnd])

            let totalPages = (total + pageSize - 1) / pageSize
            if totalPages > 1 {
                parts.append("\(pageIndex + 1)/\(totalPages)")
            }
            if look.showReading && !candidates.reading.isEmpty {
                parts.append(candidates.reading)
            }
            if candidates.learned {
                parts.append("Ctrl+Delete: 学習を消す")
            }
        } else {
            self.pageStart = 0
            self.pageItems = []
        }
        if let notice = notice {
            switch notice {
            case "registered":
                parts.append("ユーザー辞書に登録しました")
            case "cannot_register_reading":
                parts.append("読みがひらがなでないため登録できません")
            case "cannot_register":
                parts.append("登録できませんでした")
            case "engine_not_ready":
                parts.append("辞書を読み込み中...")
            default:
                break
            }
        }
        self.footerText = parts.joined(separator: "  ")

        let itemFont = NSFont.systemFont(ofSize: fontSize)
        let footerFontSize = max(11, fontSize - 2)
        let footerFont = NSFont.systemFont(ofSize: footerFontSize)
        self.rowHeight = ceil(fontSize * 1.75)
        self.footerHeight = footerText.isEmpty ? 0 : ceil(footerFontSize * 1.6) + 6

        var maxWidth: CGFloat = 150
        let isInput = candidates?.isInput ?? true
        let badgeSpace: CGFloat = isInput ? 12 : 34
        for item in pageItems {
            let w = (item as NSString).size(withAttributes: [.font: itemFont]).width + badgeSpace + 20
            if w > maxWidth { maxWidth = w }
        }
        if !footerText.isEmpty {
            let fw = (footerText as NSString).size(withAttributes: [.font: footerFont]).width + 24
            if fw > maxWidth { maxWidth = fw }
        }
        let width = pageItems.isEmpty && footerText.isEmpty ? 0 : ceil(min(maxWidth, 460))
        let height = pageItems.isEmpty && footerText.isEmpty
            ? 0
            : ceil(headerPadding * 2 + CGFloat(pageItems.count) * rowHeight + footerHeight)

        self.frame = NSRect(x: 0, y: 0, width: width, height: height)
        self.needsDisplay = true
        return NSSize(width: width, height: height)
    }

    override func draw(_ dirtyRect: NSRect) {
        if pageItems.isEmpty && footerText.isEmpty {
            return
        }

        let bgColor = isDark
            ? NSColor(calibratedWhite: 0.14, alpha: 0.96)
            : NSColor(calibratedWhite: 0.99, alpha: 0.97)
        let borderColor = isDark
            ? NSColor(calibratedWhite: 1.0, alpha: 0.16)
            : NSColor(calibratedWhite: 0.0, alpha: 0.14)
        let textColor = isDark ? NSColor.white : NSColor(calibratedWhite: 0.1, alpha: 1.0)
        let subTextColor = isDark
            ? NSColor(calibratedWhite: 0.72, alpha: 1.0)
            : NSColor(calibratedWhite: 0.45, alpha: 1.0)

        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: cornerRadius, yRadius: cornerRadius)
        bgColor.setFill()
        path.fill()
        borderColor.setStroke()
        path.lineWidth = 1.0
        path.stroke()

        let itemFont = NSFont.systemFont(ofSize: fontSize)
        let badgeFont = NSFont.monospacedDigitSystemFont(ofSize: max(11, fontSize - 2), weight: .medium)

        if let candidates = candidates {
            for (localIdx, text) in pageItems.enumerated() {
                let globalIdx = pageStart + localIdx
                let isSelected = !candidates.unselected && globalIdx == candidates.selected
                let rowRect = NSRect(
                    x: 4,
                    y: headerPadding + CGFloat(localIdx) * rowHeight,
                    width: bounds.width - 8,
                    height: rowHeight
                )

                if isSelected {
                    let rowRadius: CGFloat = cornerRadius > 0 ? max(4, min(cornerRadius - 2, 6)) : 0
                    let hlPath = NSBezierPath(roundedRect: rowRect, xRadius: rowRadius, yRadius: rowRadius)
                    accentColor.setFill()
                    hlPath.fill()
                }

                var textX: CGFloat = rowRect.minX + 8
                if !candidates.isInput {
                    let numStr = "\(localIdx + 1)" as NSString
                    let numAttrs: [NSAttributedString.Key: Any] = [
                        .font: badgeFont,
                        .foregroundColor: isSelected ? NSColor.white.withAlphaComponent(0.85) : subTextColor,
                    ]
                    let numSize = numStr.size(withAttributes: numAttrs)
                    let numY = rowRect.minY + (rowHeight - numSize.height) / 2
                    numStr.draw(at: NSPoint(x: textX, y: numY), withAttributes: numAttrs)
                    textX += 20
                }

                let itemStr = text as NSString
                let itemAttrs: [NSAttributedString.Key: Any] = [
                    .font: itemFont,
                    .foregroundColor: isSelected ? NSColor.white : textColor,
                ]
                let itemSize = itemStr.size(withAttributes: itemAttrs)
                let itemY = rowRect.minY + (rowHeight - itemSize.height) / 2
                let drawRect = NSRect(
                    x: textX,
                    y: itemY,
                    width: rowRect.maxX - textX - 8,
                    height: itemSize.height
                )
                itemStr.draw(with: drawRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: itemAttrs)
            }
        }

        if !footerText.isEmpty {
            let sepY = headerPadding + CGFloat(pageItems.count) * rowHeight + (pageItems.isEmpty ? 0 : 2)
            if !pageItems.isEmpty {
                borderColor.setStroke()
                let sep = NSBezierPath()
                sep.move(to: NSPoint(x: 8, y: sepY))
                sep.line(to: NSPoint(x: bounds.width - 8, y: sepY))
                sep.lineWidth = 0.5
                sep.stroke()
            }

            let footerFont = NSFont.systemFont(ofSize: max(11, fontSize - 2))
            let attrs: [NSAttributedString.Key: Any] = [
                .font: footerFont,
                .foregroundColor: subTextColor,
            ]
            let fStr = footerText as NSString
            let fSize = fStr.size(withAttributes: attrs)
            let fY = sepY + (footerHeight - (pageItems.isEmpty ? 0 : 2) - fSize.height) / 2
            let fRect = NSRect(x: 10, y: fY, width: bounds.width - 20, height: fSize.height)
            fStr.draw(with: fRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attrs)
        }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard point.y >= headerPadding else { return }
        let localIdx = Int((point.y - headerPadding) / rowHeight)
        if localIdx >= 0 && localIdx < pageItems.count {
            onClickRow?(pageStart + localIdx)
        }
    }

    private func resolveDarkMode(theme: String) -> Bool {
        switch theme {
        case "dark": return true
        case "light": return false
        default:
            let match = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua])
            return match == .darkAqua
        }
    }

    private func parseHexColor(_ hex: String) -> NSColor? {
        guard hex.hasPrefix("#"), hex.count == 7 else { return nil }
        let hexDigits = String(hex.dropFirst())
        guard let value = UInt32(hexDigits, radix: 16) else { return nil }
        let r = CGFloat((value >> 16) & 0xFF) / 255.0
        let g = CGFloat((value >> 8) & 0xFF) / 255.0
        let b = CGFloat(value & 0xFF) / 255.0
        return NSColor(calibratedRed: r, green: g, blue: b, alpha: 1.0)
    }
}
