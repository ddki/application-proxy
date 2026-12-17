// One Windows DNS Client lookup, restricted to our local synthetic test zone.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <windns.h>
#include <cstdio>
#include <cwchar>
#include <string>
#pragma comment(lib, "dnsapi.lib")
#pragma comment(lib, "ws2_32.lib")

int wmain(int argc, wchar_t** argv) {
    if (argc != 2 || wcslen(argv[1]) != 16 || wcsspn(argv[1], L"0123456789abcdef") != 16)
        return 2;
    const std::wstring name = std::wstring(L"ap-") + argv[1] + L".proxy.test.";
    DNS_CUSTOM_SERVER server{};
    server.dwServerType = DNS_CUSTOM_SERVER_TYPE_UDP;
    server.ServerAddr.Ipv6.sin6_family = AF_INET6;
    server.ServerAddr.Ipv6.sin6_addr = in6addr_loopback;

    DNS_QUERY_REQUEST3 request{};
    request.Version = DNS_QUERY_REQUEST_VERSION3;
    request.QueryName = name.c_str();
    request.QueryType = DNS_TYPE_A;
    request.QueryOptions = DNS_QUERY_TREAT_AS_FQDN | DNS_QUERY_NO_MULTICAST |
        DNS_QUERY_NO_NETBT | DNS_QUERY_NO_HOSTS_FILE | DNS_QUERY_NO_LOCAL_NAME;
    request.cCustomServers = 1;
    request.pCustomServers = &server;

    DNS_QUERY_RESULT result{};
    result.Version = DNS_QUERY_RESULTS_VERSION1;
    std::puts("ready");
    std::fflush(stdout);
    if (std::getchar() != '1') return 3;
    DNS_STATUS status = DnsQueryEx(reinterpret_cast<DNS_QUERY_REQUEST*>(&request), &result, nullptr);
    bool matched = false;
    for (auto record = result.pQueryRecords; record; record = record->pNext) {
        if (record->wType == DNS_TYPE_A && record->Data.A.IpAddress == htonl(0x7f000007))
            matched = true;
    }
    if (result.pQueryRecords) DnsRecordListFree(result.pQueryRecords, DnsFreeRecordList);
    if (status) return status;
    if (result.QueryStatus) return result.QueryStatus;
    return matched ? 0 : 4;
}
