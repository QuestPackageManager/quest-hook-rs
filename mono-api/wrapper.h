// What the structs in src/bindings are generated from, by build.rs

// The same names as in il2cpp, so that libil2cpp can read either struct
#define name_space namespaze
#define nested_in declaringType
#define _byval_arg byval_arg

// What Mono's configure would put into config.h and eglib-config.h. It only has
// to get the headers to compile, and changes none of the structs
#define _GNU_SOURCE
#define SIZEOF_VOID_P __SIZEOF_POINTER__
#define TARGET_SIZEOF_VOID_P __SIZEOF_POINTER__
#define SIZEOF_REGISTER __SIZEOF_POINTER__
#if defined(__x86_64__)
#define TARGET_AMD64 1
#define HOST_AMD64 1
#elif defined(__i386__)
#define TARGET_X86 1
#define HOST_X86 1
#elif defined(__aarch64__)
#define TARGET_ARM64 1
#define HOST_ARM64 1
#endif
#define HAVE_BOEHM_GC 1
#define HAVE_SIGNAL_H 1
#define HAVE_SYS_TYPES_H 1
#define USE_GCC_ATOMIC_OPS 1

#define G_BREAKPOINT()
#define G_BYTE_ORDER 1234
#define G_GNUC_NORETURN __attribute__((noreturn))
#define G_GNUC_PRETTY_FUNCTION
#define G_GNUC_UNUSED __attribute__((unused))
#define G_GSIZE_FORMAT "zu"

#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

typedef size_t gsize;
typedef ptrdiff_t gssize;

#ifdef _WIN32
#define HOST_WIN32 1
#define TARGET_WIN32 1
#define G_OS_WIN32
#define G_DIR_SEPARATOR '\\'
#define G_DIR_SEPARATOR_S "\\"
#define G_SEARCHPATH_SEPARATOR ';'
#define G_SEARCHPATH_SEPARATOR_S ";"
#include <winsock2.h>
#include <windows.h>
#include <io.h>
typedef void *GPid;
#else
#ifdef __APPLE__
#define HOST_DARWIN 1
#define TARGET_MACH 1
#define USE_MACH_SEMA 1
#else
#define HOST_LINUX 1
#define TARGET_LINUX 1
#define HAVE_SEMAPHORE_H 1
#define USE_POSIX_SEM 1
#endif
#define HAVE_SYS_TIME_H 1
#define HAVE_UNISTD_H 1
#define G_HAVE_ALLOCA_H
#define G_HAVE_UNISTD_H
#define G_OS_UNIX
#define G_DIR_SEPARATOR '/'
#define G_DIR_SEPARATOR_S "/"
#define G_SEARCHPATH_SEPARATOR ':'
#define G_SEARCHPATH_SEPARATOR_S ":"
#include <alloca.h>
#include <pthread.h>
#include <unistd.h>
typedef int GPid;
#endif

#include <glib.h>
#include <mono/metadata/class-internals.h>
#include <mono/metadata/object-internals.h>
#if __has_include(<mono/metadata/class-private-definition.h>)
#include <mono/metadata/class-private-definition.h>
#endif
