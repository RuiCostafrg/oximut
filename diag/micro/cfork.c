#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/wait.h>
#ifdef __APPLE__
#include <mach/mach.h>
#include <malloc/malloc.h>
#include <pthread.h>
#endif
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
static int cmp(const void*a,const void*b){double x=*(const double*)a,y=*(const double*)b;return x<y?-1:x>y;}
static void bench(const char*name){
  double f[60],r[60];
  for(int i=0;i<60;i++){double a=now();pid_t p=fork();if(p==0)_exit(0);double b=now();waitpid(p,0,0);double c=now();f[i]=b-a;r[i]=c-b;}
  qsort(f,60,sizeof(double),cmp);qsort(r,60,sizeof(double),cmp);
  printf("%-28s fork %.2f ms, reap %.2f ms\n",name,f[30],r[30]);
}
#ifdef __APPLE__
static unsigned long long resident(void){struct mach_task_basic_info i;mach_msg_type_number_t n=MACH_TASK_BASIC_INFO_COUNT;task_info(mach_task_self(),MACH_TASK_BASIC_INFO,(task_info_t)&i,&n);return i.resident_size;}
static void alloc_free(const char*name,size_t size,int count,int relief){
  unsigned long long before=resident();
  for(int round=0;round<5;round++){void*v[64];for(int i=0;i<count;i++){v[i]=malloc(size);memset(v[i],1,size);}for(int i=0;i<count;i++)free(v[i]);}
  unsigned long long after=resident();
  if(relief)malloc_zone_pressure_relief(0,0);
  printf("%-14s size %8zu x %2d: +%llu MiB resident after free, +%llu after relief\n",name,size,count,(after-before)>>20,(resident()-before)>>20);
}
#endif
int main(int argc,char**argv){
  if(argc>1&&!strcmp(argv[1],"alloc")){
#ifdef __APPLE__
    size_t size=(size_t)atol(argv[2]);int count=atoi(argv[3]);
    alloc_free(getenv("LABEL")?getenv("LABEL"):"default",size,count,1);
#endif
    return 0;
  }
  bench("bare");
  size_t sizes[]={32,128,512};
  for(int s=0;s<3;s++){size_t n=sizes[s]<<20;char*m=mmap(0,n,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANON,-1,0);memset(m,1,n);char label[64];sprintf(label,"%zu MiB dirty",sizes[s]);bench(label);munmap(m,n);}
  /* many small regions */
  for(int i=0;i<4000;i++){char*m=mmap(0,65536,i%2?PROT_READ:PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANON,-1,0);if(!(i%2))m[0]=1;}
  bench("4000 regions");
#ifdef __APPLE__
  size_t n=32<<20;char*j=mmap(0,n,PROT_READ|PROT_WRITE|PROT_EXEC,MAP_PRIVATE|MAP_ANON|MAP_JIT,-1,0);
  if(j!=MAP_FAILED){pthread_jit_write_protect_np(0);memset(j,1,n);pthread_jit_write_protect_np(1);bench("+32 MiB dirty MAP_JIT");}else puts("no MAP_JIT");
#endif
  return 0;
}
