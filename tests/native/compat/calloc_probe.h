// Reject impossible sizes without reading or writing a failed allocation.
static unsigned calloc_probe(void) {
    unsigned char *p=malloc(21);
    CHECK(p);
    for(unsigned i=0;i<21;++i)p[i]=0xab;
    free(p);
    p=calloc(3,7);
    CHECK(p);
    for(unsigned i=0;i<21;++i)CHECK(p[i]==0);
    free(p);

    const size_t requests[][2]={{0x40000001u,4},{0x80000000u,2},{0x70000000u,1}};
    for(unsigned i=0;i<sizeof(requests)/sizeof(requests[0]);++i){
        errno=0;
        p=calloc(requests[i][0],requests[i][1]);
        const int status=errno;
        if(p){
            free(p);
            return __LINE__;
        }
        CHECK(status==ENOMEM);
    }
    return 0;
}
