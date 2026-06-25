public struct LogPouchStatus {
    public let enabled: Bool
    public let queueDepth: UInt32
    public let droppedLogCount: UInt64
    public let lastError: String?

    init(ffi: FfiStatus) {
        enabled = ffi.enabled
        queueDepth = ffi.queueDepth
        droppedLogCount = ffi.droppedLogCount
        lastError = ffi.lastError
    }
}
