// Only selected waiting fixture actors may reach the private NSS test socket.
#include <linux/bpf.h>
#include <linux/un.h>
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_core_read.h>
#include "nss.h"

struct bpf_sock_addr_kern {
    void *uaddr;
    __u32 uaddrlen;
} __attribute__((preserve_access_index));

extern void *bpf_cast_to_kern_ctx(void *ctx) __ksym;
extern void *bpf_rdonly_cast(const void *obj, __u32 id) __ksym;
extern int bpf_sock_addr_set_sun_path(struct bpf_sock_addr_kern *, const __u8 *, __u32) __ksym;
static const char original[] = "/run/systemd/resolve/io.systemd.Resolve";

struct {
    __uint(type, BPF_MAP_TYPE_ARRAY);
    __uint(max_entries, 1);
    __type(key, __u32);
    __type(value, struct batch);
} selected SEC(".maps");

SEC("cgroup/connect_unix")
int paired(struct bpf_sock_addr *ctx) {
    __u32 key = 0;
    struct batch *actors = bpf_map_lookup_elem(&selected, &key);
    struct bpf_pidns_info id = {};
    if (!actors || bpf_get_ns_current_pid_tgid(actors->device, actors->inode, &id, sizeof(id)))
        return 1;
    if (!id.tgid || (id.tgid != actors->pid[0] && id.tgid != actors->pid[1] && id.tgid != actors->pid[2])) return 1;

    struct bpf_sock_addr_kern *local = bpf_cast_to_kern_ctx(ctx);
    // A pathname socket can be passed with or without the terminating NUL.
    const __u32 length = sizeof(original) - 1;
    const __u32 end = __builtin_offsetof(struct sockaddr_un, sun_path) + length;
    if (local->uaddrlen < end) return 1;
    const struct sockaddr_un *address = bpf_core_cast(local->uaddr, struct sockaddr_un);
    if (__builtin_memcmp(address->sun_path, original, length)) return 1;
    if (local->uaddrlen > end && address->sun_path[length]) return 1;
    __u8 fixture[] = "/tmp/ap-nss-test.sock";
    if (bpf_sock_addr_set_sun_path(local, fixture, sizeof(fixture))) return 0;
    actors->hits[id.tgid == actors->pid[0] ? 0 : id.tgid == actors->pid[1] ? 1 : 2]++;
    return 1;
}

char LICENSE[] SEC("license") = "GPL";
