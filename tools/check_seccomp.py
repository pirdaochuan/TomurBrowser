import os
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
import struct

ARCHES = ["arm","arm64","riscv64","x86","x86_64"]

def parse(path):
    out=[]
    for raw in open(path, encoding="utf-8", errors="replace"):
        line = raw.strip()
        if not line or line.startswith('#'): continue
        lp, rp = line.find('('), line.rfind(')')
        if lp < 0 or rp <= lp: continue
        func = line[:lp]; name = func
        c = func.find(':')
        if c >= 0:
            rest = func[c+1:]; c2 = rest.find(':')
            name = rest if c2 < 0 else rest[:c2]
        ad = name.find('|')
        if ad > 0: name = name[:ad]
        al = line[rp+1:].strip(); archs=set()
        if al == "all": archs=set(ARCHES)
        else:
            for a in al.split(','):
                a=a.strip()
                if a=="lp32": archs |= {x for x in ARCHES if "64" not in x}
                elif a=="lp64": archs |= {x for x in ARCHES if "64" in x}
                elif a in ARCHES: archs.add(a)
        out.append((name.strip(), archs))
    return out

def allowed_for(arch):
    base = {n for n,a in parse("SYSCALLS.TXT") if arch in a}
    allow = {n for n,a in parse("SECCOMP_ALLOWLIST_COMMON.TXT") if arch in a} | {n for n,a in parse("SECCOMP_ALLOWLIST_APP.TXT") if arch in a}
    block = {n for n,a in parse("SECCOMP_BLOCKLIST_COMMON.TXT") if arch in a} | {n for n,a in parse("SECCOMP_BLOCKLIST_APP.TXT") if arch in a}
    return (base | allow) - block

serve = "accept4 access arch_prctl bind brk clock_gettime clock_nanosleep clone3 close epoll_create1 epoll_ctl epoll_wait eventfd2 fcntl fstat futex getpid getrandom getsockname gettid ioctl listen lseek madvise mmap mprotect munmap newfstatat openat pkey_alloc pkey_mprotect poll prctl pread64 prlimit64 read recvfrom rseq rt_sigaction rt_sigprocmask rt_sigreturn sched_getaffinity sched_getparam sched_getscheduler sendto set_robust_list setsockopt set_tid_address sigaltstack socket socketpair statx uname write".split()
for arch in ["x86_64","arm64"]:
    a = allowed_for(arch)
    print(arch, "被拦截:", sorted(set(p for p in serve if p not in a)))

# arm64: 查找 set_robust_list(99) 的实际调用形式
d = open(os.path.join(ROOT, 'android/app/src/main/assets/tomur/glibc/libc.so.6'),'rb').read()
svc = struct.pack('<I', 0xD4000001)
# 收集所有 svc 前 6 条指令，找包含 99 的 movz/movk 组合
i=0; hits=[]
while True:
    i = d.find(svc, i)
    if i<0: break
    window=[]
    for back in range(4,28,4):
        if i-back<0: break
        w = struct.unpack('<I', d[i-back:i-back+4])[0]
        window.append((back,w))
    # 检查 movz x8, #99 或 movz w8, #99
    for back,w in window:
        if w == (0xD2800000|(99<<5)|8) or w == (0x52800000|(99<<5)|8):
            hits.append((i,back,hex(w)))
    i+=4
print("arm64 mov x8/w8,#99 紧邻 svc 的命中:", hits[:10], "共", len(hits))