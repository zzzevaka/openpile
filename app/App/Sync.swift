import CloudKit
import os

/// Carries the changes of the notes between the devices of one Apple Account, through the user's
/// own iCloud. What is sent and which version wins: see `Replica`.
final class Sync: CKSyncEngineDelegate, @unchecked Sendable {
    private let storage: Storage
    private let files: URL
    /// Something has come in. Files to remove. Waited for: iOS may suspend the app as soon as a push is handled.
    private let changed: @MainActor ([String]) async -> Void
    private let database: CKDatabase
    private var engine: CKSyncEngine!

    private static let zone = CKRecordZone.ID(zoneName: "Notes")
    private static let type = "Record"
    /// Without what is in the notes: log show --info --predicate 'subsystem == "app.putonstack"'
    private static let log = Logger(subsystem: "app.putonstack", category: "sync")

    /// Nil in a build without iCloud, see docs/DEVELOPMENT.md: CloudKit would end the app.
    init?(storage: Storage, files: URL, changed: @escaping @MainActor ([String]) async -> Void) {
        guard let container = Bundle.main.object(forInfoDictionaryKey: "ICloudContainer") as? String, !container.isEmpty,
              ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil else { return nil }
        (self.storage, self.files, self.changed) = (storage, files, changed)
        database = CKContainer(identifier: container).privateCloudDatabase
        // The version of a record on one server says nothing on another: it would look as if all notes had been deleted there.
        let environment = Bundle.main.object(forInfoDictionaryKey: "ICloudEnvironment") as? String ?? ""
        do { try storage.use(server: "\(container) \(environment)") } catch {
            Self.log.error("\(error, privacy: .public)")
            return nil
        }
        let state = try? storage.state("engine").map { try JSONDecoder().decode(CKSyncEngine.State.Serialization.self, from: Data($0.utf8)) }
        engine = CKSyncEngine(.init(database: database, stateSerialization: state, delegate: self))
        push()
    }

    /// Hands over what has changed here. The engine sends it when it can, soon as a rule.
    func push() {
        guard let unsent = try? storage.unsent(), !unsent.isEmpty else { return }
        if (try? storage.state("zone")) == nil { engine.state.add(pendingDatabaseChanges: [.saveZone(CKRecordZone(zoneID: Self.zone))]) }
        engine.state.add(pendingRecordZoneChanges: unsent.map { name, exists in
            let id = CKRecord.ID(recordName: name, zoneID: Self.zone)
            return exists ? .saveRecord(id) : .deleteRecord(id)
        })
    }

    /// Asks now, without waiting for a word from the server.
    func fetch() {
        Task {
            do {
                try await engine.fetchChanges()
                try await fetchMissed()
            } catch { Self.log.error("fetch: \(error, privacy: .public)") }
        }
    }

    // MARK: CKSyncEngineDelegate

    func handleEvent(_ event: CKSyncEngine.Event, syncEngine _: CKSyncEngine) async {
        do {
            if case .stateUpdate = event {} else { Self.log.info("\(event, privacy: .public)") }
            switch event {
            case .stateUpdate(let update):
                try storage.setState("engine", String(decoding: try JSONEncoder().encode(update.stateSerialization), as: UTF8.self))
            case .accountChange(let change):
                // Signed out: the notes stay here.
                if case .signOut = change.changeType { return }
                try sendEverything()
            case .fetchedDatabaseChanges(let changes):
                for deletion in changes.deletions where deletion.zoneID == Self.zone {
                    try storage.setState("zone", nil)
                    // Deleted in the settings of iCloud: the notes here stay, but do not go there by themselves.
                    if deletion.reason == .encryptedDataReset { try sendEverything() } else { try storage.forgetServer() }
                }
            case .fetchedRecordZoneChanges(let changes): try await take(changes)
            case .sentDatabaseChanges(let sent):
                for failed in sent.failedZoneSaves { Self.log.error("zone: \(failed.error, privacy: .public)") }
                if sent.savedZones.contains(where: { $0.zoneID == Self.zone }) { try storage.setState("zone", "saved") }
            case .sentRecordZoneChanges(let sent): try await finish(sent)
            default: break
            }
        } catch {
            Self.log.error("\(error, privacy: .public)")
        }
    }

    func nextRecordZoneChangeBatch(_ context: CKSyncEngine.SendChangesContext, syncEngine engine: CKSyncEngine) async -> CKSyncEngine.RecordZoneChangeBatch? {
        let changes = engine.state.pendingRecordZoneChanges.filter { context.options.scope.contains($0) }
        return await CKSyncEngine.RecordZoneChangeBatch(pendingChanges: changes) { [storage, files] id in
            guard let out = try? storage.outgoing(id.recordName), let record = Self.record(id, out, files) else {
                engine.state.remove(pendingRecordZoneChanges: [.saveRecord(id)]) // deleted meanwhile
                return nil
            }
            return record
        }
    }

    // MARK: -

    private func sendEverything() throws {
        try storage.setState("zone", nil)
        try storage.sendEverything()
        push()
    }

    private func take(_ changes: CKSyncEngine.Event.FetchedRecordZoneChanges) async throws {
        // One that fails must not take the others with it: the engine does not bring them again.
        var missed = try self.missed()
        for change in changes.modifications {
            let name = change.record.recordID.recordName
            do {
                try receive(change.record)
                missed.remove(name)
            } catch {
                Self.log.error("\(name, privacy: .public): \(error, privacy: .public)")
                missed.insert(name)
            }
        }
        try setMissed(missed)
        var gone: [String] = []
        for deletion in changes.deletions { gone += try storage.receiveDeletion(of: deletion.recordID.recordName) }
        await changed(gone)
    }

    /// Asks for what could not be taken over when it came, for example because the disk was full.
    private func fetchMissed() async throws {
        var missed = try self.missed()
        if missed.isEmpty { return }
        for (id, result) in try await database.records(for: missed.map { CKRecord.ID(recordName: $0, zoneID: Self.zone) }) {
            do {
                try receive(try result.get())
                missed.remove(id.recordName)
            } catch let error as CKError where error.code == .unknownItem {
                missed.remove(id.recordName) // deleted meanwhile
            } catch { Self.log.error("\(id.recordName, privacy: .public): \(error, privacy: .public)") }
        }
        try setMissed(missed)
        await changed([])
    }

    private func missed() throws -> Set<String> { Set(try storage.state("missed")?.split(separator: " ").map(String.init) ?? []) }
    private func setMissed(_ names: Set<String>) throws { try storage.setState("missed", names.isEmpty ? nil : names.sorted().joined(separator: " ")) }

    private func finish(_ sent: CKSyncEngine.Event.SentRecordZoneChanges) async throws {
        for record in sent.savedRecords {
            if let content = Self.content(record) { try storage.sent(record.recordID.recordName, content, system: Self.system(record)) }
        }
        for id in sent.deletedRecordIDs { try storage.sentDeletion(of: id.recordName) }
        for (id, error) in sent.failedRecordDeletes where error.code == .unknownItem { try storage.sentDeletion(of: id.recordName) }
        var gone: [String] = [], lost = false
        for failed in sent.failedRecordSaves {
            switch failed.error.code {
            case .serverRecordChanged: if let theirs = failed.error.serverRecord { try receive(theirs) }
            case .unknownItem: gone += try storage.receiveDeletion(of: failed.record.recordID.recordName)
            case .zoneNotFound, .userDeletedZone: lost = true
            default: Self.log.error("\(failed.record.recordID.recordName, privacy: .public): \(failed.error, privacy: .public)") // the engine tries again
            }
        }
        if lost { try sendEverything() }
        await changed(gone)
        // What has been merged, or changed while it was sent.
        push()
    }

    private func receive(_ record: CKRecord) throws {
        guard record.recordType == Self.type, let content = Self.content(record) else { return }
        let name = record.recordID.recordName
        var file: String?
        if try storage.needsFile(name) {
            guard let from = (record["file"] as? CKAsset)?.fileURL else { throw CoreError(message: "\(name) came without its file") }
            file = "\(UUID().uuidString).\(content["type"] ?? "")"
            try FileManager.default.copyItem(at: from, to: files.appending(path: file!))
        }
        let used = try storage.receive(name, content, system: Self.system(record), file: file)
        if let file, !used { try? FileManager.default.removeItem(at: files.appending(path: file)) }
    }

    private static func record(_ id: CKRecord.ID, _ out: Storage.Outgoing, _ files: URL) -> CKRecord? {
        let record: CKRecord
        if let system = out.system.flatMap({ Data(base64Encoded: $0) }), let coder = try? NSKeyedUnarchiver(forReadingFrom: system),
           let known = CKRecord(coder: coder) {
            record = known
        } else {
            record = CKRecord(recordType: type, recordID: id)
        }
        record.encryptedValues["content"] = try? JSONEncoder().encode(out.content)
        if let file = out.file {
            // The server encrypts files by itself.
            let url = files.appending(path: file)
            guard FileManager.default.fileExists(atPath: url.path(percentEncoded: false)) else { return nil }
            record["file"] = CKAsset(fileURL: url)
        }
        return record
    }

    private static func content(_ record: CKRecord) -> Storage.Content? {
        (record.encryptedValues["content"] as Data?).flatMap { try? JSONDecoder().decode(Storage.Content.self, from: $0) }
    }

    /// The server's own fields, among them the version.
    private static func system(_ record: CKRecord) -> String {
        let coder = NSKeyedArchiver(requiringSecureCoding: true)
        record.encodeSystemFields(with: coder)
        return coder.encodedData.base64EncodedString()
    }
}
