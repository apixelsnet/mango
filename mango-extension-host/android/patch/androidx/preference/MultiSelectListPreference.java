package patch.androidx.preference;

import android.content.SharedPreferences;
import java.util.Set;

public abstract class MultiSelectListPreference extends androidx.preference.Preference {
    private CharSequence[] entryValues;
    /** What a source chose before the setting was tied to where it is kept. */
    private transient Set<String> chosen;

    public MultiSelectListPreference() {
        super(null);
    }

    public void setValues(Set<String> values) {
        chosen = values;
        SharedPreferences kept = getSharedPreferences();
        if (kept != null && getKey() != null) kept.edit().putStringSet(getKey(), values).apply();
    }

    @SuppressWarnings("unchecked")
    public Set<String> getValues() {
        SharedPreferences kept = getSharedPreferences();
        Set<String> otherwise = chosen != null ? chosen : getDefaultValue() instanceof Set<?> set ? (Set<String>) set : Set.of();
        return kept == null || getKey() == null ? otherwise : kept.getStringSet(getKey(), otherwise);
    }

    public int findIndexOfValue(String value) {
        for (int i = 0; entryValues != null && i < entryValues.length; i++) if (entryValues[i].toString().equals(value)) return i;
        return -1;
    }
}
