// Minimal N-API addon for a Node "zygote" fork server.
//
// Compiled with gcc -shared -fPIC (Linux/glibc) or clang -bundle
// -undefined dynamic_lookup (macOS) and loaded by Node. Node/libuv symbols are
// intentionally left undefined so they bind against the node binary at dlopen
// time (do NOT link with -z defs).
//
// Linux needs glibc-specific repairs around fork() (V8's MADV_DONTFORK heap and
// a sleeping-waiter condvar), under `#ifdef __linux__`. macOS needs neither, but
// there fork() is slow because XNU copies V8's JIT code range; see JitFork below.
#include <node_api.h>
#include <uv.h>

#include <errno.h>
#include <sys/mman.h>
#include <stdio.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>
#ifdef __APPLE__
#include <libkern/OSCacheControl.h>
#include <libproc.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <stdint.h>
#include <sys/resource.h>
#endif

// Build for the glibc Node that loads the addon. A bionic Node needs a bionic
// toolchain; mixing a glibc build into bionic Node is unsupported.

static napi_value ThrowErrno(napi_env env, const char* what, int err) {
  char buf[256];
  snprintf(buf, sizeof(buf), "%s: %s", what, strerror(err));
  napi_throw_error(env, NULL, buf);
  return NULL;
}

static napi_value GetInt(napi_env env, int64_t value) {
  napi_value out;
  if (napi_create_int64(env, value, &out) != napi_ok) return NULL;
  return out;
}

// V8 marks its heap reservations MADV_DONTFORK (VmFlags "dc"), so a plain
// fork() child would lose the JavaScript heap and fault on first use. Clear
// that flag on every mapping immediately before forking. Returns the number
// of ranges successfully re-marked.
#include <execinfo.h>
#include <signal.h>
static void DumpStack(int sig) {
  (void)sig;
  void* frames[64];
  int n = backtrace(frames, 64);
  backtrace_symbols_fd(frames, n, 2);
}

#include <stdint.h>

// Diagnostics of the last fork; only Linux fills them in (futexOffset stays -1
// elsewhere).
static long futex_offset = -1;  // offset of __g_signals[0] in pthread_cond_t
static uintptr_t last_condvar = 0;
static int last_workers = 0;

#ifdef __linux__
static int ReenableForkCopy(void) {
  FILE* maps = fopen("/proc/self/maps", "re");
  if (!maps) return -1;
  char line[512];
  int marked = 0;
  while (fgets(line, sizeof(line), maps)) {
    unsigned long start, end;
    if (sscanf(line, "%lx-%lx", &start, &end) != 2) continue;
    if (madvise((void*)start, end - start, MADV_DOFORK) == 0) marked++;
  }
  fclose(maps);
  return marked;
}

// Node's V8 worker threads sleep in pthread_cond_wait on the platform task
// queue's condition variable. fork() copies that condvar with its sleeping
// waiters counted but not the threads, so the child's first signal that
// switches waiter groups waits forever for them (glibc's
// __condvar_quiesce_and_switch_g1). Before each fork, find the condvar every
// idle worker sleeps on from /proc; the child re-initializes it while it is
// still single-threaded. The task queue's mutex is free while they all sleep.
#include <dirent.h>
#include <pthread.h>
#include <stdint.h>
#include <sys/syscall.h>
#include <time.h>


static int ReadSyscall(pid_t tid, long* nr, uintptr_t* arg0) {
  char path[64], buf[256];
  snprintf(path, sizeof(path), "/proc/self/task/%d/syscall", (int)tid);
  FILE* f = fopen(path, "re");
  if (!f) return -1;
  int ok = fgets(buf, sizeof(buf), f) != NULL;
  fclose(f);
  if (!ok) return -1;
  unsigned long a0 = 0;
  if (sscanf(buf, "%ld 0x%lx", nr, &a0) < 1) return -1;
  *arg0 = (uintptr_t)a0;
  return 0;
}

static pthread_cond_t probe_cond = PTHREAD_COND_INITIALIZER;
static pthread_mutex_t probe_mutex = PTHREAD_MUTEX_INITIALIZER;
static volatile pid_t probe_tid = 0;
static volatile int probe_done = 0;
static void* ProbeWaiter(void* unused) {
  (void)unused;
  pthread_mutex_lock(&probe_mutex);
  probe_tid = (pid_t)syscall(SYS_gettid);
  while (!probe_done) pthread_cond_wait(&probe_cond, &probe_mutex);
  pthread_mutex_unlock(&probe_mutex);
  return NULL;
}

// Measure where a waiter on a fresh condvar (group index 0) sleeps.
static long CalibrateFutexOffset(void) {
  pthread_t thread;
  probe_done = 0;
  probe_tid = 0;
  if (pthread_create(&thread, NULL, ProbeWaiter, NULL) != 0) return -1;
  long offset = -1;
  for (int attempt = 0; attempt < 2000 && offset < 0; attempt++) {
    struct timespec pause = {0, 500000};
    nanosleep(&pause, NULL);
    long nr;
    uintptr_t addr;
    if (probe_tid && ReadSyscall(probe_tid, &nr, &addr) == 0 && nr == SYS_futex) {
      long delta = (long)(addr - (uintptr_t)&probe_cond);
      if (delta >= 0 && delta < (long)sizeof(pthread_cond_t)) offset = delta;
    }
  }
  pthread_mutex_lock(&probe_mutex);
  probe_done = 1;
  pthread_cond_broadcast(&probe_cond);
  pthread_mutex_unlock(&probe_mutex);
  pthread_join(thread, NULL);
  return offset;
}

// 1: every V8 worker sleeps on one condvar (stored in *condvar); 0: some
// worker is busy, try again shortly; -1: the layout is not understood.
static int FindWorkerCondvar(uintptr_t* condvar, int* workers) {
  DIR* dir = opendir("/proc/self/task");
  if (!dir) return -1;
  struct dirent* entry;
  uintptr_t found = 0;
  int count = 0, result = 1;
  while ((entry = readdir(dir)) != NULL) {
    pid_t tid = (pid_t)atoi(entry->d_name);
    if (tid <= 0) continue;
    char path[64], comm[32] = {0};
    snprintf(path, sizeof(path), "/proc/self/task/%d/comm", (int)tid);
    FILE* f = fopen(path, "re");
    if (!f) continue;
    int ok = fgets(comm, sizeof(comm), f) != NULL;
    fclose(f);
    // Node 26 prefixes its thread names with "node-"; Node 24 does not.
    const char* name = strncmp(comm, "node-", 5) == 0 ? comm + 5 : comm;
    if (!ok || strncmp(name, "V8Worker", 8) != 0) continue;
    count++;
    long nr;
    uintptr_t addr;
    if (ReadSyscall(tid, &nr, &addr) != 0 || nr != SYS_futex) { result = 0; continue; }
    // A waiter sleeps on __g_signals[0] or __g_signals[1].
    uintptr_t base = addr - (uintptr_t)futex_offset;
    if (base % 8) base -= 4;
    if (base % 8) { result = -1; continue; }
    if (found && found != base) result = -1;
    found = base;
  }
  closedir(dir);
  *workers = count;
  if (count == 0) return -1;
  *condvar = found;
  return result;
}

#endif  // __linux__

// Pages of the JIT code range copied into the last child; -1 for a plain fork().
static int last_jit_pages = -1;

#if defined(__APPLE__) && defined(__aarch64__)
// V8 keeps its compiled code in a MAP_JIT code range (256 MiB on arm64 macOS,
// almost all of it untouched). XNU does not copy-on-write MAP_JIT memory: fork()
// walks the whole range, which made one fork of a Vitest process cost 4 to 9 ms
// instead of well under 1 ms. So the child only shares the range
// (VM_INHERIT_SHARE), which copies nothing, and before any JavaScript runs it
// replaces it with a fresh MAP_JIT region at the same address and copies in only
// the pages in use, which the parent saved first. Sharing keeps the address taken
// until then: before fork() returns in the child, the system's malloc can map new
// memory, and in a hole of that size (VM_INHERIT_NONE) it did so now and then.
// Anything unexpected falls back to a plain fork(). `OXIMUT_JIT_FORK=0` turns
// this off.
#define JIT_VM_TAG 255          // V8's mmap tag
#define JIT_MIN_BYTES (1u << 20)
#define JIT_MAX_REGIONS 4
#define JIT_CHUNK_PAGES 256     // mincore() costs time in proportion to its span
#define JIT_MAX_PAGES 2048      // beyond 32 MiB of code a plain fork is as good

typedef struct {
  mach_vm_address_t start;
  mach_vm_size_t size;
  unsigned char* used;  // chunks that held pages last time: looked at first
} JitRegion;
static JitRegion jit_regions[JIT_MAX_REGIONS];
static int jit_count = -1;  // -1: not scanned yet
static int jit_disabled = 0;
static int jit_broken = 0;  // this process's mappings could not be restored: no more forks
static uintptr_t jit_page_addresses[JIT_MAX_PAGES];
static char* jit_saved = NULL;
static int jit_pages = 0;

static size_t PageSize(void) { return (size_t)sysconf(_SC_PAGESIZE); }

static void ScanJit(void) {
  for (int r = 0; r < jit_count; r++) free(jit_regions[r].used);
  jit_count = 0;
  mach_vm_address_t address = 0;
  for (;;) {
    mach_vm_size_t size = 0;
    natural_t depth = 0;
    vm_region_submap_info_data_64_t info;
    mach_msg_type_number_t count = VM_REGION_SUBMAP_INFO_COUNT_64;
    if (mach_vm_region_recurse(mach_task_self(), &address, &size, &depth,
                               (vm_region_recurse_info_t)&info, &count) != KERN_SUCCESS)
      break;
    // Only V8's executable code: arm64 macOS allows RWX only as MAP_JIT.
    if (!info.is_submap && info.user_tag == JIT_VM_TAG && info.protection == VM_PROT_ALL &&
        size >= JIT_MIN_BYTES && jit_count < JIT_MAX_REGIONS) {
      unsigned char* used = calloc(size / PageSize() / JIT_CHUNK_PAGES + 1, 1);
      if (used) jit_regions[jit_count++] = (JitRegion){address, size, used};
    }
    address += size;
  }
}

// The pages the kernel counts for a region still shaped as when it was scanned,
// resident or compressed; -1 once it has changed.
static long RegionPages(const JitRegion* region) {
  mach_vm_address_t address = region->start;
  mach_vm_size_t size = 0;
  vm_region_extended_info_data_t info;
  mach_msg_type_number_t count = VM_REGION_EXTENDED_INFO_COUNT;
  mach_port_t object = MACH_PORT_NULL;
  if (mach_vm_region(mach_task_self(), &address, &size, VM_REGION_EXTENDED_INFO,
                     (vm_region_info_t)&info, &count, &object) != KERN_SUCCESS)
    return -1;
  if (object != MACH_PORT_NULL) mach_port_deallocate(mach_task_self(), object);
  if (address != region->start || size != region->size || info.protection != VM_PROT_ALL ||
      info.user_tag != JIT_VM_TAG)
    return -1;
  return (long)info.pages_resident + (long)info.pages_swapped_out;
}

// Records every page of the region holding code: all that the kernel counts, or
// failure. Chunks that held pages before are looked at first.
static int FindJitPages(JitRegion* region, long expected) {
  size_t page = PageSize();
  size_t pages = region->size / page;
  size_t chunks = (pages + JIT_CHUNK_PAGES - 1) / JIT_CHUNK_PAGES;
  long found = 0;
  char vector[JIT_CHUNK_PAGES];
  for (int pass = 0; pass < 2 && found < expected; pass++) {
    for (size_t chunk = 0; chunk < chunks && found < expected; chunk++) {
      if ((pass == 0) != (region->used[chunk] != 0)) continue;
      size_t first = chunk * JIT_CHUNK_PAGES;
      size_t span = pages - first < JIT_CHUNK_PAGES ? pages - first : JIT_CHUNK_PAGES;
      if (mincore((void*)(region->start + first * page), span * page, vector) != 0) return -1;
      region->used[chunk] = 0;
      for (size_t i = 0; i < span; i++) {
        if (!(vector[i] & (MINCORE_INCORE | MINCORE_MODIFIED | MINCORE_MODIFIED_OTHER |
                           MINCORE_PAGED_OUT)))
          continue;
        if (jit_pages == JIT_MAX_PAGES) return -1;
        jit_page_addresses[jit_pages++] = region->start + (first + i) * page;
        region->used[chunk] = 1;
        found++;
      }
    }
  }
  return found >= expected ? 0 : -1;
}

// Saves the pages in use. Returns 0 when the next fork() may leave the range out.
static int SaveJit(void) {
  if (jit_disabled) return -1;
  const char* setting = getenv("OXIMUT_JIT_FORK");
  if (setting && strcmp(setting, "0") == 0) return -1;
  if (jit_count < 0) ScanJit();
  long expected[JIT_MAX_REGIONS];
  for (int attempt = 0; attempt < 2; attempt++) {
    int changed = 0;
    for (int r = 0; r < jit_count; r++)
      if ((expected[r] = RegionPages(&jit_regions[r])) < 0) changed = 1;
    if (!changed) break;
    if (attempt) return -1;
    ScanJit();
  }
  if (jit_count == 0) return -1;
  jit_pages = 0;
  for (int r = 0; r < jit_count; r++)
    if (FindJitPages(&jit_regions[r], expected[r]) != 0) return -1;
  size_t page = PageSize();
  if (!jit_saved) jit_saved = malloc((size_t)JIT_MAX_PAGES * page);  // untouched until used
  if (!jit_saved) return -1;
  for (int i = 0; i < jit_pages; i++)
    memcpy(jit_saved + (size_t)i * page, (const void*)jit_page_addresses[i], page);
  return 0;
}

// Sets every region, so that a failure never leaves the later ones unrestored.
static int InheritJit(int inherit) {
  int result = 0;
  for (int r = 0; r < jit_count; r++)
    if (minherit((void*)jit_regions[r].start, jit_regions[r].size, inherit) != 0) result = -1;
  return result;
}

// In the child, before any JavaScript can run: its own code range where the shared
// one is. MAP_JIT excludes MAP_FIXED, so the shared range is unmapped first and the
// address is a hint that must be honored; nothing may map memory in between.
static int RestoreJit(void) {
  for (int r = 0; r < jit_count; r++) {
    void* wanted = (void*)jit_regions[r].start;
    if (munmap(wanted, jit_regions[r].size) != 0) return -1;
    if (mmap(wanted, jit_regions[r].size, PROT_READ | PROT_WRITE | PROT_EXEC,
             MAP_PRIVATE | MAP_ANON | MAP_JIT, VM_MAKE_TAG(JIT_VM_TAG), 0) != wanted)
      return -1;
  }
  size_t page = PageSize();
  pthread_jit_write_protect_np(0);
  for (int i = 0; i < jit_pages; i++)
    memcpy((void*)jit_page_addresses[i], jit_saved + (size_t)i * page, page);
  pthread_jit_write_protect_np(1);
  for (int i = 0; i < jit_pages; i++) sys_icache_invalidate((void*)jit_page_addresses[i], page);
  return 0;
}

// fork() that does not copy the JIT code range and has the child rebuild it before
// either side goes on. Returns -2 when a plain fork() is needed instead (no child
// is left: a child whose restore failed has been reaped), and -1 like fork() when
// no further fork of this process is safe.
static pid_t JitFork(void) {
  if (jit_broken) {
    errno = EFAULT;
    return -1;
  }
  if (SaveJit() != 0) return -2;
  int status_pipe[2];
  if (pipe(status_pipe) != 0) return -2;
  if (InheritJit(VM_INHERIT_SHARE) != 0) {
    close(status_pipe[0]);
    close(status_pipe[1]);
    jit_disabled = 1;
    if (InheritJit(VM_INHERIT_COPY) == 0) return -2;
    // A plain fork() could leave parent and child writing to one code range.
    jit_broken = 1;
    errno = EFAULT;
    return -1;
  }
  pid_t pid = fork();
  if (pid == 0) {
    char ok = RestoreJit() == 0;
    close(status_pipe[0]);
    ssize_t written = write(status_pipe[1], &ok, 1);
    close(status_pipe[1]);
    if (!ok || written != 1) _exit(126);
    return 0;
  }
  int fork_errno = errno;
  if (InheritJit(VM_INHERIT_COPY) != 0) jit_broken = 1;
  close(status_pipe[1]);
  char ok = 0;
  if (pid > 0) {
    while (read(status_pipe[0], &ok, 1) < 0 && errno == EINTR) {
    }
  }
  close(status_pipe[0]);
  if (pid > 0 && !ok) {
    // The child could not rebuild the range: reap it and never try again.
    while (waitpid(pid, NULL, 0) < 0 && errno == EINTR) {
    }
    jit_disabled = 1;
    if (!jit_broken) return -2;
    // The range is still shared, so not even a plain fork() is safe.
    errno = EFAULT;
    return -1;
  }
  errno = fork_errno;
  return pid;
}
#endif  // __APPLE__ && __aarch64__

// fork(): returns the pid (0 in the child), or -2 while a V8 worker is busy.
// In the child the libuv loop must be reinitialized before any further loop use.
static napi_value Fork(napi_env env, napi_callback_info info) {
  (void)info;
#ifdef __linux__
  if (futex_offset < 0) futex_offset = CalibrateFutexOffset();
  if (futex_offset < 0) {
    napi_throw_error(env, NULL, "fork: could not calibrate the condvar layout");
    return NULL;
  }
  uintptr_t condvar = 0;
  int workers = 0;
  int found = FindWorkerCondvar(&condvar, &workers);
  if (found == 0) return GetInt(env, -2);
  if (found < 0) {
    napi_throw_error(env, NULL, "fork: V8 workers are not waiting on one condvar");
    return NULL;
  }
  last_condvar = condvar;
  last_workers = workers;
  if (ReenableForkCopy() < 0) return ThrowErrno(env, "maps", errno);
#endif
  pid_t pid = -2;
  last_jit_pages = -1;
#if defined(__APPLE__) && defined(__aarch64__)
  pid = JitFork();
  if (pid >= 0) last_jit_pages = jit_pages;
#endif
  if (pid == -2) pid = fork();
  if (pid < 0) return ThrowErrno(env, "fork", errno);
  if (pid == 0) {
#ifdef __linux__
    // As uv_cond_init does: a fresh condvar on the monotonic clock.
    pthread_condattr_t attr;
    pthread_condattr_init(&attr);
    pthread_condattr_setclock(&attr, CLOCK_MONOTONIC);
    pthread_cond_init((pthread_cond_t*)condvar, &attr);
    pthread_condattr_destroy(&attr);
#endif
    signal(SIGUSR2, DumpStack);  // diagnostic: kill -USR2 <pid> prints a stack
    int rc = uv_loop_fork(uv_default_loop());
    if (rc != 0) {
      const char* msg = "zygote: uv_loop_fork failed\n";
      ssize_t ignored = write(2, msg, strlen(msg));
      (void)ignored;
      _exit(127);
    }
  }
  return GetInt(env, (int64_t)pid);
}

// Diagnostic: the condvar re-initialized in the last child, and how many
// V8 workers slept on it.
static napi_value LastCondvar(napi_env env, napi_callback_info info) {
  (void)info;
  napi_value out, base, workers, offset;
  napi_create_object(env, &out);
  napi_create_bigint_uint64(env, (uint64_t)last_condvar, &base);
  napi_create_int32(env, last_workers, &workers);
  napi_create_int64(env, futex_offset, &offset);
  napi_set_named_property(env, out, "condvar", base);
  napi_set_named_property(env, out, "workers", workers);
  napi_set_named_property(env, out, "futexOffset", offset);
  return out;
}

// Diagnostic: the JIT code pages copied into the last child, -1 for a plain fork().
static napi_value LastJitPages(napi_env env, napi_callback_info info) {
  (void)info;
  return GetInt(env, last_jit_pages);
}

// socketpair(): -> [fd0, fd1]
static napi_value Socketpair(napi_env env, napi_callback_info info) {
  (void)info;
  int fds[2];
#ifdef SOCK_CLOEXEC
  if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, fds) != 0)
    return ThrowErrno(env, "socketpair", errno);
#else
  // macOS has no SOCK_CLOEXEC: set it right after creation (the zygote is
  // single-threaded in its fork path, so there is no race with an exec).
  if (socketpair(AF_UNIX, SOCK_STREAM, 0, fds) != 0)
    return ThrowErrno(env, "socketpair", errno);
  for (int i = 0; i < 2; i++) {
    int flags = fcntl(fds[i], F_GETFD);
    if (flags < 0 || fcntl(fds[i], F_SETFD, flags | FD_CLOEXEC) < 0) {
      int err = errno;
      close(fds[0]);
      close(fds[1]);
      return ThrowErrno(env, "fcntl(FD_CLOEXEC)", err);
    }
  }
#endif

  napi_value arr, a, b;
  if (napi_create_array_with_length(env, 2, &arr) != napi_ok) return NULL;
  if (napi_create_int32(env, fds[0], &a) != napi_ok) return NULL;
  if (napi_create_int32(env, fds[1], &b) != napi_ok) return NULL;
  napi_set_element(env, arr, 0, a);
  napi_set_element(env, arr, 1, b);
  return arr;
}

static int GetFdArg(napi_env env, napi_callback_info info, const char* name) {
  size_t argc = 1;
  napi_value argv[1];
  napi_get_cb_info(env, info, &argc, argv, NULL, NULL);
  if (argc < 1) {
    char buf[128];
    snprintf(buf, sizeof(buf), "%s: expected a file descriptor", name);
    napi_throw_type_error(env, NULL, buf);
    return -1;
  }
  int32_t fd = -1;
  if (napi_get_value_int32(env, argv[0], &fd) != napi_ok) {
    napi_throw_type_error(env, NULL, "fd must be a number");
    return -1;
  }
  return fd;
}

static napi_value CloseFd(napi_env env, napi_callback_info info) {
  int fd = GetFdArg(env, info, "closeFd");
  if (fd < 0) return NULL;
  if (close(fd) != 0) return ThrowErrno(env, "close", errno);
  napi_value undef;
  napi_get_undefined(env, &undef);
  return undef;
}

static napi_value ClearCloexec(napi_env env, napi_callback_info info) {
  int fd = GetFdArg(env, info, "clearCloexec");
  if (fd < 0) return NULL;
  int flags = fcntl(fd, F_GETFD);
  if (flags < 0) return ThrowErrno(env, "fcntl(F_GETFD)", errno);
  if (fcntl(fd, F_SETFD, flags & ~FD_CLOEXEC) < 0)
    return ThrowErrno(env, "fcntl(F_SETFD)", errno);
  napi_value undef;
  napi_get_undefined(env, &undef);
  return undef;
}

static napi_value DupFd(napi_env env, napi_callback_info info) {
  int fd = GetFdArg(env, info, "dupFd");
  if (fd < 0) return NULL;
  int duped = dup(fd);
  if (duped < 0) return ThrowErrno(env, "dup", errno);
  return GetInt(env, duped);
}

static void SetNamed(napi_env env, napi_value obj, const char* key,
                     napi_value value) {
  napi_set_named_property(env, obj, key, value);
}

static napi_value SetNamedInt(napi_env env, napi_value obj, const char* key,
                              int64_t value) {
  napi_value v = GetInt(env, value);
  if (v == NULL) return NULL;
  SetNamed(env, obj, key, v);
  return v;
}

// waitpidNohang(): -> {pid, code, signal} | null
static napi_value WaitpidNohang(napi_env env, napi_callback_info info) {
  (void)info;
  int status = 0;
  pid_t pid = waitpid(-1, &status, WNOHANG);
  if (pid == 0 || (pid < 0 && errno == ECHILD)) {
    napi_value null_value;
    napi_get_null(env, &null_value);
    return null_value;
  }
  if (pid < 0) return ThrowErrno(env, "waitpid", errno);

  napi_value obj, null_value;
  napi_create_object(env, &obj);
  napi_get_null(env, &null_value);
  SetNamedInt(env, obj, "pid", (int64_t)pid);
  if (WIFEXITED(status)) {
    SetNamedInt(env, obj, "code", (int64_t)WEXITSTATUS(status));
    SetNamed(env, obj, "signal", null_value);
  } else if (WIFSIGNALED(status)) {
    SetNamed(env, obj, "code", null_value);
    SetNamedInt(env, obj, "signal", (int64_t)WTERMSIG(status));
  } else {
    SetNamed(env, obj, "code", null_value);
    SetNamed(env, obj, "signal", null_value);
  }
  return obj;
}

static napi_value ExitNow(napi_env env, napi_callback_info info) {
  int code = GetFdArg(env, info, "_exitNow");
  if (code < 0 && code != 0) return NULL;
  _exit(code);
  return NULL;  // unreachable
}

static napi_value GetPid(napi_env env, napi_callback_info info) {
  (void)info;
  return GetInt(env, (int64_t)getpid());
}

static napi_value GetPpid(napi_env env, napi_callback_info info) {
  (void)info;
  return GetInt(env, (int64_t)getppid());
}

#ifdef __APPLE__
// macOS has no /proc, and starting `ps` blocks the controller's event loop for
// milliseconds per reading. These two libproc calls take microseconds.

// cpuTicks(pid): user plus system CPU time in 1/100 s, or null when unreadable.
static napi_value CpuTicks(napi_env env, napi_callback_info info) {
  int pid = GetFdArg(env, info, "cpuTicks");
  if (pid < 0) return NULL;
  struct rusage_info_v0 usage;
  mach_timebase_info_data_t base;
  napi_value result;
  if (pid == 0 || proc_pid_rusage(pid, RUSAGE_INFO_V0, (rusage_info_t*)&usage) != 0 ||
      mach_timebase_info(&base) != KERN_SUCCESS || base.denom == 0) {
    napi_get_null(env, &result);
    return result;
  }
  // The times are in Mach absolute time units, not nanoseconds, on Apple Silicon.
  uint64_t units = usage.ri_user_time + usage.ri_system_time;
  double nanoseconds = (double)units * base.numer / base.denom;
  return GetInt(env, (int64_t)(nanoseconds / 1e7));
}

// childPids(pid): the direct children of a process, or undefined when the list
// cannot be read whole, so that the caller falls back to `ps`.
static napi_value ChildPids(napi_env env, napi_callback_info info) {
  int pid = GetFdArg(env, info, "childPids");
  if (pid < 0) return NULL;
  pid_t pids[1024];
  // Count the filled entries rather than trust the unit of the return value.
  memset(pids, 0, sizeof(pids));
  napi_value result;
  if (napi_create_array(env, &result) != napi_ok) return NULL;
  if (pid == 0) return result;
  errno = 0;
  int listed = proc_listchildpids(pid, pids, sizeof(pids));
  // A process that is gone, or has no children, lists none.
  if (listed < 0 || (listed == 0 && errno != 0 && errno != ESRCH)) return NULL;
  size_t capacity = sizeof(pids) / sizeof(pids[0]);
  if (pids[capacity - 1] > 0) return NULL;  // may be truncated
  uint32_t length = 0;
  for (size_t i = 0; i < capacity; i++) {
    if (pids[i] <= 0) continue;
    napi_value child = GetInt(env, pids[i]);
    if (child == NULL) return NULL;
    napi_set_element(env, result, length++, child);
  }
  return result;
}
#endif


// What could still wake this thread's event loop, for the lane worker's idle stop
// (idle-stop.cjs). Reads libuv's own bookkeeping and changes nothing:
//   backendTimeout  uv_backend_timeout(): -1 blocks forever, 0 means work is queued
//                   (idle, pending or closing handles), otherwise the next libuv timer
//   activeReqs      requests in flight (file system, DNS, writes, connects, thread pool)
//   activeHandles   handles that keep the loop alive
//   handles         every handle: [type, active, referenced, closing, fd, wakeupPending,
//                   address, detail]. wakeupPending: an async handle with a send not yet
//                   delivered. address and detail identify the handle: the detail is
//                   the callback of an async or timer handle, the signal number, the pid.
//   events          poll events delivered so far (uv_metrics_info)
typedef struct {
  napi_env env;
  napi_value list;
  uint32_t length;
  int failed;
} Census;

static void CensusHandle(uv_handle_t* handle, void* data) {
  Census* census = (Census*)data;
  if (census->failed) return;
  napi_env env = census->env;
  napi_value row;
  if (napi_create_array_with_length(env, 8, &row) != napi_ok) {
    census->failed = 1;
    return;
  }
  int fd = -1;
  switch (handle->type) {
    case UV_TCP:
    case UV_UDP:
    case UV_NAMED_PIPE:
    case UV_TTY:
    case UV_POLL:
    case UV_STREAM: {
      uv_os_fd_t os_fd;
      if (uv_fileno(handle, &os_fd) == 0) fd = (int)os_fd;
      break;
    }
    default:
      break;
  }
  int pending = 0;
  if (handle->type == UV_ASYNC)
    pending = __atomic_load_n(&((uv_async_t*)handle)->pending, __ATOMIC_SEQ_CST);
  napi_value cells[8];
  if (napi_create_string_utf8(env, uv_handle_type_name(handle->type), NAPI_AUTO_LENGTH,
                              &cells[0]) != napi_ok) {
    census->failed = 1;
    return;
  }
  int64_t detail = 0;
  if (handle->type == UV_ASYNC) detail = (int64_t)(intptr_t)((uv_async_t*)handle)->async_cb;
  if (handle->type == UV_SIGNAL) detail = ((uv_signal_t*)handle)->signum;
  if (handle->type == UV_PROCESS) detail = ((uv_process_t*)handle)->pid;
  if (handle->type == UV_TIMER) detail = (int64_t)(intptr_t)((uv_timer_t*)handle)->timer_cb;
  int64_t numbers[7] = {uv_is_active(handle) != 0, uv_has_ref(handle) != 0,
                        uv_is_closing(handle) != 0, fd, pending != 0,
                        (int64_t)(intptr_t)handle, detail};
  for (int i = 0; i < 7; i++) {
    if (napi_create_int64(env, numbers[i], &cells[i + 1]) != napi_ok) {
      census->failed = 1;
      return;
    }
  }
  for (uint32_t i = 0; i < 8; i++) napi_set_element(env, row, i, cells[i]);
  napi_set_element(env, census->list, census->length++, row);
}

static napi_value LoopCensus(napi_env env, napi_callback_info info) {
  (void)info;
  uv_loop_t* loop;
  if (napi_get_uv_event_loop(env, &loop) != napi_ok || loop == NULL) return NULL;
  napi_value result, list;
  if (napi_create_object(env, &result) != napi_ok) return NULL;
  if (napi_create_array(env, &list) != napi_ok) return NULL;
  Census census = {env, list, 0, 0};
  uv_walk(loop, CensusHandle, &census);
  if (census.failed) return NULL;
  uv_metrics_t metrics;
  if (uv_metrics_info(loop, &metrics) != 0) return NULL;
  napi_value value;
  if (napi_create_int64(env, uv_backend_timeout(loop), &value) != napi_ok) return NULL;
  napi_set_named_property(env, result, "backendTimeout", value);
  napi_create_int64(env, (int64_t)loop->active_reqs.count, &value);
  napi_set_named_property(env, result, "activeReqs", value);
  napi_create_int64(env, (int64_t)loop->active_handles, &value);
  napi_set_named_property(env, result, "activeHandles", value);
  napi_create_int64(env, (int64_t)metrics.events, &value);
  napi_set_named_property(env, result, "events", value);
  napi_set_named_property(env, result, "handles", list);
  return result;
}

NAPI_MODULE_INIT() {
  napi_property_descriptor props[] = {
      {"fork", NULL, Fork, NULL, NULL, NULL, napi_default_jsproperty, NULL},
      {"lastCondvar", NULL, LastCondvar, NULL, NULL, NULL, napi_default_jsproperty, NULL},
      {"lastJitPages", NULL, LastJitPages, NULL, NULL, NULL, napi_default_jsproperty, NULL},
      {"socketpair", NULL, Socketpair, NULL, NULL, NULL,
       napi_default_jsproperty, NULL},
      {"closeFd", NULL, CloseFd, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
      {"clearCloexec", NULL, ClearCloexec, NULL, NULL, NULL,
       napi_default_jsproperty, NULL},
      {"dupFd", NULL, DupFd, NULL, NULL, NULL, napi_default_jsproperty, NULL},
      {"waitpidNohang", NULL, WaitpidNohang, NULL, NULL, NULL,
       napi_default_jsproperty, NULL},
      {"_exitNow", NULL, ExitNow, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
      {"getpid", NULL, GetPid, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
      {"getppid", NULL, GetPpid, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
      {"loopCensus", NULL, LoopCensus, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
  };
  if (napi_define_properties(env, exports,
                             sizeof(props) / sizeof(props[0]),
                             props) != napi_ok)
    return NULL;
#ifdef __APPLE__
  napi_property_descriptor darwin[] = {
      {"cpuTicks", NULL, CpuTicks, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
      {"childPids", NULL, ChildPids, NULL, NULL, NULL, napi_default_jsproperty,
       NULL},
  };
  if (napi_define_properties(env, exports, sizeof(darwin) / sizeof(darwin[0]),
                             darwin) != napi_ok)
    return NULL;
#endif
  return exports;
}
