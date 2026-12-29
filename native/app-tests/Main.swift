import Testing

@main
enum Main {
    // Swift packages start their tests here too. There is no package, so the app calls it itself.
    static func main() async { await Testing.__swiftPMEntryPoint() as Never }
}
