#include <limits.h>

// Refreshing the same private stream tests successful seek after a failure.
static unsigned seek_probe(const char *path) {
    FILE *stream=fopen(path,"w+b");
    CHECK(stream && fwrite("abc",1,3,stream)==3);
    for (int op=0;op<3;++op) {
        CHECK(!fseek(stream,0,SEEK_SET));
        CHECK(fgetc(stream)=='a' && ungetc('Q',stream)=='Q' && ftell(stream)==0);
        fpos_t original;
        CHECK(!fgetpos(stream,&original));
        errno=0;
        int rc;
        if(op==0) {
            rc=fseek(stream,-1,SEEK_SET);
        } else if(op==1) {
            rc=fseek(stream,0,42);
        } else {
            // ARM32 Bionic fpos_t is a signed offset word.
            fpos_t invalid=-1;
            rc=fsetpos(stream,&invalid);
        }
        CHECK(rc==-1 && errno==EINVAL);
        CHECK(ftell(stream)==0 && !ferror(stream) && !feof(stream));
        CHECK(fgetc(stream)=='Q' && fgetc(stream)=='b');
        CHECK(!fsetpos(stream,&original) && ftell(stream)==0 && fgetc(stream)=='a');
    }
    CHECK(!fseek(stream,0,SEEK_END) && fgetc(stream)==EOF && feof(stream));
    CHECK(fseek(stream,-1,SEEK_SET)==-1 && errno==EINVAL && feof(stream) && ftell(stream)==3);
    CHECK(!fseek(stream,0,SEEK_SET) && !feof(stream));

    CHECK(!fseek(stream,LONG_MAX,SEEK_SET) && fgetc(stream)==EOF && feof(stream));
    errno=0;
    CHECK(fseek(stream,1,SEEK_CUR)==-1 && errno==EOVERFLOW);
    CHECK(ftell(stream)==LONG_MAX && feof(stream) && !ferror(stream));
    CHECK(!fseek(stream,-1,SEEK_CUR) && ftell(stream)==LONG_MAX-1 && !feof(stream));
    errno=0;
    CHECK(fseek(stream,LONG_MAX,SEEK_END)==-1 && errno==EOVERFLOW);
    CHECK(ftell(stream)==LONG_MAX-1 && !fclose(stream));

    int fd=open(path,O_RDONLY);
    CHECK(fd>=0 && lseek(fd,LONG_MAX,SEEK_SET)==LONG_MAX);
    errno=0;
    CHECK(lseek(fd,1,SEEK_CUR)==-1 && errno==EOVERFLOW);
    CHECK(lseek(fd,0,SEEK_CUR)==LONG_MAX);
    CHECK(!close(fd) && !unlink(path));
    return 0;
}
