// The host owns this object for one Activity. No Objective-C object pointers
// are passed to Android. The synthetic application argument is a session token.
#include "application.h"

int imp_Responder_launch(Delegate *self, U32 cmd, void *app, void *options) {
    if (cmd!=SEL_rd_launch || app!=self || options) return -10;
    if (self->phase!=COLD) return 0;
    self->phase=READY;
    self->launches++;
    return 1;
}

int imp_Responder_resume(Delegate *self, U32 cmd, void *app) {
    if (cmd!=SEL_rd_resume || app!=self || self->phase==COLD) return -11;
    if (self->phase==ACTIVE) return 0;
    self->phase=ACTIVE;
    self->resumes++;
    return 1;
}

int imp_Responder_pause(Delegate *self, U32 cmd, void *app) {
    if (cmd!=SEL_rd_pause || app!=self || self->phase==COLD) return -12;
    if (self->phase!=ACTIVE) return 0;
    self->phase=SUSPENDED;
    self->pauses++;
    return 1;
}

int imp_Responder_display(Delegate *self, U32 cmd, const Frame *frame) {
    (void)self; (void)cmd; (void)frame;
    return -13; // Base responder does not draw.
}

// identity and mix:with:bias: are the actual iOS-compiled methods from methods.m.
__attribute__((noinline))
int imp_Delegate_display(Delegate *self,U32 cmd,const Frame *frame) {
    if (cmd!=SEL_rd_display || self->phase!=ACTIVE) return -16;
    int result=rd_frame(frame);
    if (result>0) self->frames++;
    return result;
}

// Direct NDK baseline for the test APK. Production draw always calls rd_display.
int rd_direct_control(Delegate *self,const Frame *frame) {
    return imp_Delegate_display(self,SEL_rd_display,frame);
}

int rd_transition(Delegate *self,int event) {
    if (!self) return -17;
    if (event==CREATE && !self->isa) {
        // Exercise all three iOS method bodies on device too, once per Activity.
        // Assign the class at run time to avoid relocated data templates.
        Delegate probe={0};
        probe.isa=rd_slots_Responder;
        if (rd_identity(&probe)!=1) return -20;
        probe.isa=rd_slots_Delegate;
        if (rd_identity(&probe)!=2) return -20;
        if (rd_mix(&probe,2.5,3.25,-3)!=5.125) return -21;
        self->isa=rd_slots_Delegate;
    }
    if (self->isa!=rd_slots_Delegate) return -18;
    switch (event) {
        case CREATE: return rd_launch(self,self,0);
        case RESUME: return rd_resume(self,self);
        case PAUSE: return rd_pause(self,self);
        default: return -19;
    }
}
