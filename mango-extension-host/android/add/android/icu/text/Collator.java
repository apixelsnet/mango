package android.icu.text;

import java.util.Comparator;
import java.util.Locale;

/** Android's names for the library the runtime carries as com.ibm.icu; so are the others in this folder. */
public abstract class Collator implements Comparator<Object>, Cloneable {
    public static final int PRIMARY = 0;
    public static final int SECONDARY = 1;
    public static final int TERTIARY = 2;
    public static final int QUATERNARY = 3;
    public static final int IDENTICAL = 15;
    public static final int NO_DECOMPOSITION = 16;
    public static final int CANONICAL_DECOMPOSITION = 17;

    public static final Collator getInstance() {
        return new RuleBasedCollator(com.ibm.icu.text.Collator.getInstance());
    }

    public static final Collator getInstance(Locale locale) {
        return new RuleBasedCollator(com.ibm.icu.text.Collator.getInstance(locale));
    }

    public abstract int compare(String a, String b);

    @Override
    public int compare(Object a, Object b) {
        return compare(a.toString(), b.toString());
    }

    public boolean equals(String a, String b) {
        return compare(a, b) == 0;
    }

    public abstract void setStrength(int strength);

    public abstract int getStrength();

    public abstract void setDecomposition(int decomposition);

    public abstract int getDecomposition();

    public abstract Collator freeze();

    public abstract boolean isFrozen();
}
