import Testing

/// A Keychain in memory, which can refuse, fail and forget.
private final class FakeKeychain {
    var items: [String: String]
    var refused: Set<String> = []
    var failsToWrite = false, failsToDelete = false
    /// What a written item holds instead of its text.
    var garbles: String?
    private(set) var reads: [String] = []

    init(_ items: [String: String] = [:]) { self.items = items }

    /// Start the app: read the keys, and move them when they are still separate.
    func start() -> SavedKeys {
        reads = []
        return SavedKeys(names: ["A", "B", "C"], in: Keychain(
            read: { name in
                self.reads.append(name)
                guard let text = self.items[name] else { return .missing }
                return self.refused.contains(name) ? .refused : .value(text)
            },
            write: { name, text in
                if self.failsToWrite { return "The disk is full." }
                self.items[name] = self.garbles ?? text
                return nil
            },
            delete: { name in
                if self.failsToDelete { return "The Keychain is locked." }
                self.items[name] = nil
                return nil
            }))
    }
}

@Suite struct KeyTests {
    private let one = SavedKeys.item

    @Test func movesSeparateKeysIntoOneItem() {
        let keychain = FakeKeychain(["A": "1", "B": "2"])
        let keys = keychain.start()
        #expect(keys.values == ["A": "1", "B": "2"] && keys.hidden.isEmpty && keys.problem == nil)
        #expect(Set(keychain.items.keys) == [one])
        // An item that exists can show a dialog. The second start reads only one.
        let moved = keychain.items
        #expect(keychain.start().values == ["A": "1", "B": "2"])
        #expect(keychain.items == moved && keychain.reads.filter { moved[$0] != nil } == [one])
    }

    @Test func writesNothingWithoutKeys() {
        let keychain = FakeKeychain()
        var keys = keychain.start()
        #expect(keys.values.isEmpty && keys.problem == nil && keychain.items.isEmpty)
        #expect(keys.save(["B": "2"]) == nil && keys.values == ["B": "2"])
        #expect(keychain.start().values == ["B": "2"])
    }

    @Test func waitsForARefusedKey() {
        let old = ["A": "1", "B": "2", "C": "3"]
        let keychain = FakeKeychain(old)
        keychain.refused = ["B"]
        var keys = keychain.start()
        #expect(keys.values == ["A": "1", "C": "3"] && keys.hidden == ["B"])
        #expect(keys.problem?.contains("Always Allow") == true)
        #expect(keys.save(["A": "new"]) == keys.problem && keys.save(["A": ""]) == keys.problem)
        #expect(keychain.items == old)
        keychain.refused = []
        #expect(keychain.start().values == old && Set(keychain.items.keys) == [one])
    }

    @Test func aNewKeyReplacesARefusedOne() {
        let keychain = FakeKeychain(["A": "1", "B": "2"])
        keychain.refused = ["B"]
        var keys = keychain.start()
        #expect(keys.save(["B": "new"]) == nil && keys.hidden.isEmpty && keys.problem == nil)
        #expect(Set(keychain.items.keys) == [one])
        #expect(keychain.start().values == ["A": "1", "B": "new"])
    }

    @Test func keepsTheSeparateItemsWhenTheMoveFails() {
        let old = ["A": "1", "B": "2"]
        let keychain = FakeKeychain(old)
        keychain.failsToWrite = true
        #expect(keychain.start().values == old && keychain.items == old)
        #expect(keychain.start().problem?.hasSuffix("The disk is full.") == true)
        keychain.failsToWrite = false
        for text in ["{", #"{"A":"1"}"#] {
            keychain.garbles = text
            let keys = keychain.start()
            #expect(keys.values == old && keys.problem != nil && keychain.items == old)
        }
        keychain.garbles = nil
        keychain.refused = [one]
        #expect(keychain.start().values == old && keychain.items == old)
        keychain.refused = []
        #expect(keychain.start().problem == nil && Set(keychain.items.keys) == [one])
    }

    @Test func finishesAnInterruptedMove() {
        let keychain = FakeKeychain(["A": "1", "B": "2"])
        keychain.failsToDelete = true
        #expect(keychain.start().values == ["A": "1", "B": "2"] && keychain.items.count == 3)
        keychain.failsToDelete = false
        // This separate item holds something else, so it is not ours to remove.
        keychain.items["B"] = "other"
        #expect(keychain.start().values == ["A": "1", "B": "2"])
        #expect(Set(keychain.items.keys) == [one, "B"])
    }

    @Test func neverOverwritesKeysItCouldNotRead() {
        for (text, isRefused) in [(#"{"A":"1","B":"2"}"#, true), ("{\"A\":\"secr", false), ("", false)] {
            let keychain = FakeKeychain([one: text])
            keychain.refused = isRefused ? [one] : []
            var keys = keychain.start()
            #expect(keys.values.isEmpty && keys.hidden == ["A", "B", "C"])
            let reason = keys.save(["A": "new"])
            #expect(reason != nil && reason == keys.problem && reason?.contains("secr") == false)
            #expect(keychain.items == [one: text])
        }
    }

    @Test func removesKeys() {
        let keychain = FakeKeychain(["A": "1", "B": "2"])
        var keys = keychain.start()
        #expect(keys.save(["A": ""]) == nil && keychain.start().values == ["B": "2"])
        #expect(keys.save(["B": ""]) == nil && keychain.items.isEmpty)
        #expect(keychain.start().values.isEmpty)
    }

    @Test func aRemovedKeyDoesNotComeBack() {
        let keychain = FakeKeychain(["A": "1", "B": "2"])
        keychain.failsToDelete = true
        var keys = keychain.start()
        #expect(keychain.items.count == 3)
        #expect(keys.save(["A": ""]) == "The Keychain is locked." && keys.values == ["A": "1", "B": "2"])
        keychain.failsToDelete = false
        #expect(keys.save(["A": ""]) == nil && keys.save(["B": ""]) == nil)
        #expect(keychain.items.isEmpty)
    }

    @Test func reportsAFailedSave() {
        let keychain = FakeKeychain(["A": "1"])
        var keys = keychain.start()
        let saved = keychain.items
        keychain.failsToWrite = true
        #expect(keys.save(["A": "new"]) == "The disk is full." && keys.values == ["A": "1"] && keychain.items == saved)
    }
}
