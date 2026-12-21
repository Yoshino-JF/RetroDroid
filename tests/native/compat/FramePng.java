import java.awt.image.BufferedImage;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import javax.imageio.ImageIO;

// Preserve the exact GPU readback. glReadPixels starts with the bottom row.
class FramePng {
    public static void main(String[] args) throws IOException {
        final int width=args.length==4?Integer.parseInt(args[2]):320;
        final int height=args.length==4?Integer.parseInt(args[3]):180;
        if(width<=0||height<=0||width>4096||height>4096)throw new IOException("invalid dimensions");
        byte[] data=Files.readAllBytes(Path.of(args[0]));
        if(data.length!=4*width*height)throw new IOException("unexpected frame size");
        var image=new BufferedImage(width,height,BufferedImage.TYPE_INT_ARGB);
        for(int y=0;y<height;y++)for(int x=0;x<width;x++){
            int p=(y*width+x)*4;
            image.setRGB(x,height-1-y,((data[p+3]&255)<<24)|((data[p]&255)<<16)|
                ((data[p+1]&255)<<8)|(data[p+2]&255));
        }
        if(!ImageIO.write(image,"png",Path.of(args[1]).toFile()))throw new IOException("PNG writer");
    }
}
