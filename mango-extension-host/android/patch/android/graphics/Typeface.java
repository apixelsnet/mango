package patch.android.graphics;

import java.awt.Font;
import java.awt.font.TextAttribute;
import java.util.List;
import java.util.Map;

public class Typeface {
    private Font mFont;
    private List<Font> mFallbackFonts;

    private static native android.graphics.Typeface getSystemDefaultTypeface(String familyName);

    public static android.graphics.Typeface create(android.graphics.Typeface family, int style) {
        android.graphics.Typeface from = family == null ? android.graphics.Typeface.DEFAULT : family;
        return from.deriveFont(style & android.graphics.Typeface.BOLD_ITALIC, from.getFont().getSize2D());
    }

    public static android.graphics.Typeface create(String familyName, int style) {
        // The names Android gives its own fonts; Java knows none of them
        android.graphics.Typeface family = familyName == null ? null
            : familyName.startsWith("sans-serif") ? android.graphics.Typeface.SANS_SERIF
            : familyName.equals("serif") ? android.graphics.Typeface.SERIF
            : familyName.contains("monospace") ? android.graphics.Typeface.MONOSPACE
            : getSystemDefaultTypeface(familyName);
        return create(family, style);
    }

    /** Android counts from 400, regular, to 700, bold; Java from 1 to 2. */
    private static android.graphics.Typeface createWeightStyle(android.graphics.Typeface base, int weight, boolean italic) {
        float bold = TextAttribute.WEIGHT_REGULAR + (weight - 400) / 300f * (TextAttribute.WEIGHT_BOLD - TextAttribute.WEIGHT_REGULAR);
        return base.deriveFont(Map.<TextAttribute, Object>of(
            TextAttribute.WEIGHT, Math.max(TextAttribute.WEIGHT_EXTRA_LIGHT, Math.min(TextAttribute.WEIGHT_ULTRABOLD, bold)),
            TextAttribute.POSTURE, italic ? TextAttribute.POSTURE_OBLIQUE : TextAttribute.POSTURE_REGULAR));
    }

    public static android.graphics.Typeface defaultFromStyle(int style) {
        return create(android.graphics.Typeface.DEFAULT, style);
    }

    boolean canDraw(String text) {
        for (int i = 0; i < text.length(); i += Character.charCount(text.codePointAt(i))) {
            int c = text.codePointAt(i);
            boolean found = mFont.canDisplay(c);
            for (Font other : mFallbackFonts) found |= other.canDisplay(c);
            if (!found) return false;
        }
        return true;
    }
}
