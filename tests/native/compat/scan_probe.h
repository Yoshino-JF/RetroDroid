#include <errno.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

static unsigned scan_probe(const char *path) {
    const char text[] = "23 0x1.8p2,word!";
    int a = -1, used = -1;
    double d = -1;
    CHECK(sscanf(text,"%d %la%n",&a,&d,&used)==2 && a==23 && d==6 && used==10);
    FILE *file = fopen(path,"wb");
    CHECK(file && fwrite(text,1,sizeof(text)-1,file)==sizeof(text)-1);
    errno = 0;
    CHECK(fscanf(file,"%d",&a)==EOF && errno==EBADF && ferror(file));
    CHECK(!fclose(file));
    file=fopen(path,"rb");
    CHECK(file && !ftell(file));
    a=used=-1;
    d=-1;
    CHECK(fscanf(file,"%d %la%n",&a,&d,&used)==2);
    CHECK(a==23 && d==6 && used==10 && ftell(file)==10 && !feof(file));
    CHECK(fscanf(file,"%d",&a)==0 && ftell(file)==10 && fgetc(file)==',');
    char word[5]={0};
    CHECK(fscanf(file,"%4s",word)==1 && !strcmp(word,"word"));
    CHECK(fgetc(file)=='!' && !feof(file));
    CHECK(fscanf(file,"%d",&a)==EOF && feof(file) && !ferror(file));
    rewind(file);
    CHECK(fgetc(file)=='2' && ungetc('X',file)=='X');
    CHECK(fscanf(file,"%d",&a)==0 && !ftell(file) && fgetc(file)=='X');
    CHECK(ungetc('7',file)=='7' && fscanf(file,"%d",&a)==1 && a==73 && ftell(file)==2);
    CHECK(fscanf(file,"%*s%n",&used)==0 && used==14 && feof(file));
    rewind(file);
    signed char h[2]={-1,37};
    CHECK(fscanf(file,"%*2c%hhn %*7c,%4[a-z]",h,word)==1 && h[0]==2 && h[1]==37);
    CHECK(!strcmp(word,"word") && ftell(file)==15 && !fclose(file));
    errno=0;
    CHECK(fscanf(file,"%d",&a)==EOF && errno==EBADF);
    file=fopen(path,"wb");
    char pad[255];
    memset(pad,' ',sizeof(pad));
    CHECK(file && fwrite(pad,1,sizeof(pad),file)==sizeof(pad));
    CHECK(fputs("-123+AB\n45",file)>=0 && !fclose(file));
    file=fopen(path,"rb");
    CHECK(file && fscanf(file,"%d%n",&a,&used)==1 && a==-123 && used==259);
    CHECK(fscanf(file,"%x",&a)==1 && a==171 && ftell(file)==262);
    CHECK(fscanf(file,"%d%d",&a,&used)==1 && a==45 && feof(file));
    // Invalid outputs must not alias low memory or partially write across
    // the 512 MiB guest boundary. The error policy belongs to this runtime.
    rewind(file);
    errno=0;
    CHECK(fscanf(file,"%2c",(char *)(uintptr_t)0x1fffffff)==EOF && errno==EFAULT);
    CHECK(ferror(file) && !feof(file) && ftell(file)==0);
    clearerr(file);
    errno=0;
    CHECK(fscanf(file,"%d%2s",&a,(char *)(uintptr_t)0x1ffffffe)==1 && a==-123);
    CHECK(ferror(file) && errno==EFAULT && ftell(file)==259);
    clearerr(file);
    CHECK(fgetc(file)=='+' && !ferror(file));
    errno=0;
    CHECK(sscanf("4","%d",(int *)(uintptr_t)4)==EOF && errno==EFAULT);
    errno=0;
    CHECK(sscanf("1.5","%lf",(double *)(uintptr_t)0x1ffffffc)==EOF && errno==EFAULT);
    errno=0;
    CHECK(sscanf("abc","%n",(int *)(uintptr_t)0xffffffff)==EOF && errno==EFAULT);
    CHECK(!fclose(file) && !unlink(path));
    return 0;
}
