package android.graphics;

import java.awt.Shape;
import java.awt.geom.Ellipse2D;
import java.awt.geom.Path2D;
import java.awt.geom.Point2D;
import java.awt.geom.Rectangle2D;
import java.awt.geom.RoundRectangle2D;

public class Path {
    public enum Direction { CW, CCW }

    private final Path2D.Float path = new Path2D.Float(Path2D.WIND_NON_ZERO);

    public Path() {}

    public Path(Path from) {
        if (from != null) path.append(from.path, false);
    }

    /** For the canvas. */
    public Shape shape() {
        return path;
    }

    public void reset() {
        path.reset();
    }

    public void rewind() {
        path.reset();
    }

    public boolean isEmpty() {
        return path.getCurrentPoint() == null;
    }

    public void moveTo(float x, float y) {
        path.moveTo(x, y);
    }

    public void lineTo(float x, float y) {
        start();
        path.lineTo(x, y);
    }

    public void quadTo(float x1, float y1, float x2, float y2) {
        start();
        path.quadTo(x1, y1, x2, y2);
    }

    public void cubicTo(float x1, float y1, float x2, float y2, float x3, float y3) {
        start();
        path.curveTo(x1, y1, x2, y2, x3, y3);
    }

    public void rMoveTo(float dx, float dy) {
        Point2D at = start();
        moveTo((float) at.getX() + dx, (float) at.getY() + dy);
    }

    public void rLineTo(float dx, float dy) {
        Point2D at = start();
        lineTo((float) at.getX() + dx, (float) at.getY() + dy);
    }

    /** A path with nothing in it goes from 0,0 on Android; Java refuses. */
    private Point2D start() {
        if (path.getCurrentPoint() == null) path.moveTo(0, 0);
        return path.getCurrentPoint();
    }

    public void close() {
        if (path.getCurrentPoint() != null) path.closePath();
    }

    public void addRect(float left, float top, float right, float bottom, Direction direction) {
        path.append(new Rectangle2D.Float(left, top, right - left, bottom - top), false);
    }

    public void addRect(RectF rect, Direction direction) {
        addRect(rect.left, rect.top, rect.right, rect.bottom, direction);
    }

    public void addRoundRect(RectF rect, float rx, float ry, Direction direction) {
        path.append(new RoundRectangle2D.Float(rect.left, rect.top, rect.width(), rect.height(), rx * 2, ry * 2), false);
    }

    public void addCircle(float x, float y, float radius, Direction direction) {
        path.append(new Ellipse2D.Float(x - radius, y - radius, radius * 2, radius * 2), false);
    }

    public void addPath(Path other) {
        path.append(other.path, false);
    }

    public void transform(Matrix matrix) {
        path.transform(matrix.transform());
    }
}
