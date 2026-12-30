#include <stdio.h>
#include <unistd.h>
#include <sys/prctl.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include BPF_HEADER
int main(int argc, char** argv){
  if(argc<2){ fprintf(stderr,"usage: launcher cmd args...\n"); return 2; }
  if(prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0)){ perror("no_new_privs"); return 1; }
  struct sock_fprog prog; prog.len=(unsigned short)filter_len; prog.filter=filter;
  if(prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog)){ perror("seccomp"); return 1; }
  execv(argv[1], &argv[1]);
  perror("execv"); return 1;
}
