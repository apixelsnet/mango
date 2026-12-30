package android.icu.text;

import java.text.CharacterIterator;

public abstract class SearchIterator {
    public static final int DONE = -1;

    abstract com.ibm.icu.text.SearchIterator icu();

    public void setTarget(CharacterIterator text) {
        icu().setTarget(text);
    }

    public void setIndex(int position) {
        icu().setIndex(position);
    }

    public int getIndex() {
        return icu().getIndex();
    }

    public void setOverlapping(boolean allowed) {
        icu().setOverlapping(allowed);
    }

    public boolean isOverlapping() {
        return icu().isOverlapping();
    }

    public final int first() {
        return icu().first();
    }

    public final int last() {
        return icu().last();
    }

    public int next() {
        return icu().next();
    }

    public int previous() {
        return icu().previous();
    }

    public int getMatchStart() {
        return icu().getMatchStart();
    }

    public int getMatchLength() {
        return icu().getMatchLength();
    }

    public String getMatchedText() {
        return icu().getMatchedText();
    }

    public void reset() {
        icu().reset();
    }
}
