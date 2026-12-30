import re, os

ARCHES = ["arm","arm64","riscv64","x86","x86_64"]
OUT = os.environ.get("TOMUR_LAB") or os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), ".lab")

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
    base = {n for n,a in parse("/tmp/SYSCALLS.TXT") if arch in a}
    allow = {n for n,a in parse("/tmp/SECCOMP_ALLOWLIST_COMMON.TXT") if arch in a} | {n for n,a in parse("/tmp/SECCOMP_ALLOWLIST_APP.TXT") if arch in a}
    block = {n for n,a in parse("/tmp/SECCOMP_BLOCKLIST_COMMON.TXT") if arch in a} | {n for n,a in parse("/tmp/SECCOMP_BLOCKLIST_APP.TXT") if arch in a}
    return (base | allow) - block

def nr_map(header):
    m={}
    for line in open(header, encoding="utf-8", errors="replace"):
        mo = re.match(r'#define\s+__NR_([a-zA-Z0-9_]+)\s+(\d+)', line)
        if mo: m[mo.group(1)] = int(mo.group(2))
    return m

# BPF 常量
BPF_LD=0x00; BPF_W=0x00; BPF_ABS=0x20
BPF_JMP=0x05; BPF_JEQ=0x10; BPF_K=0x00
BPF_RET=0x06
RET_ALLOW=0x7fff0000; RET_TRAP=0x00030000
AUDIT={"x86_64":0xC000003E, "arm64":0xC00000B7}
HDR={"x86_64":"/usr/include/x86_64-linux-gnu/asm/unistd_64.h",
     "arm64":"/usr/include/asm-generic/unistd.h"}

def stmt(code,k): return (code,0,0,k)
def jump(code,k,jt,jf): return (code,jt,jf,k)

for arch in ["x86_64","arm64"]:
    names = allowed_for(arch)
    nm = nr_map(HDR[arch])
    nrs = sorted({nm[n] for n in names if n in nm})
    missing = [n for n in names if n not in nm]
    prog=[]
    prog.append(stmt(BPF_LD|BPF_W|BPF_ABS, 4))           # load arch
    # arch 检查：不等则跳到 TRAP
    n=len(nrs)
    trap_idx = 3+n
    prog.append(jump(BPF_JMP|BPF_JEQ|BPF_K, AUDIT[arch], 0, trap_idx-1-1))
    prog.append(stmt(BPF_LD|BPF_W|BPF_ABS, 0))           # load nr
    allow_idx = 4+n
    for i,nr in enumerate(nrs):
        k=3+i
        prog.append(jump(BPF_JMP|BPF_JEQ|BPF_K, nr, allow_idx-k-1, 0))
    prog.append(stmt(BPF_RET|BPF_K, RET_TRAP))
    prog.append(stmt(BPF_RET|BPF_K, RET_ALLOW))
    # 输出 C 头
    h=os.path.join(OUT, f"bpf_{arch}.h")
    with open(h,"w") as f:
        f.write(f"/* Android app seccomp allowlist for {arch}, {len(nrs)} syscalls */\n")
        f.write("#include <linux/filter.h>\n")
        f.write(f"static struct sock_filter filter[] = {{\n")
        for (code,jt,jf,k) in prog:
            f.write(f"  BPF_STMT(BPF_LD|BPF_W|BPF_ABS, 0),\n" if False else f"  {{ 0x{code:02x}, {jt}, {jf}, 0x{k:08x} }},\n")
        f.write("};\n")
        f.write(f"static const int filter_len = {len(prog)};\n")
    print(arch, "允许", len(nrs), "个 syscall, BPF 指令", len(prog), "未映射:", missing[:10])