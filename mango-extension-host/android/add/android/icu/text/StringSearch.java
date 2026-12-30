package android.icu.text;

import java.text.CharacterIterator;

public final class StringSearch extends SearchIterator {
    private final com.ibm.icu.text.StringSearch icu;

    public StringSearch(String pattern, CharacterIterator target, RuleBasedCollator collator) {
        icu = new com.ibm.icu.text.StringSearch(pattern, target, collator.icu);
    }

    public StringSearch(String pattern, String target) {
        icu = new com.ibm.icu.text.StringSearch(pattern, target);
    }

    @Override
    com.ibm.icu.text.SearchIterator icu() {
        return icu;
    }

    public void setPattern(String pattern) {
        icu.setPattern(pattern);
    }

    public String getPattern() {
        return icu.getPattern();
    }
}
