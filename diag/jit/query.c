// How fast can we find the resident pages of a large MAP_JIT region?
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
int main(void){
  size_t page=getpagesize(), size=256<<20, count=size/page;
  char*j=mmap(0,size,PROT_READ|PROT_WRITE|PROT_EXEC,MAP_PRIVATE|MAP_ANON|MAP_JIT,-1,0);
  pthread_jit_write_protect_np(0);
  for(int i=0;i<64;i++) j[(size_t)i*page*3]=1; j[size-page]=1;
  pthread_jit_write_protect_np(1);
  for(int round=0;round<2;round++){
    char*vec=malloc(count);
    double t0=now(); mincore(j,size,vec); double t1=now();
    int n=0; for(size_t i=0;i<count;i++) if(vec[i]&0x1f) n++;
    printf("mincore whole: %.3f ms, %d pages\n",t1-t0,n);
    int *disp=malloc(count*sizeof(int)); mach_vm_size_t got=count;
    t0=now(); kern_return_t kr=mach_vm_page_range_query(mach_task_self(),(mach_vm_offset_t)j,size,(mach_vm_address_t)disp,&got); t1=now();
    n=0; for(size_t i=0;i<got;i++) if(disp[i]&(VM_PAGE_QUERY_PAGE_PRESENT|VM_PAGE_QUERY_PAGE_PAGED_OUT)) n++;
    printf("page_range_query whole: %.3f ms, kr %d, %llu entries, %d pages\n",t1-t0,kr,got,n);
    t0=now(); mincore(j,16<<20,vec); t1=now(); printf("mincore 16 MiB: %.3f ms\n",t1-t0);
    t0=now(); got=(16<<20)/page; mach_vm_page_range_query(mach_task_self(),(mach_vm_offset_t)j,16<<20,(mach_vm_address_t)disp,&got); t1=now(); printf("page_range_query 16 MiB: %.3f ms\n",t1-t0);
    mach_vm_address_t a=(mach_vm_address_t)j; mach_vm_size_t s; natural_t depth=0; vm_region_submap_info_data_64_t info; mach_msg_type_number_t c=VM_REGION_SUBMAP_INFO_COUNT_64;
    t0=now(); mach_vm_region_recurse(mach_task_self(),&a,&s,&depth,(vm_region_recurse_info_t)&info,&c); t1=now();
    printf("region_recurse one: %.3f ms, resident %u dirty %u size %llu\n",t1-t0,info.pages_resident,info.pages_dirtied,s>>20);
    vm_region_extended_info_data_t ext; c=VM_REGION_EXTENDED_INFO_COUNT; mach_port_t obj; a=(mach_vm_address_t)j;
    t0=now(); mach_vm_region(mach_task_self(),&a,&s,VM_REGION_EXTENDED_INFO,(vm_region_info_t)&ext,&c,&obj); t1=now();
    printf("region extended: %.3f ms, resident %u dirtied %u shadow %d ref %d\n",t1-t0,ext.pages_resident,ext.pages_dirtied,ext.shadow_depth,ext.ref_count);
  }
  return 0;
}
