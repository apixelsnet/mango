package android.graphics;

import java.awt.geom.AffineTransform;
import java.awt.geom.NoninvertibleTransformException;

/** Without perspective, which a page has no use for. */
public class Matrix {
    private final AffineTransform transform = new AffineTransform();

    public Matrix() {}

    public Matrix(Matrix from) {
        set(from);
    }

    /** For the canvas. */
    public AffineTransform transform() {
        return new AffineTransform(transform);
    }

    public void set(Matrix from) {
        if (from == null) transform.setToIdentity();
        else transform.setTransform(from.transform);
    }

    public void reset() {
        transform.setToIdentity();
    }

    public boolean isIdentity() {
        return transform.isIdentity();
    }

    private void set(AffineTransform to) {
        transform.setTransform(to);
    }

    /** Happens after what is there. */
    private boolean post(AffineTransform next) {
        transform.preConcatenate(next);
        return true;
    }

    /** Happens before what is there. */
    private boolean pre(AffineTransform first) {
        transform.concatenate(first);
        return true;
    }

    private static AffineTransform scale(float sx, float sy, float px, float py) {
        return new AffineTransform(sx, 0, 0, sy, px - sx * px, py - sy * py);
    }

    public void setTranslate(float dx, float dy) {
        set(AffineTransform.getTranslateInstance(dx, dy));
    }

    public void setScale(float sx, float sy) {
        set(scale(sx, sy, 0, 0));
    }

    public void setScale(float sx, float sy, float px, float py) {
        set(scale(sx, sy, px, py));
    }

    public void setRotate(float degrees) {
        set(AffineTransform.getRotateInstance(Math.toRadians(degrees)));
    }

    public void setRotate(float degrees, float px, float py) {
        set(AffineTransform.getRotateInstance(Math.toRadians(degrees), px, py));
    }

    public boolean postTranslate(float dx, float dy) {
        return post(AffineTransform.getTranslateInstance(dx, dy));
    }

    public boolean postScale(float sx, float sy) {
        return post(scale(sx, sy, 0, 0));
    }

    public boolean postScale(float sx, float sy, float px, float py) {
        return post(scale(sx, sy, px, py));
    }

    public boolean postRotate(float degrees) {
        return post(AffineTransform.getRotateInstance(Math.toRadians(degrees)));
    }

    public boolean postRotate(float degrees, float px, float py) {
        return post(AffineTransform.getRotateInstance(Math.toRadians(degrees), px, py));
    }

    public boolean postConcat(Matrix other) {
        return post(other.transform);
    }

    public boolean preTranslate(float dx, float dy) {
        return pre(AffineTransform.getTranslateInstance(dx, dy));
    }

    public boolean preScale(float sx, float sy) {
        return pre(scale(sx, sy, 0, 0));
    }

    public boolean preScale(float sx, float sy, float px, float py) {
        return pre(scale(sx, sy, px, py));
    }

    public boolean preRotate(float degrees) {
        return pre(AffineTransform.getRotateInstance(Math.toRadians(degrees)));
    }

    public boolean preRotate(float degrees, float px, float py) {
        return pre(AffineTransform.getRotateInstance(Math.toRadians(degrees), px, py));
    }

    public boolean preConcat(Matrix other) {
        return pre(other.transform);
    }

    public boolean invert(Matrix to) {
        try {
            if (to != null) to.set(transform.createInverse());
            return transform.getDeterminant() != 0;
        } catch (NoninvertibleTransformException e) {
            return false;
        }
    }

    public void mapPoints(float[] points) {
        transform.transform(points, 0, points, 0, points.length / 2);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Matrix m && transform.equals(m.transform);
    }

    @Override
    public int hashCode() {
        return transform.hashCode();
    }
}
