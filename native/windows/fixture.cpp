// Read-only calibration for the five temporary fixtures. No WFP objects are added.
// Only a unique loopback owner in our test parent's fixture tree can be returned.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <fwpmu.h>
#include <iphlpapi.h>
#include <tlhelp32.h>
#include <cstdio>
#include <memory>
#include <string>
#include <type_traits>
#include <vector>
#pragma comment(lib, "iphlpapi.lib")
#pragma comment(lib, "ws2_32.lib")
#pragma comment(lib, "advapi32.lib")

using Handle = std::unique_ptr<void, decltype(&CloseHandle)>;
using Bytes = std::vector<BYTE>;

static void require(bool ok, const char* stage) {
    if (!ok) throw stage;
}

static bool loopback(DWORD ip) { return ip == htonl(INADDR_LOOPBACK); }
static bool loopback(const UCHAR (&ip)[16]) {
    static constexpr UCHAR local[16] = {0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1};
    return memcmp(ip, local, sizeof local) == 0;
}

template<class T, class Predicate>
static DWORD find_owner(bool tcp, ULONG family, Predicate match) {
    DWORD size = 0;
    Bytes storage;
    for (int attempt = 0; attempt < 4; ++attempt) {
        void* buf = storage.empty() ? nullptr : storage.data();
        const DWORD code = tcp
            ? GetExtendedTcpTable(buf, &size, FALSE, family, TCP_TABLE_OWNER_PID_ALL, 0)
            : GetExtendedUdpTable(buf, &size, FALSE, family, UDP_TABLE_OWNER_PID, 0);
        if (code == ERROR_INSUFFICIENT_BUFFER) {
            storage.resize(size);
            continue;
        }
        require(code == NO_ERROR && buf, "endpoint table");
        const auto* rows = static_cast<T*>(buf);
        DWORD pid = 0;
        for (DWORD i = 0; i < rows->dwNumEntries; ++i) {
            const auto& row = rows->table[i];
            if (!match(row)) continue;
            require(!pid && row.dwOwningPid, "ambiguous endpoint");
            pid = row.dwOwningPid;
        }
        require(pid != 0, "no active fixture endpoint");
        return pid;
    }
    throw "unstable endpoint table";
}

static DWORD owner(ULONG family, USHORT local, USHORT remote) {
    // The UDP owner table has no remote tuple. Reject ambiguous bindings.
    if (remote && family == AF_INET) {
        return find_owner<MIB_TCPTABLE_OWNER_PID>(true, family, [=](const auto& row) {
            return row.dwState == MIB_TCP_STATE_ESTAB && row.dwLocalPort == local &&
                row.dwRemotePort == remote && loopback(row.dwLocalAddr) && loopback(row.dwRemoteAddr);
        });
    }
    if (remote) {
        return find_owner<MIB_TCP6TABLE_OWNER_PID>(true, family, [=](const auto& row) {
            return row.dwState == MIB_TCP_STATE_ESTAB && row.dwLocalPort == local &&
                row.dwRemotePort == remote && loopback(row.ucLocalAddr) && loopback(row.ucRemoteAddr);
        });
    }
    if (family == AF_INET) {
        return find_owner<MIB_UDPTABLE_OWNER_PID>(false, family, [=](const auto& row) {
            return row.dwLocalPort == local && loopback(row.dwLocalAddr);
        });
    }
    return find_owner<MIB_UDP6TABLE_OWNER_PID>(false, family, [=](const auto& row) {
        const UCHAR any[16]{};
        return row.dwLocalPort == local && (loopback(row.ucLocalAddr) || !memcmp(row.ucLocalAddr, any, sizeof any));
    });
}

static DWORD parent(HANDLE snapshot, DWORD pid) {
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof entry;
    for (BOOL ok = Process32FirstW(snapshot, &entry); ok; ok = Process32NextW(snapshot, &entry)) {
        if (entry.th32ProcessID == pid) return entry.th32ParentProcessID;
    }
    throw "missing process";
}

static std::wstring image(HANDLE process) {
    std::wstring name(32768, L'\0');
    DWORD size = static_cast<DWORD>(name.size());
    require(QueryFullProcessImageNameW(process, 0, name.data(), &size) != 0, "image path");
    name.resize(size);
    return name;
}

static Bytes token_user(HANDLE process) {
    HANDLE raw = nullptr;
    require(OpenProcessToken(process, TOKEN_QUERY, &raw) != 0, "process token");
    Handle token(raw, CloseHandle);
    DWORD size = 0;
    GetTokenInformation(raw, TokenUser, nullptr, 0, &size);
    Bytes data(size);
    require(GetTokenInformation(raw, TokenUser, data.data(), size, &size) != 0, "token owner");
    return data;
}

static Bytes app_id(const std::wstring& path) {
    FWP_BYTE_BLOB* blob = nullptr;
    require(FwpmGetAppIdFromFileName0(path.c_str(), &blob) == ERROR_SUCCESS && blob && blob->size,
            "WFP application identity");
    Bytes data(blob->data, blob->data + blob->size);
    FwpmFreeMemory0(reinterpret_cast<void**>(&blob));
    return data;
}

static USHORT port(const char* value) {
    char* end = nullptr;
    unsigned long n = strtoul(value, &end, 10);
    require(end != value && !*end && n <= 65535, "invalid port");
    return htons(static_cast<USHORT>(n));
}

static bool dns_service(DWORD pid) {
    const auto closer = [](SC_HANDLE h) { CloseServiceHandle(h); };
    using Service = std::unique_ptr<std::remove_pointer_t<SC_HANDLE>, decltype(closer)>;
    Service manager(OpenSCManagerW(nullptr, nullptr, SC_MANAGER_CONNECT), closer);
    require(manager != nullptr, "service manager");
    Service service(OpenServiceW(manager.get(), L"Dnscache", SERVICE_QUERY_STATUS), closer);
    require(service != nullptr, "DNS client service");
    SERVICE_STATUS_PROCESS info{};
    DWORD needed = 0;
    require(QueryServiceStatusEx(service.get(), SC_STATUS_PROCESS_INFO,
        reinterpret_cast<BYTE*>(&info), sizeof info, &needed) != 0, "DNS client status");
    return info.dwCurrentState == SERVICE_RUNNING && info.dwProcessId == pid;
}

// Reuse one local process so starting an observer cannot delay each DNS reply.
static int dns_queries() {
    require(GetFileType(GetStdHandle(STD_INPUT_HANDLE)) == FILE_TYPE_PIPE, "test input");
    char line[128];
    std::puts("ready");
    std::fflush(stdout);
    while (std::fgets(line, sizeof line, stdin)) {
        unsigned int local = 0;
        DWORD a = 0, b = 0, c = 0;
        require(sscanf_s(line, "%u %lu %lu %lu", &local, &a, &b, &c) == 4 &&
                local && local <= 65535 && a && b && c, "DNS test actors");
        const USHORT port_number = htons(static_cast<USHORT>(local));
        const auto pid = owner(AF_INET6, port_number, 0);
        const char* source = dns_service(pid) ? "service" :
            pid == a ? "A" : pid == b ? "B" : pid == c ? "C" : "unknown";
        require(owner(AF_INET6, port_number, 0) == pid, "DNS owner changed");
        std::puts(source);
        std::fflush(stdout);
    }
    return 0;
}

int main(int argc, char** argv) try {
    require(GetFileType(GetStdHandle(STD_OUTPUT_HANDLE)) == FILE_TYPE_PIPE, "fixture pipe");
    if (argc == 2 && !strcmp(argv[1], "dns")) return dns_queries();
    require(argc == 4 && (!strcmp(argv[1], "4") || !strcmp(argv[1], "6")), "fixture arguments");
    ULONG family = *argv[1] == '4' ? AF_INET : AF_INET6;
    const USHORT local = port(argv[2]), remote = port(argv[3]);
    require(local != 0, "missing client port");
    const DWORD client = owner(family, local, remote);
    const auto self = image(GetCurrentProcess());
    const auto dir = self.substr(0, self.find_last_of(L'\\') + 1);
    Handle snapshot(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0), CloseHandle);
    require(snapshot.get() != INVALID_HANDLE_VALUE, "process snapshot");
    const DWORD controller = parent(snapshot.get(), GetCurrentProcessId());
    DWORD session = 0;
    require(ProcessIdToSessionId(GetCurrentProcessId(), &session) != 0, "session");
    auto user = token_user(GetCurrentProcess());
    std::vector<Handle> open;
    std::string result;
    ULONGLONG latest = MAXULONGLONG;
    for (DWORD pid = client; pid != controller; pid = parent(snapshot.get(), pid)) {
        require(pid && open.size() < 3, "not a live fixture chain");
        open.emplace_back(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, pid), CloseHandle);
        HANDLE proc = open.back().get();
        require(proc != nullptr, "open process");
        const auto path = image(proc);
        require(path.size() == dir.size() + 5 && path.compare(0, dir.size(), dir) == 0 &&
                path.substr(dir.size() + 1) == L".exe", "outside fixture directory");
        wchar_t label = path[dir.size()];
        require(label >= L'A' && label <= L'E', "unknown fixture");
        const auto actual = app_id(path);
        for (wchar_t expected = L'A'; expected <= L'E'; ++expected) {
            require((actual == app_id(dir + expected + L".exe")) == (expected == label),
                    "WFP identity missing or ambiguous");
        }
        auto other = token_user(proc);
        DWORD current = 0;
        require(ProcessIdToSessionId(pid, &current) && current == session &&
                EqualSid(reinterpret_cast<TOKEN_USER*>(user.data())->User.Sid,
                         reinterpret_cast<TOKEN_USER*>(other.data())->User.Sid), "foreign owner");
        FILETIME created, exited, kernel, runtime;
        require(GetProcessTimes(proc, &created, &exited, &kernel, &runtime) != 0, "process time");
        const ULONGLONG birth = (static_cast<ULONGLONG>(created.dwHighDateTime) << 32) | created.dwLowDateTime;
        require(birth && birth <= latest, "stale parent PID");
        latest = birth;
        result += std::string(1, static_cast<char>(label)) + " " + std::to_string(pid) +
                  " " + std::to_string(birth) + "\n";
    }
    require(!open.empty() && owner(family, local, remote) == client, "owner changed");
    for (const auto& proc : open) require(WaitForSingleObject(proc.get(), 0) == WAIT_TIMEOUT, "retired instance");
    // The Rust test reads this anonymous pipe. It logs only aggregate counts.
    std::fputs(result.c_str(), stdout);
    return 0;
} catch (const char* stage) {
    std::fprintf(stderr, "Fixture rejected at %s\n", stage);
    return 1;
}
