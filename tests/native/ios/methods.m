// Self-contained leaf methods for the binary half of the local dispatch test.
// Lifecycle and rendering are host services, supplied separately in application.c.
__attribute__((objc_root_class))
@interface Responder
- (int)identity;
- (double)mix:(double)value with:(double)factor bias:(int)bias;
@end
@interface Delegate : Responder
- (int)identity;
@end

@implementation Responder
- (int)identity {return 1;}
- (double)mix:(double)value with:(double)factor bias:(int)bias {
    return value*factor+bias;
}
@end

@implementation Delegate
- (int)identity {return 2;}
@end
