package android.os;

import java.util.Arrays;
import java.util.Locale;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Languages in the order someone prefers them; here, those the host was started with. */
public final class LocaleList implements Parcelable {
    private static final LocaleList EMPTY = new LocaleList();
    private static LocaleList chosen;

    private final Locale[] locales;

    public LocaleList(Locale... locales) {
        this.locales = Stream.of(locales).distinct().toArray(Locale[]::new);
    }

    public static LocaleList getEmptyLocaleList() {
        return EMPTY;
    }

    public static LocaleList forLanguageTags(String tags) {
        return tags == null || tags.isEmpty() ? EMPTY : new LocaleList(Stream.of(tags.split(",")).map(Locale::forLanguageTag).toArray(Locale[]::new));
    }

    /** The JVM's own language comes first, also after a source has changed it. */
    public static synchronized LocaleList getDefault() {
        Locale first = Locale.getDefault();
        if (chosen == null || !first.equals(chosen.get(0))) chosen = new LocaleList(first);
        return chosen;
    }

    public static LocaleList getAdjustedDefault() {
        return getDefault();
    }

    public static synchronized void setDefault(LocaleList locales) {
        if (locales.isEmpty()) throw new IllegalArgumentException("locales is empty");
        Locale.setDefault(locales.get(0));
        chosen = locales;
    }

    public Locale get(int index) {
        return index >= 0 && index < locales.length ? locales[index] : null;
    }

    public boolean isEmpty() {
        return locales.length == 0;
    }

    public int size() {
        return locales.length;
    }

    public int indexOf(Locale locale) {
        return Arrays.asList(locales).indexOf(locale);
    }

    public String toLanguageTags() {
        return Stream.of(locales).map(Locale::toLanguageTag).collect(Collectors.joining(","));
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof LocaleList list && Arrays.equals(locales, list.locales);
    }

    @Override
    public int hashCode() {
        return Arrays.hashCode(locales);
    }

    @Override
    public String toString() {
        return Arrays.toString(locales);
    }

    @Override
    public int describeContents() {
        return 0;
    }

    @Override
    public void writeToParcel(Parcel to, int flags) {
        to.writeString(toLanguageTags());
    }
}
