// A test-only ARM library, deliberately larger in memory than on disk.
extern unsigned strlen(const char *);
extern void glClear(unsigned);
extern void glFlush(void);
// Raw two-word operands avoid generating host floating-point helper calls
// in the test harness. The ARM base ABI passes doubles in the same registers.
typedef unsigned long long Bits;
extern Bits __aeabi_i2d(int);
extern Bits __aeabi_dadd(Bits, Bits);
extern Bits __aeabi_dmul(Bits, Bits);
extern int __aeabi_d2iz(Bits);
extern int __fixdfsi(Bits);
extern long long __aeabi_d2lz(Bits);
__attribute__((visibility("default"))) int numeric_probe(int seed){
    Bits a=__aeabi_i2d(seed);
    Bits b=__aeabi_dadd(a,0x3fe0000000000000ULL);
    Bits c=__aeabi_dmul(b,0x4000000000000000ULL);
    if(__aeabi_d2iz(b)!=-16 || __aeabi_d2iz(c)!=-33)return 0;
    static const Bits cases[]={
        0x4278bcfe5861208bULL,0x41dfffffffffffffULL,0x41e0000000000000ULL,
        0x41efffffffffffffULL,0x41f0000000000000ULL,0x7ff0000000000000ULL,
        0x7ff8000000000000ULL,0x3fee000000000000ULL,0x400f000000000000ULL
    };
    for(unsigned i=0;i<sizeof cases/sizeof *cases;i++){
        Bits v=cases[i],negative=v|(1ULL<<63);
        if(__aeabi_d2iz(v)!=__fixdfsi(v)||__aeabi_d2iz(negative)!=__fixdfsi(negative))return 0;
    }
    if(__aeabi_d2lz(0xc1f0000000080000ULL)!=-4294967296LL)return 0;
    return 1;
}
extern void *fopen(const char *,const char *);
extern unsigned fread(void *,unsigned,unsigned,void *);
extern unsigned fwrite(const void *,unsigned,unsigned,void *);
extern int fclose(void *);
#ifdef OVERSIZE
static volatile unsigned char pad[0xf10000];
#else
static volatile unsigned char pad[0x710000];
#endif
#ifdef MISSING
extern unsigned absent_import(void);
#endif
__attribute__((visibility("default"))) unsigned compat_probe(unsigned seed){
#ifdef MISSING
    return absent_import();
#else
    pad[sizeof(pad)-1]=(unsigned char)seed;
    char buf[4]={0};
    void* f=fopen("/sdcard/vendor/title/data/file","rb");
    if(!f||fread(buf,1,3,f)!=3||fclose(f))return 0;
    f=fopen("/data/data/org.synthetic.one/slot","wb");
    if(!f||fwrite(buf,1,3,f)!=3||fclose(f))return 0;
    glClear(0x4000);
    glFlush();
    return pad[sizeof(pad)-1]+strlen(buf)+buf[1];
#endif
}
