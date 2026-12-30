#define _GNU_SOURCE
#include <ucontext.h>
#include <sys/ucontext.h>
#include <stdio.h>
#include <stddef.h>
#include <signal.h>
int main(){
#ifdef __x86_64__
  printf("x86_64 REG_RAX=%d RDI=%d RSI=%d RDX=%d R10=%d R8=%d R9=%d\n",
    REG_RAX,REG_RDI,REG_RSI,REG_RDX,REG_R10,REG_R8,REG_R9);
  printf("uc_mcontext_off=%zu gregsRAX=%zu gregsRDI=%zu gregsRSI=%zu gregsRDX=%zu gregsR10=%zu\n",
    offsetof(ucontext_t,uc_mcontext),
    offsetof(ucontext_t,uc_mcontext)+REG_RAX*sizeof(greg_t),
    offsetof(ucontext_t,uc_mcontext)+REG_RDI*sizeof(greg_t),
    offsetof(ucontext_t,uc_mcontext)+REG_RSI*sizeof(greg_t),
    offsetof(ucontext_t,uc_mcontext)+REG_RDX*sizeof(greg_t),
    offsetof(ucontext_t,uc_mcontext)+REG_R10*sizeof(greg_t));
#else
  ucontext_t uc;
  printf("aarch64 uc_mcontext_off=%zu regs0=%zu\n",
    offsetof(ucontext_t,uc_mcontext),
    offsetof(ucontext_t,uc_mcontext)+offsetof(mcontext_t,regs));
#endif
  printf("siginfo sizeof=%zu\n", sizeof(siginfo_t));
  return 0;
}
