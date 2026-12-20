// One shared Bonjour connection per operation. Only DNSServiceProcessResult calls
// the callbacks, synchronously on this thread. Closing stop's peer cancels even
// when no records arrive. Deallocating the parent releases every child operation.
#include <arpa/inet.h>
#include <dns_sd.h>
#include <errno.h>
#include <poll.h>
#include <strings.h>
#include <string.h>

static const char type[] = "_roundhouse._udp";
static const DNSServiceFlags shared = kDNSServiceFlagsShareConnection;

typedef struct {
    DNSServiceRef dns;
    DNSServiceErrorType error;
} Operation;

static int32_t run(Operation *op, int stop) {
    struct pollfd fds[] = {{stop, POLLIN, 0}, {DNSServiceRefSockFD(op->dns), POLLIN, 0}};
    while (!op->error) {
        if (poll(fds, 2, -1) < 0) {
            if (errno == EINTR) continue;
            op->error = kDNSServiceErr_Unknown;
            break;
        }
        if (fds[0].revents) break;
        DNSServiceErrorType error = DNSServiceProcessResult(op->dns);
        if (error) op->error = error;
    }
    DNSServiceRefDeallocate(op->dns);
    return op->error;
}

static void registered(DNSServiceRef ref, DNSServiceFlags flags, DNSServiceErrorType error,
                       const char *name, const char *regtype, const char *domain, void *ctx) {
    (void)ref; (void)flags; (void)name; (void)regtype; (void)domain;
    if (error) ((Operation *)ctx)->error = error;
}

int32_t rh_publish(int stop, const char *const *names, size_t count, uint16_t port) {
    Operation op = {0};
    DNSServiceErrorType error = DNSServiceCreateConnection(&op.dns);
    if (error) return error;
    for (size_t i = 0; i < count && !op.error; ++i) {
        DNSServiceRef child = op.dns;
        op.error = DNSServiceRegister(&child, shared | kDNSServiceFlagsNoAutoRename, 0, names[i],
                                      type, "local.", NULL, htons(port), 0, NULL, registered, &op);
    }
    return run(&op, stop);
}

typedef uint16_t (*Recognize)(const void *, const char *);
typedef void (*Found)(const void *, const uint8_t *, uint16_t, uint32_t);
typedef struct Search Search;
typedef struct {
    Search *search;
    uint16_t port;
    int queried;
} Candidate;

struct Search {
    Operation op;
    const void *context;
    Recognize recognize;
    Found found;
    size_t count;
    Candidate candidates[16];
};

static void address(DNSServiceRef ref, DNSServiceFlags flags, uint32_t index, DNSServiceErrorType error,
                    const char *host, const struct sockaddr *addr, uint32_t ttl, void *ctx) {
    (void)ref; (void)host; (void)ttl;
    if (error || !(flags & kDNSServiceFlagsAdd) || !addr) return;
    Candidate *candidate = ctx;
    Search *s = candidate->search;
    struct in6_addr ip = {0};
    uint32_t scope = 0;
    if (addr->sa_family == AF_INET) {
        ip.s6_addr[10] = ip.s6_addr[11] = 0xff;
        memcpy(ip.s6_addr + 12, &((const struct sockaddr_in *)addr)->sin_addr, 4);
    } else if (addr->sa_family == AF_INET6) {
        ip = ((const struct sockaddr_in6 *)addr)->sin6_addr;
        if (IN6_IS_ADDR_LINKLOCAL(&ip)) scope = index;
    } else return;
    s->found(s->context, ip.s6_addr, candidate->port, scope);
}

static void resolved(DNSServiceRef ref, DNSServiceFlags flags, uint32_t index, DNSServiceErrorType error,
                     const char *name, const char *host, uint16_t port, uint16_t size, const unsigned char *txt, void *ctx) {
    (void)ref; (void)flags; (void)name; (void)size; (void)txt;
    Candidate *candidate = ctx;
    if (error || candidate->queried || ntohs(port) != candidate->port || !host) return;
    size_t len = strlen(host);
    if (len <= 7 || strcasecmp(host + len - 7, ".local.")) return;
    DNSServiceRef child = candidate->search->op.dns;
    candidate->queried = !DNSServiceGetAddrInfo(&child, shared | kDNSServiceFlagsForceMulticast,
                                                index, 0, host, address, candidate);
}

static void browsed(DNSServiceRef ref, DNSServiceFlags flags, uint32_t index, DNSServiceErrorType error,
                    const char *name, const char *regtype, const char *domain, void *ctx) {
    (void)ref;
    Search *s = ctx;
    if (error) { s->op.error = error; return; }
    if (!(flags & kDNSServiceFlagsAdd) || s->count == sizeof(s->candidates) / sizeof(Candidate)) return;
    uint16_t port = s->recognize(s->context, name);
    if (!port) return;
    Candidate *candidate = &s->candidates[s->count++];
    *candidate = (Candidate){s, port, 0};
    DNSServiceRef child = s->op.dns;
    DNSServiceResolve(&child, shared, index, name, regtype, domain, resolved, candidate);
}

int32_t rh_browse(int stop, const void *context, Recognize recognize, Found found) {
    Search s = {.context = context, .recognize = recognize, .found = found};
    DNSServiceErrorType error = DNSServiceCreateConnection(&s.op.dns);
    if (error) return error;
    DNSServiceRef child = s.op.dns;
    s.op.error = DNSServiceBrowse(&child, shared, 0, type, "local.", browsed, &s);
    return run(&s.op, stop);
}
