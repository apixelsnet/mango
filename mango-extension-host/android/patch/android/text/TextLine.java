package patch.android.text;

import android.graphics.Canvas;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.style.CharacterStyle;

public class TextLine {
    private TextPaint mPaint;
    private CharSequence mText;
    private int mStart;
    private int mLen;
    private Spanned mSpanned;

    native void was$draw(Canvas canvas, float x, int top, int y, int bottom);

    /** A line whose text has spans is drawn piece by piece, each with the paint its spans make of the line's. */
    void draw(Canvas canvas, float x, int top, int y, int bottom) {
        int end = mStart + mLen;
        CharacterStyle[] styles = mSpanned == null ? null : mSpanned.getSpans(mStart, end, CharacterStyle.class);
        if (styles == null || styles.length == 0) {
            was$draw(canvas, x, top, y, bottom);
            return;
        }
        for (int from = mStart; from < end; ) {
            int to = mSpanned.nextSpanTransition(from, end, CharacterStyle.class);
            TextPaint paint = new TextPaint(mPaint);
            for (CharacterStyle style : mSpanned.getSpans(from, to, CharacterStyle.class)) style.updateDrawState(paint);
            canvas.drawText(mText, from, to, x, y, paint);
            x += paint.measureText(mText, from, to);
            from = to;
        }
    }
}
