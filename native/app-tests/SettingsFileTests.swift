import Testing

@Suite struct SettingsFileTests {
    @Test func readsKeysLikeTheCore() {
        let file = SettingsFile.values("# note\nOPENAI_API_KEY=\"made up\"\nexport A='x # y'\nB=1 # one\nEMPTY=\nurl=a=b\nC=# none\n#D=2\r\nE = 5\r\n")
        #expect(file == ["OPENAI_API_KEY": "made up", "A": "x # y", "B": "1", "EMPTY": "", "URL": "a=b", "C": "", "E": "5"])
    }

    @Test func neverReplacesAKey() {
        let found = SettingsFile.missing(["A", "B", "C"], in: ["A": "mine", "B": ""], from: ["A": "old", "B": "old", "C": "", "D": "other"])
        #expect(found == ["B": "old"])
    }

    @Test func aWorktreeBelongsToTheMainFolder() {
        #expect(SettingsFile.mainProject("/a/Bot/.claude/worktrees/x") == "/a/Bot")
        #expect(SettingsFile.mainProject("/a/Bot") == "/a/Bot")
    }
}
