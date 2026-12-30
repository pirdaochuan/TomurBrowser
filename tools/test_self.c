#define _GNU_SOURCE
#include <stdio.h>
#include <signal.h>
#include <unistd.h>
#include <sys/prctl.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <sys/syscall.h>
#include "bpf_x86_64.h"
static void h(int s, siginfo_t* i, void* u){ const char m[]="HANDLER RAN\n"; write(2,m,sizeof(m)-1); }
int main(){
  struct sigaction sa={0}; sa.sa_sigaction=h; sa.sa_flags=SA_SIGINFO;
  sigaction(31,&sa,0);
  printf("handler installed\n"); fflush(stdout);
  prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0);
  struct sock_fprog p; p.len=filter_len; p.filter=filter;
  prctl(PR_SET_SECCOMP,SECCOMP_MODE_FILTER,&p);
  printf("seccomp installed\n"); fflush(stdout);
  syscall(SYS_kill, getpid(), 31);
  printf("survived kill\n"); fflush(stdout);
  long r=syscall(SYS_access,"/tmp",0);
  printf("access=%ld survived\n", r); fflush(stdout);
  return 0;
}
