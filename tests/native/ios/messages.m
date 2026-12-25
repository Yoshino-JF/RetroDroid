// These are real, non-ARC Objective-C sends, built for the Apple ARM64 target.
// Each entry is a leaf. The second argument is reserved for the implicit SEL.
#include "frame.h"

@interface Responder
- (int)application:(void *)app didFinishLaunchingWithOptions:(void *)options;
- (int)applicationDidBecomeActive:(void *)app;
- (int)applicationWillResignActive:(void *)app;
- (int)drawFrame:(const Frame *)frame;
- (int)identity;
- (double)mix:(double)value with:(double)factor bias:(int)bias;
@end

@interface Delegate : Responder
- (int)drawFrame:(const Frame *)frame;
- (int)identity;
@end

// Declared for the diagnostic send but intentionally absent in both host classes.
@interface Delegate (Optional)
- (int)optionalAction;
@end

int rd_launch(Delegate *obj,void *app,void *options) {
    return [obj application:app didFinishLaunchingWithOptions:options];
}
int rd_resume(Delegate *obj,void *app) {return [obj applicationDidBecomeActive:app];}
int rd_pause(Delegate *obj,void *app) {return [obj applicationWillResignActive:app];}
int rd_display(Delegate *obj,const Frame *f) {return [obj drawFrame:f];}
int rd_identity(Delegate *obj) {return [obj identity];}
double rd_mix(Delegate *obj,double x,double scale,int bias) {
    return [obj mix:x with:scale bias:bias];
}
int rd_optional(Delegate *obj) {return [obj optionalAction];}
