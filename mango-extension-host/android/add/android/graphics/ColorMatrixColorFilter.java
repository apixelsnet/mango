package android.graphics;

import java.awt.image.BufferedImage;

public class ColorMatrixColorFilter extends ColorFilter {
    private final float[] matrix;

    public ColorMatrixColorFilter(ColorMatrix matrix) {
        this(matrix.getArray());
    }

    public ColorMatrixColorFilter(float[] matrix) {
        this.matrix = matrix.clone();
    }

    /** For the canvas: a copy of the picture in its new colors. */
    public BufferedImage filter(BufferedImage image) {
        int width = image.getWidth(), height = image.getHeight();
        BufferedImage filtered = new BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB);
        int[] row = new int[width];
        for (int y = 0; y < height; y++) {
            image.getRGB(0, y, width, 1, row, 0, width);
            for (int x = 0; x < width; x++) {
                int color = row[x];
                float r = color >> 16 & 0xff, g = color >> 8 & 0xff, b = color & 0xff, a = color >>> 24;
                row[x] = part(15, r, g, b, a) << 24 | part(0, r, g, b, a) << 16 | part(5, r, g, b, a) << 8 | part(10, r, g, b, a);
            }
            filtered.setRGB(0, y, width, 1, row, 0, width);
        }
        return filtered;
    }

    private int part(int at, float r, float g, float b, float a) {
        float value = matrix[at] * r + matrix[at + 1] * g + matrix[at + 2] * b + matrix[at + 3] * a + matrix[at + 4];
        return Math.max(0, Math.min(255, Math.round(value)));
    }
}
