package local.retrodroid.host;

import java.io.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Arrays;
import java.util.zip.ZipInputStream;

/** Host-selected files only. The adapter owns the slot lock and the game-specific limits. */
public final class HostFiles {
    private HostFiles() {}
    public interface Check { void run() throws IOException; }

    public static void exact(InputStream in,byte[] out,int offset,int length,Check check) throws IOException {
        if(offset<0 || length<0 || offset>out.length-length) throw new IOException("invalid resource range");
        // Avoid repeatedly copying a large destination array through checked JNI.
        byte[] block=in instanceof ZipInputStream ? new byte[16384] : null;
        while(length>0){
            if(check!=null) check.run();
            int n=block==null ? in.read(out,offset,length) : in.read(block,0,Math.min(length,block.length));
            if(n<=0) throw new EOFException("文件不完整或版本不匹配");
            if(block!=null) System.arraycopy(block,0,out,offset,n);
            offset+=n;
            length-=n;
        }
        if(in.read()!=-1) throw new IOException("文件长度与测试版本不同");
    }

    private static byte[] digest(byte[] data){
        try {return MessageDigest.getInstance("SHA-256").digest(data);}
        catch(NoSuchAlgorithmException e){throw new IllegalStateException(e);}
    }

    public static byte[] load(Path file,int magic,int min,int max) throws IOException {
        if(!Files.isRegularFile(file,LinkOption.NOFOLLOW_LINKS)) throw new IOException("invalid save path");
        try(DataInputStream in=new DataInputStream(Files.newInputStream(file,LinkOption.NOFOLLOW_LINKS))){
            if(in.readInt()!=magic) throw new IOException("wrong save format");
            int length=in.readInt();
            if(length<0 || length<min || length>max) throw new IOException("wrong save size");
            byte[] data=new byte[length], hash=new byte[32];
            in.readFully(data);
            in.readFully(hash);
            if(in.read()!=-1 || !Arrays.equals(digest(data),hash)) throw new IOException("damaged save");
            return data;
        }
    }

    public static void replace(Path file,int magic,int min,int max,byte[] data) throws IOException {
        if(data.length<min || data.length>max) throw new IOException("invalid snapshot length");
        Path tmp=Files.createTempFile(file.toAbsolutePath().getParent(),"rd-save-",".tmp");
        try {
            try(FileOutputStream stream=new FileOutputStream(tmp.toFile());
                DataOutputStream out=new DataOutputStream(stream)){
                out.writeInt(magic);
                out.writeInt(data.length);
                out.write(data);
                out.write(digest(data));
                out.flush();
                stream.getFD().sync();
            }
            Files.move(tmp,file,StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING);
        } finally {Files.deleteIfExists(tmp);}
    }
}
