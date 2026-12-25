#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>

_Static_assert(PTHREAD_DESTRUCTOR_ITERATIONS == 4, "NDK destructor passes");
static pthread_key_t tls_key, tls_second;
static pthread_t tls_owner;
static int tls_main, tls_worker_object, tls_result;
static volatile unsigned tls_mode, tls_calls, tls_bad;

__attribute__((noinline,target("thumb")))
static void tls_destroy(void *p) {
    if (p!=&tls_worker_object || pthread_getspecific(tls_key) ||
        !pthread_equal(tls_owner,pthread_self())) tls_bad|=1;
    ++tls_calls;
    if (tls_mode==7) {
        if (sched_yield() || pthread_getspecific(tls_key)) tls_bad|=8;
    }
    if ((tls_mode==3 && tls_calls==1) || tls_mode==5) {
        if (pthread_setspecific(tls_key,p)) tls_bad|=2;
    }
}

// Either key can be visited first. Deleting both must invalidate any
// outstanding callback for the other key.
__attribute__((noinline,target("arm")))
static void tls_delete_both(void *p) {
    ++tls_calls;
    if (p!=&tls_worker_object || pthread_key_delete(tls_key) ||
        pthread_key_delete(tls_second)) tls_bad|=16;
}

static void *tls_worker(void *p) {
    tls_owner=pthread_self();
    if (pthread_getspecific(tls_key) || pthread_setspecific(tls_key,p) ||
        pthread_getspecific(tls_key)!=p) tls_bad|=4;
    if (tls_mode==2) pthread_exit(&tls_result);
    if (tls_mode==4 && pthread_setspecific(tls_key,0)) tls_bad|=32;
    if (tls_mode==6 && pthread_key_delete(tls_key)) tls_bad|=64;
    if (tls_mode==8 && pthread_setspecific(tls_second,p)) tls_bad|=128;
    return &tls_result;
}

static unsigned tls_probe(void) {
    const unsigned expected[]={0,1,1,2,0,PTHREAD_DESTRUCTOR_ITERATIONS,0,1,1};
    for (unsigned i=0;i<sizeof(expected)/sizeof(expected[0]);i++) {
        pthread_t thread;
        void *rv=0;
        tls_mode=i;
        tls_calls=tls_bad=0;
        CHECK(!pthread_key_create(&tls_key,i==0 ? 0 : i==8 ? tls_delete_both : tls_destroy));
        if (i==8) CHECK(!pthread_key_create(&tls_second,tls_delete_both));
        CHECK(!pthread_getspecific(tls_key));
        CHECK(!pthread_setspecific(tls_key,&tls_main));
        CHECK(!pthread_create(&thread,0,tls_worker,&tls_worker_object));
        CHECK(!pthread_join(thread,&rv));
        CHECK(rv==&tls_result && !tls_bad);
        CHECK(tls_calls==expected[i]);
        if (i!=6 && i!=8) {
            CHECK(pthread_getspecific(tls_key)==&tls_main);
            CHECK(!pthread_key_delete(tls_key));
        }
        CHECK(tls_calls==expected[i]);
    }
    return 0;
}

// Both workers enter cleanup before either can finish. One returns from its
// start routine and the other calls pthread_exit. Each re-arms its own key.
struct tls_job {
    pthread_t id, owner;
    unsigned count, bad, arrived;
    int token;
};
static struct tls_job tls_pair[2];
static pthread_key_t tls_pair_key;

__attribute__((noinline,target("arm")))
static void tls_pair_destroy(void *p) {
    struct tls_job *self=p;
    struct tls_job *other=self==tls_pair?tls_pair+1:tls_pair;
    if (!pthread_equal(self->owner,pthread_self()) || pthread_getspecific(tls_pair_key))
        self->bad|=1;
    if (++self->count!=1) return;
    if (pthread_setspecific(tls_pair_key,self)) self->bad|=2;
    __atomic_store_n(&self->arrived,1,__ATOMIC_RELEASE);
    for (unsigned i=0;i<16 && !__atomic_load_n(&other->arrived,__ATOMIC_ACQUIRE);i++)
        sched_yield();
    if (!__atomic_load_n(&other->arrived,__ATOMIC_ACQUIRE)) self->bad|=4;
    if (pthread_getspecific(tls_pair_key)!=self) self->bad|=8;
}

__attribute__((noinline,target("thumb")))
static void *tls_pair_start(void *p) {
    struct tls_job *self=p;
    self->owner=pthread_self();
    if (pthread_setspecific(tls_pair_key,p)) self->bad|=16;
    if (self==tls_pair) pthread_exit(&self->token);
    return &self->token;
}

static unsigned tls_begin(void) {
    CHECK(!pthread_key_create(&tls_pair_key,tls_pair_destroy));
    CHECK(!pthread_setspecific(tls_pair_key,&tls_main));
    for (unsigned i=0;i<2;i++) {
        tls_pair[i]=(struct tls_job){0};
        CHECK(!pthread_create(&tls_pair[i].id,0,tls_pair_start,tls_pair+i));
    }
    return 0;
}

static unsigned tls_finish(void) {
    for (unsigned i=0;i<2;i++) {
        void *rv=0;
        struct tls_job *self=tls_pair+i;
        CHECK(!pthread_join(self->id,&rv) && rv==&self->token);
        CHECK(!self->bad && self->count==2);
        CHECK(pthread_equal(self->id,self->owner) && !pthread_equal(self->id,pthread_self()));
    }
    CHECK(pthread_getspecific(tls_pair_key)==&tls_main);
    CHECK(!pthread_key_delete(tls_pair_key));
    return 0;
}
