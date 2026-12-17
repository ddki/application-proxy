// Private actors and their helpers in one test container, one query each.
#ifndef AP_NSS_H
#define AP_NSS_H
#include <linux/types.h>

struct batch {
    __u64 device, inode;
    __u32 pid[3], hits[3];
};
#endif
