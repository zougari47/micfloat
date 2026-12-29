// Asks macOS what its documentation leaves open. Temporary.
import AppKit
import Carbon

setbuf(stdout, nil)
let me = CommandLine.arguments[0]
func say(_ text: String) { print(text) }

func run(_ program: String, _ arguments: [String], patience: Double = 10) -> (Int32, String) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: program)
    process.arguments = arguments
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = pipe
    try! process.run()
    let timer = DispatchWorkItem { process.terminate() }
    DispatchQueue.global().asyncAfter(deadline: .now() + patience, execute: timer)
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    timer.cancel()
    return (process.terminationStatus, String(data: data, encoding: .utf8) ?? "?")
}

func register(_ exclusive: Bool) -> (OSStatus, EventHotKeyRef?) {
    var ref: EventHotKeyRef?
    let id = EventHotKeyID(signature: 0x4d696346, id: 1)
    let status = RegisterEventHotKey(46, UInt32(controlKey | optionKey), id,
        GetEventDispatcherTarget(), exclusive ? 1 : 0, &ref)
    return (status, ref)
}

func layoutCode() -> String {
    let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource().takeRetainedValue()
    let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
    return data == nil ? "no layout data" : "layout data"
}

let begin = Date()
func time() -> String { String(format: "%.3f", Date().timeIntervalSince(begin)) }

final class Provider: NSObject, NSPasteboardItemDataProvider {
    var read: Date?
    func pasteboard(_ board: NSPasteboard?, item: NSPasteboardItem, provideDataForType type: NSPasteboard.PasteboardType) {
        read = Date()
        say("  \(time()) asked for \(type.rawValue) on the main thread: \(Thread.isMainThread)")
        item.setString("promised text", forType: type)
    }
    func pasteboardFinishedWithDataProvider(_ board: NSPasteboard) {
        say("  \(time()) finished with the provider, main thread: \(Thread.isMainThread)")
    }
}

func promise(_ board: NSPasteboard, _ provider: Provider) {
    board.clearContents()
    let item = NSPasteboardItem()
    item.setDataProvider(provider, forTypes: [.string])
    item.setString("", forType: .init("org.nspasteboard.TransientType"))
    say("  \(time()) written: \(board.writeObjects([item])), changeCount \(board.changeCount)")
}

func key(_ code: UInt16, _ down: Bool, _ flags: CGEventFlags, repeats: Bool = false) {
    let event = CGEvent(keyboardEventSource: CGEventSource(stateID: .hidSystemState), virtualKey: code, keyDown: down)!
    event.flags = flags
    if repeats { event.setIntegerValueField(.keyboardEventAutorepeat, value: 1) }
    event.post(tap: .cghidEventTap)
    usleep(50000)
}

switch CommandLine.arguments.dropFirst().first {
case "second":
    say("status \(register(true).0), not exclusive \(register(false).0)")
    exit(0)
case "tis":
    Thread.detachNewThread { say(layoutCode()); exit(0) }
    sleep(5)
    exit(3)
default: break
}

say("== permissions")
say("accessibility \(AXIsProcessTrusted()), post \(CGPreflightPostEventAccess()), listen \(CGPreflightListenEventAccess()), secure input \(IsSecureEventInputEnabled())")
say("accessBehavior known: \(NSPasteboard.general.responds(to: NSSelectorFromString("accessBehavior")))")
say("on the main thread: \(layoutCode())")
say("in another thread: \(run(me, ["tis"]))")

say("== hot key")
let (status, ref) = register(true)
say("registered exclusively: \(status)")
say("another process: \(run(me, ["second"]))")
var types = [EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: 5), EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: 6)]
InstallEventHandler(GetEventDispatcherTarget(), { _, event, _ in
    say("  \(time()) hot key event \(GetEventKind(event)) \(GetEventKind(event) == 5 ? "pressed" : "released")")
    return noErr
}, 2, &types, nil, nil)
func pump(_ seconds: Double) {
    let end = Date().addingTimeInterval(seconds)
    while Date() < end {
        var event: EventRef?
        if ReceiveNextEvent(0, nil, 0.1, true, &event) == noErr, let event = event {
            SendEventToEventTarget(event, GetEventDispatcherTarget())
            ReleaseEvent(event)
        }
    }
}
let both: CGEventFlags = [.maskControl, .maskAlternate]
for order in ["key first", "modifiers first"] {
    say(" \(order)")
    Thread.detachNewThread {
        usleep(300000)
        key(59, true, .maskControl); key(58, true, both)
        say("  \(time()) M goes down")
        key(46, true, both); key(46, true, both, repeats: true); key(46, true, both, repeats: true)
        if order == "key first" { say("  \(time()) M goes up"); key(46, false, both) }
        say("  \(time()) modifiers go up")
        key(58, false, .maskControl); key(59, false, [])
        usleep(200000)
        if order != "key first" { say("  \(time()) M goes up"); key(46, false, []) }
    }
    pump(2)
}
UnregisterEventHotKey(ref)
say("another process after giving it back: \(run(me, ["second"]))")

say("== a promise by a thread with a run loop, the main thread blocked")
let general = NSPasteboard.general
let unique = NSPasteboard.withUniqueName()
for board in [unique, general] {
    say(" \(board.name.rawValue)")
    let done = DispatchSemaphore(value: 0)
    let provider = Provider()
    Thread.detachNewThread {
        promise(board, provider)
        let reader = Thread {
            if board === general { say("  \(time()) pbpaste \(run("/usr/bin/pbpaste", [], patience: 4))") }
            else { say("  \(time()) read \(NSPasteboard(name: board.name).string(forType: .string) ?? "nothing")") }
            done.signal()
        }
        reader.start()
        let end = Date().addingTimeInterval(5)
        while provider.read == nil && Date() < end { RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.05)); usleep(1000) }
        say("  \(time()) the thread stops")
    }
    say("  finished: \(done.wait(timeout: .now() + 8) == .success)")
}
say("== a promise with the main run loop running")
let provider = Provider()
Thread.detachNewThread {
    promise(general, provider)
    say("  \(time()) pbpaste \(run("/usr/bin/pbpaste", [], patience: 4))")
}
RunLoop.main.run(until: Date().addingTimeInterval(6))

say("== paste into a dialog")
let pasted = Provider()
Thread.detachNewThread {
    promise(general, pasted)
    Thread.detachNewThread {
        say("  \(time()) dialog \(run("/usr/bin/osascript", ["-e", "display dialog \"probe\" default answer \"\" giving up after 8"], patience: 15))")
    }
    sleep(4)
    say("  \(time()) in front: \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "none"), secure input \(IsSecureEventInputEnabled())")
    key(9, true, .maskCommand); key(9, false, .maskCommand)
    say("  \(time()) Cmd+V sent")
    sleep(1)
    key(36, true, []); key(36, false, [])
}
RunLoop.main.run(until: Date().addingTimeInterval(16))
say("done")
exit(0)
