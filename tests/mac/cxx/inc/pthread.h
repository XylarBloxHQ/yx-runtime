#pragma once

#include "_base.h"

FB_BEGIN

#include <time.h>
#include <sched.h>

typedef struct _pt *pthread_t;
typedef unsigned long pthread_key_t;

typedef struct {
    long sig;
    char o[56];
} pthread_mutex_t;

typedef struct {
    long sig;
    char o[8];
} pthread_mutexattr_t;

typedef struct {
    long sig;
    char o[40];
} pthread_cond_t;

typedef struct {
    long sig;
    char o[8];
} pthread_condattr_t;

typedef struct {
    long sig;
    char o[8];
} pthread_once_t;

typedef struct {
    long sig;
    char o[56];
} pthread_attr_t;

typedef struct {
    long sig;
    char o[192];
} pthread_rwlock_t;

typedef struct {
    long sig;
    char o[16];
} pthread_rwlockattr_t;

#define PTHREAD_MUTEX_INITIALIZER {0x32AAABA7, {0}}
#define PTHREAD_COND_INITIALIZER {0x3CB0B1BB, {0}}
#define PTHREAD_ONCE_INIT {0x30B1BCBA, {0}}
#define PTHREAD_MUTEX_RECURSIVE 2

int pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);
int pthread_detach(pthread_t);
pthread_t pthread_self(void);
int pthread_equal(pthread_t, pthread_t);
int pthread_key_create(pthread_key_t *, void (*)(void *));
int pthread_key_delete(pthread_key_t);
void *pthread_getspecific(pthread_key_t);
int pthread_setspecific(pthread_key_t, const void *);
int pthread_once(pthread_once_t *, void (*)(void));
int pthread_mutex_init(pthread_mutex_t *, const pthread_mutexattr_t *);
int pthread_mutex_lock(pthread_mutex_t *);
int pthread_mutex_trylock(pthread_mutex_t *);
int pthread_mutex_unlock(pthread_mutex_t *);
int pthread_mutex_destroy(pthread_mutex_t *);
int pthread_mutexattr_init(pthread_mutexattr_t *);
int pthread_mutexattr_settype(pthread_mutexattr_t *, int);
int pthread_mutexattr_destroy(pthread_mutexattr_t *);
int pthread_cond_signal(pthread_cond_t *);
int pthread_cond_broadcast(pthread_cond_t *);
int pthread_cond_wait(pthread_cond_t *, pthread_mutex_t *);
int pthread_cond_timedwait(pthread_cond_t *, pthread_mutex_t *, const struct timespec *);
int pthread_cond_destroy(pthread_cond_t *);

FB_END
