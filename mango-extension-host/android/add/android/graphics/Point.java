package android.graphics;

public class Point {
    public int x;
    public int y;

    public Point() {}

    public Point(int x, int y) {
        set(x, y);
    }

    public Point(Point from) {
        set(from.x, from.y);
    }

    public void set(int x, int y) {
        this.x = x;
        this.y = y;
    }

    public final void offset(int dx, int dy) {
        set(x + dx, y + dy);
    }

    public final void negate() {
        set(-x, -y);
    }

    public final boolean equals(int x, int y) {
        return this.x == x && this.y == y;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Point p && equals(p.x, p.y);
    }

    @Override
    public int hashCode() {
        return 31 * x + y;
    }

    @Override
    public String toString() {
        return "Point(" + x + ", " + y + ")";
    }
}
