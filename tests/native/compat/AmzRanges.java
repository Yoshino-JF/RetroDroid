import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;

// Independent JDK reference for the --amz report. No extraction or guest execution.
class AmzRanges {
    static String sample(RandomAccessFile file, AmzCheck.Item item) throws IOException {
        long size=item.size();
        long[] at={0,4096,131068,Math.max(0,size-4096),size/2,0,size};
        byte[][] samples=new byte[at.length][4096];
        file.seek(item.offset());
        try(var zip=new ZipInputStream(new AmzCheck.Slice(file,item.packed()))){
            var entry=zip.getNextEntry();
            if(entry==null || !entry.getName().equals(item.path())) throw new IOException("name");
            var buf=new byte[65536];
            long pos=0;
            for(int n;(n=zip.read(buf))!=-1;){
                for(int i=0;i<at.length;i++){
                    long start=Math.max(pos,at[i]), end=Math.min(pos+n,at[i]+4096);
                    if(end>start) System.arraycopy(buf,(int)(start-pos),samples[i],(int)(start-at[i]),(int)(end-start));
                }
                pos+=n;
            }
            if(pos!=size || entry.getCrc()!=item.crc() || zip.getNextEntry()!=null) throw new IOException("member");
        }
        var crc=new CRC32();
        for(int i=0;i<at.length;i++) crc.update(samples[i],0,(int)Math.min(4096,Math.max(0,size-at[i])));
        return "%08x".formatted(crc.getValue());
    }
    public static void main(String[] args) throws Exception {
        try(var f=new RandomAccessFile(args[0],"r")){
            var items=new HashMap<String,AmzCheck.Item>();
            long base=4L+f.readInt();
            f.readInt();
            for(int i=f.readInt();i>0;i--){
                long off=base+Integer.toUnsignedLong(f.readInt()), size=Integer.toUnsignedLong(f.readInt());
                f.readInt();
                long crc=Integer.toUnsignedLong(f.readInt());
                String name=f.readUTF();
                items.put(name,new AmzCheck.Item(off,size,crc,name,f.readInt()));
                f.readUTF();
            }
            int count=0;
            for(String line:Files.readAllLines(Path.of(args[1]))){
                if(!line.startsWith("AMZ ")) continue;
                int end=line.indexOf(" size=");
                var item=items.get(line.substring(4,end));
                if(item==null || !line.startsWith(" size="+item.size()+" ranges="+sample(f,item)+" ",end))
                    throw new IOException("sample mismatch "+line);
                count++;
            }
            if(count==0) throw new IOException("no samples");
            System.out.println("PASS JDK independent ZIP reads matched Rust, entries="+count+" ranges="+(count*7));
        }
    }
}
