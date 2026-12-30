import os
#!/usr/bin/env python3
"""从生成的 BPF 白名单反解允许的 syscall 号，并与 qemu -strace 实际调用比对。"""
import re, sys, collections

A = os.environ.get("TOMUR_LAB") or os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), ".lab")
BPF = f"{A}/bpf_arm64_a14.h"
HDR = "/usr/include/asm-generic/unistd.h"

# 1) 白名单：BPF 里所有 JEQ(0x15) 的立即数即为允许的 syscall 号
allowed = set()
for line in open(BPF):
    m = re.match(r"\s*\{(0x[0-9a-fA-F]+),\s*(\d+),\s*(\d+),\s*(0x[0-9a-fA-F]+)\}", line)
    if not m:
        continue
    code, jt, jf, k = m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4), 16)
    if code == "0x15" and jt > 0:      # 命中即跳到 RET_ALLOW
        allowed.add(k)

# 2) 号 -> 名
nr2name = {}
for line in open(HDR, errors="replace"):
    m = re.match(r"#define\s+__NR(?:3264)?_([a-zA-Z0-9_]+)\s+(\d+)", line)
    if m:
        nr2name.setdefault(int(m.group(2)), m.group(1))
name2nr = {}
for n, nm in nr2name.items():
    name2nr.setdefault(nm, n)
nr2name.setdefault(291, "epoll_pwait2")

# 3) qemu -strace：形如 "1234 ioctl(...)" 或 "1234 <syscallname>(...)"
used = collections.Counter()
unknown = collections.Counter()
trace = sys.argv[1] if len(sys.argv) > 1 else f"{A}/arm64trace/trace.log"
for line in open(trace, errors="replace"):
    m = re.match(r"\d+\s+([a-zA-Z_][a-zA-Z0-9_]*)\(", line)
    if not m:
        continue
    nm = m.group(1)
    used[nm] += 1

print(f"白名单 syscall 数: {len(allowed)}")
print(f"实际调用种类: {len(used)}")
bad = []
for nm, cnt in used.most_common():
    nr = name2nr.get(nm)
    if nr is None:
        unknown[nm] = cnt
        continue
    if nr not in allowed:
        bad.append((nm, nr, cnt))
print("\n=== 不在白名单（会被 SIGSYS 杀掉）===")
for nm, nr, cnt in sorted(bad, key=lambda x: -x[2]):
    print(f"  {nm:<24} nr={nr:<5} 调用 {cnt} 次")
if not bad:
    print("  （无）")
print("\n=== qemu 名称无法映射 ===")
for nm, cnt in unknown.most_common(20):
    print(f"  {nm} x{cnt}")
print("\n=== 调用频次前 25 ===")
for nm, cnt in used.most_common(25):
    nr = name2nr.get(nm, "?")
    ok = "OK" if isinstance(nr, int) and nr in allowed else "!!"
    print(f"  {ok} {nm:<24} nr={nr:<5} x{cnt}")