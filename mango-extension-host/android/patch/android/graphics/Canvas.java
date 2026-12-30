package patch.android.graphics;

import android.graphics.Bitmap;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import java.awt.BasicStroke;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.Shape;
import java.awt.font.TextLayout;
import java.awt.geom.AffineTransform;
import java.awt.geom.Ellipse2D;
import java.awt.geom.Line2D;
import java.awt.geom.Rectangle2D;
import java.awt.geom.RoundRectangle2D;
import java.awt.image.BufferedImage;
import java.util.ArrayList;
import java.util.List;

public final class Canvas {
    private BufferedImage canvasImage;
    private Graphics2D canvas;
    private List<Shape> clips;

    public native int getSaveCount();

    public native int was$save();

    public native void was$restoreToCount(int saveCount);

    public native void was$drawBitmap(Bitmap bitmap, Rect from, Rect to, Paint paint);

    public native void was$drawBitmap(Bitmap bitmap, float left, float top, Paint paint);

    private native void was$applyPaint(Paint paint);

    private static native int paintToStrokeCap(Paint paint);

    public int getWidth() {
        return canvasImage.getWidth();
    }

    public int getHeight() {
        return canvasImage.getHeight();
    }

    // ---------- where it draws ----------

    /** Android turns by degrees, Java by radians. */
    public void rotate(float degrees) {
        canvas.rotate(Math.toRadians(degrees));
    }

    public final void rotate(float degrees, float px, float py) {
        canvas.rotate(Math.toRadians(degrees), px, py);
    }

    public int save() {
        if (clips == null) clips = new ArrayList<>();
        clips.add(canvas.getClip());
        return was$save();
    }

    public void restoreToCount(int saveCount) {
        was$restoreToCount(saveCount);
        canvas.setClip(clips.get(saveCount - 1));
        clips.subList(saveCount - 1, clips.size()).clear();
    }

    private boolean clip(Shape to) {
        canvas.clip(to);
        return !canvas.getClip().getBounds2D().isEmpty();
    }

    public boolean clipRect(float left, float top, float right, float bottom) {
        return clip(new Rectangle2D.Float(left, top, right - left, bottom - top));
    }

    public boolean clipRect(int left, int top, int right, int bottom) {
        return clip(new Rectangle2D.Float(left, top, right - left, bottom - top));
    }

    public boolean clipRect(Rect to) {
        return clipRect(to.left, to.top, to.right, to.bottom);
    }

    public boolean clipRect(RectF to) {
        return clipRect(to.left, to.top, to.right, to.bottom);
    }

    public boolean clipPath(Path to) {
        return clip(to.shape());
    }

    // ---------- pictures ----------

    public void drawBitmap(Bitmap bitmap, Rect from, Rect to, Paint paint) {
        BufferedImage image = bitmap.getImage();
        boolean inside = from != null && from.left >= 0 && from.top >= 0 && from.right <= image.getWidth() && from.bottom <= image.getHeight();
        if (inside && plain(paint)) {
            if (from.right > from.left && from.bottom > from.top && to.right > to.left && to.bottom > to.top) was$drawBitmap(bitmap, from, to, paint);
        } else {
            drawBitmap(bitmap, from, new RectF(to.left, to.top, to.right, to.bottom), paint);
        }
    }

    public void drawBitmap(Bitmap bitmap, Rect from, RectF to, Paint paint) {
        BufferedImage image = bitmap.getImage();
        Rect part = from == null ? new Rect(0, 0, image.getWidth(), image.getHeight()) : from;
        double scaleX = (double) (to.right - to.left) / (part.right - part.left), scaleY = (double) (to.bottom - to.top) / (part.bottom - part.top);
        // What the part asks for beyond the picture's edge is left out, and the rest stays in its place
        int left = Math.max(0, part.left), top = Math.max(0, part.top);
        int right = Math.min(image.getWidth(), part.right), bottom = Math.min(image.getHeight(), part.bottom);
        if (left >= right || top >= bottom) return;
        draw(image.getSubimage(left, top, right - left, bottom - top),
            new AffineTransform(scaleX, 0, 0, scaleY, to.left + (left - part.left) * scaleX, to.top + (top - part.top) * scaleY), paint);
    }

    public void drawBitmap(Bitmap bitmap, Matrix matrix, Paint paint) {
        draw(bitmap.getImage(), matrix.transform(), paint);
    }

    public void drawBitmap(Bitmap bitmap, float left, float top, Paint paint) {
        if (plain(paint)) was$drawBitmap(bitmap, left, top, paint);
        else draw(bitmap.getImage(), AffineTransform.getTranslateInstance(left, top), paint);
    }

    private static boolean plain(Paint paint) {
        return paint == null || !(paint.getColorFilter() instanceof ColorMatrixColorFilter) && (paint.getFlags() & Paint.FILTER_BITMAP_FLAG) == 0;
    }

    private void draw(BufferedImage image, AffineTransform to, Paint paint) {
        boolean smooth = paint != null && (paint.getFlags() & Paint.FILTER_BITMAP_FLAG) != 0;
        canvas.setRenderingHint(RenderingHints.KEY_INTERPOLATION, smooth ? RenderingHints.VALUE_INTERPOLATION_BILINEAR : RenderingHints.VALUE_INTERPOLATION_NEAREST_NEIGHBOR);
        boolean colored = paint != null && paint.getColorFilter() instanceof ColorMatrixColorFilter;
        canvas.drawImage(colored ? ((ColorMatrixColorFilter) paint.getColorFilter()).filter(image) : image, to, null);
        canvas.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_NEAREST_NEIGHBOR);
    }

    // ---------- shapes ----------

    private void applyPaint(Paint paint) {
        was$applyPaint(paint);
        Paint.Join asked = paint.getStrokeJoin();
        int join = asked == Paint.Join.ROUND ? BasicStroke.JOIN_ROUND : asked == Paint.Join.BEVEL ? BasicStroke.JOIN_BEVEL : BasicStroke.JOIN_MITER;
        canvas.setStroke(new BasicStroke(paint.getStrokeWidth(), paintToStrokeCap(paint), join, Math.max(1, paint.getStrokeMiter())));
    }

    private void draw(Shape shape, Paint paint) {
        applyPaint(paint);
        if (paint.getStyle() != Paint.Style.STROKE) canvas.fill(shape);
        if (paint.getStyle() != Paint.Style.FILL) canvas.draw(shape);
    }

    public void drawLine(float fromX, float fromY, float toX, float toY, Paint paint) {
        applyPaint(paint);
        canvas.draw(new Line2D.Float(fromX, fromY, toX, toY));
    }

    public void drawRect(float left, float top, float right, float bottom, Paint paint) {
        draw(new Rectangle2D.Float(left, top, right - left, bottom - top), paint);
    }

    public void drawRect(Rect rect, Paint paint) {
        drawRect(rect.left, rect.top, rect.right, rect.bottom, paint);
    }

    public void drawRect(RectF rect, Paint paint) {
        drawRect(rect.left, rect.top, rect.right, rect.bottom, paint);
    }

    public void drawRoundRect(float left, float top, float right, float bottom, float rx, float ry, Paint paint) {
        draw(new RoundRectangle2D.Float(left, top, right - left, bottom - top, rx * 2, ry * 2), paint);
    }

    public void drawRoundRect(RectF rect, float rx, float ry, Paint paint) {
        drawRoundRect(rect.left, rect.top, rect.right, rect.bottom, rx, ry, paint);
    }

    public void drawCircle(float x, float y, float radius, Paint paint) {
        draw(new Ellipse2D.Float(x - radius, y - radius, radius * 2, radius * 2), paint);
    }

    public void drawPath(Path path, Paint paint) {
        draw(path.shape(), paint);
    }

    /** The outline comes from the same laid out line as the filled letters, so both fall in the same place in any script. */
    public void drawText(String text, float x, float y, Paint paint) {
        if (text.isEmpty()) return;
        applyPaint(paint);
        canvas.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
        TextLayout line = new TextLayout(paint.getTypeface().createWithFallback(text).getIterator(), canvas.getFontRenderContext());
        Paint.Align align = paint.getTextAlign();
        float from = align == Paint.Align.CENTER ? x - line.getAdvance() / 2 : align == Paint.Align.RIGHT ? x - line.getAdvance() : x;
        if (paint.getStyle() != Paint.Style.STROKE) line.draw(canvas, from, y);
        if (paint.getStyle() != Paint.Style.FILL) canvas.draw(line.getOutline(AffineTransform.getTranslateInstance(from, y)));
    }
}
