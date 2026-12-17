// Read-only WFP preflight. Never register a filter, callout, or provider.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <fwpmu.h>
#include <cstdio>

int main() {
    FWPM_SESSION0 session{};
    session.flags = FWPM_SESSION_FLAG_DYNAMIC;
    HANDLE engine = nullptr;
    DWORD opened = FwpmEngineOpen0(nullptr, RPC_C_AUTHN_WINNT, nullptr, &session, &engine);
    DWORD v4 = ERROR_NOT_READY, v6 = ERROR_NOT_READY, closed = ERROR_NOT_READY;
    if (opened == ERROR_SUCCESS) {
        FWPM_LAYER0* layer = nullptr;
        v4 = FwpmLayerGetByKey0(engine, &FWPM_LAYER_ALE_CONNECT_REDIRECT_V4, &layer);
        if (layer) FwpmFreeMemory0(reinterpret_cast<void**>(&layer));
        layer = nullptr;
        v6 = FwpmLayerGetByKey0(engine, &FWPM_LAYER_ALE_CONNECT_REDIRECT_V6, &layer);
        if (layer) FwpmFreeMemory0(reinterpret_cast<void**>(&layer));
        closed = FwpmEngineClose0(engine);
    }
    std::printf("{\"platform\":\"windows\",\"open\":%lu,\"redirectV4\":%lu,"
                "\"redirectV6\":%lu,\"close\":%lu,\"filtersAdded\":0,"
                "\"dnsAttribution\":\"unverified\",\"ready\":false}\n",
                opened, v4, v6, closed);
    return opened == ERROR_SUCCESS && closed != ERROR_SUCCESS ? 1 : 0;
}
