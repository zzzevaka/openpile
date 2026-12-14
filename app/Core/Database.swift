import Foundation
import SQLite3

/// One connection to an SQLite file, the system's own library.
final class Database {
    private var handle: OpaquePointer?
    private var prepared: [String: OpaquePointer] = [:]

    init(_ file: URL) throws {
        guard sqlite3_open_v2(file.path(percentEncoded: false), &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, nil) == SQLITE_OK
        else { throw failure }
        sqlite3_busy_timeout(handle, 5000)
        try script("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")
        // SQLite's own lower() knows only ASCII.
        sqlite3_create_function_v2(handle, "lower_u", 1, SQLITE_UTF8 | SQLITE_DETERMINISTIC, nil, { context, _, values in
            guard let text = sqlite3_value_text(values![0]) else { return sqlite3_result_null(context) }
            sqlite3_result_text(context, String(cString: text).lowercased(), -1, transient)
        }, nil, nil, nil)
    }

    deinit {
        prepared.values.forEach { sqlite3_finalize($0) }
        sqlite3_close_v2(handle)
    }

    private var failure: CoreError { CoreError(message: "database: \(handle.map { String(cString: sqlite3_errmsg($0)) } ?? "cannot be opened")") }

    /// Several statements without arguments.
    func script(_ sql: String) throws {
        guard sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK else { throw failure }
    }

    /// The number of rows changed. Arguments: String, Int, Bool, Date (kept in ms), or nil.
    @discardableResult
    func run(_ sql: String, _ arguments: Any?...) throws -> Int { try run(sql, arguments: arguments) }

    func run(_ sql: String, arguments: [Any?]) throws -> Int {
        _ = try query(sql, arguments) { _ in }
        return Int(sqlite3_changes(handle))
    }

    func rows<T>(_ sql: String, _ arguments: Any?..., map: (Row) throws -> T) throws -> [T] { try query(sql, arguments, map) }

    func query<T>(_ sql: String, _ arguments: [Any?], _ map: (Row) throws -> T) throws -> [T] {
        let statement = try prepare(sql)
        defer {
            sqlite3_reset(statement)
            sqlite3_clear_bindings(statement)
        }
        for (i, argument) in arguments.enumerated() {
            let at = Int32(i + 1)
            let result = switch argument {
            case let text as String: sqlite3_bind_text(statement, at, text, -1, transient)
            case let yes as Bool: sqlite3_bind_int64(statement, at, yes ? 1 : 0)
            case let number as Int: sqlite3_bind_int64(statement, at, Int64(number))
            case let date as Date: sqlite3_bind_int64(statement, at, Int64((date.timeIntervalSince1970 * 1000).rounded()))
            case nil: sqlite3_bind_null(statement, at)
            default: fatalError("cannot keep \(type(of: argument))")
            }
            guard result == SQLITE_OK else { throw failure }
        }
        var found: [T] = []
        while true {
            switch sqlite3_step(statement) {
            case SQLITE_ROW: found.append(try map(Row(statement: statement)))
            case SQLITE_DONE: return found
            default: throw failure
            }
        }
    }

    private func prepare(_ sql: String) throws -> OpaquePointer {
        if let statement = prepared[sql] { return statement }
        var statement: OpaquePointer?
        guard sqlite3_prepare_v3(handle, sql, -1, UInt32(SQLITE_PREPARE_PERSISTENT), &statement, nil) == SQLITE_OK, let statement else { throw failure }
        prepared[sql] = statement
        return statement
    }

    /// Takes the lock for writing at once: another process may write too, and a transaction that
    /// starts by reading fails if somebody else writes in between.
    func transaction<T>(_ body: () throws -> T) throws -> T {
        try script("BEGIN IMMEDIATE")
        do {
            let result = try body()
            try script("COMMIT")
            return result
        } catch {
            try? script("ROLLBACK")
            throw error
        }
    }

    struct Row {
        fileprivate let statement: OpaquePointer

        func text(_ i: Int32) -> String? { sqlite3_column_text(statement, i).map { String(cString: $0) } }
        func int(_ i: Int32) -> Int? { sqlite3_column_type(statement, i) == SQLITE_NULL ? nil : Int(sqlite3_column_int64(statement, i)) }
        func date(_ i: Int32) -> Date? { int(i).map { Date(timeIntervalSince1970: Double($0) / 1000) } }
    }
}

/// SQLite copies the text.
private let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
