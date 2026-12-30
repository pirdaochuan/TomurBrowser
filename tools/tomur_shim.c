/*
 * 托木尔浏览器 · 安卓沙箱兼容层（LD_PRELOAD）
 *
 * 安卓应用进程 seccomp 白名单不含 poll / access / epoll_wait / pkey_* /
 * set_robust_list / rseq。本兼容层双保险：
 *   1) PLT 包装：把引擎经 PLT 发起的上述调用改道为白名单等价 syscall；
 *   2) SIGSYS 兜底：安卓用 SECCOMP_RET_TRAP，被拦截时收到 SIGSYS。处理器
 *      读取 si_syscall，用白名单 syscall 模拟并把结果写回 ucontext 返回寄存器，
 *      使 glibc 内部（绕过 PLT）的调用也能存活；未知 syscall 写 stderr 便于诊断。
 *
 * 纯独立实现，不依赖头文件；按架构内联汇编发起系统调用。
 */
typedef unsigned long ulong_t;
typedef unsigned int uint_t;

extern int *__errno_location(void);
extern int sigaction(int, const void *, void *);

#define ENOSYS 38
#define AT_FDCWD (-100)
#define SIGSYS 31
#define SA_SIGINFO 4

#if defined(__x86_64__)
#define NR_ppoll 271
#define NR_faccessat 269
#define NR_epoll_pwait 281
#define NR_mprotect 10
#define NR_write 1
#define NR_set_robust_list 273
#define NR_rseq 334
#define NR_pkey_alloc 330
#define NR_pkey_mprotect 331
#define NR_access 21
#define NR_poll 7
#define NR_epoll_wait 232
/* ucontext 内偏移（已实测） */
#define UC_RET 144
#define UC_A1 104
#define UC_A2 112
#define UC_A3 136
static inline long sys6(long nr, long a, long b, long c, long d, long e, long f) {
    long ret;
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    register long r9 __asm__("r9") = f;
    __asm__ volatile("syscall"
                     : "=a"(ret)
                     : "a"(nr), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
                     : "rcx", "r11", "memory");
    return ret;
}
#elif defined(__aarch64__)
#define NR_ppoll 73
#define NR_faccessat 48
#define NR_epoll_pwait 22
#define NR_mprotect 226
#define NR_write 64
#define NR_set_robust_list 99
#define NR_rseq 293
#define NR_pkey_alloc 289
#define NR_pkey_mprotect 290
#define NR_access -1
#define NR_poll -1
#define NR_epoll_wait -1
/* ucontext 内偏移：uc_mcontext@40, sigcontext.regs[0]@48 */
#define UC_RET 48
#define UC_A1 48
#define UC_A2 56
#define UC_A3 64
static inline long sys6(long nr, long a, long b, long c, long d, long e, long f) {
    register long x8 __asm__("x8") = nr;
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    register long x3 __asm__("x3") = d;
    register long x4 __asm__("x4") = e;
    register long x5 __asm__("x5") = f;
    __asm__ volatile("svc #0"
                     : "+r"(x0)
                     : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5)
                     : "memory");
    return x0;
}
#else
#error "仅支持 x86_64 / aarch64"
#endif

static inline int finish(long ret) {
    if (ret < 0 && ret >= -4095) {
        *__errno_location() = (int)(-ret);
        return -1;
    }
    return (int)ret;
}

struct tomur_timespec { long tv_sec; long tv_nsec; };

/* ---- PLT 包装（引擎经 PLT 的调用） ---- */
int poll(void *fds, ulong_t nfds, int timeout) {
    struct tomur_timespec ts; void *tsp = 0;
    if (timeout >= 0) { ts.tv_sec = timeout / 1000; ts.tv_nsec = (long)(timeout % 1000) * 1000000L; tsp = &ts; }
    return finish(sys6(NR_ppoll, (long)fds, (long)nfds, (long)tsp, 0, 0, 0));
}
int access(const char *path, int mode) {
    return finish(sys6(NR_faccessat, AT_FDCWD, (long)path, mode, 0, 0, 0));
}
int epoll_wait(int epfd, void *events, int maxevents, int timeout) {
    return finish(sys6(NR_epoll_pwait, epfd, (long)events, maxevents, timeout, 0, 0));
}
int pkey_alloc(uint_t flags, uint_t access_rights) {
    (void)flags; (void)access_rights; *__errno_location() = ENOSYS; return -1;
}
int pkey_mprotect(void *addr, ulong_t len, int prot, int pkey) {
    (void)pkey; return finish(sys6(NR_mprotect, (long)addr, (long)len, prot, 0, 0, 0));
}

/* ---- SIGSYS 兜底 ---- */
static void put_msg(const char *s) {
    ulong_t n = 0; while (s[n]) n++;
    sys6(NR_write, 2, (long)s, (long)n, 0, 0, 0);
}
static void log_nr(long nr) {
    char buf[64]; int i = 0;
    const char *pre = "TOMUR-SHIM SIGSYS nr=";
    while (*pre) buf[i++] = *pre++;
    char tmp[24]; int t = 0;
    if (nr == 0) tmp[t++] = '0';
    long v = nr < 0 ? -nr : nr;
    while (v > 0) { tmp[t++] = (char)('0' + v % 10); v /= 10; }
    if (nr < 0) buf[i++] = '-';
    while (t > 0) buf[i++] = tmp[--t];
    buf[i++] = '\n'; buf[i] = 0;
    put_msg(buf);
}

static void sigsys_handler(int sig, void *info, void *uc) {
    (void)sig;
    int nr = *(int *)((char *)info + 16);   /* siginfo_t._sifields._sigsys._syscall */
    long a1 = *(long *)((char *)uc + UC_A1);
    long a2 = *(long *)((char *)uc + UC_A2);
    long a3 = *(long *)((char *)uc + UC_A3);
    long result;
    if (nr == NR_set_robust_list) {
        result = 0;
    } else if (nr == NR_rseq || nr == NR_pkey_alloc) {
        result = -ENOSYS;
    } else if (nr == NR_access) {
        result = sys6(NR_faccessat, AT_FDCWD, a1, a2, 0, 0, 0);
    } else if (nr == NR_poll) {
        struct tomur_timespec ts; void *tsp = 0;
        if (a3 >= 0) { ts.tv_sec = a3 / 1000; ts.tv_nsec = (a3 % 1000) * 1000000L; tsp = &ts; }
        result = sys6(NR_ppoll, a1, a2, (long)tsp, 0, 0, 0);
    } else if (nr == NR_epoll_wait) {
        result = sys6(NR_epoll_pwait, a1, a2, a3, 0, 0, 0);
    } else if (nr == NR_pkey_mprotect) {
        result = sys6(NR_mprotect, a1, a2, a3, 0, 0, 0);
    } else {
        log_nr(nr);
        result = -ENOSYS;
    }
    *(long *)((char *)uc + UC_RET) = result;
}

/* glibc struct sigaction 布局（已实测）：handler@0 mask@8(128B) flags@136 restorer@144 */
struct tomur_sigaction {
    void *handler;
    unsigned long mask[16];
    int flags;
    int _pad;
    void *restorer;
};

/* ---- 保护 SIGSYS 处理器不被引擎/glibc 复位 ---- */
#define RTLD_NEXT ((void *)-1)
extern void *dlsym(void *, const char *);
static int (*real_sigaction)(int, const void *, void *);
static void *(*real_signal)(int, void *);
static int (*real_sigprocmask)(int, const void *, void *);

static void resolve_real(void) {
    if (!real_sigaction) real_sigaction = (int (*)(int, const void *, void *))dlsym(RTLD_NEXT, "sigaction");
    if (!real_signal) real_signal = (void *(*)(int, void *))dlsym(RTLD_NEXT, "signal");
    if (!real_sigprocmask) real_sigprocmask = (int (*)(int, const void *, void *))dlsym(RTLD_NEXT, "sigprocmask");
}

/* 拦截 sigaction：任何对 SIGSYS 的改动都强制保留本兼容层处理器 */
int sigaction(int sig, const void *act, void *old) {
    resolve_real();
    if (sig == SIGSYS && act) {
        struct tomur_sigaction m;
        for (int i = 0; i < (int)sizeof(m); i++) ((char *)&m)[i] = ((const char *)act)[i];
        m.handler = (void *)sigsys_handler;
        m.flags |= SA_SIGINFO;
        return real_sigaction(sig, &m, old);
    }
    return real_sigaction(sig, act, old);
}
int __sigaction(int sig, const void *act, void *old) {
    return sigaction(sig, act, old);
}
int __libc_sigaction(int sig, const void *act, void *old) {
    return sigaction(sig, act, old);
}

/* 拦截 signal：忽略对 SIGSYS 的改动 */
void *signal(int sig, void *h) {
    resolve_real();
    if (sig == SIGSYS) return (void *)sigsys_handler;
    return real_signal(sig, h);
}

/* 拦截 sigprocmask/pthread_sigmask：禁止把 SIGSYS 加入阻塞集 */
static int guarded_sigprocmask(int how, const void *set, void *old) {
    resolve_real();
    if (set && how != 1 /*SIG_UNBLOCK*/) {
        unsigned long s[16];
        for (int i = 0; i < 16; i++) s[i] = ((const unsigned long *)set)[i];
        s[0] &= ~(1UL << 30);  /* SIGSYS=31 -> bit30 */
        return real_sigprocmask(how, s, old);
    }
    return real_sigprocmask(how, set, old);
}
int sigprocmask(int how, const void *set, void *old) { return guarded_sigprocmask(how, set, old); }
int pthread_sigmask(int how, const void *set, void *old) { return guarded_sigprocmask(how, set, old); }

/* 通过原始 rt_sigaction 安装处理器，绕过 glibc 信号表，避免被其复位 */
#if defined(__x86_64__)
#define NR_rt_sigaction 13
#define SA_RESTORER_FLAG 0x04000000UL
__attribute__((naked)) static void sigreturn_tramp(void) {
    __asm__ volatile("mov $15, %rax\n\tsyscall");
}
#else
#define NR_rt_sigaction 134
#define SA_RESTORER_FLAG 0UL
__attribute__((naked)) static void sigreturn_tramp(void) {
    __asm__ volatile("mov x8, #139\n\tsvc #0");
}
#endif
struct k_sigaction { void *handler; unsigned long flags; void *restorer; unsigned long mask; };
static void install_raw_handler(void) {
    struct k_sigaction k;
    k.handler = (void *)sigsys_handler;
    k.flags = SA_SIGINFO | SA_RESTORER_FLAG;
    k.restorer = (void *)sigreturn_tramp;
    k.mask = 0;
    long rc = sys6(NR_rt_sigaction, SIGSYS, (long)&k, 0, 8, 0, 0);
    if (rc != 0) put_msg("TOMUR-SHIM: 原始安装失败\n");
}

__attribute__((constructor))
static void tomur_shim_init(void) {
    resolve_real();
    install_raw_handler();
    put_msg("TOMUR-SHIM: 安卓沙箱兼容层已加载\n");
}

/* =====================================================================
 * 自带 DNS 解析（安卓没有 /etc/resolv.conf，glibc getaddrinfo 必然 EAI_AGAIN）
 * 拦截 getaddrinfo / freeaddrinfo / gethostbyname，用原始 UDP syscall 直接
 * 向系统 DNS（由 App 写入 TOMUR_RESOLV_CONF）+ 公共 DNS 查询 A/AAAA。
 * 全部 syscall 均在安卓 seccomp 白名单内。
 * ===================================================================== */
#if defined(__x86_64__)
#define NR_socket 41
#define NR_sendto 44
#define NR_recvfrom 45
#define NR_close 3
#define NR_openat 257
#define NR_read 0
#define NR_clock_gettime 228
#define NR_mmap 9
#define NR_munmap 11
#else
#define NR_socket 198
#define NR_sendto 206
#define NR_recvfrom 207
#define NR_close 57
#define NR_openat 56
#define NR_read 63
#define NR_clock_gettime 113
#define NR_mmap 222
#define NR_munmap 215
#endif

extern char *getenv(const char *);

struct t_sockaddr_in { unsigned short family; unsigned short port; unsigned char addr[4]; unsigned char zero[8]; };
struct t_sockaddr_in6 { unsigned short family; unsigned short port; unsigned int flowinfo; unsigned char addr[16]; unsigned int scope; };
struct t_addrinfo {
    int ai_flags; int ai_family; int ai_socktype; int ai_protocol;
    unsigned int ai_addrlen;
    void *ai_addr;
    char *ai_canonname;
    struct t_addrinfo *ai_next;
};
struct t_pollfd { int fd; short events; short revents; };

#define T_AF_INET 2
#define T_AF_INET6 10
#define T_EAI_NONAME (-2)
#define T_EAI_AGAIN (-3)
#define T_EAI_SERVICE (-8)
#define T_EAI_MEMORY (-10)
#define T_EAI_FAMILY (-6)

static int raw_open(const char *path) { return finish(sys6(NR_openat, AT_FDCWD, (long)path, 0, 0, 0, 0)); }
static long raw_read(int fd, void *buf, long n) { return sys6(NR_read, fd, (long)buf, n, 0, 0, 0); }
static void raw_close(int fd) { sys6(NR_close, fd, 0, 0, 0, 0, 0); }

static int parse4(const char *s, unsigned char out[4]) {
    int part = 0, digits = 0, i = 0;
    for (int k = 0; k < 4; k++) {
        part = 0; digits = 0;
        while (s[i] >= '0' && s[i] <= '9') { part = part * 10 + (s[i] - '0'); digits++; i++; if (part > 255) return 0; }
        if (!digits) return 0;
        out[k] = (unsigned char)part;
        if (k < 3) { if (s[i] != '.') return 0; i++; }
    }
    return s[i] == 0;
}

/* 读取 App 写好的 resolv.conf（nameserver 行），仅取 IPv4 */
static int load_nameservers(unsigned char ns[][4], int max) {
    int n = 0;
    const char *path = getenv("TOMUR_RESOLV_CONF");
    if (path && path[0]) {
        int fd = raw_open(path);
        if (fd >= 0) {
            char buf[1024]; long got = raw_read(fd, buf, sizeof(buf) - 1); raw_close(fd);
            if (got > 0) {
                buf[got] = 0;
                long i = 0;
                while (i < got && n < max) {
                    long start = i;
                    while (i < got && buf[i] != '\n') i++;
                    long end = i; if (i < got) i++;
                    /* line = buf[start..end) */
                    const char *pre = "nameserver";
                    int ok = 1; long p = start;
                    for (int k = 0; pre[k]; k++, p++) { if (p >= end || buf[p] != pre[k]) { ok = 0; break; } }
                    if (!ok) continue;
                    while (p < end && (buf[p] == ' ' || buf[p] == '\t')) p++;
                    long vs = p; while (p < end && buf[p] != ' ' && buf[p] != '\t' && buf[p] != '\r') p++;
                    char ip[64]; int L = (int)(p - vs); if (L <= 0 || L >= 60) continue;
                    for (int k = 0; k < L; k++) ip[k] = buf[vs + k]; ip[L] = 0;
                    if (parse4(ip, ns[n])) n++;
                }
            }
        }
    }
    /* 公共 DNS 兜底 */
    const char *fb[] = { "223.5.5.5", "119.29.29.29", "8.8.8.8", "1.1.1.1" };
    for (int k = 0; k < 4 && n < max; k++) {
        int dup = 0;
        unsigned char tmp[4]; parse4(fb[k], tmp);
        for (int j = 0; j < n; j++) { int same = 1; for (int b = 0; b < 4; b++) if (ns[j][b] != tmp[b]) same = 0; if (same) dup = 1; }
        if (!dup) { for (int b = 0; b < 4; b++) ns[n][b] = tmp[b]; n++; }
    }
    return n;
}

static unsigned short dns_id(void) {
    struct tomur_timespec ts;
    sys6(NR_clock_gettime, 1, (long)&ts, 0, 0, 0, 0);
    return (unsigned short)((ts.tv_nsec ^ ts.tv_sec) & 0xffff);
}

static int build_query(unsigned char *buf, const char *name, int qtype, unsigned short id) {
    buf[0] = (unsigned char)(id >> 8); buf[1] = (unsigned char)(id & 0xff);
    buf[2] = 0x01; buf[3] = 0x00;
    buf[4] = 0; buf[5] = 1; buf[6] = 0; buf[7] = 0; buf[8] = 0; buf[9] = 0; buf[10] = 0; buf[11] = 0;
    int p = 12;
    const char *s = name;
    while (*s) {
        const char *dot = s; int L = 0;
        while (*dot && *dot != '.') { dot++; L++; }
        if (L == 0 || L > 63) return -1;
        buf[p++] = (unsigned char)L;
        for (int k = 0; k < L; k++) buf[p++] = (unsigned char)s[k];
        s = *dot ? dot + 1 : dot;
    }
    buf[p++] = 0;
    buf[p++] = (unsigned char)(qtype >> 8); buf[p++] = (unsigned char)(qtype & 0xff);
    buf[p++] = 0; buf[p++] = 1;
    return p;
}

static int skip_name(unsigned char *buf, int len, int p) {
    while (p < len) {
        unsigned char l = buf[p];
        if (l == 0) return p + 1;
        if ((l & 0xc0) == 0xc0) return p + 2;
        p += 1 + l;
    }
    return -1;
}

/* 返回地址条数；-1 表示 NXDOMAIN */
static int parse_answers(unsigned char *buf, int len, int qtype, unsigned char *out, int max) {
    if (len < 12) return 0;
    if ((buf[3] & 0x0f) == 3) return -1;
    int qd = (buf[4] << 8) | buf[5];
    int an = (buf[6] << 8) | buf[7];
    int p = 12;
    for (int i = 0; i < qd; i++) { p = skip_name(buf, len, p); if (p < 0) return 0; p += 4; }
    int sz = (qtype == 1) ? 4 : 16;
    int count = 0;
    for (int i = 0; i < an && p < len; i++) {
        p = skip_name(buf, len, p); if (p < 0 || p + 10 > len) break;
        int type = (buf[p] << 8) | buf[p + 1];
        int rdlen = (buf[p + 8] << 8) | buf[p + 9];
        p += 10;
        if (type == qtype && rdlen == sz && count < max && p + rdlen <= len) {
            for (int b = 0; b < sz; b++) out[count * 16 + b] = buf[p + b];
            count++;
        }
        p += rdlen;
    }
    return count;
}

static int dns_query(unsigned char ns[][4], int nns, const char *name, int qtype, unsigned char *out, int max) {
    unsigned short id = dns_id();
    unsigned char q[512];
    int qlen = build_query(q, name, qtype, id);
    if (qlen < 0) return 0;
    for (int s = 0; s < nns; s++) {
        int fd = (int)sys6(NR_socket, T_AF_INET, 2, 0, 0, 0, 0);
        if (fd < 0) continue;
        struct t_sockaddr_in sa;
        sa.family = T_AF_INET; sa.port = 0x3500; /* 53 网络序 */
        for (int b = 0; b < 4; b++) sa.addr[b] = ns[s][b];
        for (int b = 0; b < 8; b++) sa.zero[b] = 0;
        long sent = sys6(NR_sendto, fd, (long)q, qlen, 0, (long)&sa, sizeof(sa));
        if (sent != qlen) { raw_close(fd); continue; }
        struct t_pollfd pf; pf.fd = fd; pf.events = 1; pf.revents = 0;
        struct tomur_timespec ts; ts.tv_sec = 1; ts.tv_nsec = 500000000L;
        long pr = sys6(NR_ppoll, (long)&pf, 1, (long)&ts, 0, 0, 0);
        if (pr <= 0) { raw_close(fd); continue; }
        unsigned char resp[1500];
        long got = sys6(NR_recvfrom, fd, (long)resp, sizeof(resp), 0, 0, 0);
        raw_close(fd);
        if (got < 12) continue;
        if (((unsigned short)resp[0] << 8 | resp[1]) != id) continue;
        int n = parse_answers(resp, (int)got, qtype, out, max);
        if (n != 0) return n;
    }
    return 0;
}

static int strlen_local(const char *s) { int n = 0; while (s[n]) n++; return n; }

/* /system/etc/hosts 精确匹配 */
static int hosts_lookup(const char *name, unsigned char *out4, unsigned char *out6) {
    int fd = raw_open("/system/etc/hosts");
    if (fd < 0) return 0;
    char buf[4096]; long got = raw_read(fd, buf, sizeof(buf) - 1); raw_close(fd);
    if (got <= 0) return 0;
    buf[got] = 0;
    long i = 0; int found = 0;
    while (i < got) {
        long start = i; while (i < got && buf[i] != '\n') i++;
        long end = i; if (i < got) i++;
        long p = start;
        while (p < end && (buf[p] == ' ' || buf[p] == '\t')) p++;
        if (p >= end || buf[p] == '#') continue;
        long is = p; while (p < end && buf[p] != ' ' && buf[p] != '\t') p++;
        char ip[64]; int L = (int)(p - is); if (L <= 0 || L >= 60) continue;
        for (int k = 0; k < L; k++) ip[k] = buf[is + k]; ip[L] = 0;
        while (p < end) {
            while (p < end && (buf[p] == ' ' || buf[p] == '\t')) p++;
            long ns = p; while (p < end && buf[p] != ' ' && buf[p] != '\t') p++;
            int nl = (int)(p - ns); if (nl <= 0) continue;
            int same = (nl == (int)strlen_local(name));
            if (same) for (int k = 0; k < nl; k++) if (buf[ns + k] != name[k]) same = 0;
            if (same) {
                if (parse4(ip, out4)) found |= 1;
            }
        }
    }
    (void)out6;
    return found;
}

/* mmap  bump 块：header{magic,len} + addrinfo[] + sockaddr[] + canonname */
#define T_MAGIC 0x544d5552444e5301UL
struct t_block { unsigned long magic; unsigned long len; };

static void *block_alloc(unsigned long len) {
    long p = sys6(NR_mmap, 0, (long)len, 3, 0x22, -1, 0);
    if (p < 0 && p >= -4095) return 0;
    struct t_block *b = (struct t_block *)p;
    b->magic = T_MAGIC; b->len = len;
    return (void *)(p + 16);
}

int getaddrinfo(const char *node, const char *service, const void *hints, void **res) {
    *res = 0;
    int family = T_AF_INET; /* 默认只回 IPv4，避免设备无 IPv6 时连接等待 */
    int socktype = 0, flags = 0;
    if (hints) {
        const int *h = (const int *)hints;
        flags = h[0]; family = h[1]; socktype = h[2];
    }
    if (family != 0 && family != T_AF_INET && family != T_AF_INET6) return T_EAI_FAMILY;
    /* service */
    int port = 0;
    if (service && service[0]) {
        int numeric = 1; long v = 0;
        for (int i = 0; service[i]; i++) { if (service[i] < '0' || service[i] > '9') { numeric = 0; break; } v = v * 10 + (service[i] - '0'); }
        if (numeric) port = (int)v;
        else {
            const char *names[] = { "http", "https", "ftp", "ssh", "domain" };
            int ports[] = { 80, 443, 21, 22, 53 };
            port = -1;
            for (int k = 0; k < 5; k++) {
                int same = 1; for (int i = 0; names[k][i] || service[i]; i++) if (names[k][i] != service[i]) { same = 0; break; }
                if (same) { port = ports[k]; break; }
            }
            if (port < 0) return T_EAI_SERVICE;
        }
    }
    unsigned char addrs[8 * 16]; int n = 0; int fam_out = T_AF_INET;
    if (!node || !node[0]) {
        if (flags & 1 /*AI_PASSIVE*/) { for (int b = 0; b < 4; b++) addrs[b] = 0; n = 1; }
        else { addrs[0] = 127; addrs[1] = 0; addrs[2] = 0; addrs[3] = 1; n = 1; }
    } else {
        unsigned char ip4[4];
        if (parse4(node, ip4)) { for (int b = 0; b < 4; b++) addrs[b] = ip4[b]; n = 1; }
        else {
            unsigned char h4[4]; unsigned char h6[16];
            if (hosts_lookup(node, h4, h6)) { for (int b = 0; b < 4; b++) addrs[b] = h4[b]; n = 1; }
            else {
                unsigned char ns[8][4]; int nns = load_nameservers(ns, 8);
                int want4 = (family == 0 || family == T_AF_INET);
                int want6 = (family == T_AF_INET6);
                if (want4) {
                    int c = dns_query(ns, nns, node, 1, addrs, 8);
                    if (c > 0) { n = c; fam_out = T_AF_INET; }
                    else if (c < 0) return T_EAI_NONAME;
                }
                if (want6 && n == 0) {
                    int c = dns_query(ns, nns, node, 28, addrs, 8);
                    if (c > 0) { n = c; fam_out = T_AF_INET6; }
                    else if (c < 0) return T_EAI_NONAME;
                }
                if (n == 0) return T_EAI_AGAIN;
            }
        }
    }
    int is6 = (fam_out == T_AF_INET6);
    int salen = is6 ? 28 : 16;
    int canon_len = (node && (flags & 2 /*AI_CANONNAME*/)) ? strlen_local(node) + 1 : 0;
    unsigned long total = 16 + (unsigned long)n * sizeof(struct t_addrinfo) + (unsigned long)n * 128 + (unsigned long)canon_len;
    char *mem = (char *)block_alloc(total);
    if (!mem) return T_EAI_MEMORY;
    struct t_addrinfo *ai = (struct t_addrinfo *)mem;
    char *sas = mem + n * sizeof(struct t_addrinfo);
    char *canon = sas + n * 128;
    if (canon_len) { for (int k = 0; k < canon_len; k++) canon[k] = node[k]; }
    for (int i = 0; i < n; i++) {
        ai[i].ai_flags = 0;
        ai[i].ai_family = fam_out;
        ai[i].ai_socktype = socktype;
        ai[i].ai_protocol = 0;
        ai[i].ai_addrlen = (unsigned int)salen;
        char *sa = sas + i * 128;
        for (int b = 0; b < 128; b++) sa[b] = 0;
        if (is6) {
            struct t_sockaddr_in6 *s6 = (struct t_sockaddr_in6 *)sa;
            s6->family = T_AF_INET6; s6->port = (unsigned short)((port >> 8) | (port << 8));
            for (int b = 0; b < 16; b++) s6->addr[b] = addrs[i * 16 + b];
        } else {
            struct t_sockaddr_in *s4 = (struct t_sockaddr_in *)sa;
            s4->family = T_AF_INET; s4->port = (unsigned short)((port >> 8) | (port << 8));
            for (int b = 0; b < 4; b++) s4->addr[b] = addrs[i * 16 + b];
        }
        ai[i].ai_addr = sa;
        ai[i].ai_canonname = canon_len ? canon : 0;
        ai[i].ai_next = (i + 1 < n) ? &ai[i + 1] : 0;
    }
    *res = ai;
    return 0;
}

void freeaddrinfo(void *ai) {
    if (!ai) return;
    struct t_block *b = (struct t_block *)((char *)ai - 16);
    if (b->magic == T_MAGIC) sys6(NR_munmap, (long)b, (long)b->len, 0, 0, 0, 0);
}

const char *gai_strerror(int code) {
    switch (code) {
        case 0: return "Success";
        case T_EAI_NONAME: return "Name or service not known";
        case T_EAI_AGAIN: return "Temporary failure in name resolution";
        case T_EAI_SERVICE: return "Servname not supported";
        case T_EAI_MEMORY: return "Memory allocation failure";
        case T_EAI_FAMILY: return "Address family not supported";
        default: return "Unknown error";
    }
}

/* 少量 C 依赖可能走 gethostbyname */
struct t_hostent { char *h_name; char **h_aliases; int h_addrtype; int h_length; char **h_addr_list; };
static struct t_hostent g_he;
static char *g_addr_ptr[2];
static unsigned char g_addr4[4];
static char g_name[256];
void *gethostbyname(const char *name) {
    unsigned char ns[8][4]; int nns = load_nameservers(ns, 8);
    unsigned char out[8 * 16];
    int c = dns_query(ns, nns, name, 1, out, 1);
    if (c <= 0) { unsigned char h4[4], h6[16]; if (hosts_lookup(name, h4, h6)) { for (int b = 0; b < 4; b++) g_addr4[b] = h4[b]; } else return 0; }
    else for (int b = 0; b < 4; b++) g_addr4[b] = out[b];
    int L = strlen_local(name); if (L > 255) L = 255;
    for (int k = 0; k < L; k++) g_name[k] = name[k]; g_name[L] = 0;
    g_addr_ptr[0] = (char *)g_addr4; g_addr_ptr[1] = 0;
    g_he.h_name = g_name; g_he.h_aliases = 0; g_he.h_addrtype = T_AF_INET; g_he.h_length = 4; g_he.h_addr_list = g_addr_ptr;
    return &g_he;
}
void *gethostbyname2(const char *name, int af) { (void)af; return gethostbyname(name); }