package android.text.util;

import android.text.Spannable;

/** A setting's text is shown as it is: nothing in it can be pressed. */
public class Linkify {
    public static final int WEB_URLS = 1;
    public static final int EMAIL_ADDRESSES = 2;
    public static final int PHONE_NUMBERS = 4;
    public static final int MAP_ADDRESSES = 8;
    public static final int ALL = 15;

    public static final boolean addLinks(Spannable text, int mask) {
        return false;
    }
}
