// Non-root PID 1 of the private combined NSS experiment. Only the test
// controller gets the container capabilities, never the DNS clients.
#define _GNU_SOURCE
#include <assert.h>
#include <bpf/bpf.h>
#include <bpf/libbpf.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/rtnetlink.h>
#include <linux/sock_diag.h>
#include <linux/unix_diag.h>
#include <linux/capability.h>
#include <linux/magic.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>
#include "nss.h"

#ifdef NDEBUG
#error Isolation checks require assertions
#endif

static void links(int group, __u32 expected) {
    __u32 count = 0;
    assert(bpf_prog_query(group, BPF_CGROUP_UNIX_CONNECT, 0, NULL, NULL, &count) == 0);
    assert(count == expected);
}

static void clear_selection(int map) {
    __u32 key = 0;
    struct batch empty = {0}, readback;
    assert(bpf_map_update_elem(map, &key, &empty, BPF_ANY) == 0);
    assert(bpf_map_lookup_elem(map, &key, &readback) == 0);
    assert(!memcmp(&empty, &readback, sizeof(empty)));
}

static void check_actor(__u32 pid, char label) {
    assert(pid > 1);
    char link[64], name[64], expected[] = "/work/A";
    expected[6] = label;
    snprintf(link, sizeof(link), "/proc/%u/exe", pid);
    ssize_t n = readlink(link, name, sizeof(name));
    assert(n == (ssize_t)strlen(expected) && !memcmp(name, expected, n));
}

// Fixture-only admission probe. Both clients are waiting on pipes, so the
// caller can compare their live descriptors without racing another lookup.
// Count only peers of the isolated system resolver. Never read socket data.
static int owns_socket(__u32 pid, __u32 inode) {
    char name[64];
    snprintf(name, sizeof(name), "/proc/%u/fd", pid);
    DIR *fds = opendir(name);
    assert(fds);
    int found = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(fds);
        if (!entry) {
            assert(!errno);
            break;
        }
        if (entry->d_name[0] == '.') continue;
        struct stat info;
        assert(fstatat(dirfd(fds), entry->d_name, &info, 0) == 0);
        if (S_ISSOCK(info.st_mode) && info.st_ino == inode) found = 1;
    }
    assert(closedir(fds) == 0);
    return found;
}

static unsigned int held_resolvers(const __u32 pids[2]) {
    static const char endpoint[] = "/run/systemd/resolve/io.systemd.Resolve";
    int fd = socket(AF_NETLINK, SOCK_RAW | SOCK_CLOEXEC, NETLINK_SOCK_DIAG);
    assert(fd >= 0);
    struct sockaddr_nl kernel = {.nl_family = AF_NETLINK};
    struct {
        struct nlmsghdr header;
        struct unix_diag_req query;
    } request = {
        .header = {.nlmsg_len = sizeof(request), .nlmsg_type = SOCK_DIAG_BY_FAMILY,
                   .nlmsg_flags = NLM_F_REQUEST | NLM_F_DUMP, .nlmsg_seq = 1},
        .query = {.sdiag_family = AF_UNIX, .udiag_states = ~0U,
                  .udiag_show = UDIAG_SHOW_PEER | UDIAG_SHOW_NAME},
    };
    assert(sendto(fd, &request, sizeof(request), 0, (struct sockaddr *)&kernel, sizeof(kernel)) ==
           (ssize_t)sizeof(request));
    unsigned int held = 0;
    for (;;) {
        _Alignas(struct nlmsghdr) char buf[32768];
        ssize_t n = recv(fd, buf, sizeof(buf), MSG_TRUNC);
        assert(n > 0 && (size_t)n <= sizeof(buf));
        for (struct nlmsghdr *h = (void *)buf; NLMSG_OK(h, n); h = NLMSG_NEXT(h, n)) {
            assert(h->nlmsg_seq == 1 && !(h->nlmsg_flags & NLM_F_DUMP_INTR));
            if (h->nlmsg_type == NLMSG_DONE) {
                assert(NLMSG_PAYLOAD(h, 0) >= sizeof(int) && *(int *)NLMSG_DATA(h) == 0);
                close(fd);
                return held;
            }
            assert(h->nlmsg_type == SOCK_DIAG_BY_FAMILY &&
                   h->nlmsg_len >= NLMSG_LENGTH(sizeof(struct unix_diag_msg)));
            struct unix_diag_msg *msg = NLMSG_DATA(h);
            unsigned int left = NLMSG_PAYLOAD(h, sizeof(*msg));
            __u32 peer = 0;
            int resolver = 0;
            for (struct rtattr *a = (void *)(msg + 1); RTA_OK(a, left); a = RTA_NEXT(a, left)) {
                if (a->rta_type == UNIX_DIAG_NAME) {
                    size_t len = RTA_PAYLOAD(a);
                    resolver = (len == sizeof(endpoint) || len == sizeof(endpoint) - 1) &&
                               !memcmp(RTA_DATA(a), endpoint, len);
                }
                if (a->rta_type == UNIX_DIAG_PEER && RTA_PAYLOAD(a) == sizeof(peer))
                    memcpy(&peer, RTA_DATA(a), sizeof(peer));
            }
            assert(left == 0);
            if (resolver && peer) {
                for (int i = 0; i < 2; i++)
                    if (owns_socket(pids[i], peer)) held |= 1U << i;
            }
        }
        assert(n == 0);
    }
}

int main(void) {
    alarm(60);
    assert(getpid() == 1 && getuid() != 0 && access("/run/.containerenv", F_OK) == 0);
    struct statfs fs;
    assert(statfs("/sys/fs/cgroup", &fs) == 0 && fs.f_type == CGROUP2_SUPER_MAGIC);
    FILE *members = fopen("/sys/fs/cgroup/cgroup.procs", "r");
    int pid;
    assert(members && fscanf(members, "%d", &pid) == 1 && pid == 1 && fscanf(members, "%d", &pid) == EOF);
    fclose(members);
    int group = open("/sys/fs/cgroup", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    links(group, 0);
    struct stat ns;
    assert(stat("/proc/self/ns/pid", &ns) == 0);
    struct bpf_object *obj = bpf_object__open_file("nss.bpf.o", NULL);
    assert(obj && bpf_object__load(obj) == 0);
    // The verifier requires PERFMON to read the Unix destination in this
    // address hook. We never open performance events or tracing programs.
    struct __user_cap_header_struct header = {.version = _LINUX_CAPABILITY_VERSION_3};
    struct __user_cap_data_struct caps[2] = {0};
    assert(syscall(SYS_capget, &header, caps) == 0);
    unsigned int index = CAP_TO_INDEX(CAP_PERFMON);
    caps[index].effective &= ~CAP_TO_MASK(CAP_PERFMON);
    caps[index].permitted &= ~CAP_TO_MASK(CAP_PERFMON);
    caps[index].inheritable &= ~CAP_TO_MASK(CAP_PERFMON);
    assert(syscall(SYS_capset, &header, caps) == 0);
    assert(syscall(SYS_capget, &header, caps) == 0);
    assert(!((caps[index].effective | caps[index].permitted | caps[index].inheritable) &
             CAP_TO_MASK(CAP_PERFMON)));
    struct bpf_program *prog = bpf_object__find_program_by_name(obj, "paired");
    int map = bpf_object__find_map_fd_by_name(obj, "selected");
    assert(prog && map >= 0);

    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair) == 0);
    pid_t runner = fork();
    assert(runner >= 0);
    if (!runner) {
        struct __user_cap_data_struct empty[2] = {0};
        assert(syscall(SYS_capset, &header, empty) == 0);
        umask(0077);
        assert(dup2(pair[1], STDIN_FILENO) == STDIN_FILENO);
        execl("/usr/bin/python3", "python3", "-B", "tests/fixtures/resolved.py", "--paired", NULL);
        _exit(1);
    }
    close(pair[1]);
    __u32 key = 0, pids[3];
    struct batch batch = {.device = ns.st_dev, .inode = ns.st_ino};
    int link = -1;
    int rounds = 0;
    for (;;) {
        if (recv(pair[0], pids, sizeof(pids), MSG_WAITALL) != sizeof(pids)) {
            assert(bpf_map_lookup_elem(map, &key, &batch) == 0);
            fprintf(stderr, "NSS control lost after %d rounds, selected hits %u/%u/%u\n",
                    rounds, batch.hits[0], batch.hits[1], batch.hits[2]);
            return 1;
        }
        if (link >= 0) {
            assert(bpf_map_lookup_elem(map, &key, &batch) == 0);
            assert(batch.hits[0] == 1 && batch.hits[1] == 1);
            assert(batch.hits[2] == (batch.pid[2] != 0));
            rounds++;
        }
        if (!pids[0] && !pids[1] && !pids[2]) break;
        assert(rounds < 46 && pids[0] != pids[1] && pids[2] != pids[0] && pids[2] != pids[1]);
        int helpers = rounds >= 21 && rounds < 25;
        check_actor(pids[0], helpers ? 'D' : 'A');
        check_actor(pids[1], helpers ? 'E' : 'B');
        // The independent D is only selected in the override round.
        if (rounds == 22) check_actor(pids[2], 'D');
        else assert(!pids[2]);
        // Admission is provisional until the second read. No client receives
        // permission to start the measured lookups until the final 'x'.
        if (link < 0) {
            unsigned int held = held_resolvers(pids);
            if (held) {
                assert(held == 1 && rounds == 0);
                links(group, 0);
                assert(write(pair[0], "b", 1) == 1);
                continue;
            }
            // Let the runner reproduce a client connecting in the gap.
            char ready;
            assert(write(pair[0], "p", 1) == 1);
            assert(read(pair[0], &ready, 1) == 1 && ready == 'c');
        }
        memcpy(batch.pid, pids, sizeof(pids));
        memset(batch.hits, 0, sizeof(batch.hits));
        assert(bpf_map_update_elem(map, &key, &batch, BPF_ANY) == 0);
        if (link < 0) {
            link = bpf_link_create(bpf_program__fd(prog), group, BPF_CGROUP_UNIX_CONNECT, NULL);
            assert(link >= 0);
            links(group, 1);
            if (held_resolvers(pids)) {
                assert(close(link) == 0);
                link = -1;
                links(group, 0);
                clear_selection(map);
                assert(write(pair[0], "r", 1) == 1);
                continue;
            }
            puts("NSS admission: no held service connections at both checks");
        }
        assert(write(pair[0], "x", 1) == 1);
    }
    assert(rounds == 46 && close(link) == 0);
    clear_selection(map);
    links(group, 0);
    assert(write(pair[0], "x", 1) == 1);
    close(pair[0]);
    int status;
    assert(waitpid(runner, &status, 0) == runner && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    bpf_object__close(obj);
    close(group);
    puts("NSS private link: A=42 B=42 A/D=4 A/D/E=4 independent D=1, empty selection, remaining links 0");
    return 0;
}
