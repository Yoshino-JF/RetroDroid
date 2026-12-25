#pragma once
#include "frame.h"

typedef struct {
    const int *isa;
    U32 phase, launches, resumes, pauses, frames;
} Delegate;
enum { COLD, READY, ACTIVE, SUSPENDED };
enum { CREATE, RESUME, PAUSE };

#include "selectors.h"
int rd_transition(Delegate *, int);
