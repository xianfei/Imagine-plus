import Foundation
import Testing
@testable import ImagineMac

@Test func systemLanguageSelection() {
    #expect(AppLanguage.preferred(in: ["zh-Hant-HK"]) == .zhCN)
    #expect(AppLanguage.preferred(in: ["ja-JP", "fr-CA"]) == .fr)
    #expect(AppLanguage.preferred(in: ["sr-Cyrl-RS"]) == .sr)
    #expect(AppLanguage.preferred(in: ["ja-JP"]) == .en)
    #expect(AppLanguage.preferred(in: []) == .en)
    #expect(AppLanguage.allCases.filter(\.isRTL) == [.ar, .fa])
}

@Test func languagePreferences() throws {
    let languages = AppLanguage.allCases
    #expect(languages.count == 15)
    #expect(AppLanguage.zhCN.rawValue == "zh-CN")
    for language in languages {
        var preferences = AppPreferences()
        preferences.language = language
        let data = try JSONEncoder().encode(preferences)
        let decoded = try JSONDecoder().decode(AppPreferences.self, from: data)
        #expect(decoded.language == language)
        #expect(!language.label(in: language.strings).isEmpty)
        for field in Mirror(reflecting: language.strings).children {
            #expect((field.value as? String)?.isEmpty == false)
        }
    }
}
