#include <stdio.h>
#include <signal.h>
#include <unistd.h>
#include <fcntl.h>
static void h(int s, siginfo_t*i, void*u){ const char m[]="HANDLER\n"; write(2,m,8); }
int main(){
  struct sigaction sa={0}; sa.sa_sigaction=h; sa.sa_flags=SA_SIGINFO;
  sigaction(31,&sa,0);
  printf("installed in main\n"); fflush(stdout);
  int r=access("/tmp",F_OK);
  printf("access=%d\n",r); fflush(stdout);
  return 0;
}
