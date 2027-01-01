import AppKit
import Carbon
import InputMethodKit

private struct TranslatedKey {
    var keyJson: [String: Any]
    var modifiers: KinamociModifiers
    var isToggle: Bool = false
    var isCtrlSpace: Bool = false
}

@objc(KinamociInputController)
final class KinamociInputController: IMKInputController {
    private let ipc = KinamociIpcClient()
    private var retry = RetryPolicy()
    private var mode: KinamociMode = .hiragana
    private var modeKnown: Bool = false
    private var userToggled: Bool = false
    private var hasPreedit: Bool = false
    private var shownPreedit: String = ""
    private var hasNotice: Bool = false
    private var converting: Bool = false
    private var currentSelected: Int = 0
    private var currentCandidateCount: Int = 0
    private var currentCandidatesIsInput: Bool = false
    private var currentCandidatesUnselected: Bool = false
    private var currentAppId: String?

    override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        super.init(server: server, delegate: delegate, client: inputClient)
    }

    override func recognizedEvents(_ sender: Any!) -> Int {
        Int(NSEvent.EventTypeMask.keyDown.rawValue)
    }

    override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        if let client = sender as? IMKTextInput, let bundleId = client.bundleIdentifier(), !bundleId.isEmpty {
            let nextApp = "bundle:\(bundleId.lowercased())"
            if nextApp != currentAppId {
                currentAppId = nextApp
                modeKnown = false
                userToggled = false
                ipc.disconnect()
            }
        }
        retry.reset()
        if !ipc.isConnected {
            DispatchQueue.global(qos: .userInitiated).async {
                ServerLauncher.shared.ensureServerStarted(waitForSocket: false)
            }
        }
        CandidatePanelController.shared.onSelectCandidate = { [weak self] index in
            self?.selectCandidate(at: index)
        }
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        CandidatePanelController.shared.hide()
        hasNotice = false
        super.deactivateServer(sender)
    }

    override func commitComposition(_ sender: Any!) {
        let client = (sender as? IMKTextInput) ?? self.client()
        if hasPreedit {
            if ipc.isConnected, let out = ipc.commit() {
                applyOutput(out, to: client)
                return
            }
            if !shownPreedit.isEmpty {
                client?.insertText(shownPreedit, replacementRange: NSRange(location: NSNotFound, length: 0))
                clearUi(client: client, clearMarkedText: false)
                return
            }
        }
        clearUi(client: client)
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event = event, event.type == .keyDown else {
            return false
        }
        let client = (sender as? IMKTextInput) ?? self.client()

        let flags = event.modifierFlags
        if flags.contains(.command) {
            return false
        }

        if event.keyCode == 104 {
            return switchMode(to: .hiragana, client: client)
        }
        if event.keyCode == 102 {
            return switchMode(to: .direct, client: client)
        }

        guard let translated = translateKey(event) else {
            return false
        }

        if modeKnown && mode == .direct && !hasPreedit && !translated.isToggle && !translated.isCtrlSpace {
            if hasNotice {
                CandidatePanelController.shared.hide()
                hasNotice = false
            }
            return false
        }

        if !ensureConnected() {
            return failOver(translated: translated, client: client)
        }

        if mode == .direct && !hasPreedit && !translated.isToggle && !translated.isCtrlSpace {
            if hasNotice {
                CandidatePanelController.shared.hide()
                hasNotice = false
            }
            return false
        }

        let previousMode = mode
        let noLearning = IsSecureEventInputEnabled()
        guard let out = ipc.sendKey(translated.keyJson, modifiers: translated.modifiers, noLearning: noLearning) else {
            retry.onFailure()
            return failOver(translated: translated, client: client)
        }

        retry.onSuccess()
        if translated.isToggle || (out.mode != nil && out.mode != previousMode) {
            userToggled = true
        }
        applyOutput(out, to: client)
        return out.consumed
    }

    override func menu() -> NSMenu! {
        let menu = NSMenu(title: "KinaMoci")

        let hiraganaItem = NSMenuItem(
            title: "ひらがな入力",
            action: #selector(menuSwitchHiragana(_:)),
            keyEquivalent: ""
        )
        hiraganaItem.target = self
        hiraganaItem.state = (mode == .hiragana) ? .on : .off
        menu.addItem(hiraganaItem)

        let directItem = NSMenuItem(
            title: "直接入力 (英数)",
            action: #selector(menuSwitchDirect(_:)),
            keyEquivalent: ""
        )
        directItem.target = self
        directItem.state = (mode == .direct) ? .on : .off
        menu.addItem(directItem)

        menu.addItem(.separator())

        let openConfigItem = NSMenuItem(
            title: "設定フォルダを開く",
            action: #selector(menuOpenConfigDir(_:)),
            keyEquivalent: ""
        )
        openConfigItem.target = self
        menu.addItem(openConfigItem)

        let restartItem = NSMenuItem(
            title: "変換サーバーを再起動",
            action: #selector(menuRestartServer(_:)),
            keyEquivalent: ""
        )
        restartItem.target = self
        menu.addItem(restartItem)

        menu.addItem(.separator())

        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0.0"
        let aboutItem = NSMenuItem(title: "KinaMoci-IME v\(version)", action: nil, keyEquivalent: "")
        aboutItem.isEnabled = false
        menu.addItem(aboutItem)

        return menu
    }

    @objc private func menuSwitchHiragana(_ sender: Any?) {
        _ = switchMode(to: .hiragana, client: self.client())
    }

    @objc private func menuSwitchDirect(_ sender: Any?) {
        _ = switchMode(to: .direct, client: self.client())
    }

    @objc private func menuOpenConfigDir(_ sender: Any?) {
        let supportDir: URL
        if let xdg = ProcessInfo.processInfo.environment["XDG_CONFIG_HOME"], !xdg.isEmpty {
            supportDir = URL(fileURLWithPath: xdg).appendingPathComponent("kinamoci")
        } else {
            supportDir = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Library/Application Support/KinaMoci")
        }
        try? FileManager.default.createDirectory(at: supportDir, withIntermediateDirectories: true)
        NSWorkspace.shared.open(supportDir)
    }

    @objc private func menuRestartServer(_ sender: Any?) {
        commitComposition(self.client())
        ipc.disconnect()
        retry.reset()
        DispatchQueue.global(qos: .userInitiated).async {
            ServerLauncher.shared.restartServer()
        }
    }

    private func switchMode(to target: KinamociMode, client: IMKTextInput?) -> Bool {
        if !ensureConnected() {
            if hasPreedit && !shownPreedit.isEmpty {
                client?.insertText(shownPreedit, replacementRange: NSRange(location: NSNotFound, length: 0))
                clearUi(client: client, clearMarkedText: false)
            } else {
                clearUi(client: client)
            }
            mode = target
            modeKnown = true
            userToggled = true
            return true
        }
        userToggled = true
        if target == .direct && hasPreedit {
            if let out = ipc.commit() {
                applyOutput(out, to: client)
            } else if !shownPreedit.isEmpty {
                client?.insertText(shownPreedit, replacementRange: NSRange(location: NSNotFound, length: 0))
                clearUi(client: client, clearMarkedText: false)
            } else {
                clearUi(client: client)
            }
        }
        if mode != target {
            if let out = ipc.sendKey(["kind": "toggle_mode"], modifiers: KinamociModifiers()) {
                applyOutput(out, to: client)
            } else {
                mode = target
                modeKnown = true
            }
        }
        return true
    }

    private func ensureConnected() -> Bool {
        if ipc.isConnected {
            return true
        }
        guard retry.canTry() else {
            return false
        }
        if !ipc.connect(appId: currentAppId) {
            retry.onFailure()
            DispatchQueue.global(qos: .userInitiated).async {
                ServerLauncher.shared.ensureServerStarted(waitForSocket: false)
            }
            return false
        }
        retry.onSuccess()
        let serverMode = ipc.initialMode ?? .hiragana
        if userToggled {
            if serverMode != mode {
                if let out = ipc.sendKey(["kind": "toggle_mode"], modifiers: KinamociModifiers()),
                   let newMode = out.mode
                {
                    mode = newMode
                }
            }
        } else {
            mode = serverMode
        }
        modeKnown = true
        return true
    }

    private func failOver(translated: TranslatedKey, client: IMKTextInput?) -> Bool {
        let hadPreedit = hasPreedit
        if hadPreedit && !shownPreedit.isEmpty {
            client?.insertText(shownPreedit, replacementRange: NSRange(location: NSNotFound, length: 0))
            clearUi(client: client, clearMarkedText: false)
        } else {
            clearUi(client: client)
        }
        guard hadPreedit else {
            return false
        }
        let kind = translated.keyJson["kind"] as? String
        let isPlainChar = kind == "char" && !translated.modifiers.ctrl && !translated.modifiers.alt
        return !isPlainChar
    }

    private func clearUi(client: IMKTextInput?, clearMarkedText: Bool = true) {
        let shouldClearMarked = hasPreedit && clearMarkedText
        hasPreedit = false
        shownPreedit = ""
        hasNotice = false
        converting = false
        currentSelected = 0
        currentCandidateCount = 0
        currentCandidatesIsInput = false
        currentCandidatesUnselected = false
        if shouldClearMarked {
            client?.setMarkedText(
                NSAttributedString(string: ""),
                selectionRange: NSRange(location: 0, length: 0),
                replacementRange: NSRange(location: NSNotFound, length: 0)
            )
        }
        CandidatePanelController.shared.hide()
    }

    private func applyOutput(_ out: KinamociOutput, to client: IMKTextInput?) {
        if let newMode = out.mode {
            mode = newMode
            modeKnown = true
        }

        if let committed = out.committed, !committed.isEmpty {
            client?.insertText(committed, replacementRange: NSRange(location: NSNotFound, length: 0))
        }

        if let preedit = out.preedit, !preedit.text.isEmpty {
            hasPreedit = true
            shownPreedit = preedit.text
            converting = preedit.converting
            let attrStr = buildMarkedText(preedit: preedit, candidates: out.candidates)
            let cursorUtf16 = codepointOffsetToUTF16(preedit.text, codepoints: preedit.cursor)
            client?.setMarkedText(
                attrStr,
                selectionRange: NSRange(location: cursorUtf16, length: 0),
                replacementRange: NSRange(location: NSNotFound, length: 0)
            )
        } else {
            if hasPreedit {
                client?.setMarkedText(
                    NSAttributedString(string: ""),
                    selectionRange: NSRange(location: 0, length: 0),
                    replacementRange: NSRange(location: NSNotFound, length: 0)
                )
            }
            hasPreedit = false
            shownPreedit = ""
            converting = false
        }

        let hasItems = !(out.candidates?.items.isEmpty ?? true)
        let noticePresent = !(out.notice?.isEmpty ?? true)
        if hasItems || noticePresent {
            hasNotice = noticePresent
            currentSelected = out.candidates?.selected ?? 0
            currentCandidateCount = out.candidates?.items.count ?? 0
            currentCandidatesIsInput = out.candidates?.isInput ?? false
            currentCandidatesUnselected = out.candidates?.unselected ?? false
            let caretRect = queryCaretRect(client: client, preedit: out.preedit, candidates: out.candidates)
            CandidatePanelController.shared.show(candidates: out.candidates, notice: out.notice, caretRect: caretRect)
        } else {
            hasNotice = false
            currentCandidateCount = 0
            currentCandidatesIsInput = false
            currentCandidatesUnselected = false
            CandidatePanelController.shared.hide()
        }
    }

    private func buildMarkedText(preedit: KinamociPreedit, candidates: KinamociCandidates?) -> NSAttributedString {
        let fullRange = NSRange(location: 0, length: (preedit.text as NSString).length)
        let attr = NSMutableAttributedString(string: preedit.text)
        attr.addAttribute(.underlineStyle, value: NSUnderlineStyle.single.rawValue, range: fullRange)

        if preedit.converting, let c = candidates, c.clauseLen > 0 {
            let start = codepointOffsetToUTF16(preedit.text, codepoints: c.clauseStart)
            let end = codepointOffsetToUTF16(preedit.text, codepoints: c.clauseStart + c.clauseLen)
            if end > start && end <= fullRange.length {
                let clauseRange = NSRange(location: start, length: end - start)
                attr.addAttribute(.underlineStyle, value: NSUnderlineStyle.thick.rawValue, range: clauseRange)
            }
        }
        return attr
    }

    private func queryCaretRect(
        client: IMKTextInput?,
        preedit: KinamociPreedit?,
        candidates: KinamociCandidates?
    ) -> NSRect {
        var rect = NSRect.zero
        if let client = client {
            var charIdx = 0
            if let p = preedit, !p.text.isEmpty, let c = candidates {
                charIdx = codepointOffsetToUTF16(p.text, codepoints: c.clauseStart)
            }
            _ = client.attributes(forCharacterIndex: charIdx, lineHeightRectangle: &rect)
            if rect.width == 0 && rect.height == 0 {
                _ = client.attributes(forCharacterIndex: 0, lineHeightRectangle: &rect)
            }
        }
        if rect.origin == .zero && rect.size == .zero {
            let mouse = NSEvent.mouseLocation
            return NSRect(x: mouse.x, y: mouse.y, width: 1, height: 18)
        }
        return rect
    }

    private func failOverCandidateClick(client: IMKTextInput?) {
        retry.onFailure()
        if hasPreedit && !shownPreedit.isEmpty {
            client?.insertText(shownPreedit, replacementRange: NSRange(location: NSNotFound, length: 0))
            clearUi(client: client, clearMarkedText: false)
        } else {
            clearUi(client: client)
        }
    }

    private func selectCandidate(at index: Int) {
        guard ensureConnected(), index >= 0, index < currentCandidateCount else { return }
        let noLearning = IsSecureEventInputEnabled()
        let client = self.client()
        if converting {
            if index > currentSelected {
                for _ in 0..<(index - currentSelected) {
                    guard let out = ipc.sendKey(["kind": "down"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                        failOverCandidateClick(client: client)
                        return
                    }
                    applyOutput(out, to: client)
                }
            } else if index < currentSelected {
                for _ in 0..<(currentSelected - index) {
                    guard let out = ipc.sendKey(["kind": "up"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                        failOverCandidateClick(client: client)
                        return
                    }
                    applyOutput(out, to: client)
                }
            }
            guard let out = ipc.sendKey(["kind": "enter"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                failOverCandidateClick(client: client)
                return
            }
            applyOutput(out, to: client)
        } else if currentCandidatesIsInput {
            if currentCandidatesUnselected {
                for _ in 0...(index) {
                    guard let out = ipc.sendKey(["kind": "down"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                        failOverCandidateClick(client: client)
                        return
                    }
                    applyOutput(out, to: client)
                }
            } else if index > currentSelected {
                for _ in 0..<(index - currentSelected) {
                    guard let out = ipc.sendKey(["kind": "down"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                        failOverCandidateClick(client: client)
                        return
                    }
                    applyOutput(out, to: client)
                }
            } else if index < currentSelected {
                for _ in 0..<(currentSelected - index) {
                    guard let out = ipc.sendKey(["kind": "up"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                        failOverCandidateClick(client: client)
                        return
                    }
                    applyOutput(out, to: client)
                }
            }
            guard let out = ipc.sendKey(["kind": "enter"], modifiers: KinamociModifiers(), noLearning: noLearning) else {
                failOverCandidateClick(client: client)
                return
            }
            applyOutput(out, to: client)
        }
    }

    private func translateKey(_ event: NSEvent) -> TranslatedKey? {
        let flags = event.modifierFlags
        let mods = KinamociModifiers(
            ctrl: flags.contains(.control),
            alt: flags.contains(.option),
            shift: flags.contains(.shift),
            keypad: flags.contains(.numericPad)
        )

        let isCtrlSpace = event.keyCode == 49 && mods.ctrl && !mods.alt && !mods.shift
        if !hasPreedit && (mods.ctrl || mods.alt) && !isCtrlSpace {
            return nil
        }

        switch event.keyCode {
        case 49:
            return TranslatedKey(
                keyJson: ["kind": "space"],
                modifiers: mods,
                isToggle: false,
                isCtrlSpace: isCtrlSpace
            )
        case 36, 76:
            return TranslatedKey(keyJson: ["kind": "enter"], modifiers: mods)
        case 51:
            return TranslatedKey(keyJson: ["kind": "backspace"], modifiers: mods)
        case 117:
            return TranslatedKey(keyJson: ["kind": "delete"], modifiers: mods)
        case 53:
            return TranslatedKey(keyJson: ["kind": "escape"], modifiers: mods)
        case 48:
            return TranslatedKey(keyJson: ["kind": "tab"], modifiers: mods)
        case 123:
            return TranslatedKey(keyJson: ["kind": "left"], modifiers: mods)
        case 124:
            return TranslatedKey(keyJson: ["kind": "right"], modifiers: mods)
        case 126:
            return TranslatedKey(keyJson: ["kind": "up"], modifiers: mods)
        case 125:
            return TranslatedKey(keyJson: ["kind": "down"], modifiers: mods)
        case 115:
            return TranslatedKey(keyJson: ["kind": "home"], modifiers: mods)
        case 119:
            return TranslatedKey(keyJson: ["kind": "end"], modifiers: mods)
        case 116:
            return TranslatedKey(keyJson: ["kind": "page_up"], modifiers: mods)
        case 121:
            return TranslatedKey(keyJson: ["kind": "page_down"], modifiers: mods)
        case 98:
            return TranslatedKey(keyJson: ["kind": "f7"], modifiers: mods)
        default:
            break
        }

        let chars = mods.ctrl ? event.charactersIgnoringModifiers : event.characters
        if let chars = chars, chars.unicodeScalars.count == 1, let scalar = chars.unicodeScalars.first {
            if scalar.value >= 0x20 && scalar.value != 0x7F {
                if scalar.value < 0xF700 || scalar.value > 0xF8FF {
                    return TranslatedKey(
                        keyJson: ["kind": "char", "char": String(scalar)],
                        modifiers: mods
                    )
                }
            }
        }

        if hasPreedit {
            return TranslatedKey(keyJson: ["kind": "other"], modifiers: mods)
        }
        return nil
    }
}
