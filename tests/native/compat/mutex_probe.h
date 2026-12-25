// Shared by the isolated ARM/Thumb and WASM test guests.
#include <pthread.h>

static void *mutex_compete(void *arg) {
    pthread_mutex_t *lock = arg;
    int error = pthread_mutex_trylock(lock);
    if (error != EBUSY) {
        if (!error) pthread_mutex_unlock(lock);
        return (void *)1;
    }
    return (void *)(uintptr_t)(pthread_mutex_unlock(lock) != EPERM);
}

static unsigned mutex_probe(void) {
    pthread_mutex_t normal = PTHREAD_MUTEX_INITIALIZER;
    pthread_mutex_t checked = PTHREAD_ERRORCHECK_MUTEX_INITIALIZER_NP;
    pthread_mutex_t recursive = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;
    pthread_t worker;
    void *result;

    CHECK(!pthread_mutex_lock(&normal));
    CHECK(pthread_mutex_trylock(&normal) == EBUSY);
    CHECK(!pthread_mutex_unlock(&normal));
    CHECK(!pthread_mutex_destroy(&normal));

    CHECK(pthread_mutex_unlock(&checked) == EPERM);
    CHECK(!pthread_mutex_lock(&checked));
    CHECK(pthread_mutex_lock(&checked) == EDEADLK);
    CHECK(pthread_mutex_trylock(&checked) == EBUSY);
    CHECK(pthread_mutex_destroy(&checked) == EBUSY);
    CHECK(!pthread_create(&worker, 0, mutex_compete, &checked));
    CHECK(!pthread_join(worker, &result) && !result);
    CHECK(pthread_mutex_trylock(&checked) == EBUSY);
    CHECK(!pthread_mutex_unlock(&checked));
    CHECK(!pthread_mutex_destroy(&checked));

    CHECK(!pthread_mutex_lock(&recursive) && !pthread_mutex_trylock(&recursive));
    CHECK(!pthread_mutex_unlock(&recursive));
    CHECK(!pthread_create(&worker, 0, mutex_compete, &recursive));
    CHECK(!pthread_join(worker, &result) && !result);
    CHECK(!pthread_mutex_unlock(&recursive));
    CHECK(pthread_mutex_unlock(&recursive) == EPERM);
    for (unsigned depth = 0; depth < 2048; ++depth)
        CHECK(!pthread_mutex_lock(&recursive));
    CHECK(pthread_mutex_lock(&recursive) == EAGAIN);
    CHECK(pthread_mutex_trylock(&recursive) == EAGAIN);
    for (unsigned depth = 0; depth < 2048; ++depth)
        CHECK(!pthread_mutex_unlock(&recursive));
    CHECK(!pthread_mutex_destroy(&recursive));

    pthread_mutexattr_t attr;
    int kind;
    CHECK(!pthread_mutexattr_init(&attr));
    CHECK(!pthread_mutexattr_gettype(&attr, &kind) && kind == PTHREAD_MUTEX_DEFAULT);
    CHECK(!pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE));
    CHECK(pthread_mutexattr_settype(&attr, 99) == EINVAL);
    CHECK(!pthread_mutexattr_gettype(&attr, &kind) && kind == PTHREAD_MUTEX_RECURSIVE);
    CHECK(!pthread_mutex_init(&recursive, &attr));
    CHECK(!pthread_mutex_lock(&recursive) && !pthread_mutex_trylock(&recursive));
    CHECK(!pthread_mutex_unlock(&recursive) && !pthread_mutex_unlock(&recursive));
    CHECK(!pthread_mutex_destroy(&recursive));
    CHECK(!pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_ERRORCHECK));
    CHECK(!pthread_mutex_init(&checked, &attr));
    CHECK(!pthread_mutexattr_destroy(&attr));
    CHECK(!pthread_mutex_lock(&checked) && pthread_mutex_lock(&checked) == EDEADLK);
    CHECK(!pthread_mutex_unlock(&checked) && pthread_mutex_unlock(&checked) == EPERM);
    CHECK(!pthread_mutex_destroy(&checked));
    return 0;
}
