#include <stdio.h>
#include <unistd.h>
#include <sys/syscall.h>
int main(){
  printf("start\n"); fflush(stdout);
  long r = syscall(SYS_access, "/tmp", 0);
  printf("access raw=%ld\n", r); fflush(stdout);
  return 0;
}
