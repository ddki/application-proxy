// Fixed counters for the private Linux fixture. No addresses or payloads are exported.
#ifndef AP_LAB_H
#define AP_LAB_H
#include <linux/types.h>

// Consecutive test-only ports in a network namespace with loopback only.
enum { TARGETS = 3, ORIGINAL = 20200, ALTERNATE = ORIGINAL + TARGETS, DNS_ALT = 20253 };

static const unsigned char question[] = {
    0x12,0x34, 1,0, 0,1, 0,0, 0,0, 0,0,
    2,'a','p', 5,'p','r','o','x','y', 4,'t','e','s','t', 0, 0,1, 0,1
};

enum hook { CONNECT4, CONNECT6, SEND4, SEND6, RECV4, RECV6, PEER4, PEER6, LOCAL, HOOK_COUNT };

struct observation {
    __u64 device, inode;
    __u32 actor, uid, active, questions, answers;
    __u32 calls[HOOK_COUNT];
    __u32 tcp[2], udp[2], destinations[2], replies[2];
};
#endif
