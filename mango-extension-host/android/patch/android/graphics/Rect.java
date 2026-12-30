package patch.android.graphics;

public final class Rect {
    public int left;
    public int top;
    public int right;
    public int bottom;

    public int width() {
        return right - left;
    }

    public int height() {
        return bottom - top;
    }

    public boolean isEmpty() {
        return left >= right || top >= bottom;
    }

    public int centerX() {
        return (left + right) >> 1;
    }

    public int centerY() {
        return (top + bottom) >> 1;
    }

    public float exactCenterX() {
        return (left + right) * 0.5f;
    }

    public float exactCenterY() {
        return (top + bottom) * 0.5f;
    }

    public void setEmpty() {
        left = top = right = bottom = 0;
    }

    public void inset(int dx, int dy) {
        left += dx;
        top += dy;
        right -= dx;
        bottom -= dy;
    }

    public void offset(int dx, int dy) {
        left += dx;
        top += dy;
        right += dx;
        bottom += dy;
    }

    public void offsetTo(int newLeft, int newTop) {
        offset(newLeft - left, newTop - top);
    }

    public boolean contains(int x, int y) {
        return !isEmpty() && x >= left && x < right && y >= top && y < bottom;
    }

    public boolean contains(int l, int t, int r, int b) {
        return !isEmpty() && left <= l && top <= t && right >= r && bottom >= b;
    }

    public boolean contains(android.graphics.Rect r) {
        return contains(r.left, r.top, r.right, r.bottom);
    }

    public boolean intersects(int l, int t, int r, int b) {
        return left < r && l < right && top < b && t < bottom;
    }

    public static boolean intersects(android.graphics.Rect a, android.graphics.Rect b) {
        return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
    }

    public boolean intersect(int l, int t, int r, int b) {
        if (!intersects(l, t, r, b)) return false;
        left = Math.max(left, l);
        top = Math.max(top, t);
        right = Math.min(right, r);
        bottom = Math.min(bottom, b);
        return true;
    }

    public boolean intersect(android.graphics.Rect r) {
        return intersect(r.left, r.top, r.right, r.bottom);
    }

    public void union(int l, int t, int r, int b) {
        if (l >= r || t >= b) return;
        boolean empty = isEmpty();
        left = empty ? l : Math.min(left, l);
        top = empty ? t : Math.min(top, t);
        right = empty ? r : Math.max(right, r);
        bottom = empty ? b : Math.max(bottom, b);
    }

    public void union(android.graphics.Rect r) {
        union(r.left, r.top, r.right, r.bottom);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof android.graphics.Rect r && left == r.left && top == r.top && right == r.right && bottom == r.bottom;
    }

    @Override
    public int hashCode() {
        return 31 * (31 * (31 * left + top) + right) + bottom;
    }

    @Override
    public String toString() {
        return "Rect(" + left + ", " + top + " - " + right + ", " + bottom + ")";
    }
}
