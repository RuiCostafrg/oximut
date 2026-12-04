// fork() that does not copy V8's MAP_JIT code range: experiment.
#include <node_api.h>
#include <uv.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <libkern/OSCacheControl.h>
#endif

#define MAX_REGIONS 64
#define MAX_PAGES 4096
typedef struct { mach_vm_address_t start; mach_vm_size_t size; vm_prot_t prot; unsigned tag; } Region;
static Region regions[MAX_REGIONS];
static int nregions;
static struct { uintptr_t addr; int region; } pages[MAX_PAGES];
static int npages;
static char *saved;
#include <time.h>
static double Now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static double tScan, tSave, tInherit, tFork;
static int cached;

#ifdef __APPLE__
static void Scan(int print) {
  nregions = 0;
  mach_vm_address_t addr = 0;
  for (;;) {
    mach_vm_size_t size = 0;
    natural_t depth = 0;
    vm_region_submap_info_data_64_t info;
    mach_msg_type_number_t count = VM_REGION_SUBMAP_INFO_COUNT_64;
    if (mach_vm_region_recurse(mach_task_self(), &addr, &size, &depth, (vm_region_recurse_info_t)&info, &count) != KERN_SUCCESS) break;
    if (!info.is_submap && info.max_protection == VM_PROT_ALL && size >= (1 << 20)) {
      if (print) fprintf(stderr, "region %llx %llu KiB prot %d max %d tag %u resident %u dirty %u share %d\n",
          addr, size >> 10, info.protection, info.max_protection, info.user_tag, info.pages_resident, info.pages_dirtied, info.share_mode);
      if ((info.protection & VM_PROT_ALL) == VM_PROT_ALL && nregions < MAX_REGIONS)
        regions[nregions++] = (Region){addr, size, info.protection, info.user_tag};
    }
    addr += size;
  }
}
#endif

static napi_value Fork(napi_env env, napi_callback_info info) {
  size_t argc = 1; napi_value argv[1]; int32_t remap = 0;
  napi_get_cb_info(env, info, &argc, argv, NULL, NULL);
  if (argc) napi_get_value_int32(env, argv[0], &remap);
#ifdef __APPLE__
  size_t page = (size_t)sysconf(_SC_PAGESIZE);
  npages = 0;
  double t0 = Now();
  if (remap) {
    if (remap != 3 || !cached) { Scan(remap == 2); cached = 1; }
    double t1 = Now(); tScan = t1 - t0; t0 = t1;
    for (int r = 0; r < nregions; r++) {
      size_t count = regions[r].size / page;
      char *vec = malloc(count);
      if (mincore((void *)regions[r].start, regions[r].size, vec) != 0) { free(vec); napi_throw_error(env, NULL, "mincore"); return NULL; }
      for (size_t i = 0; i < count; i++)
        if ((vec[i] & (0x1 | 0x20 | 0x4 | 0x10)) && npages < MAX_PAGES) { pages[npages].addr = regions[r].start + i * page; pages[npages].region = r; npages++; }
      if (remap == 2) { int h[256] = {0}; for (size_t i = 0; i < count; i++) h[(unsigned char)vec[i]]++; for (int v = 0; v < 256; v++) if (h[v]) fprintf(stderr, "mincore 0x%02x x %d\n", v, h[v]); }
      free(vec);
    }
    if (npages == MAX_PAGES) { napi_throw_error(env, NULL, "too many resident JIT pages"); return NULL; }
    saved = malloc((size_t)npages * page + 1);
    for (int i = 0; i < npages; i++) memcpy(saved + (size_t)i * page, (void *)pages[i].addr, page);
    { double t1 = Now(); tSave = t1 - t0; t0 = t1; }
    for (int r = 0; r < nregions; r++)
      if (minherit((void *)regions[r].start, regions[r].size, VM_INHERIT_NONE) != 0) { napi_throw_error(env, NULL, "minherit"); return NULL; }
    if (remap == 2) fprintf(stderr, "regions %d resident pages %d (%zu KiB)\n", nregions, npages, (size_t)npages * page >> 10);
  }
#endif
  { double t1 = Now(); tInherit = t1 - t0; t0 = t1; }
  pid_t pid = fork();
  if (pid != 0) tFork = Now() - t0;
  if (pid == 0) {
#ifdef __APPLE__
    double c0 = Now();
    if (remap) {
      for (int r = 0; r < nregions; r++) {
        void *got = mmap((void *)regions[r].start, regions[r].size, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANON | MAP_JIT, -1, 0);
        if (got != (void *)regions[r].start) { fprintf(stderr, "remap failed %p wanted %llx errno %d\n", got, regions[r].start, errno); _exit(126); }
      }
      pthread_jit_write_protect_np(0);
      for (int i = 0; i < npages; i++) memcpy((void *)pages[i].addr, saved + (size_t)i * page, page);
      pthread_jit_write_protect_np(1);
      for (int i = 0; i < npages; i++) sys_icache_invalidate((void *)pages[i].addr, page);
      if (remap == 2) fprintf(stderr, "child restore %.3f ms\n", Now() - c0);
    }
#endif
    uv_loop_fork(uv_default_loop());
  }
#ifdef __APPLE__
  if (remap && pid != 0) { free(saved); saved = NULL; }
#endif
  napi_value out; napi_create_int32(env, pid, &out); return out;
}
static napi_value Times(napi_env env, napi_callback_info info) {
  napi_value out; char buf[128];
  snprintf(buf, sizeof buf, "%.3f %.3f %.3f %.3f", tScan, tSave, tInherit, tFork);
  napi_create_string_utf8(env, buf, NAPI_AUTO_LENGTH, &out); return out;
}
static napi_value Wait(napi_env env, napi_callback_info info) {
  int status = 0; pid_t pid = waitpid(-1, &status, WNOHANG);
  napi_value out; napi_create_int32(env, pid <= 0 ? 0 : (WIFEXITED(status) ? 1000 + WEXITSTATUS(status) : 2000 + WTERMSIG(status)), &out); return out;
}
static napi_value ExitNow(napi_env env, napi_callback_info info) {
  size_t argc = 1; napi_value argv[1]; int32_t code = 0;
  napi_get_cb_info(env, info, &argc, argv, NULL, NULL);
  napi_get_value_int32(env, argv[0], &code); _exit(code); return NULL;
}
NAPI_MODULE_INIT() {
  napi_property_descriptor props[] = {
    {"fork", NULL, Fork, NULL, NULL, NULL, napi_default_jsproperty, NULL},
    {"times", NULL, Times, NULL, NULL, NULL, napi_default_jsproperty, NULL},
    {"wait", NULL, Wait, NULL, NULL, NULL, napi_default_jsproperty, NULL},
    {"exit", NULL, ExitNow, NULL, NULL, NULL, napi_default_jsproperty, NULL},
  };
  napi_define_properties(env, exports, sizeof(props) / sizeof(props[0]), props);
  return exports;
}
