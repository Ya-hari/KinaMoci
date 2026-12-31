import AppKit
import InputMethodKit

private final class InstallerAppDelegate: NSObject, NSApplicationDelegate {
    private var controller: InstallerWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        let wc = InstallerWindowController()
        controller = wc
        wc.showWindow(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

private func isRunningAsInstalledInputMethod() -> Bool {
    if CommandLine.arguments.contains("--ime-server") {
        return true
    }
    if CommandLine.arguments.contains("--installer") {
        return false
    }
    let path = (Bundle.main.bundlePath as NSString).standardizingPath
    let homeInputMethods = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Input Methods").path + "/"
    return path.hasPrefix("/Library/Input Methods/") || path.hasPrefix(homeInputMethods)
}

let app = NSApplication.shared

if isRunningAsInstalledInputMethod() {
    DispatchQueue.global(qos: .userInitiated).async {
        ServerLauncher.shared.ensureServerStarted(waitForSocket: false)
    }

    let connectionName = Bundle.main.object(forInfoDictionaryKey: "InputMethodConnectionName") as? String
        ?? "KinaMoci_Connection"
    let bundleId = Bundle.main.bundleIdentifier ?? "com.kinamoci.inputmethod.KinaMoci"
    guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleId) else {
        exit(1)
    }
    withExtendedLifetime(server) {
        app.run()
    }
} else {
    let delegate = InstallerAppDelegate()
    app.delegate = delegate
    withExtendedLifetime(delegate) {
        app.run()
    }
}
