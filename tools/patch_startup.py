import struct, shutil, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
A = os.environ.get("TOMUR_ANDROID_MAIN") or os.path.join(ROOT, "android/app/src/main")
BK = os.environ.get("TOMUR_PATCH_BACKUP") or os.path.join(ROOT, ".patch_backup")
os.makedirs(BK, exist_ok=True)

ARM = {
    "libc": A + "/assets/tomur/glibc/libc.so.6",
    "ld":   A + "/jniLibs/arm64-v8a/libtomur_ld.so",
}
X86 = {
    "libc": A + "/assets/tomur/glibc_x86_64/libc.so.6",
    "ld":   A + "/jniLibs/x86_64/libtomur_ld.so",
}

def backup(p):
    b = os.path.join(BK, os.path.basename(os.path.dirname(p)) + "_" + os.path.basename(p))
    if not os.path.exists(b):
        shutil.copy(p, b)

SVC = struct.pack('<I', 0xD4000001)
MOV_X0_0 = struct.pack('<I', 0xD2800000)      # mov x0, #0
MOVN_X0_37 = struct.pack('<I', 0x928004A0)    # movn x0, #37 -> x0=-38=-ENOSYS

def is_branch(w):
    # b/bl (0x14/0x94), cbz/cbnz (0x34/0x35/0xB4/0xB5), tbz/tbnz (0x36/0x37/0xB6/0xB7), br/blr/ret
    op = w >> 26
    if op in (0x05, 0x25): return True  # b, bl
    if (w & 0x7E000000) == 0x34000000: return True  # cbz/cbnz
    if (w & 0x7E000000) == 0x36000000: return True  # tbz/tbnz
    if (w & 0xFE000000) == 0xD6000000: return True  # br/blr/ret
    return False

def writes_x8(w):
    # movz x8 (0xD2800008) / movk x8 (0xF2800008 / 0xF2A00008) / mov x8,xN (0xAA0003E8)
    if (w & 0xFFE0001F) == 0xD2800008: return True
    if (w & 0xFFE0001F) == 0xF2800008: return True
    if (w & 0xFFE0001F) == 0xF2A00008: return True
    if (w & 0xFFFFFFE0) == 0xAA0003E0 and (w & 0x1F) == 8: return True
    return False

def patch_arm(path):
    backup(path)
    d = bytearray(open(path, 'rb').read())
    # arm64 目标: 99 set_robust_list -> 返回0; 293 rseq / 289 pkey_alloc -> -ENOSYS
    targets = {99: MOV_X0_0, 293: MOVN_X0_37, 289: MOVN_X0_37}
    i = 0; patched = []
    while True:
        i = d.find(SVC, i)
        if i < 0: break
        # 向前回溯找最近的 movz x8,#imm，遇到分支或另一处 x8 写入即停
        nr = None
        for back in range(4, 96, 4):
            j = i - back
            if j < 0: break
            w = struct.unpack('<I', bytes(d[j:j+4]))[0]
            if (w & 0xFFE0001F) == 0xD2800008:  # movz x8,#imm
                nr = (w >> 5) & 0xFFFF
                break
            if is_branch(w) or writes_x8(w):
                break
        if nr in targets:
            d[i:i+4] = targets[nr]
            patched.append((hex(i), nr))
        i += 4
    open(path, 'wb').write(bytes(d))
    return patched

def patch_x86(path):
    backup(path)
    d = bytearray(open(path, 'rb').read())
    patched = []
    # 273 set_robust_list -> 返回0 ; 334 rseq / 330 pkey_alloc -> -ENOSYS
    targets = {273: "zero", 334: "enosys", 330: "enosys"}
    for nr, action in targets.items():
        for mov in (b'\xb8', b'\x48\xc7\xc0'):
            enc = mov + nr.to_bytes(4, 'little')
            i = 0
            while True:
                i = d.find(enc, i)
                if i < 0: break
                sc = i + len(enc)
                if d[sc:sc+2] == b'\x0f\x05':  # syscall
                    if action == "zero":
                        d[sc:sc+2] = b'\x31\xc0'  # xor eax,eax
                    else:
                        # 用 mov eax,-38 覆盖 mov+syscall，其余 nop
                        total = len(enc) + 2
                        d[i:i+total] = b'\xb8\xda\xff\xff\xff' + b'\x90' * (total - 5)
                    patched.append((hex(i), nr, action))
                    i = sc + 2
                elif d[sc:sc+2] == b'\x31\xc0' and action == "zero":
                    patched.append((hex(i), nr, "already"))
                    i = sc + 2
                else:
                    i = sc
    open(path, 'wb').write(bytes(d))
    return patched

print("=== arm64 ===")
for k, p in ARM.items():
    print(k, patch_arm(p))
print("=== x86_64 ===")
for k, p in X86.items():
    print(k, patch_x86(p))