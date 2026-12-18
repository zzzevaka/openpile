import Foundation
import Testing
@testable import OpenPile

@MainActor
struct LockTests {
    final class Device {
        var answer = Lock.Answer.yes
        var asked = 0
    }

    let device = Device()
    func lock() -> Lock {
        Lock { [device] _ in
            device.asked += 1
            return device.answer
        }
    }

    @Test func lockingAFolderTakesTheUser() async {
        let lock = lock()
        device.answer = .no
        #expect(await !lock.allow(locking: true), "somebody else")
        device.answer = .impossible
        #expect(await !lock.allow(locking: true), "without a password there is nothing to lock with")
        #expect(await lock.allow(locking: false), "and nothing that keeps it locked")
        device.answer = .yes
        #expect(await lock.allow(locking: true) && !lock.isLocked, "the user is there: the folders are open")
    }

    @Test func lockedFoldersOpenOnlyForTheUser() async {
        let lock = lock()
        #expect(lock.isLocked, "from the start")
        device.answer = .no
        await lock.unlock(byItself: true)
        await lock.unlock(byItself: true)
        #expect(lock.isLocked && device.asked == 1, "it does not ask again and again")
        await lock.unlock()
        #expect(lock.isLocked && device.asked == 2)
        device.answer = .yes
        await lock.unlock()
        #expect(!lock.isLocked)
        lock.lock()
        await lock.unlock(byItself: true)
        #expect(!lock.isLocked && device.asked == 4, "it asks by itself after every locking")
    }

    @Test func aPasswordThatIsGoneLocksNobodyOut() async {
        let lock = lock()
        device.answer = .impossible
        await lock.unlock(byItself: true)
        #expect(!lock.isLocked)
    }
}
