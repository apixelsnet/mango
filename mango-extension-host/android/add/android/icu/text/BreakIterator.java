package android.icu.text;

import java.text.CharacterIterator;
import java.util.Locale;

public abstract class BreakIterator {
    public static final int DONE = -1;
    public static final int WORD_NONE = 0;
    public static final int WORD_NONE_LIMIT = 100;
    public static final int WORD_NUMBER = 100;
    public static final int WORD_NUMBER_LIMIT = 200;
    public static final int WORD_LETTER = 200;
    public static final int WORD_LETTER_LIMIT = 300;
    public static final int WORD_KANA = 300;
    public static final int WORD_KANA_LIMIT = 400;
    public static final int WORD_IDEO = 400;
    public static final int WORD_IDEO_LIMIT = 500;

    private static BreakIterator of(com.ibm.icu.text.BreakIterator icu) {
        return new BreakIterator() {
            @Override
            com.ibm.icu.text.BreakIterator icu() {
                return icu;
            }
        };
    }

    abstract com.ibm.icu.text.BreakIterator icu();

    public static BreakIterator getCharacterInstance() {
        return of(com.ibm.icu.text.BreakIterator.getCharacterInstance());
    }

    public static BreakIterator getCharacterInstance(Locale locale) {
        return of(com.ibm.icu.text.BreakIterator.getCharacterInstance(locale));
    }

    public static BreakIterator getWordInstance() {
        return of(com.ibm.icu.text.BreakIterator.getWordInstance());
    }

    public static BreakIterator getWordInstance(Locale locale) {
        return of(com.ibm.icu.text.BreakIterator.getWordInstance(locale));
    }

    public void setText(String text) {
        icu().setText(text);
    }

    public void setText(CharacterIterator text) {
        icu().setText(text);
    }

    public CharacterIterator getText() {
        return icu().getText();
    }

    public int first() {
        return icu().first();
    }

    public int last() {
        return icu().last();
    }

    public int next() {
        return icu().next();
    }

    public int next(int count) {
        return icu().next(count);
    }

    public int previous() {
        return icu().previous();
    }

    public int current() {
        return icu().current();
    }

    public int following(int offset) {
        return icu().following(offset);
    }

    public int getRuleStatus() {
        return icu().getRuleStatus();
    }
}
