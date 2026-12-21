import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;

// Read-only check for the legacy Gameloft AMZ variant with a big-endian
// index and a sequence of independently stored ZIP files. Never run the ELF.
class AmzCheck {
    record Item(long offset,long size,long crc,String path,int packed){}
    static void require(boolean ok,String reason)throws IOException{
        if(!ok)throw new IOException(reason);
    }
    static class Slice extends InputStream {
        final RandomAccessFile file;
        long left;
        Slice(RandomAccessFile f,long size){file=f;left=size;}
        public int read()throws IOException{
            if(left==0)return -1;
            --left;return file.readUnsignedByte();
        }
        public int read(byte[] b,int off,int len)throws IOException{
            if(len==0)return 0;
            if(left==0)return -1;
            int amount=(int)Math.min(left,len);
            file.readFully(b,off,amount);left-=amount;return amount;
        }
    }
    public static void main(String[] args)throws Exception{
        if(args.length!=3||!args[1].matches("lib[A-Za-z0-9_.+-]+\\.so"))
            throw new IllegalArgumentException("archive, library basename, new output file required");
        Path file=Path.of(args[0]);
        try(var f=new RandomAccessFile(file.toFile(),"r")){
            long start=4L+f.readInt();
            int variant=f.readInt(),count=f.readInt();
            require(start>=12&&start<=Math.min(16L<<20,f.length())&&count>0&&count<=65536,"index header");
            var entries=new ArrayList<Item>();
            var names=new HashSet<String>();
            long end=0,total=0;
            for(int i=0;i<count;i++){
                long offset=Integer.toUnsignedLong(f.readInt());
                long size=Integer.toUnsignedLong(f.readInt());
                int reserved=f.readInt();
                long crc=Integer.toUnsignedLong(f.readInt());
                String name=f.readUTF();
                int packed=f.readInt();
                String zip=f.readUTF();
                require(offset==end&&reserved==0&&packed>0&&name.length()>0&&names.add(name)
                    &&zip.equals(name+".zip")&&!name.matches(".*[\\p{Cntrl}].*"),"unrecognized index entry "+i);
                require((total+=size)<=(4L<<30)&&f.getFilePointer()<=start,"resource limit");
                end+=packed;entries.add(new Item(offset,size,crc,name,packed));
            }
            require(f.getFilePointer()==start&&start+end==f.length(),"index length");
            byte[] buffer=new byte[65536];
            ByteArrayOutputStream library=null;
            for(var item:entries){
                f.seek(start+item.offset);
                boolean selected=item.path.equals(args[1]);
                if(selected){
                    require(item.size<=64L<<20,"library too large");
                    library=new ByteArrayOutputStream((int)item.size);
                }
                try(var zip=new ZipInputStream(new Slice(f,item.packed))){
                    var z=zip.getNextEntry();
                    require(z!=null&&!z.isDirectory()&&z.getName().equals(item.path),"member name "+item.path);
                    long n=0;
                    CRC32 crc=new CRC32();
                    for(int r;(r=zip.read(buffer))!=-1;){
                        require((n+=r)<=item.size,"too much data");
                        crc.update(buffer,0,r);
                        if(selected)library.write(buffer,0,r);
                    }
                    require(n==item.size&&crc.getValue()==z.getCrc()&&crc.getValue()==item.crc,"size or CRC "+item.path);
                    require(zip.getNextEntry()==null,"multiple members");
                    System.out.printf("%s\t%d\t%08x%n",item.path,n,item.crc);
                }
            }
            require(library!=null,"no matching library");
            Files.write(Path.of(args[2]),library.toByteArray(),StandardOpenOption.CREATE_NEW);
            System.out.printf("PASS variant=%d entries=%d uncompressed=%d index=%d%n",variant,count,total,start);
        }
    }
}
