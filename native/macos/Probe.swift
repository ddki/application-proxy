import Foundation
import NetworkExtension
import Darwin

// Do not create or save a configuration, request approval, or activate an extension.
NEAppProxyProviderManager.loadAllFromPreferences { managers, error in
    let status = (error as NSError?)?.code ?? 0
    let found = managers?.isEmpty == false
    print("{\"platform\":\"macos\",\"loadStatus\":\(status),\"hasConfiguration\":\(found),\"dnsAttribution\":\"unverified\",\"ready\":false}")
    exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
    print("{\"platform\":\"macos\",\"timeout\":true,\"ready\":false}")
    exit(1)
}
dispatchMain()
