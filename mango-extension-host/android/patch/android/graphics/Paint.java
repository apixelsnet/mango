package patch.android.graphics;

import android.graphics.Rect;
import java.awt.RenderingHints;
import java.awt.font.FontRenderContext;
import java.awt.font.LineMetrics;
import java.awt.font.TextAttribute;
import java.awt.font.TextLayout;
import java.awt.font.TransformAttribute;
import java.awt.geom.AffineTransform;
import java.awt.geom.Rectangle2D;
import java.util.HashMap;
import java.util.Map;

public class Paint {
    private int mFlags;
    private android.graphics.Typeface mTypeface;
    private android.graphics.Paint.Join strokeJoin;
    private android.graphics.Paint.Align textAlign;
    private float strokeMiter;
    private float letterSpacing;
    private float textSkewX;
    /** 0 until it is set, which stands for 1. */
    private float textScaleX;

    public native void setFlags(int flags);

    private native void was$setClassVariablesFrom(android.graphics.Paint from);

    public native void was$reset();

    private void setClassVariablesFrom(android.graphics.Paint paint) {
        was$setClassVariablesFrom(paint);
        Paint from = (Paint) (Object) paint;
        strokeJoin = from.strokeJoin;
        textAlign = from.textAlign;
        strokeMiter = from.strokeMiter;
        letterSpacing = from.letterSpacing;
        textSkewX = from.textSkewX;
        textScaleX = from.textScaleX;
    }

    public void reset() {
        strokeJoin = null;
        textAlign = null;
        strokeMiter = letterSpacing = textSkewX = textScaleX = 0;
        was$reset();
    }

    private void flag(int flag, boolean on) {
        setFlags(on ? mFlags | flag : mFlags & ~flag);
    }

    public void setFilterBitmap(boolean filter) {
        flag(android.graphics.Paint.FILTER_BITMAP_FLAG, filter);
    }

    public void setDither(boolean dither) {
        flag(android.graphics.Paint.DITHER_FLAG, dither);
    }

    public void setUnderlineText(boolean underline) {
        flag(android.graphics.Paint.UNDERLINE_TEXT_FLAG, underline);
    }

    public void setStrikeThruText(boolean strike) {
        flag(android.graphics.Paint.STRIKE_THRU_TEXT_FLAG, strike);
    }

    public void setLinearText(boolean linear) {
        flag(android.graphics.Paint.LINEAR_TEXT_FLAG, linear);
    }

    public void setSubpixelText(boolean subpixel) {
        flag(android.graphics.Paint.SUBPIXEL_TEXT_FLAG, subpixel);
    }

    public android.graphics.Paint.Join getStrokeJoin() {
        return strokeJoin == null ? android.graphics.Paint.Join.MITER : strokeJoin;
    }

    public void setStrokeJoin(android.graphics.Paint.Join join) {
        strokeJoin = join;
    }

    public float getStrokeMiter() {
        return strokeMiter == 0 ? 4 : strokeMiter;
    }

    public void setStrokeMiter(float miter) {
        strokeMiter = miter;
    }

    public android.graphics.Paint.Align getTextAlign() {
        return textAlign == null ? android.graphics.Paint.Align.LEFT : textAlign;
    }

    public void setTextAlign(android.graphics.Paint.Align align) {
        textAlign = align;
    }

    // The font carries the style of the typeface, the size of the paint, and what stretches and spaces its letters

    public android.graphics.Typeface setTypeface(android.graphics.Typeface typeface) {
        mTypeface = (typeface == null ? android.graphics.Typeface.DEFAULT : typeface).deriveFont(mTypeface.getFont().getSize2D());
        setFlags(mFlags);
        if (letterSpacing != 0 || textSkewX != 0 || textScaleX != 0) shape();
        return typeface;
    }

    private void shape() {
        Map<TextAttribute, Object> shape = new HashMap<>();
        shape.put(TextAttribute.TRACKING, letterSpacing);
        shape.put(TextAttribute.TRANSFORM, new TransformAttribute(new AffineTransform(getTextScaleX(), 0, textSkewX, 1, 0, 0)));
        mTypeface = mTypeface.deriveFont(shape);
    }

    public float getTextScaleX() {
        return textScaleX == 0 ? 1 : textScaleX;
    }

    public void setTextScaleX(float scale) {
        textScaleX = scale;
        shape();
    }

    public float getTextSkewX() {
        return textSkewX;
    }

    public void setTextSkewX(float skew) {
        textSkewX = skew;
        shape();
    }

    public float getLetterSpacing() {
        return letterSpacing;
    }

    public void setLetterSpacing(float spacing) {
        letterSpacing = spacing;
        shape();
    }

    public boolean hasGlyph(String text) {
        return !text.isEmpty() && ((Typeface) (Object) mTypeface).canDraw(text);
    }

    // ---------- measuring, the way the lines of a text are ----------

    private static FontRenderContext measuring() {
        return new FontRenderContext(null, RenderingHints.VALUE_TEXT_ANTIALIAS_DEFAULT, RenderingHints.VALUE_FRACTIONALMETRICS_DEFAULT);
    }

    public float measureText(String text) {
        return text.isEmpty() ? 0 : new TextLayout(mTypeface.createWithFallback(text).getIterator(), measuring()).getAdvance();
    }

    public float measureText(String text, int start, int end) {
        return measureText(text.substring(start, end));
    }

    public float measureText(CharSequence text, int start, int end) {
        return measureText(text.subSequence(start, end).toString());
    }

    public float measureText(char[] text, int index, int count) {
        return measureText(new String(text, index, count));
    }

    public void getTextBounds(String text, int start, int end, Rect bounds) {
        if (start == end) {
            bounds.set(0, 0, 0, 0);
            return;
        }
        Rectangle2D ink = new TextLayout(mTypeface.createWithFallback(text.substring(start, end)).getIterator(), measuring()).getBounds();
        bounds.set((int) Math.floor(ink.getMinX()), (int) Math.floor(ink.getMinY()), (int) Math.ceil(ink.getMaxX()), (int) Math.ceil(ink.getMaxY()));
    }

    public void getTextBounds(char[] text, int index, int count, Rect bounds) {
        getTextBounds(new String(text, index, count), 0, count, bounds);
    }

    /** Up from the baseline is below zero on Android. */
    public float getFontMetrics(android.graphics.Paint.FontMetrics metrics) {
        LineMetrics line = mTypeface.getFont().getLineMetrics("x", measuring());
        if (metrics != null) {
            metrics.top = metrics.ascent = -line.getAscent();
            metrics.bottom = metrics.descent = line.getDescent();
            metrics.leading = line.getLeading();
        }
        return line.getHeight();
    }

    public int getFontMetricsInt(android.graphics.Paint.FontMetricsInt metrics) {
        LineMetrics line = mTypeface.getFont().getLineMetrics("x", measuring());
        int ascent = -Math.round(line.getAscent()), descent = Math.round(line.getDescent()), leading = Math.round(line.getLeading());
        if (metrics != null) {
            metrics.top = metrics.ascent = ascent;
            metrics.bottom = metrics.descent = descent;
            metrics.leading = leading;
        }
        return descent - ascent + leading;
    }

    public float ascent() {
        return -mTypeface.getFont().getLineMetrics("x", measuring()).getAscent();
    }

    public float descent() {
        return mTypeface.getFont().getLineMetrics("x", measuring()).getDescent();
    }
}
