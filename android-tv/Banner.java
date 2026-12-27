import java.awt.*;
import java.awt.image.BufferedImage;
import java.io.File;
import javax.imageio.ImageIO;

// Android TV launchers display the banner instead of a separate app name.
class Banner {
    public static void main(String[] args) throws Exception {
        BufferedImage img = new BufferedImage(320, 180, BufferedImage.TYPE_INT_RGB);
        Graphics2D g = img.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        g.setPaint(new GradientPaint(0, 0, new Color(0x173a65), 255, 180, new Color(0x0b1422)));
        g.fillRect(0, 0, 320, 180);
        g.drawImage(ImageIO.read(new File(args[0])), 28, 49, 82, 82, null);
        g.setColor(Color.WHITE);
        Font title = new Font("SansSerif", Font.BOLD, 35);
        if (title.canDisplayUpTo("课程导航") != -1) {
            title = new Font("SansSerif", Font.BOLD, 27);
            g.setFont(title);
            g.drawString("Course", 130, 80);
            g.drawString("Navigator", 130, 112);
        } else {
            g.setFont(title);
            g.drawString("课程导航", 131, 93);
            g.setFont(new Font("SansSerif", Font.PLAIN, 16));
            g.setColor(new Color(0x9fd6ec));
            g.drawString("Course Navigator", 133, 119);
        }
        g.dispose();
        ImageIO.write(img, "png", new File(args[1]));
    }
}
