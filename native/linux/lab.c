// Dedicated PID 1 of the isolated Podman test only. No pinning or legacy attachments.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <assert.h>
#include <bpf/bpf.h>
#include <bpf/libbpf.h>
#include <fcntl.h>
#include <linux/capability.h>
#include <linux/magic.h>
#include <poll.h>
#include <signal.h>
#include <netdb.h>
#include <net/if.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
#include "lab.h"

#ifdef NDEBUG
#error Assertions are required for the isolation checks
#endif

// Keep expected authorization failures distinguishable from assertion failures.
enum { DENIED_TCX = 77, DENIED_BIND, DENIED_UID };

static int denied(void) {
    return errno == EPERM || errno == EACCES;
}

static void send_ready(int fd) {
    assert(write(fd, "x", 1) == 1);
}

static void wait_ready(int fd) {
    char c;
    assert(read(fd, &c, 1) == 1);
    if (c == '!') _exit(DENIED_UID);
    assert(c == 'x');
}

static void stream(int family, struct sockaddr *addr, socklen_t len) {
    int server = socket(family, SOCK_STREAM, 0);
    int client = socket(family, SOCK_STREAM, 0);
    assert(bind(server, addr, len) == 0 && listen(server, 1) == 0);
    assert(getsockname(server, addr, &len) == 0 && connect(client, addr, len) == 0);
    int peer = accept(server, NULL, NULL);
    send_ready(client);
    wait_ready(peer);
    close(client);
    close(peer);
    close(server);
}

// Only paired loopback sockets in this process, with no external listener.
struct endpoints {
    struct sockaddr_storage addr[2 * TARGETS];
    struct pollfd fds[2 * TARGETS];
    socklen_t len;
    int count;
};

static struct sockaddr *address(struct endpoints *e, int index) {
    return (struct sockaddr *)&e->addr[index];
}

static void prepare(struct endpoints *e, int family, int type, int dns) {
    e->count = dns || type == SOCK_STREAM ? 2 : 2 * TARGETS;
    for (int i = 0; i < e->count; i++) {
        struct sockaddr *addr = address(e, i);
        addr->sa_family = family;
        int port = ORIGINAL + i;
        if (type == SOCK_STREAM && i) port = ALTERNATE;
        if (dns) port = i ? DNS_ALT : 53;
        if (family == AF_INET) {
            struct sockaddr_in *v4 = (struct sockaddr_in *)addr;
            v4->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
            v4->sin_port = htons(port);
            e->len = sizeof(*v4);
        } else {
            struct sockaddr_in6 *v6 = (struct sockaddr_in6 *)addr;
            v6->sin6_addr = in6addr_loopback;
            v6->sin6_port = htons(port);
            e->len = sizeof(*v6);
        }
        int fd = socket(family, type, 0);
        assert(fd >= 0);
        int bound = bind(fd, addr, e->len);
        if (bound < 0 && dns && port == 53 && denied()) {
            perror("fixture DNS bind denied");
            _exit(DENIED_BIND);
        }
        assert(bound == 0);
        if (type == SOCK_STREAM) assert(listen(fd, 2) == 0);
        e->fds[i] = (struct pollfd){.fd = fd, .events = POLLIN};
    }
}

static int arrived(struct endpoints *e, int expected) {
    assert(poll(e->fds, e->count, 1000) == 1);
    if (e->fds[expected].revents != POLLIN) {
        for (int i = 0; i < e->count; i++) {
            if (e->fds[i].revents)
                fprintf(stderr, "fixture IPv%d: expected endpoint %d, received on %d\n",
                        e->addr[i].ss_family == AF_INET ? 4 : 6, expected, i);
        }
        assert(0 && "unexpected endpoint");
    }
    return e->fds[expected].fd;
}

static void dispose(struct endpoints *e) {
    assert(poll(e->fds, e->count, 0) == 0);
    for (int i = 0; i < e->count; i++) close(e->fds[i].fd);
}

static void check_peer(int client, struct endpoints *e) {
    struct sockaddr_storage peer = {0};
    socklen_t len = sizeof(peer);
    assert(getpeername(client, (struct sockaddr *)&peer, &len) == 0);
    assert(len == e->len && memcmp(&peer, &e->addr[0], len) == 0);
}

static int connect_to(int family, int type, struct endpoints *e) {
    int fd = socket(family, type, 0);
    assert(connect(fd, address(e, 0), e->len) == 0);
    check_peer(fd, e);
    return fd;
}

static void datagram(struct endpoints *e, int client, int index, int routed, int connected) {
    struct sockaddr *target = address(e, index);
    if (connected) send_ready(client);
    else assert(sendto(client, "x", 1, 0, target, e->len) == 1);
    int server = arrived(e, index + (routed ? TARGETS : 0));
    struct sockaddr_storage peer = {0};
    socklen_t len = sizeof(peer);
    char c;
    assert(recvfrom(server, &c, 1, 0, (struct sockaddr *)&peer, &len) == 1 && c == 'x');
    assert(sendto(server, "y", 1, 0, (struct sockaddr *)&peer, len) == 1);
    assert(recvfrom(client, &c, 1, 0, (struct sockaddr *)&peer, &len) == 1 && c == 'y');
    assert(len == e->len && memcmp(&peer, target, len) == 0);
}

static void exchange(int family, int channel, int routed) {
    struct endpoints tcp = {0}, udp = {0};
    prepare(&tcp, family, SOCK_STREAM, 0);
    prepare(&udp, family, SOCK_DGRAM, 0);
    int stream_fd = connect_to(family, SOCK_STREAM, &tcp);
    int peer = accept(arrived(&tcp, routed), NULL, NULL);
    send_ready(stream_fd);
    wait_ready(peer);
    int client = socket(family, SOCK_DGRAM, 0);
    int connected = connect_to(family, SOCK_DGRAM, &udp);
    datagram(&udp, connected, 0, routed, 1);
    datagram(&udp, client, 0, routed, 0);
    datagram(&udp, client, 1, routed, 0);

    // The controller now stops choosing the alternate endpoint for new flows.
    if (routed) { send_ready(channel); wait_ready(channel); }
    check_peer(stream_fd, &tcp);
    check_peer(connected, &udp);
    send_ready(stream_fd);
    wait_ready(peer);
    datagram(&udp, connected, 0, routed, 1);
    datagram(&udp, client, 1, routed, 0);
    datagram(&udp, client, 0, routed, 0);
    datagram(&udp, client, 2, 0, 0);
    int fresh = socket(family, SOCK_DGRAM, 0);
    datagram(&udp, fresh, 0, 0, 0);
    int direct = connect_to(family, SOCK_STREAM, &tcp);
    int second = accept(arrived(&tcp, 0), NULL, NULL);
    send_ready(direct);
    wait_ready(second);
    close(direct);
    close(second);
    close(fresh);
    close(client);
    close(connected);
    close(stream_fd);
    close(peer);
    dispose(&tcp);
    dispose(&udp);
    if (routed) { send_ready(channel); wait_ready(channel); }
}

// The DNS fixture answers only one fixed A question. Each endpoint has a
// different answer even though the owner, query name and TTL do not change.
static struct endpoints resolvers[2];

struct response {
    int fd;
    struct sockaddr_storage peer;
    socklen_t len;
    unsigned char packet[sizeof(question) + 16];
};

static void collect(struct endpoints *e, int routed, struct response *reply) {
    int fd = arrived(e, routed);
    unsigned char packet[512];
    reply->fd = fd;
    reply->len = sizeof(reply->peer);
    ssize_t n = recvfrom(fd, packet, sizeof(packet), 0, (struct sockaddr *)&reply->peer, &reply->len);
    assert(n >= (ssize_t)sizeof(question) && packet[4] == 0 && packet[5] == 1);
    assert(!memcmp(packet + 12, question + 12, sizeof(question) - 12));
    const unsigned char record[] = {
        0xc0,12, 0,1, 0,1, 0,0,0,60, 0,4, 127,0,0,7 + routed
    };
    packet[2] = 0x81;
    packet[3] = 0x80;
    memset(packet + 6, 0, 6);
    packet[7] = 1;
    memcpy(packet + sizeof(question), record, sizeof(record));
    memcpy(reply->packet, packet, sizeof(reply->packet));
}

static void respond(struct response *reply) {
    assert(sendto(reply->fd, reply->packet, sizeof(reply->packet), 0,
                  (struct sockaddr *)&reply->peer, reply->len) == (ssize_t)sizeof(reply->packet));
}

static void answer(struct endpoints *e, int routed) {
    struct response reply = {0};
    collect(e, routed, &reply);
    respond(&reply);
}

enum dns_step { CONNECT_RESOLVER, SEND_QUESTION, EXPECT_ORIGINAL, EXPECT_ALTERNATE };
static void direct(int fd, int family, int id, enum dns_step step) {
    struct sockaddr_in v4 = {.sin_family = AF_INET, .sin_port = htons(53),
                             .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    struct sockaddr_in6 v6 = {.sin6_family = AF_INET6, .sin6_port = htons(53),
                              .sin6_addr = IN6ADDR_LOOPBACK_INIT};
    const struct sockaddr *target = family == AF_INET ? (struct sockaddr *)&v4 : (struct sockaddr *)&v6;
    socklen_t size = family == AF_INET ? sizeof(v4) : sizeof(v6);
    if (step == CONNECT_RESOLVER) {
        assert(connect(fd, target, size) == 0);
        return;
    }
    unsigned char packet[sizeof(question)];
    memcpy(packet, question, sizeof(packet));
    packet[1] += id;
    if (step == SEND_QUESTION) {
        assert(sendto(fd, packet, sizeof(packet), 0, target, size) == (ssize_t)sizeof(packet));
        return;
    }
    struct sockaddr_storage peer = {0};
    socklen_t len = sizeof(peer);
    unsigned char reply[512];
    ssize_t n = recvfrom(fd, reply, sizeof(reply), 0, (struct sockaddr *)&peer, &len);
    assert(n == (ssize_t)sizeof(question) + 16 && !memcmp(reply, packet, 2));
    assert(len == size && !memcmp(&peer, target, len));
    assert(reply[2] == 0x81 && reply[3] == 0x80 && reply[7] == 1);
    assert(!memcmp(reply + 12, question + 12, sizeof(question) - 12));
    assert(!memcmp(reply + n - 4, step == EXPECT_ALTERNATE ? "\x7f\0\0\x08" : "\x7f\0\0\x07", 4));
}

static void query(int fd, int routed) {
    // Real glibc files/dns resolver with a private IPv4 loopback stub.
    struct addrinfo hints = {.ai_family = AF_INET, .ai_socktype = SOCK_STREAM};
    struct addrinfo *result = NULL;
    assert(getaddrinfo("ap.proxy.test.", NULL, &hints, &result) == 0);
    assert(result && !result->ai_next && result->ai_family == AF_INET);
    const struct sockaddr_in *ip = (struct sockaddr_in *)result->ai_addr;
    assert(ip->sin_addr.s_addr == htonl(0x7f000007 + routed));
    freeaddrinfo(result);

    direct(fd, AF_INET6, 0, SEND_QUESTION);
    direct(fd, AF_INET6, 0, routed ? EXPECT_ALTERNATE : EXPECT_ORIGINAL);
}

static int completed_pairs;

static void check_dns(int channel, int routed) {
    assert(write(channel, routed ? "r" : "d", 1) == 1);
    answer(&resolvers[0], routed);
    answer(&resolvers[1], routed);
    wait_ready(channel);
    completed_pairs++;
}

// Keep three same-name questions outstanding across two policy changes.
// The resolver deliberately returns the newest answer first.
enum { BATCH = 3 };

static void overlap(int channel, int dns, int family) {
    for (int i = 0; i < BATCH; ++i) {
        wait_ready(channel);
        direct(dns, family, i, SEND_QUESTION);
    }
    for (int i = BATCH - 1; i >= 0; --i)
        direct(dns, family, i, i == 1 ? EXPECT_ORIGINAL : EXPECT_ALTERNATE);
    send_ready(channel);
}

static void set_active(int map, struct observation *data, int active) {
    __u32 key = 0;
    assert(bpf_map_lookup_elem(map, &key, data) == 0);
    data->active = active;
    assert(bpf_map_update_elem(map, &key, data, BPF_ANY) == 0);
}

static void check_overlap(int channel, int map, struct observation *data) {
    assert(write(channel, "b", 1) == 1);
    for (int family = 0; family < 2; ++family) {
        struct response replies[BATCH] = {0};
        for (int i = 0; i < BATCH; ++i) {
            set_active(map, data, i != 1);
            send_ready(channel);
            collect(&resolvers[family], data->active, &replies[i]);
            assert(replies[i].packet[0] == question[0] && replies[i].packet[1] == question[1] + i);
        }
        set_active(map, data, 0); // Replies still belong to the original requests.
        for (int i = BATCH - 1; i >= 0; --i) respond(&replies[i]);
        wait_ready(channel);
    }
    set_active(map, data, 1);
}

// A connected datagram socket can send without supplying an address.
// Measure the actual path separately from the unconnected sendto tests.
static void connected_questions(int channel, int sockets[2], int reconnect) {
    for (int i = 0; i < 2; ++i) {
        int family = i ? AF_INET6 : AF_INET;
        if (reconnect) {
            if (sockets[i] >= 0) close(sockets[i]);
            sockets[i] = socket(family, SOCK_DGRAM, 0);
            direct(sockets[i], family, 0, CONNECT_RESOLVER);
        }
        assert(send(sockets[i], question, sizeof(question), 0) == sizeof(question));
        char route;
        assert(read(channel, &route, 1) == 1 && (route == 'r' || route == 'd'));
        direct(sockets[i], family, 0, route == 'r' ? EXPECT_ALTERNATE : EXPECT_ORIGINAL);
    }
    send_ready(channel);
}

static void probe_connected(int channel, int reconnect, int active) {
    assert(write(channel, reconnect ? "c" : "u", 1) == 1);
    for (int i = 0; i < 2; ++i) {
        struct endpoints *e = &resolvers[i];
        assert(poll(e->fds, e->count, 1000) == 1);
        int routed = e->fds[1].revents == POLLIN;
        answer(e, routed);
        assert(write(channel, routed ? "r" : "d", 1) == 1);
        if (active != routed)
            fprintf(stderr, "connected DNS IPv%d %s expected=%d observed=%d\n",
                    i ? 6 : 4, reconnect ? "new" : "reused", active, routed);
        assert(active == routed);
    }
    wait_ready(channel);
}

static void actor(int fd) {
    struct __user_cap_header_struct header = { .version = _LINUX_CAPABILITY_VERSION_3 };
    struct __user_cap_data_struct empty[2] = {0};
    assert(syscall(SYS_capset, &header, empty) == 0);
    int dns = socket(AF_INET6, SOCK_DGRAM, 0);
    int dns4 = socket(AF_INET, SOCK_DGRAM, 0);
    int connected[2] = {-1, -1};
    assert(dns >= 0 && dns4 >= 0);
    send_ready(fd);
    for (;;) {
        char command;
        assert(read(fd, &command, 1) == 1);
        if (command == 'q') break;
        if (command == 'c' || command == 'u') {
            connected_questions(fd, connected, command == 'c');
            continue;
        }
        if (command == 'b') {
            overlap(fd, dns4, AF_INET);
            overlap(fd, dns, AF_INET6);
            continue;
        }
        if (command == 'd' || command == 'r') {
            query(dns, command == 'r');
            send_ready(fd);
            continue;
        }
        assert(command == 'x' || command == 't');
        exchange(AF_INET, fd, command == 't');
        exchange(AF_INET6, fd, command == 't');
        struct sockaddr_un name = { .sun_family = AF_UNIX, .sun_path = "\0app-proxy-test" };
        stream(AF_UNIX, (struct sockaddr *)&name, sizeof(name));
        send_ready(fd);
    }
    for (int i = 0; i < 2; i++) if (connected[i] >= 0) close(connected[i]);
    close(dns4);
    close(dns);
    _exit(0);
}

static pid_t start_actor(int *channel, uid_t uid) {
    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    pid_t pid = fork();
    assert(pid >= 0);
    if (!pid) {
        // Do not inherit the controller's cgroup or the other actor's channel.
        assert(dup2(pair[1], 3) == 3 && close_range(4, ~0U, 0) == 0);
        if (uid != getuid() && setresuid(uid, uid, uid) < 0) {
            assert(denied());
            perror("fixture UID switch denied");
            assert(write(3, "!", 1) == 1);
            _exit(DENIED_UID);
        }
        assert(getuid() == uid && geteuid() == uid);
        actor(3);
    }
    close(pair[1]);
    *channel = pair[0];
    wait_ready(*channel);
    return pid;
}

static void run_actor(int channel) {
    send_ready(channel);
    wait_ready(channel);
}

static const enum bpf_attach_type hooks[] = {
    BPF_CGROUP_INET4_CONNECT, BPF_CGROUP_INET6_CONNECT,
    BPF_CGROUP_UDP4_SENDMSG, BPF_CGROUP_UDP6_SENDMSG,
    BPF_CGROUP_UDP4_RECVMSG, BPF_CGROUP_UDP6_RECVMSG,
    BPF_CGROUP_INET4_GETPEERNAME, BPF_CGROUP_INET6_GETPEERNAME, BPF_CGROUP_UNIX_CONNECT
};

static unsigned int loopback(void) {
    struct if_nameindex *devices = if_nameindex();
    assert(devices && devices[0].if_index && !strcmp(devices[0].if_name, "lo") && !devices[1].if_index);
    unsigned int index = devices[0].if_index;
    if_freenameindex(devices);
    return index;
}

static void check_links(int group, unsigned int expected) {
    __u32 attached = 0;
    int rc = bpf_prog_query(loopback(), BPF_TCX_EGRESS, 0, NULL, NULL, &attached);
    if (rc < 0 && denied()) {
        perror("fixture TCX query denied");
        _exit(DENIED_TCX);
    }
    assert(rc == 0);
    assert(attached == expected);
    for (unsigned i = 0; i < HOOK_COUNT; i++) {
        __u32 count = 0;
        assert(bpf_prog_query(group, hooks[i], 0, NULL, NULL, &count) == 0);
        assert(count == expected);
    }
}

static void owner(struct bpf_object *obj, int group, int fd) {
    struct bpf_program *prog;
    bpf_object__for_each_program(prog, obj) {
        enum bpf_attach_type type = bpf_program__expected_attach_type(prog);
        int target = type == BPF_TCX_EGRESS ? (int)loopback() : group;
        int link = bpf_link_create(bpf_program__fd(prog), target, type, NULL);
        if (link < 0) perror("private fixture link");
        assert(link >= 0);
    }
    send_ready(fd);
    char command;
    ssize_t count = read(fd, &command, 1);
    if (count == 1 && command == 'k') raise(SIGKILL);
    assert(count == 0); // The controller disconnected without a release message.
    // No detach call. The kernel must remove the links when the owner dies.
    _exit(0);
}

static pid_t start_owner(struct bpf_object *obj, int group, int *fd) {
    int control[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, control) == 0);
    pid_t holder = fork();
    assert(holder >= 0);
    if (!holder) { close(control[0]); owner(obj, group, control[1]); }
    close(control[1]);
    wait_ready(control[0]);
    check_links(group, 1);
    *fd = control[0];
    return holder;
}

static void join(pid_t child) {
    int status;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 0);
}

static void drop_capability(unsigned long mask) {
    struct __user_cap_header_struct header = { .version = _LINUX_CAPABILITY_VERSION_3 };
    struct __user_cap_data_struct caps[2] = {0};
    assert(syscall(SYS_capget, &header, caps) == 0);
    caps[0].effective &= ~mask;
    caps[0].permitted &= ~mask;
    caps[0].inheritable &= ~mask;
    assert(syscall(SYS_capset, &header, caps) == 0);
    assert(syscall(SYS_capget, &header, caps) == 0);
    assert(!((caps[0].effective | caps[0].permitted | caps[0].inheritable) & mask));
}

int main(int argc, char **argv) {
    int users = argc == 2 && strcmp(argv[1], "--users") == 0;
    assert(argc == 1 || users);
    alarm(15);
    setvbuf(stdout, NULL, _IOLBF, 0);
    assert(getpid() == 1 && access("/run/.containerenv", F_OK) == 0);
    struct statfs fs;
    assert(statfs("/sys/fs/cgroup", &fs) == 0 && fs.f_type == CGROUP2_SUPER_MAGIC);
    FILE *members = fopen("/sys/fs/cgroup/cgroup.procs", "r");
    int pid;
    assert(members && fscanf(members, "%d", &pid) == 1 && pid == 1 && fscanf(members, "%d", &pid) == EOF);
    fclose(members);
    int group = open("/sys/fs/cgroup", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    check_links(group, 0);
    int app, other, control;
    uid_t uid = users ? 10001 : getuid();
    pid_t child = start_actor(&app, uid);
    pid_t unrelated = start_actor(&other, users ? 10002 : uid);
    drop_capability(1u << CAP_SETUID);

    // Only PID 1 binds the two port 53 sockets. Drop that capability before loading the object.
    prepare(&resolvers[0], AF_INET, SOCK_DGRAM, 1);
    prepare(&resolvers[1], AF_INET6, SOCK_DGRAM, 1);
    drop_capability(1u << CAP_NET_BIND_SERVICE);
    check_dns(app, 0);
    probe_connected(app, 1, 0);
    probe_connected(other, 1, 0);
    struct stat ns;
    assert(stat("/proc/self/ns/pid", &ns) == 0);
    struct observation data = { .device = ns.st_dev, .inode = ns.st_ino, .actor = child, .uid = uid, .active = 1 };
    struct bpf_object *obj = bpf_object__open_file("lab.bpf.o", NULL);
    assert(obj && bpf_object__load(obj) == 0);
    int map = bpf_object__find_map_fd_by_name(obj, "results");
    __u32 key = 0;
    assert(bpf_map_update_elem(map, &key, &data, BPF_ANY) == 0);
    pid_t holder = start_owner(obj, group, &control);
    struct observation after;
    if (users) {
        // A stale selection names the second PID but still belongs to the first user.
        struct observation stale = data;
        stale.actor = unrelated;
        assert(bpf_map_update_elem(map, &key, &stale, BPF_ANY) == 0);
        run_actor(other);
        check_dns(other, 0);
        probe_connected(other, 0, 0);
        assert(bpf_map_lookup_elem(map, &key, &after) == 0 && !memcmp(&stale, &after, sizeof(stale)));
        assert(bpf_map_update_elem(map, &key, &data, BPF_ANY) == 0);
        puts("separate UIDs, same executable, matched PID with wrong UID: TCP/UDP/stub/direct unchanged");
    }
    run_actor(other);
    assert(bpf_map_lookup_elem(map, &key, &after) == 0 && !memcmp(&data, &after, sizeof(data)));
    assert(write(app, "t", 1) == 1);
    for (int i = 0; i < 2; i++) {
        for (int active = 0; active <= 1; active++) {
            wait_ready(app);
            set_active(map, &data, active);
            send_ready(app);
        }
    }
    wait_ready(app);
    assert(bpf_map_lookup_elem(map, &key, &data) == 0);
    for (int i = 0; i < 2; i++) {
        assert(data.tcp[i] == 2 && data.udp[i] == 1 && data.destinations[i] == 3 && data.replies[i] == 3);
        assert(data.calls[SEND4 + i] >= 2 && data.calls[RECV4 + i] >= 2 && data.calls[PEER4 + i] >= 5);
    }
    assert(data.calls[LOCAL] == 1);
    check_dns(other, 0);
    for (int i = 0; i < 3; i++) {
        set_active(map, &data, i != 1);
        check_dns(app, data.active);
    }
    check_overlap(app, map, &data);
    // Both actors already have connected resolver sockets. The unselected
    // actor must stay direct across all changes, even for the same question.
    probe_connected(app, 0, 1);
    probe_connected(app, 1, 1);
    for (int round = 0; round < 10; round++) {
        for (int active = 0; active <= 1; active++) {
            set_active(map, &data, active);
            probe_connected(app, 0, active);
            probe_connected(other, 0, 0);
        }
    }
    puts("connected DNS: 10 disable/enable cycles, IPv4/6 selected 40/40, unrelated 40/40");
    assert(bpf_map_lookup_elem(map, &key, &data) == 0);
    close(control);
    join(holder);
    check_links(group, 0);
    probe_connected(app, 0, 0);
    run_actor(app);
    check_dns(app, 0);
    assert(bpf_map_lookup_elem(map, &key, &after) == 0 && !memcmp(&data, &after, sizeof(data)));

    // Reattach with the same running actors, then lose the link owner itself.
    holder = start_owner(obj, group, &control);
    probe_connected(app, 0, 1);
    check_dns(app, 1);
    assert(bpf_map_lookup_elem(map, &key, &data) == 0);
    assert(write(control, "k", 1) == 1);
    int status;
    assert(waitpid(holder, &status, 0) == holder && WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL);
    close(control);
    check_links(group, 0);
    probe_connected(app, 0, 0);
    run_actor(app);
    run_actor(other);
    check_dns(app, 0);
    check_dns(other, 0);
    dispose(&resolvers[0]);
    dispose(&resolvers[1]);
    assert(write(app, "q", 1) == 1 && write(other, "q", 1) == 1);
    join(child);
    join(unrelated);
    assert(bpf_map_lookup_elem(map, &key, &after) == 0 && !memcmp(&data, &after, sizeof(data)));
    int pending = bpf_object__find_map_fd_by_name(obj, "pending");
    __u64 next;
    assert(pending >= 0);
    int remaining = bpf_map_get_next_key(pending, NULL, &next);
    if (remaining != -ENOENT)
        fprintf(stderr, "pending lookup=%d errno=%d, questions=%u answers=%u\n",
                remaining, errno, data.questions, data.answers);
    assert(remaining == -ENOENT);
    assert(data.questions == 36 && data.questions == data.answers);
    printf("loopback TCX: %u questions, %u matched replies, pending 0, links 0\n",
           data.questions, data.answers);
    bpf_object__close(obj);
    close(group);
    assert(completed_pairs == (users ? 10 : 9));
    printf("private cgroup: 9/9 hooks, unrelated 0, v4/v6 TCP and UDP paired endpoints, "
           "old and new paths after disable, restored peers, Unix 1/1, glibc stub %d and direct DNS %d, "
           "out-of-order v4/v6 DNS 6/6, controller EOF and holder loss: 0 links, unchanged after release\n",
           completed_pairs, completed_pairs);
    return 0;
}
