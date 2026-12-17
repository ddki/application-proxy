// Read-only preflight. BPF_PROG_QUERY neither loads nor attaches code.
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/bpf.h>
#include <linux/magic.h>
#include <linux/version.h>
#include <net/if.h>
#include <stdio.h>
#include <errno.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <unistd.h>

static int query(int fd, enum bpf_attach_type kind) {
    union bpf_attr attr = {0};
    attr.query.target_fd = fd;
    attr.query.attach_type = kind;
    return syscall(SYS_bpf, BPF_PROG_QUERY, &attr, sizeof attr) == 0 ? 0 : errno;
}

int main(void) {
    struct statfs fs;
    int v2 = statfs("/sys/fs/cgroup", &fs) == 0 && fs.f_type == CGROUP2_SUPER_MAGIC;
    int fd = open("/sys/fs/cgroup", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0 || !v2) {
        if (fd >= 0) close(fd);
        puts("{\"platform\":\"linux\",\"cgroupAvailable\":false,\"ready\":false}");
        return 0;
    }
    printf("{\"platform\":\"linux\",\"cgroupV2\":true,\"unixConnect\":");
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 7, 0)
    printf("%d", query(fd, BPF_CGROUP_UNIX_CONNECT));
#else
    printf("null");  // No Unix connect query in these UAPI headers.
#endif
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 6, 0)
    unsigned int lo = if_nametoindex("lo");
    printf(",\"loopbackTcxEgress\":%d", lo ? query((int)lo, BPF_TCX_EGRESS) : ENODEV);
#else
    printf(",\"loopbackTcxEgress\":null");
#endif
    printf(",\"connect4\":%d,\"connect6\":%d,"
           "\"send4\":%d,\"send6\":%d,\"recv4\":%d,\"recv6\":%d,"
           "\"peer4\":%d,\"peer6\":%d,\"resolvedSocket\":%s,\"dnsAttribution\":\"unverified\",\"ready\":false}\n",
           query(fd, BPF_CGROUP_INET4_CONNECT), query(fd, BPF_CGROUP_INET6_CONNECT),
           query(fd, BPF_CGROUP_UDP4_SENDMSG), query(fd, BPF_CGROUP_UDP6_SENDMSG),
           query(fd, BPF_CGROUP_UDP4_RECVMSG), query(fd, BPF_CGROUP_UDP6_RECVMSG),
           query(fd, BPF_CGROUP_INET4_GETPEERNAME), query(fd, BPF_CGROUP_INET6_GETPEERNAME),
           access("/run/systemd/resolve/io.systemd.Resolve", F_OK) == 0 ? "true" : "false");
    return close(fd) == 0 ? 0 : 1;
}
