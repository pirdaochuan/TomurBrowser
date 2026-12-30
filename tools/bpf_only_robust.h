#include <linux/filter.h>
static struct sock_filter filter[]={
  {0x20,0,0,0x00000000},
  {0x15,0,1,0x00000111},
  {0x06,0,0,0x00030000},
  {0x06,0,0,0x7fff0000},
};
static const int filter_len=4;
