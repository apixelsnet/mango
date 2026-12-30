package android.text;

import java.lang.reflect.Array;
import java.util.ArrayList;
import java.util.List;

public class SpannableString implements CharSequence, GetChars, Spannable {
    private record Mark(Object what, int start, int end, int flags) {}

    private final String text;
    private final List<Mark> marks = new ArrayList<>();

    public SpannableString(CharSequence source) {
        text = source.toString();
        copy(source, 0, text.length());
    }

    private SpannableString(CharSequence source, int from, int to) {
        text = source.toString().substring(from, to);
        copy(source, from, to);
    }

    public static SpannableString valueOf(CharSequence source) {
        return source instanceof SpannableString s ? s : new SpannableString(source);
    }

    private void copy(CharSequence source, int from, int to) {
        Object[] spans = source instanceof Spanned s ? s.getSpans(from, to, Object.class) : null;
        if (spans == null) return;
        for (Object span : spans) {
            Spanned s = (Spanned) source;
            setSpan(span, Math.max(s.getSpanStart(span), from) - from, Math.min(s.getSpanEnd(span), to) - from, s.getSpanFlags(span));
        }
    }

    @Override
    public void setSpan(Object what, int start, int end, int flags) {
        if (start < 0 || end < start || end > text.length()) throw new IndexOutOfBoundsException("setSpan (" + start + " ... " + end + ") of " + text.length());
        removeSpan(what);
        marks.add(new Mark(what, start, end, flags));
    }

    @Override
    public void removeSpan(Object what) {
        marks.removeIf(m -> m.what == what);
    }

    private Mark find(Object what) {
        for (Mark mark : marks) if (mark.what == what) return mark;
        return null;
    }

    @Override
    public int getSpanStart(Object what) {
        Mark mark = find(what);
        return mark == null ? -1 : mark.start;
    }

    @Override
    public int getSpanEnd(Object what) {
        Mark mark = find(what);
        return mark == null ? -1 : mark.end;
    }

    @Override
    public int getSpanFlags(Object what) {
        Mark mark = find(what);
        return mark == null ? 0 : mark.flags;
    }

    /** Spans that only touch the range count when one of the two is empty. */
    @Override
    @SuppressWarnings("unchecked")
    public <T> T[] getSpans(int start, int end, Class<T> type) {
        Class<?> of = type == null ? Object.class : type;
        List<Object> found = new ArrayList<>();
        for (Mark mark : marks) {
            boolean touches = mark.start <= end && mark.end >= start;
            boolean overlaps = mark.start < end && mark.end > start;
            if (of.isInstance(mark.what) && (overlaps || touches && (start == end || mark.start == mark.end))) found.add(mark.what);
        }
        return found.toArray((T[]) Array.newInstance(of, 0));
    }

    @Override
    public int nextSpanTransition(int start, int limit, Class type) {
        int next = limit;
        for (Mark mark : marks) {
            if (type != null && !type.isInstance(mark.what)) continue;
            if (mark.start > start && mark.start < next) next = mark.start;
            if (mark.end > start && mark.end < next) next = mark.end;
        }
        return next;
    }

    @Override
    public int length() {
        return text.length();
    }

    @Override
    public char charAt(int index) {
        return text.charAt(index);
    }

    @Override
    public CharSequence subSequence(int start, int end) {
        return new SpannableString(this, start, end);
    }

    @Override
    public void getChars(int start, int end, char[] to, int at) {
        text.getChars(start, end, to, at);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof SpannableString s && text.equals(s.text) && marks.equals(s.marks);
    }

    @Override
    public int hashCode() {
        return text.hashCode();
    }

    @Override
    public String toString() {
        return text;
    }
}
