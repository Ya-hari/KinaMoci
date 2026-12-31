import AppKit
import Carbon

final class InstallerWindowController: NSWindowController {
    private let statusLabel = NSTextField(wrappingLabelWithString: "")
    private let installButton = NSButton()
    private let openSettingsButton = NSButton()
    private let uninstallButton = NSButton()

    private static let inputMethodId = "com.kinamoci.inputmethod.KinaMoci"

    private static var installDestinationURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Input Methods/KinaMoci.app")
    }

    init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 320),
            styleMask: [.titled, .closable, .miniaturizable],
            backing: .buffered,
            defer: false
        )
        window.title = "KinaMoci-IME セットアップ"
        window.center()
        super.init(window: window)
        setupUI()
        refreshStatus()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private func setupUI() {
        guard let contentView = window?.contentView else { return }

        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0.0"

        let iconView = NSImageView(frame: NSRect(x: 28, y: 224, width: 64, height: 64))
        iconView.image = NSApp.applicationIconImage
        iconView.imageScaling = .scaleProportionallyUpOrDown
        contentView.addSubview(iconView)

        let titleLabel = NSTextField(labelWithString: "KinaMoci-IME for macOS")
        titleLabel.font = NSFont.boldSystemFont(ofSize: 18)
        titleLabel.frame = NSRect(x: 108, y: 258, width: 320, height: 26)
        contentView.addSubview(titleLabel)

        let subtitleLabel = NSTextField(labelWithString: "バージョン \(version) — Rust 製 日本語入力 (IME)")
        subtitleLabel.font = NSFont.systemFont(ofSize: 12)
        subtitleLabel.textColor = .secondaryLabelColor
        subtitleLabel.frame = NSRect(x: 108, y: 234, width: 320, height: 20)
        contentView.addSubview(subtitleLabel)

        statusLabel.font = NSFont.systemFont(ofSize: 13)
        statusLabel.frame = NSRect(x: 28, y: 112, width: 404, height: 104)
        contentView.addSubview(statusLabel)

        installButton.title = "インストールして有効化"
        installButton.bezelStyle = .rounded
        installButton.keyEquivalent = "\r"
        installButton.target = self
        installButton.action = #selector(handleInstall(_:))
        installButton.frame = NSRect(x: 28, y: 64, width: 200, height: 32)
        contentView.addSubview(installButton)

        openSettingsButton.title = "入力ソース設定を開く"
        openSettingsButton.bezelStyle = .rounded
        openSettingsButton.target = self
        openSettingsButton.action = #selector(handleOpenSettings(_:))
        openSettingsButton.frame = NSRect(x: 240, y: 64, width: 192, height: 32)
        contentView.addSubview(openSettingsButton)

        uninstallButton.title = "アンインストール"
        uninstallButton.bezelStyle = .rounded
        uninstallButton.target = self
        uninstallButton.action = #selector(handleUninstall(_:))
        uninstallButton.frame = NSRect(x: 28, y: 22, width: 140, height: 28)
        contentView.addSubview(uninstallButton)

        let quitButton = NSButton()
        quitButton.title = "終了"
        quitButton.bezelStyle = .rounded
        quitButton.target = NSApp
        quitButton.action = #selector(NSApplication.terminate(_:))
        quitButton.frame = NSRect(x: 342, y: 22, width: 90, height: 28)
        contentView.addSubview(quitButton)
    }

    private func refreshStatus() {
        let dest = Self.installDestinationURL
        let installed = FileManager.default.fileExists(atPath: dest.path)
        let hasDict = bundledDataDir() != nil

        if installed {
            statusLabel.stringValue = """
            状態: インストール済み (~/Library/Input Methods/KinaMoci.app)
            辞書: \(hasDict ? "同梱辞書あり" : "未検出")

            「入力ソース設定を開く」から「日本語」→「KinaMoci-IME」が追加されているか確認してください。反映されない場合は一度ログアウトして再ログインすると表示されます。
            """
            installButton.title = "上書きインストール (更新)"
            uninstallButton.isEnabled = true
        } else {
            statusLabel.stringValue = """
            状態: 未インストール
            辞書: \(hasDict ? "同梱辞書あり" : "未検出")

            「インストールして有効化」を押すと、KinaMoci.app を ~/Library/Input Methods/ にコピーして日本語入力メソッドとして登録します。
            """
            installButton.title = "インストールして有効化"
            uninstallButton.isEnabled = false
        }
    }

    @objc private func handleInstall(_ sender: Any?) {
        let fm = FileManager.default
        let sourceURL = Bundle.main.bundleURL.standardizedFileURL
        let destDir = fm.homeDirectoryForCurrentUser.appendingPathComponent("Library/Input Methods")
        let destURL = Self.installDestinationURL.standardizedFileURL

        do {
            try fm.createDirectory(at: destDir, withIntermediateDirectories: true)

            if sourceURL != destURL {
                disableInputSource()
                ServerLauncher.shared.stopServer()
                terminateExistingInputMethod()

                let stagingDir = destDir.appendingPathComponent(".KinaMoci-staging-\(UUID().uuidString)")
                let stagedApp = stagingDir.appendingPathComponent("KinaMoci.app")
                defer { try? fm.removeItem(at: stagingDir) }
                try fm.createDirectory(at: stagingDir, withIntermediateDirectories: true)
                try fm.copyItem(at: sourceURL, to: stagedApp)
                clearQuarantine(at: stagedApp)

                if fm.fileExists(atPath: destURL.path) {
                    _ = try fm.replaceItemAt(destURL, withItemAt: stagedApp)
                } else {
                    try fm.moveItem(at: stagedApp, to: destURL)
                }
            }

            let registerStatus = TISRegisterInputSource(destURL as CFURL)
            let enabled = (registerStatus == noErr) && enableInputSource()

            refreshStatus()

            let alert = NSAlert()
            alert.alertStyle = .informational
            alert.messageText = "インストールが完了しました"
            if enabled {
                alert.informativeText = "KinaMoci-IME を ~/Library/Input Methods/ にインストールし、入力ソースとして有効化しました。\nメニューバーの入力メニューから KinaMoci-IME を選んで使えます。"
            } else {
                alert.informativeText = "KinaMoci-IME を ~/Library/Input Methods/ にインストールしました。\n「システム設定」→「キーボード」→「テキスト入力」→「入力ソース」の「編集」から「日本語」→「KinaMoci-IME」を追加してください。\n一覧に出ない場合は一度ログアウトして再ログインしてください。"
            }
            alert.addButton(withTitle: "OK")
            alert.addButton(withTitle: "入力ソース設定を開く")
            if alert.runModal() == .alertSecondButtonReturn {
                openKeyboardSettings()
            }
        } catch {
            let alert = NSAlert()
            alert.alertStyle = .critical
            alert.messageText = "インストールに失敗しました"
            alert.informativeText = error.localizedDescription
            alert.runModal()
        }
    }

    @objc private func handleUninstall(_ sender: Any?) {
        let confirm = NSAlert()
        confirm.alertStyle = .warning
        confirm.messageText = "KinaMoci-IME をアンインストールしますか？"
        confirm.informativeText = "~/Library/Input Methods/KinaMoci.app を削除し、変換サーバーを停止します。設定ファイルやユーザー辞書 (~/Library/Application Support/KinaMoci) は残ります。"
        confirm.addButton(withTitle: "アンインストール")
        confirm.addButton(withTitle: "キャンセル")
        guard confirm.runModal() == .alertFirstButtonReturn else { return }

        disableInputSource()
        ServerLauncher.shared.stopServer()
        terminateExistingInputMethod()

        let destURL = Self.installDestinationURL
        do {
            if FileManager.default.fileExists(atPath: destURL.path) {
                try FileManager.default.removeItem(at: destURL)
            }
            refreshStatus()
            let done = NSAlert()
            done.messageText = "アンインストールしました"
            done.informativeText = "KinaMoci-IME を削除しました。"
            done.runModal()
        } catch {
            let err = NSAlert()
            err.alertStyle = .critical
            err.messageText = "削除に失敗しました"
            err.informativeText = error.localizedDescription
            err.runModal()
        }
    }

    @objc private func handleOpenSettings(_ sender: Any?) {
        openKeyboardSettings()
    }

    private func openKeyboardSettings() {
        let urls = [
            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
            "x-apple.systempreferences:com.apple.preference.keyboard?InputSources",
        ]
        for u in urls {
            if let url = URL(string: u), NSWorkspace.shared.open(url) {
                return
            }
        }
    }

    private func clearQuarantine(at url: URL) {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/xattr")
        proc.arguments = ["-dr", "com.apple.quarantine", url.path]
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try? proc.run()
        proc.waitUntilExit()
    }

    private func terminateExistingInputMethod() {
        let myPid = ProcessInfo.processInfo.processIdentifier
        let targets = NSRunningApplication.runningApplications(withBundleIdentifier: Self.inputMethodId)
            .filter { $0.processIdentifier != myPid }
        for app in targets {
            app.terminate()
        }
        let deadline = Date().addingTimeInterval(1.0)
        while Date() < deadline && targets.contains(where: { !$0.isTerminated }) {
            usleep(50_000)
        }
        for app in targets where !app.isTerminated {
            app.forceTerminate()
        }
    }

    private func enableInputSource() -> Bool {
        guard let list = TISCreateInputSourceList(nil, true)?.takeRetainedValue() as? [TISInputSource] else {
            return false
        }
        var enabledAny = false
        for source in list {
            guard let ptr = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) else { continue }
            let id = Unmanaged<CFString>.fromOpaque(ptr).takeUnretainedValue() as String
            if id == Self.inputMethodId || id.hasPrefix("\(Self.inputMethodId).") {
                if TISEnableInputSource(source) == noErr {
                    enabledAny = true
                }
            }
        }
        return enabledAny
    }

    private func disableInputSource() {
        guard let list = TISCreateInputSourceList(nil, true)?.takeRetainedValue() as? [TISInputSource] else {
            return
        }
        for source in list {
            guard let ptr = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) else { continue }
            let id = Unmanaged<CFString>.fromOpaque(ptr).takeUnretainedValue() as String
            if id == Self.inputMethodId || id.hasPrefix("\(Self.inputMethodId).") {
                TISDisableInputSource(source)
            }
        }
    }
}
