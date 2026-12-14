import Foundation
import Testing
@testable import OpenPile

@MainActor
struct LockTests {
    final class Device {
        var answer = Lock.Answer.yes
        var asked = 0
    }

    let device = Device(), defaults = UserDefaults(suiteName: "test.\(UUID().uuidString)")!
    func lock() -> Lock {
        Lock(defaults: defaults) { [device] _ in
            device.asked += 1
            return device.answer
        }
    }

    @Test func itIsOffUntilTheUserWantsIt() async {
        let lock = lock()
        lock.lock()
        await lock.unlock(byItself: true)
        #expect(!lock.isOn && !lock.isLocked && device.asked == 0)
        device.answer = .no
        await lock.set(true)
        #expect(!lock.isOn, "somebody else")
        device.answer = .impossible
        await lock.set(true)
        #expect(!lock.isOn, "without a password there is nothing to lock with")
        device.answer = .yes
        await lock.set(true)
        #expect(lock.isOn && !lock.isLocked)
    }

    @Test func itOpensOnlyForTheUser() async {
        defaults.set(true, forKey: "lock")
        let lock = lock()
        #expect(lock.isOn && lock.isLocked, "from the start")
        device.answer = .no
        await lock.unlock(byItself: true)
        await lock.unlock(byItself: true)
        #expect(lock.isLocked && device.asked == 1, "it does not ask again and again")
        await lock.unlock()
        #expect(lock.isLocked && device.asked == 2)
        await lock.set(false)
        #expect(lock.isOn && lock.isLocked)
        device.answer = .yes
        await lock.unlock()
        #expect(!lock.isLocked)
        lock.lock()
        await lock.unlock(byItself: true)
        #expect(!lock.isLocked && device.asked == 5, "it asks by itself after every locking")
        await lock.set(false)
        #expect(!lock.isOn && !self.lock().isLocked)
    }

    @Test func aPasswordThatIsGoneLocksNobodyOut() async {
        defaults.set(true, forKey: "lock")
        let lock = lock()
        device.answer = .impossible
        await lock.unlock(byItself: true)
        #expect(!lock.isLocked)
        await lock.set(false)
        #expect(!lock.isOn)
    }
}
