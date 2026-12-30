package android.graphics;

/** Four rows, for red, green, blue and alpha, of five numbers: how much of each goes in, and what is added. */
public class ColorMatrix {
    private final float[] values = new float[20];

    public ColorMatrix() {
        reset();
    }

    public ColorMatrix(float[] from) {
        set(from);
    }

    public ColorMatrix(ColorMatrix from) {
        set(from.values);
    }

    public final float[] getArray() {
        return values;
    }

    public void reset() {
        setScale(1, 1, 1, 1);
    }

    public void set(ColorMatrix from) {
        set(from.values);
    }

    public void set(float[] from) {
        System.arraycopy(from, 0, values, 0, values.length);
    }

    public void setScale(float red, float green, float blue, float alpha) {
        java.util.Arrays.fill(values, 0);
        values[0] = red;
        values[6] = green;
        values[12] = blue;
        values[18] = alpha;
    }

    public void setSaturation(float saturation) {
        reset();
        float r = 0.213f * (1 - saturation), g = 0.715f * (1 - saturation), b = 0.072f * (1 - saturation);
        for (int row = 0; row < 3; row++) {
            values[row * 5] = r;
            values[row * 5 + 1] = g;
            values[row * 5 + 2] = b;
            values[row * 6] += saturation;
        }
    }

    public void setConcat(ColorMatrix after, ColorMatrix before) {
        float[] both = new float[20];
        for (int row = 0; row < 4; row++) {
            for (int column = 0; column < 5; column++) {
                float sum = column == 4 ? after.values[row * 5 + 4] : 0;
                for (int i = 0; i < 4; i++) sum += after.values[row * 5 + i] * before.values[i * 5 + column];
                both[row * 5 + column] = sum;
            }
        }
        set(both);
    }

    public void preConcat(ColorMatrix before) {
        setConcat(this, before);
    }

    public void postConcat(ColorMatrix after) {
        setConcat(after, this);
    }
}
