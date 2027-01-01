import Darwin
import Foundation

enum KinamociMode: String {
    case hiragana
    case direct
}

struct KinamociModifiers {
    var ctrl: Bool = false
    var alt: Bool = false
    var shift: Bool = false
    var keypad: Bool = false

    func toDict() -> [String: Any] {
        [
            "ctrl": ctrl,
            "alt": alt,
            "shift": shift,
            "keypad": keypad,
        ]
    }
}

struct KinamociPreedit {
    var text: String
    var cursor: Int
    var converting: Bool
}

struct KinamociWindowLook {
    var theme: String = "light"
    var accent: String = "#8A3B3B"
    var cornerRadius: Int = 16
    var fontSize: Int = 17
    var pageSize: Int = 9
    var showReading: Bool = false
}

struct KinamociCandidates {
    var items: [String]
    var selected: Int
    var clauseStart: Int
    var clauseLen: Int
    var isInput: Bool
    var predictionStart: Int
    var unselected: Bool
    var learned: Bool
    var reading: String
    var look: KinamociWindowLook
}

struct KinamociOutput {
    var consumed: Bool = false
    var committed: String?
    var preedit: KinamociPreedit?
    var notice: String?
    var mode: KinamociMode?
    var candidates: KinamociCandidates?
}

func codepointOffsetToUTF16(_ text: String, codepoints: Int) -> Int {
    if codepoints <= 0 {
        return 0
    }
    var utf16Count = 0
    var cpCount = 0
    for scalar in text.unicodeScalars {
        if cpCount >= codepoints {
            break
        }
        utf16Count += scalar.utf16.count
        cpCount += 1
    }
    return utf16Count
}

func defaultImeSocketPath() -> (path: String, isDefault: Bool) {
    if let overridePath = ProcessInfo.processInfo.environment["KINAMOCI_IME_SOCKET"], !overridePath.isEmpty {
        return (overridePath, false)
    }
    if let xdgRuntime = ProcessInfo.processInfo.environment["XDG_RUNTIME_DIR"],
       !xdgRuntime.isEmpty,
       xdgRuntime.hasPrefix("/")
    {
        return ((xdgRuntime as NSString).appendingPathComponent("kinamoci/ime.sock"), true)
    }
    return ("/tmp/kinamoci-\(geteuid())/ime.sock", true)
}

func validatePrivateDir(_ dirPath: String) -> Bool {
    var st = stat()
    if Darwin.lstat(dirPath, &st) != 0 {
        return false
    }
    let fileType = st.st_mode & S_IFMT
    if fileType != S_IFDIR {
        return false
    }
    if st.st_uid != geteuid() {
        return false
    }
    let perms = st.st_mode & 0o7777
    return perms == 0o700
}

func bundledServerPath() -> String? {
    let url = Bundle.main.bundleURL
        .appendingPathComponent("Contents/MacOS/kinamoci-server")
    if FileManager.default.isExecutableFile(atPath: url.path) {
        return url.path
    }
    return nil
}

func bundledCtlPath() -> String? {
    let url = Bundle.main.bundleURL
        .appendingPathComponent("Contents/MacOS/kinamoci-ctl")
    if FileManager.default.isExecutableFile(atPath: url.path) {
        return url.path
    }
    return nil
}

func bundledDataDir() -> String? {
    let url = Bundle.main.bundleURL
        .appendingPathComponent("Contents/Resources/data")
    var isDir: ObjCBool = false
    if FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), isDir.boolValue {
        return url.path
    }
    return nil
}

final class ServerLauncher {
    static let shared = ServerLauncher()
    private let lock = NSLock()
    private var lastLaunchAttempt: Date = .distantPast

    func ensureServerStarted(waitForSocket: Bool = false) {
        let resolved = defaultImeSocketPath()
        if isSocketReachable(resolved.path, validateParent: resolved.isDefault) {
            return
        }

        lock.lock()
        let now = Date()
        let shouldSpawn = now.timeIntervalSince(lastLaunchAttempt) > 2.0
        if shouldSpawn {
            lastLaunchAttempt = now
        }
        lock.unlock()

        if shouldSpawn {
            spawnBundledServer()
        }

        if waitForSocket {
            for _ in 0..<20 {
                if isSocketReachable(resolved.path, validateParent: resolved.isDefault) {
                    return
                }
                usleep(50_000)
            }
        }
    }

    func restartServer() {
        stopServer()
        usleep(200_000)
        lock.lock()
        lastLaunchAttempt = .distantPast
        lock.unlock()
        ensureServerStarted(waitForSocket: true)
    }

    func stopServer() {
        if let ctlPath = bundledCtlPath() {
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: ctlPath)
            proc.arguments = ["stop"]
            proc.standardOutput = FileHandle.nullDevice
            proc.standardError = FileHandle.nullDevice
            try? proc.run()
            proc.waitUntilExit()
        }
    }

    private func spawnBundledServer() {
        guard let serverPath = bundledServerPath() else {
            return
        }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: serverPath)
        var args: [String] = []
        if let dataDir = bundledDataDir() {
            args.append(contentsOf: ["--data-dir", dataDir])
        }
        proc.arguments = args
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        try? proc.run()
    }

    private func isSocketReachable(_ path: String, validateParent: Bool) -> Bool {
        if validateParent {
            let parentDir = (path as NSString).deletingLastPathComponent
            guard !parentDir.isEmpty, validatePrivateDir(parentDir) else {
                return false
            }
        }
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        if fd < 0 { return false }
        defer { Darwin.close(fd) }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = path.utf8CString
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard pathBytes.count <= maxLen else { return false }
        withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: maxLen) { dst in
                for i in 0..<pathBytes.count {
                    dst[i] = pathBytes[i]
                }
            }
        }
        let addrLen = socklen_t(MemoryLayout<sockaddr_un>.size)
        let rc = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(fd, sa, addrLen)
            }
        }
        return rc == 0
    }
}

struct RetryPolicy {
    static let quickRetries = 3
    static let retryDelays: [TimeInterval] = [5, 30, 60]

    private var failures: Int = 0
    private var nextTry: Date = .distantPast

    func canTry(now: Date = Date()) -> Bool {
        now >= nextTry
    }

    mutating func onSuccess() {
        failures = 0
        nextTry = .distantPast
    }

    mutating func onFailure(now: Date = Date()) {
        failures += 1
        if failures <= Self.quickRetries {
            nextTry = .distantPast
            return
        }
        let idx = min(failures - Self.quickRetries - 1, Self.retryDelays.count - 1)
        nextTry = now.addingTimeInterval(Self.retryDelays[idx])
    }

    mutating func reset() {
        failures = 0
        nextTry = .distantPast
    }
}

final class KinamociIpcClient {
    private static let maxFrameBytes: UInt32 = 1024 * 1024
    private static let protocolVersion: Int = 1

    private let socketPath: String
    private let validateParentDir: Bool
    private let timeoutMs: Int
    private var fd: Int32 = -1
    private var sessionId: UInt64 = 0
    private var nextId: UInt64 = 1
    private(set) var initialMode: KinamociMode?

    var isConnected: Bool {
        fd >= 0 && sessionId != 0
    }

    init(socketPath: String? = nil, timeoutMs: Int = 200) {
        if let socketPath = socketPath {
            self.socketPath = socketPath
            self.validateParentDir = false
        } else {
            let resolved = defaultImeSocketPath()
            self.socketPath = resolved.path
            self.validateParentDir = resolved.isDefault
        }
        self.timeoutMs = timeoutMs
    }

    deinit {
        disconnect()
    }

    private func closeFd() {
        if fd >= 0 {
            Darwin.close(fd)
            fd = -1
        }
        sessionId = 0
        initialMode = nil
        nextId = 1
    }

    func connect(appId: String?) -> Bool {
        closeFd()

        if validateParentDir {
            let parentDir = (socketPath as NSString).deletingLastPathComponent
            guard !parentDir.isEmpty, validatePrivateDir(parentDir) else {
                return false
            }
        }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = socketPath.utf8CString
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard pathBytes.count <= maxLen else {
            return false
        }

        let sock = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        if sock < 0 {
            return false
        }

        var noSigPipe: Int32 = 1
        var tv = timeval(tv_sec: timeoutMs / 1000, tv_usec: Int32((timeoutMs % 1000) * 1000))
        if Darwin.setsockopt(sock, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size)) != 0
            || Darwin.setsockopt(sock, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size)) != 0
            || Darwin.setsockopt(sock, SOL_SOCKET, SO_SNDTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size)) != 0
        {
            Darwin.close(sock)
            return false
        }

        withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: maxLen) { dst in
                for i in 0..<pathBytes.count {
                    dst[i] = pathBytes[i]
                }
            }
        }

        let addrLen = socklen_t(MemoryLayout<sockaddr_un>.size)
        let rc = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(sock, sa, addrLen)
            }
        }
        if rc != 0 {
            Darwin.close(sock)
            return false
        }
        fd = sock

        let clientVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0.0"
        var helloParams: [String: Any] = [
            "protocol": Self.protocolVersion,
            "client": "kinamoci-macos",
            "client_version": clientVersion,
        ]
        if let appId = appId, !appId.isEmpty {
            helloParams["app"] = appId
        }
        guard call(method: "Hello", params: helloParams) != nil else {
            closeFd()
            return false
        }

        guard let created = call(method: "CreateSession", params: [:]),
              let sid = (created["session"] as? NSNumber)?.uint64Value
        else {
            closeFd()
            return false
        }
        sessionId = sid
        if let modeStr = created["mode"] as? String {
            initialMode = KinamociMode(rawValue: modeStr)
        }
        return true
    }

    func disconnect() {
        if fd >= 0 && sessionId != 0 {
            _ = call(method: "DeleteSession", params: ["session": sessionId])
        }
        closeFd()
    }

    func sendKey(_ keyJson: [String: Any], modifiers: KinamociModifiers, noLearning: Bool = false) -> KinamociOutput? {
        guard isConnected else { return nil }
        let params: [String: Any] = [
            "session": sessionId,
            "key": keyJson,
            "modifiers": modifiers.toDict(),
            "no_learning": noLearning,
        ]
        guard let result = call(method: "SendKey", params: params) else {
            return nil
        }
        return parseOutput(result)
    }

    func commit() -> KinamociOutput? {
        guard isConnected else { return nil }
        guard let result = call(method: "Commit", params: ["session": sessionId]) else {
            return nil
        }
        return parseOutput(result)
    }

    @discardableResult
    func reset() -> Bool {
        guard isConnected else { return false }
        return call(method: "Reset", params: ["session": sessionId]) != nil
    }

    private func writeAll(_ bytes: [UInt8]) -> Bool {
        var sent = 0
        let total = bytes.count
        return bytes.withUnsafeBytes { rawBuf in
            guard let base = rawBuf.baseAddress else { return false }
            while sent < total {
                let n = Darwin.send(fd, base.advanced(by: sent), total - sent, 0)
                if n < 0 {
                    if errno == EINTR { continue }
                    return false
                }
                if n == 0 { return false }
                sent += n
            }
            return true
        }
    }

    private func readExact(_ count: Int) -> [UInt8]? {
        var buf = [UInt8](repeating: 0, count: count)
        var got = 0
        let ok = buf.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress else { return false }
            while got < count {
                let n = Darwin.recv(fd, base.advanced(by: got), count - got, 0)
                if n < 0 {
                    if errno == EINTR { continue }
                    return false
                }
                if n == 0 { return false }
                got += n
            }
            return true
        }
        return ok ? buf : nil
    }

    private func call(method: String, params: [String: Any]) -> [String: Any]? {
        guard fd >= 0 else { return nil }
        let reqId = nextId
        nextId += 1

        let reqObj: [String: Any] = [
            "id": reqId,
            "method": method,
            "params": params,
        ]
        guard let bodyData = try? JSONSerialization.data(withJSONObject: reqObj, options: []) else {
            return nil
        }
        if UInt32(bodyData.count) > Self.maxFrameBytes {
            return nil
        }
        let len = UInt32(bodyData.count)
        let header: [UInt8] = [
            UInt8(len & 0xFF),
            UInt8((len >> 8) & 0xFF),
            UInt8((len >> 16) & 0xFF),
            UInt8((len >> 24) & 0xFF),
        ]
        if !writeAll(header) || !writeAll([UInt8](bodyData)) {
            closeFd()
            return nil
        }

        guard let respHeader = readExact(4) else {
            closeFd()
            return nil
        }
        let respLen = UInt32(respHeader[0])
            | (UInt32(respHeader[1]) << 8)
            | (UInt32(respHeader[2]) << 16)
            | (UInt32(respHeader[3]) << 24)
        if respLen == 0 || respLen > Self.maxFrameBytes {
            closeFd()
            return nil
        }
        guard let respBytes = readExact(Int(respLen)) else {
            closeFd()
            return nil
        }
        guard let parsed = try? JSONSerialization.jsonObject(with: Data(respBytes), options: []) as? [String: Any] else {
            closeFd()
            return nil
        }
        if let err = parsed["error"], !(err is NSNull) {
            closeFd()
            return nil
        }
        guard let respId = (parsed["id"] as? NSNumber)?.uint64Value,
              respId == reqId,
              let result = parsed["result"] as? [String: Any]
        else {
            closeFd()
            return nil
        }
        return result
    }

    private func parseOutput(_ result: [String: Any]) -> KinamociOutput {
        var out = KinamociOutput()
        out.consumed = (result["consumed"] as? Bool) ?? false
        if let committed = result["committed"] as? String {
            out.committed = committed
        }
        if let p = result["preedit"] as? [String: Any] {
            let text = (p["text"] as? String) ?? ""
            let cursor = (p["cursor"] as? Int) ?? 0
            let converting = ((p["state"] as? String) ?? "input") == "converting"
            out.preedit = KinamociPreedit(text: text, cursor: cursor, converting: converting)
        }
        if let notice = result["notice"] as? String {
            out.notice = notice
        }
        if let modeStr = result["mode"] as? String {
            out.mode = KinamociMode(rawValue: modeStr)
        }
        if let c = result["candidates"] as? [String: Any] {
            let items = (c["items"] as? [String]) ?? []
            let selected = (c["selected"] as? Int) ?? 0
            let clauseStart = (c["clause_start"] as? Int) ?? 0
            let clauseLen = (c["clause_len"] as? Int) ?? 0
            let isInput = ((c["kind"] as? String) ?? "conversion") == "input"
            let predictionStart = (c["prediction_start"] as? Int) ?? 0
            let unselected = (c["unselected"] as? Bool) ?? false
            let learned = (c["learned"] as? Bool) ?? false
            let reading = (c["reading"] as? String) ?? ""
            var look = KinamociWindowLook()
            if let l = c["look"] as? [String: Any] {
                if let theme = l["theme"] as? String { look.theme = theme }
                if let accent = l["accent"] as? String { look.accent = accent }
                if let cr = l["corner_radius"] as? Int { look.cornerRadius = max(0, min(16, cr)) }
                if let fs = l["font_size"] as? Int { look.fontSize = max(12, min(22, fs)) }
                if let ps = l["page_size"] as? Int { look.pageSize = max(1, min(9, ps)) }
                if let sr = l["show_reading"] as? Bool { look.showReading = sr }
            }
            out.candidates = KinamociCandidates(
                items: items,
                selected: selected,
                clauseStart: clauseStart,
                clauseLen: clauseLen,
                isInput: isInput,
                predictionStart: predictionStart,
                unselected: unselected,
                learned: learned,
                reading: reading,
                look: look
            )
        }
        return out
    }
}
