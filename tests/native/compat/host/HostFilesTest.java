package local.retrodroid.host;
import java.nio.file.*;
import java.io.*;
import java.util.*;
import java.util.zip.*;
import java.security.MessageDigest;

public final class HostFilesTest {
    private static void rejected(HostFiles.Check run) throws Exception {
        try {run.run(); throw new AssertionError("invalid input accepted");}
        catch(IOException expected){}
    }
    private static void check(boolean ok){if(!ok) throw new AssertionError();}
    public static void main(String[] args) throws Exception {
        byte[] input=new byte[49153],out=new byte[input.length+2];
        new Random(42).nextBytes(input);
        ByteArrayOutputStream buffer=new ByteArrayOutputStream();
        try(ZipOutputStream zip=new ZipOutputStream(buffer)){
            zip.putNextEntry(new ZipEntry("sample"));
            zip.write(input);
            zip.putNextEntry(new ZipEntry("next"));
        }
        try(ZipInputStream zip=new ZipInputStream(new ByteArrayInputStream(buffer.toByteArray()))){
            zip.getNextEntry();
            HostFiles.exact(zip,out,1,input.length,null);
            check(Arrays.equals(input,Arrays.copyOfRange(out,1,out.length-1)));
            check(zip.getNextEntry().getName().equals("next"));
        }
        rejected(()->HostFiles.exact(new ByteArrayInputStream(input),out,0,input.length-1,null));
        rejected(()->HostFiles.exact(new ByteArrayInputStream(input),out,0,input.length+1,null));
        rejected(()->HostFiles.exact(new ByteArrayInputStream(input),out,4,input.length,null));
        ByteArrayInputStream cancelled=new ByteArrayInputStream(input);
        rejected(()->HostFiles.exact(cancelled,out,0,input.length,()->{throw new IOException("stop");}));
        check(cancelled.available()==input.length);

        Path dir=Files.createTempDirectory("rd-save-test");
        Path file=dir.resolve("synthetic.dat");
        int magic=0x44543138;
        HostFiles.replace(file,magic,5,65536,input);
        try(DataInputStream in=new DataInputStream(Files.newInputStream(file))){
            check(in.readInt()==magic && in.readInt()==input.length);
            check(Arrays.equals(input,in.readNBytes(input.length)));
            check(Arrays.equals(in.readAllBytes(),MessageDigest.getInstance("SHA-256").digest(input)));
        }
        rejected(()->HostFiles.replace(file,magic,5,8,input));
        check(Arrays.equals(input,HostFiles.load(file,magic,5,65536)));
        rejected(()->HostFiles.load(file,magic+1,5,65536));
        HostFiles.replace(file,magic,5,65536,new byte[5]);
        byte[] damaged=Files.readAllBytes(file);
        damaged[8]^=1;
        Files.write(file,damaged);
        rejected(()->HostFiles.load(file,magic,5,65536));
        check(Arrays.equals(damaged,Files.readAllBytes(file)));
        Files.delete(file);
        Files.delete(dir);
        System.out.println("PASS exact ZIP slices, cancellation, legacy save layout, failed write and corruption");
    }
}
