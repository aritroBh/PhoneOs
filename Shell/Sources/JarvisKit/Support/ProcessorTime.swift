import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

/// What this process has computed, and what iOS lets it compute.
public enum ProcessorTime {
    /// Processor time of all threads of this process since it started, in seconds.
    public static func used() -> Double { read(CLOCK_PROCESS_CPUTIME_ID) }

    /// Of the calling thread alone.
    static func usedByThisThread() -> Double { read(CLOCK_THREAD_CPUTIME_ID) }

    private static func read(_ clock: clockid_t) -> Double {
        var time = timespec()
        guard clock_gettime(clock, &time) == 0 else { return 0 }
        return Double(time.tv_sec) + Double(time.tv_nsec) / 1e9
    }

    /// iOS's limit for this process at this moment: this many percent of one processor over this
    /// many seconds. It changes when Jarvis goes behind another app. `nil` when there is none, or
    /// when iOS does not say.
    ///
    /// The call is not public (`libproc_internal.h` in Apple's published sources), so it is looked
    /// up by name, and nothing depends on the answer but a line in the phone test's report.
    public static func limit() -> (percent: Int, seconds: Int)? {
        #if canImport(Darwin)
        typealias Call = @convention(c) (pid_t, UnsafeMutablePointer<Int32>, UnsafeMutablePointer<Int32>) -> Int32
        guard let found = symbol("proc_get_cpumon_params") else { return nil }
        var percent: Int32 = 0, seconds: Int32 = 0
        guard unsafeBitCast(found, to: Call.self)(getpid(), &percent, &seconds) == 0, percent > 0, seconds > 0 else { return nil }
        return (Int(percent), Int(seconds))
        #else
        return nil
        #endif
    }

    /// The memory iOS would still give this process, in bytes; `nil` where the system does not say.
    /// (`os_proc_available_memory` is public on an iPhone and not there on a Mac, so by name too.)
    public static func freeMemory() -> UInt64? {
        #if canImport(Darwin)
        typealias Call = @convention(c) () -> Int
        guard let found = symbol("os_proc_available_memory") else { return nil }
        let free = unsafeBitCast(found, to: Call.self)()
        return free > 0 ? UInt64(free) : nil
        #else
        return nil
        #endif
    }

    /// Asks the system to hold the calling thread to `percent` of a processor, by letting it wait,
    /// for as long as the thread lives. Whether the system took it. Not public either (as `limit`).
    static func holdThisThread(toPercent percent: UInt8, over period: Duration) -> Bool {
        #if canImport(Darwin)
        typealias Call = @convention(c) (UInt8, UInt32) -> Int32
        guard let found = symbol("proc_setthread_cpupercent") else { return false }
        return unsafeBitCast(found, to: Call.self)(percent, UInt32(clamping: period.wholeMilliseconds)) == 0
        #else
        return false
        #endif
    }

    #if canImport(Darwin)
    private static func symbol(_ name: String) -> UnsafeMutableRawPointer? {
        // `RTLD_DEFAULT`: everything that is loaded. Swift does not import the macro.
        dlsym(UnsafeMutableRawPointer(bitPattern: -2), name)
    }
    #endif

    /// When this process was started, on the clock of `RunnerUptimeClock`; `nil` when the system
    /// does not say.
    public static func processStartedMs() -> UInt64? {
        #if canImport(Darwin)
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        guard sysctl(&name, UInt32(name.count), &info, &size, nil, 0) == 0, size > 0 else { return nil }
        // The system gives the time of day; both clocks are read now to translate it.
        let start = info.kp_proc.p_un.__p_starttime
        let ago = Date().timeIntervalSince1970 - (Double(start.tv_sec) + Double(start.tv_usec) / 1e6)
        let now = RunnerUptimeClock.nowMs()
        guard ago >= 0, ago * 1_000 < Double(now) else { return nil }
        return now - UInt64(ago * 1_000)
        #else
        return nil
        #endif
    }

    /// One of the system's own numbers (`sysctl`), `nil` when there is none of that name.
    public static func system(_ name: String) -> Int? {
        #if canImport(Darwin)
        var value: Int64 = 0
        var size = MemoryLayout<Int64>.size
        guard sysctlbyname(name, &value, &size, nil, 0) == 0 else { return nil }
        // Most of them are 32 bits wide; the rest of `value` is still zero then.
        return size == MemoryLayout<Int32>.size ? Int(Int32(truncatingIfNeeded: value)) : Int(value)
        #else
        return nil
        #endif
    }
}
