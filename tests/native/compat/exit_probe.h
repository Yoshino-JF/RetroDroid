// Original guest callbacks, shared between ARM/Thumb and WASM tests.
#include <stdint.h>
#include <pthread.h>
#include <sched.h>

typedef void (*exit_probe_destructor)(void *);
extern int __aeabi_atexit(void *, exit_probe_destructor, void *);
extern int __cxa_atexit(exit_probe_destructor, void *, void *);
extern void __cxa_finalize(void *);
extern int atexit(void (*)(void));

static int exit_probe_domain_a, exit_probe_domain_b;
static volatile unsigned exit_probe_encoded, exit_probe_count, exit_probe_error, exit_probe_phase, exit_probe_worker_seen;
static volatile int exit_probe_concurrent;
static pthread_t exit_probe_origin;

static void exit_probe_record_digit(void *number)
{
    exit_probe_encoded = exit_probe_encoded * 10 + (unsigned)(uintptr_t)number;
    ++exit_probe_count;
}

static void exit_probe_plain_callback(void)
{
    exit_probe_record_digit((void *)7);
}

__attribute__((target("thumb"))) static void exit_probe_finalizer(void *number)
{
    if (!pthread_equal(pthread_self(), exit_probe_origin)) exit_probe_error |= 1;
    exit_probe_record_digit(number);
    exit_probe_phase = 1;
    if (sched_yield()) exit_probe_error |= 2;
    if (!exit_probe_worker_seen || !pthread_equal(pthread_self(), exit_probe_origin)) exit_probe_error |= 4;
    if (exit_probe_concurrent) {
        exit_probe_record_digit((void *)3);
        return;
    }
    exit_probe_record_digit((void *)4);
    if (__cxa_atexit(exit_probe_record_digit, (void *)5, &exit_probe_domain_a)) exit_probe_error |= 8;
    __cxa_finalize(&exit_probe_domain_a);
    exit_probe_record_digit((void *)6);
}

__attribute__((target("arm"))) static void *exit_probe_worker(void *unused)
{
    (void)unused;
    for (unsigned turn = 0; exit_probe_phase == 0 && turn < 32; ++turn) sched_yield();
    if (exit_probe_phase == 0) return (void *)1;
    exit_probe_worker_seen = exit_probe_encoded;
    if (exit_probe_concurrent) __cxa_finalize(&exit_probe_domain_a);
    return 0;
}

static unsigned exit_callback_probe(unsigned op)
{
    exit_probe_encoded=exit_probe_count=exit_probe_error=exit_probe_phase=exit_probe_worker_seen=0;
    exit_probe_concurrent = op == 2;
    exit_probe_origin = pthread_self();
    if (__aeabi_atexit((void *)1, exit_probe_record_digit, &exit_probe_domain_a)) return 101;
    if (exit_probe_concurrent) {
        if (__cxa_atexit(exit_probe_finalizer, (void *)2, &exit_probe_domain_a)) return 102;
    } else if (__cxa_atexit(exit_probe_record_digit, (void *)2, &exit_probe_domain_b) ||
               __cxa_atexit(exit_probe_finalizer, (void *)3, &exit_probe_domain_a) ||
               atexit(exit_probe_plain_callback)) return 103;
    pthread_t thread;
    if (pthread_create(&thread, 0, exit_probe_worker, 0)) return 104;
    __cxa_finalize(&exit_probe_domain_a);
    void *worker_result = 0;
    if (pthread_join(thread, &worker_result)) return 105;
    if (exit_probe_count == 0 && worker_result == (void *)1) return 106;
    if (worker_result || exit_probe_error) return 107;
    if (exit_probe_concurrent) {
        if (exit_probe_worker_seen != 2 || exit_probe_encoded != 213 || exit_probe_count != 3) return 108;
        __cxa_finalize(0);
        return exit_probe_encoded == 213 && exit_probe_count == 3 ? 0 : 109;
    }
    if (exit_probe_worker_seen != 3 || exit_probe_encoded != 34516 || exit_probe_count != 5) return 110;
    __cxa_finalize(&exit_probe_domain_b);
    __cxa_finalize(0);
    __cxa_finalize(0);
    return exit_probe_encoded == 3451627 && exit_probe_count == 7 ? 0 : 111;
}
