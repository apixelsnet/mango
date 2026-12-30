package patch.android.graphics;

import java.awt.image.BufferedImage;
import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.IntBuffer;

public final class Bitmap {
    private BufferedImage image;

    public static android.graphics.Bitmap createBitmap(int[] colors, int offset, int stride, int width, int height, android.graphics.Bitmap.Config config) {
        android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(width, height, config);
        bitmap.setPixels(colors, offset, stride, 0, 0, width, height);
        return bitmap;
    }

    public static android.graphics.Bitmap createBitmap(int[] colors, int width, int height, android.graphics.Bitmap.Config config) {
        return createBitmap(colors, 0, width, width, height, config);
    }

    /** Four bytes a pixel, red first, as ARGB_8888 lies in Android's memory. */
    public void copyPixelsFromBuffer(Buffer from) {
        int width = image.getWidth(), height = image.getHeight();
        if (from.remaining() < (long) width * height * (from instanceof IntBuffer ? 1 : 4)) throw new RuntimeException("Buffer not large enough for pixels");
        IntBuffer pixels = from instanceof IntBuffer ints ? ints : ((ByteBuffer) from).order(ByteOrder.LITTLE_ENDIAN).asIntBuffer();
        int[] row = new int[width];
        for (int y = 0; y < height; y++) {
            pixels.get(row);
            for (int x = 0; x < width; x++) row[x] = row[x] & 0xff00ff00 | (row[x] & 0xff) << 16 | row[x] >> 16 & 0xff;
            image.setRGB(0, y, width, 1, row, 0, width);
        }
        if (from instanceof ByteBuffer) from.position(from.position() + width * height * 4);
    }
}
