// Private fixture only. No destination addresses, paths or payloads are configurable.
#include <linux/bpf.h>
#include <linux/in.h>
#include <linux/if_ether.h>
#include <linux/ip.h>
#include <linux/ipv6.h>
#include <linux/udp.h>
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_endian.h>
#include "lab.h"

struct {
    __uint(type, BPF_MAP_TYPE_ARRAY);
    __uint(max_entries, 1);
    __type(key, __u32);
    __type(value, struct observation);
} results SEC(".maps");

// The test has exactly three paired destinations per address family.
// An existing association outlives a rule switch, but never its socket.
struct choices {
    __u32 seen, alternate;
};

struct {
    __uint(type, BPF_MAP_TYPE_SK_STORAGE);
    __uint(map_flags, BPF_F_NO_PREALLOC);
    __type(key, int);
    __type(value, struct choices);
} flows SEC(".maps");

static __always_inline int observe(struct bpf_sock_addr *ctx, enum hook kind) {
    __u32 key = 0;
    struct observation *result = bpf_map_lookup_elem(&results, &key);
    struct bpf_pidns_info peer = {};
    if (!result || bpf_get_ns_current_pid_tgid(result->device, result->inode, &peer, sizeof(peer))
        || peer.tgid != result->actor || (__u32)bpf_get_current_uid_gid() != result->uid)
        return 1;

    // Only one single-threaded test actor can write. Its parent reads after a barrier.
    result->calls[kind]++;
    if (kind == CONNECT4 || kind == CONNECT6) {
        if (ctx->protocol == IPPROTO_TCP) result->tcp[kind]++;
        if (ctx->protocol == IPPROTO_UDP) result->udp[kind]++;
    }
    if (kind == LOCAL) return 1;
    if (kind % 2 == 0) {
        if (ctx->user_ip4 != bpf_htonl(INADDR_LOOPBACK)) return 1;
    } else if (ctx->user_ip6[0] || ctx->user_ip6[1] || ctx->user_ip6[2] ||
               ctx->user_ip6[3] != bpf_htonl(1)) return 1;

    const int reply = kind >= RECV4;
    const __u32 port = bpf_ntohs(ctx->user_port);
    __u32 index = port - (reply ? ALTERNATE : ORIGINAL);
    if (index >= TARGETS || !ctx->sk) return 1;
    struct choices *flow = bpf_sk_storage_get(&flows, ctx->sk, 0,
        reply ? 0 : BPF_SK_STORAGE_GET_F_CREATE);
    if (!flow) return 1;
    const __u32 bit = 1u << index;
    if (!reply && !(flow->seen & bit)) {
        flow->seen |= bit;
        if (result->active) flow->alternate |= bit;
    }
    if (flow->alternate & bit) {
        ctx->user_port = bpf_htons((reply ? ORIGINAL : ALTERNATE) + index);
        if (kind == SEND4 || kind == SEND6) result->destinations[kind - SEND4] |= bit;
        if (kind == RECV4 || kind == RECV6) result->replies[kind - RECV4] |= bit;
    }
    return 1;
}

#define WATCH(name, kind) SEC("cgroup/" #name) int name(struct bpf_sock_addr *ctx) { return observe(ctx, kind); }
WATCH(connect4, CONNECT4)
WATCH(connect6, CONNECT6)
WATCH(sendmsg4, SEND4)
WATCH(sendmsg6, SEND6)
WATCH(recvmsg4, RECV4)
WATCH(recvmsg6, RECV6)
WATCH(getpeername4, PEER4)
WATCH(getpeername6, PEER6)
WATCH(connect_unix, LOCAL)
// One isolated interface, two loopback addresses and exactly one DNS
// question. Never retain packet contents. Owner death releases the TCX link.
struct {
    __uint(type, BPF_MAP_TYPE_HASH);
    __uint(max_entries, 8);
    __type(key, __u64);
    __type(value, __u8);
} pending SEC(".maps");

SEC("tcx/egress")
int fixture_dns(struct __sk_buff *skb) {
    __u32 offset = ETH_HLEN;
    if (skb->protocol == bpf_htons(ETH_P_IP)) {
        struct iphdr ip;
        if (bpf_skb_load_bytes(skb, offset, &ip, sizeof(ip)) || ip.ihl != 5 ||
            ip.protocol != IPPROTO_UDP || (ip.frag_off & bpf_htons(0x3fff)) ||
            ip.saddr != bpf_htonl(INADDR_LOOPBACK) || ip.daddr != ip.saddr) return TCX_NEXT;
        offset += sizeof(ip);
    } else if (skb->protocol == bpf_htons(ETH_P_IPV6)) {
        struct ipv6hdr ip;
        const __be32 local[4] = {0, 0, 0, bpf_htonl(1)};
        if (bpf_skb_load_bytes(skb, offset, &ip, sizeof(ip)) || ip.nexthdr != IPPROTO_UDP ||
            __builtin_memcmp(&ip.saddr, local, 16) || __builtin_memcmp(&ip.daddr, local, 16))
            return TCX_NEXT;
        offset += sizeof(ip);
    } else return TCX_NEXT;

    struct udphdr udp;
    if (bpf_skb_load_bytes(skb, offset, &udp, sizeof(udp))) return TCX_NEXT;
    int reply = udp.source == bpf_htons(DNS_ALT);
    if (!reply && udp.dest != bpf_htons(53)) return TCX_NEXT;
    unsigned char dns[sizeof(question)];
    if (bpf_skb_load_bytes(skb, offset + sizeof(udp), dns, sizeof(dns)) ||
        (dns[2] >> 7) != reply || dns[4] || dns[5] != 1 ||
        __builtin_memcmp(dns + 12, question + 12, sizeof(dns) - 12)) return TCX_NEXT;

    __u32 zero = 0;
    struct observation *result = bpf_map_lookup_elem(&results, &zero);
    struct bpf_pidns_info peer = {};
    if (!result || bpf_get_ns_current_pid_tgid(result->device, result->inode, &peer, sizeof(peer)))
        return TCX_NEXT;
    __u64 key = ((__u64)skb->protocol << 32) | ((__u32)(reply ? udp.dest : udp.source) << 16)
              | (dns[0] << 8) | dns[1];
    if (!reply) {
        if (!result->active || peer.tgid != result->actor ||
            bpf_get_socket_uid(skb) != result->uid || (__u32)bpf_get_current_uid_gid() != result->uid)
            return TCX_NEXT;
        __u8 waiting = 1;
        if (bpf_map_update_elem(&pending, &key, &waiting, BPF_NOEXIST)) return TCX_DROP;
        result->questions++;
    } else {
        if (peer.tgid != 1 || bpf_map_delete_elem(&pending, &key)) return TCX_NEXT;
        result->answers++;
    }
    __be16 old = reply ? udp.source : udp.dest;
    __be16 port = bpf_htons(reply ? 53 : DNS_ALT);
    if (bpf_l4_csum_replace(skb, offset + __builtin_offsetof(struct udphdr, check),
                            old, port, sizeof(port) | BPF_F_MARK_MANGLED_0) ||
        bpf_skb_store_bytes(skb, offset + (reply ? 0 : 2), &port, sizeof(port), BPF_F_INVALIDATE_HASH))
        return TCX_DROP;
    return TCX_NEXT;
}

char LICENSE[] SEC("license") = "GPL";
