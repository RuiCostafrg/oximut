#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/wait.h>
#ifdef __APPLE__
#include <pthread.h>
#include <libkern/OSCacheControl.h>
#endif
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
static int cmp(const void*a,const void*b){double x=*(const double*)a,y=*(const double*)b;return x<y?-1:x>y;}
static void bench(const char*name){
  double f[60],r[60];
  for(int i=0;i<60;i++){double a=now();pid_t p=fork();if(p==0)_exit(0);double b=now();waitpid(p,0,0);double c=now();f[i]=b-a;r[i]=c-b;}
  qsort(f,60,sizeof(double),cmp);qsort(r,60,sizeof(double),cmp);
  printf("%-40s fork %.2f ms, reap %.2f ms\n",name,f[30],r[30]);
}
int main(){
#ifdef __APPLE__
  size_t sizes[]={16,64,128,256};
  for(int s=0;s<4;s++)for(int t=0;t<3;t++){
    size_t n=sizes[s]<<20,touch=t==0?0:t==1?(1<<20):(n/4);
    char*j=mmap(0,n,PROT_READ|PROT_WRITE|PROT_EXEC,MAP_PRIVATE|MAP_ANON|MAP_JIT,-1,0);
    if(j==MAP_FAILED){puts("no MAP_JIT");return 0;}
    pthread_jit_write_protect_np(0);if(touch)memset(j,1,touch);pthread_jit_write_protect_np(1);
    char label[80];sprintf(label,"MAP_JIT %zu MiB, %zu MiB touched",n>>20,touch>>20);bench(label);
    /* decommit: as V8 does for freed code pages */
    if(touch){madvise(j,touch,MADV_FREE_REUSABLE);sprintf(label,"  ... after MADV_FREE_REUSABLE");bench(label);
      mprotect(j,n,PROT_NONE);bench("  ... then PROT_NONE");}
    munmap(j,n);
  }
#else
  bench("bare");
#endif
  return 0;
}
