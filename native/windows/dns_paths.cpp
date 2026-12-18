// Cooperative callers only. Never change adapter or machine DNS settings.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <windns.h>
#include <iostream>
#include <string>
#pragma comment(lib, "dnsapi.lib")
#pragma comment(lib, "ws2_32.lib")

static int resolve(const std::string& id) {
    std::string name = "ap-" + id + ".proxy.test.";
    addrinfo hints{};
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    addrinfo* answers = nullptr;
    int error = getaddrinfo(name.c_str(), nullptr, &hints, &answers);
    if (error) return -error;
    int route = 0;
    for (auto item = answers; item; item = item->ai_next) {
        auto addr = reinterpret_cast<const sockaddr_in*>(item->ai_addr);
        auto ip = ntohl(addr->sin_addr.s_addr);
        // The fixture's original, HTTP and SOCKS5 resolvers return TEST-NET-1 markers.
        int marker = ip == 0xc000020a ? 3 : ip == 0xc000020b ? 1 : ip == 0xc000020c ? 2 : 0;
        if (!marker || (route && route != marker)) {
            route = 0;
            break;
        }
        route = marker;
    }
    freeaddrinfo(answers);
    return route;
}

int main() {
    WSADATA data{};
    if (WSAStartup(MAKEWORD(2, 2), &data)) return 1;
    DNS_APPLICATION_SETTINGS settings{};
    settings.Version = DNS_APP_SETTINGS_VERSION1;
    settings.Flags = DNS_APP_SETTINGS_EXCLUSIVE_SERVERS;
    DNS_CUSTOM_SERVER server{};
    server.dwServerType = DNS_CUSTOM_SERVER_TYPE_UDP;
    server.ServerAddr.Ipv4.sin_family = AF_INET;
    unsigned current = 0;
    unsigned route;
    std::string id;
    while (std::cin >> route >> id) {
        if (route < 1 || route > 5 || id.size() != 16 ||
            id.find_first_not_of("0123456789abcdef") != std::string::npos) return 2;
        if (current != route) {
            server.ServerAddr.Ipv4.sin_addr.s_addr = htonl(0x7f000000 + route);
            auto error = DnsSetApplicationSettings(1, &server, &settings);
            if (error) return static_cast<int>(error);
            current = route;
        }
        std::cout << resolve(id) << std::endl;
    }
    WSACleanup();
    return 0;
}
