#include <stdio.h>
#include <signal.h>
#include <unistd.h>
#include <sys/syscall.h>
int main(){
  printf("before kill\n"); fflush(stdout);
  syscall(SYS_kill, getpid(), 31);
  printf("after kill (handler returned)\n"); fflush(stdout);
  return 0;
}
