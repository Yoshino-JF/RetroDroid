// Metadata-only input. No Apple SDK and no third party program.
@interface LabPanel
- (int)width;
@end
extern int UIApplicationMain(int, char **, void *, void *);
extern void glViewport(int, int, int, int);
extern double CFAbsoluteTimeGetCurrent(void);

int main(int argc,char **argv) {
    LabPanel *panel=(LabPanel *)argv[0];
    if(CFAbsoluteTimeGetCurrent()>0) glViewport(0,0,[panel width],240);
    return UIApplicationMain(argc,argv,0,0);
}
