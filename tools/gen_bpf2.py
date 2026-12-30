import re, os, sys
ARCHES=["arm","arm64","riscv64","x86","x86_64"]
OUT = os.environ.get("TOMUR_LAB") or os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), ".lab")
DIR=sys.argv[1] if len(sys.argv)>1 else "/tmp/a14"
SUF=sys.argv[2] if len(sys.argv)>2 else "a14"

def parse(path):
    out=[]
    for raw in open(path,encoding="utf-8",errors="replace"):
        line=raw.strip()
        if not line or line.startswith('#'): continue
        lp,rp=line.find('('),line.rfind(')')
        if lp<0 or rp<=lp: continue
        func=line[:lp].strip().split()[-1]   # 去掉返回类型前缀
        name=func; c=func.find(':')
        if c>=0:
            rest=func[c+1:]; c2=rest.find(':'); name=rest if c2<0 else rest[:c2]
        ad=name.find('|')
        if ad>0: name=name[:ad]
        al=line[rp+1:].strip(); archs=set()
        if al=="all": archs=set(ARCHES)
        else:
            for a in al.split(','):
                a=a.strip()
                if a=="lp32": archs|={x for x in ARCHES if "64" not in x}
                elif a=="lp64": archs|={x for x in ARCHES if "64" in x}
                elif a in ARCHES: archs.add(a)
        out.append((name.strip(),archs))
    return out

def allowed(arch):
    base={n for n,a in parse(DIR+"/SYSCALLS.TXT") if arch in a}
    allow={n for n,a in parse(DIR+"/SECCOMP_ALLOWLIST_COMMON.TXT") if arch in a}|{n for n,a in parse(DIR+"/SECCOMP_ALLOWLIST_APP.TXT") if arch in a}
    block={n for n,a in parse(DIR+"/SECCOMP_BLOCKLIST_COMMON.TXT") if arch in a}|{n for n,a in parse(DIR+"/SECCOMP_BLOCKLIST_APP.TXT") if arch in a}
    return (base|allow)-block

def nr_map(header):
    m={}
    for line in open(header,encoding="utf-8",errors="replace"):
        mo=re.match(r'#define\s+__NR_([a-zA-Z0-9_]+)\s+(\d+)',line)
        if mo: m[mo.group(1)]=int(mo.group(2))
        mo=re.match(r'#define\s+__NR3264_([a-zA-Z0-9_]+)\s+(\d+)',line)
        if mo: m.setdefault(mo.group(1),int(mo.group(2)))
    m.setdefault("newfstatat", m.get("fstatat"))
    return m

BPF_LD=0x00;BPF_W=0x00;BPF_ABS=0x20;BPF_JMP=0x05;BPF_JEQ=0x10;BPF_K=0x00;BPF_RET=0x06
RET_ALLOW=0x7fff0000;RET_TRAP=0x00030000
AUDIT={"x86_64":0xC000003E,"arm64":0xC00000B7}
HDR={"x86_64":"/usr/include/x86_64-linux-gnu/asm/unistd_64.h","arm64":"/usr/include/asm-generic/unistd.h"}
def stmt(code,k):return(code,0,0,k)
def jump(code,k,jt,jf):return(code,jt,jf,k)

for arch in ["x86_64","arm64"]:
    names=allowed(arch); nm=nr_map(HDR[arch])
    nrs=sorted({nm[n] for n in names if n in nm and nm[n] is not None})
    missing=[n for n in names if n not in nm or nm[n] is None]
    n=len(nrs); prog=[]
    prog.append(stmt(BPF_LD|BPF_W|BPF_ABS,4))
    trap_idx=3+n
    prog.append(jump(BPF_JMP|BPF_JEQ|BPF_K,AUDIT[arch],0,trap_idx-2))
    prog.append(stmt(BPF_LD|BPF_W|BPF_ABS,0))
    allow_idx=4+n
    for i,nr in enumerate(nrs):
        k=3+i; prog.append(jump(BPF_JMP|BPF_JEQ|BPF_K,nr,allow_idx-k-1,0))
    prog.append(stmt(BPF_RET|BPF_K,RET_TRAP))
    prog.append(stmt(BPF_RET|BPF_K,RET_ALLOW))
    h=os.path.join(OUT,f"bpf_{arch}_{SUF}.h")
    with open(h,"w") as f:
        f.write("#include <linux/filter.h>\nstatic struct sock_filter filter[]={\n")
        for c,jt,jf,k in prog: f.write(f"  {{0x{c:02x},{jt},{jf},0x{k:08x}}},\n")
        f.write(f"}};\nstatic const int filter_len={len(prog)};\n")
    print(arch,"允许",len(nrs),"未映射:",missing)