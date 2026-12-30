#define _GNU_SOURCE
#include <signal.h>
#include <stdio.h>
#include <stddef.h>
int main(){
  printf("sigaction: handler=%zu mask=%zu flags=%zu restorer=%zu sizeof=%zu\n",
    offsetof(struct sigaction, sa_handler),
    offsetof(struct sigaction, sa_mask),
    offsetof(struct sigaction, sa_flags),
    offsetof(struct sigaction, sa_restorer),
    sizeof(struct sigaction));
  printf("SA_SIGINFO=%d SIGSYS=%d\n", SA_SIGINFO, SIGSYS);
  return 0;
}
