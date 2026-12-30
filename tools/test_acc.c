#include <stdio.h>
#include <unistd.h>
#include <fcntl.h>
#include <poll.h>
int main(){
  int r = access("/tmp", F_OK);
  printf("access=%d\n", r);
  struct pollfd pfd; pfd.fd=1; pfd.events=POLLOUT;
  int p = poll(&pfd, 1, 0);
  printf("poll=%d\n", p);
  return 0;
}
