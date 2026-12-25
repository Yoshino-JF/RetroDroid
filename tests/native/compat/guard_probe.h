#include <jni.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>

// ARM EABI uses word-aligned 32-bit static guards.
typedef uint32_t guard_t;
extern int __cxa_guard_acquire(guard_t *);
extern void __cxa_guard_release(guard_t *);
extern void __cxa_guard_abort(guard_t *);

static guard_t guard_primary, guard_secondary;
static volatile unsigned guard_value;
static char guard_indices[2];
struct guard_observation {
    volatile int entered;
    volatile int result;
    volatile unsigned seen;
};
static struct guard_observation guard_watchers[2];
static int guard_allow_retry;

static void *guard_contender(void *arg) {
    struct guard_observation *obs = &guard_watchers[*(char *)arg];
    obs->entered = 1;
    int acquired = __cxa_guard_acquire(&guard_primary);
    obs->result = acquired;
    obs->seen = guard_value;
    if (acquired == 1 && guard_allow_retry) {
        guard_value = 42;
        __cxa_guard_release(&guard_primary);
    }
    return 0;
}

static int guard_parallel(int aborting) {
    pthread_t first, second;
    guard_primary = guard_value = 0;
    guard_watchers[0].entered = guard_watchers[1].entered = 0;
    guard_allow_retry = aborting;
    guard_indices[1] = 1;
    guard_watchers[0].result = guard_watchers[1].result = -1;
    if (__cxa_guard_acquire(&guard_primary) != 1) return 11;
    if (pthread_create(&first, 0, guard_contender, &guard_indices[0])) return 12;
    if (pthread_create(&second, 0, guard_contender, &guard_indices[1])) return 13;
    if (sched_yield()) return 14;
    if (!guard_watchers[0].entered || !guard_watchers[1].entered) return 15;
    // Both contenders reached acquire while the initializer was active. No
    // guard_contender may return or observe incomplete data.
    int premature = (guard_watchers[0].result != -1) + (guard_watchers[1].result != -1);
    if (aborting) {
        __cxa_guard_abort(&guard_primary);
    } else {
        guard_value = 42;
        __cxa_guard_release(&guard_primary);
    }
    if (pthread_join(first, 0) || pthread_join(second, 0)) return 16;
    if (premature) return 20 + premature;
    if (guard_value != 42) return 17;
    if (guard_watchers[0].result + guard_watchers[1].result != aborting) return 18;
    for (unsigned i = 0; i < 2; ++i)
        if (guard_watchers[i].result == 0 && guard_watchers[i].seen != 42) return 19;
    return __cxa_guard_acquire(&guard_primary) != 0;
}

static unsigned guard_probe(unsigned op) {
    switch (op) {
        case 1:
            guard_primary = guard_secondary = 0;
            if (__cxa_guard_acquire(&guard_primary) != 1) return 11;
            if (__cxa_guard_acquire(&guard_secondary) != 1) return 12;
            __cxa_guard_release(&guard_secondary);
            if (__cxa_guard_acquire(&guard_secondary) != 0) return 13;
            __cxa_guard_abort(&guard_primary);
            if (__cxa_guard_acquire(&guard_primary) != 1) return 14;
            __cxa_guard_release(&guard_primary);
            return __cxa_guard_acquire(&guard_primary) != 0;
        case 2:
            return guard_parallel(0);
        case 3:
            return guard_parallel(1);
        case 4:
            // The Arm ABI tests bit zero for initialization, not the whole
            // first byte as on an Itanium-layout C++ guard.
            guard_primary = 0x80;
            if (__cxa_guard_acquire(&guard_primary) != 1) return 14;
            __cxa_guard_release(&guard_primary);
            return (guard_primary & 1) != 1;
        case 5:
            guard_primary = 0;
            if (__cxa_guard_acquire(&guard_primary) != 1) return 14;
            return __cxa_guard_acquire(&guard_primary);
        default:
            return 99;
    }
}
