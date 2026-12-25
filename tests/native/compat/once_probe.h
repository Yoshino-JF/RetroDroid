// Shared original guest tests. All workers are cooperatively scheduled.
#include <pthread.h>
#include <sched.h>
#include <stdint.h>

static pthread_once_t once_primary = PTHREAD_ONCE_INIT;
static pthread_once_t once_secondary = PTHREAD_ONCE_INIT;
static volatile unsigned once_primary_ticks, once_secondary_ticks, once_ready, once_attempted;
static void once_small_init(void) {
    once_secondary_ticks++;
}
static void once_init(void) {
    once_primary_ticks++;
    pthread_once(&once_secondary, once_small_init);
    sched_yield();
    once_ready = 21;
}
static void once_never_init(void) {
    once_primary_ticks += 5;
}
static void *once_run(void *arg) {
    (void)arg;
    once_attempted = 1;
    if (pthread_once(&once_primary, once_never_init)) return (void *)1;
    if (once_ready != 21) return (void *)2;
    return 0;
}
static unsigned once_probe(void) {
    pthread_t worker;
    if(pthread_create(&worker, 0, once_run, 0)) return 100;
    if(pthread_once(&once_primary, once_init)) return 101;
    if(!once_attempted || once_ready != 21) return 102;
    void *rv;
    if(pthread_join(worker, &rv) || rv) return 103;
    if(pthread_once(&once_primary, once_never_init)) return 104;
    if(once_primary_ticks != 1 || once_secondary_ticks != 1) return 105;
    return 0;
}

static pthread_once_t once_outer = PTHREAD_ONCE_INIT;
static pthread_once_t once_inner = PTHREAD_ONCE_INIT;
static pthread_once_t once_completed = PTHREAD_ONCE_INIT;
static volatile int once_inner_started, once_exit_attempted, once_exiting, once_returned, once_errors;
static volatile int once_first_calls, once_inner_calls, once_retry_calls, once_completed_calls, once_exit_ready;

static void once_completed_init(void) {
    ++once_completed_calls;
}

static void once_wrong_init(void) {
    once_errors |= 1;
}

__attribute__((target("thumb")))
static void once_abort_inner(void) {
    ++once_inner_calls;
    once_inner_started = 1;
    for (int n = 0; n < 12 && !once_exit_attempted; ++n) sched_yield();
    if (!once_exit_attempted || once_returned) once_errors |= 2;
    once_exiting = 1;
    pthread_exit((void *)(uintptr_t)0x45);
}

__attribute__((target("arm")))
static void once_abort_outer(void) {
    ++once_first_calls;
    if (pthread_once(&once_completed, once_completed_init)) once_errors |= 4;
    if (pthread_once(&once_inner, once_abort_inner)) once_errors |= 8;
    once_errors |= 16;
}

__attribute__((target("arm")))
static void once_retry_inner(void) {
    ++once_inner_calls;
    once_exit_ready = 21;
}

__attribute__((target("thumb")))
static void once_retry_outer(void) {
    ++once_retry_calls;
    if (!once_exiting || pthread_once(&once_inner, once_retry_inner)) once_errors |= 32;
    if (pthread_once(&once_completed, once_wrong_init)) once_errors |= 64;
}

static void *once_owner(void *unused) {
    (void)unused;
    (void)pthread_once(&once_outer, once_abort_outer);
    once_errors |= 128;
    return (void *)(uintptr_t)1;
}

static void *once_waiter(void *unused) {
    (void)unused;
    for (int n = 0; n < 12 && !once_inner_started; ++n) sched_yield();
    if (!once_inner_started) return (void *)(uintptr_t)2;
    once_exit_attempted = 1;
    if (pthread_once(&once_outer, once_retry_outer)) return (void *)(uintptr_t)3;
    once_returned = 1;
    if (once_exit_ready != 21) return (void *)(uintptr_t)4;
    return 0;
}

static unsigned once_exit_probe(void) {
    pthread_t a, b;
    void *result = 0;
    if (pthread_create(&a, 0, once_owner, 0)) return 100;
    if (pthread_create(&b, 0, once_waiter, 0)) return 101;
    if (pthread_join(a, &result) || (uintptr_t)result != 0x45) return 102;
    if (pthread_join(b, &result) || result) return 103;
    if (once_errors) return 200 + once_errors;
    if (once_first_calls != 1 || once_inner_calls != 2 || once_retry_calls != 1 || once_completed_calls != 1) return 104;
    if (!once_returned || once_exit_ready != 21) return 105;
    if (pthread_once(&once_outer, once_wrong_init) || pthread_once(&once_inner, once_wrong_init) ||
        pthread_once(&once_completed, once_wrong_init) || once_errors) return 106;
    return 0;
}

static pthread_once_t once_recursive = PTHREAD_ONCE_INIT;
static void once_reenter(void) {
    (void)pthread_once(&once_recursive, once_reenter);
}

static unsigned once_recursive_probe(void) {
    (void)pthread_once(&once_recursive, once_reenter);
    return 1;
}
