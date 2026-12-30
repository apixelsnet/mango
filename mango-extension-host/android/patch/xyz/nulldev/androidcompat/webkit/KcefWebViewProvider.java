package patch.xyz.nulldev.androidcompat.webkit;

import android.os.Handler;
import android.webkit.ValueCallback;
import mango.android.PageScript;
import org.cef.browser.CefBrowser;

/** The browser behind a web view. */
public class KcefWebViewProvider {
    private CefBrowser browser;
    private Handler handler;

    /** The runtime put "return" before a script, so one made of statements never ran, and one without a value never answered. */
    public void evaluateJavaScript(String script, ValueCallback<String> callback) {
        PageScript.run(browser, script.startsWith("javascript:") ? script.substring("javascript:".length()) : script, handler, callback);
    }
}
