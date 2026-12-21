import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;

// Exercise the reader with a locally compiled library, no game input required.
class AmzSmoke {
    static byte[] fixture(byte[] lib, boolean wrongCrc) throws IOException {
        var index = new ByteArrayOutputStream();
        var out = new DataOutputStream(index);
        var packed = new ByteArrayOutputStream();
        out.writeInt(1);
        var large = new byte[10*1024*1024+9];
        for (int i=0;i<large.length;i++) large[i]=(byte)(i*37+i/17);
        var files = new LinkedHashMap<String,byte[]>();
        files.put("libprobe.so",lib);
        files.put("test.frag",Files.readAllBytes(Path.of("stage/out/rd-lab/src/test.frag")));
        files.put("empty",new byte[0]);
        files.put("large",large);
        files.put("plain",lib);
        files.put("tail",new byte[]{42});
        out.writeInt(files.size());
        for (String name : files.keySet()) {
            byte[] body = files.get(name);
            int offset = packed.size();
            var crc = new CRC32();
            crc.update(body);
            try (var zip = new ZipOutputStream(packed)) {
                var entry = new ZipEntry(name);
                if(name.equals("plain")) {
                    entry.setMethod(ZipEntry.STORED);
                    entry.setSize(body.length);
                    entry.setCrc(crc.getValue());
                }
                zip.putNextEntry(entry);
                zip.write(body);
            }
            out.writeInt(offset);
            out.writeInt(body.length);
            out.writeInt(0);
            out.writeInt((int)crc.getValue() ^ (wrongCrc && name.equals("tail") ? 1 : 0));
            out.writeUTF(name);
            out.writeInt(packed.size() - offset);
            out.writeUTF(name + ".zip");
        }
        var bytes = new ByteArrayOutputStream();
        new DataOutputStream(bytes).writeInt(index.size());
        index.writeTo(bytes);
        packed.writeTo(bytes);
        return bytes.toByteArray();
    }

    static void check(String id, byte[] bytes, String error) throws Exception {
        Path input = Path.of(id + ".amz");
        Path output = Path.of(id + ".so");
        Files.write(input, bytes, StandardOpenOption.CREATE_NEW);
        try {
            AmzCheck.main(new String[]{input.toString(), "libprobe.so", output.toString()});
            if (error != null || Files.mismatch(output, Path.of("arm.so")) != -1)
                throw new AssertionError(id);
        } catch (IOException e) {
            if (error == null || !e.getMessage().equals(error) || Files.exists(output)) throw e;
        }
    }

    public static void main(String[] args) throws Exception {
        byte[] lib = Files.readAllBytes(Path.of("arm.so"));
        byte[] valid = fixture(lib, false);
        check("roundtrip", valid, null);
        check("truncated", Arrays.copyOf(valid, valid.length - 1), "index length");
        check("corrupt", fixture(lib, true), "size or CRC tail");
        System.out.println("PASS AMZ roundtrip, truncation, trailing CRC rejection before output");
    }
}
