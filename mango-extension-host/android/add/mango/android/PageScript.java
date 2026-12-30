package mango.android;

import android.os.Handler;
import android.webkit.ValueCallback;
import java.util.Map;
import java.util.function.BiConsumer;
import kotlinx.serialization.json.Json;
import kotlinx.serialization.json.JsonElement;
import kotlinx.serialization.json.JsonElementKt;
import org.cef.browser.CefBrowser;
import org.cef.browser.CefDevToolsClient;

/**
 * A script run in a web view's page, with a phone's rules: any script runs, statements too, whatever the page's
 * content security policy says, and its last value comes back as JSON. The callback always hears: "null" when the
 * script has no value, failed, or the page went away.
 */
public final class PageScript implements BiConsumer<String, Throwable>, Runnable {
    private final Handler handler;
    private final ValueCallback<String> callback;
    private String answer = "null";

    private PageScript(Handler handler, ValueCallback<String> callback) {
        this.handler = handler;
        this.callback = callback;
    }

    public static void run(CefBrowser browser, String script, Handler handler, ValueCallback<String> callback) {
        PageScript running = new PageScript(handler, callback);
        CefDevToolsClient tools = browser == null ? null : browser.getDevToolsClient();
        if (tools == null) {
            running.accept(null, null);
            return;
        }
        tools.executeDevToolsMethod("Runtime.evaluate", "{\"returnByValue\":true,\"expression\":" + JsonElementKt.JsonPrimitive(script) + "}").whenComplete(running);
    }

    /** The JSON of a script's value, out of what the browser answers. */
    public static String value(String answer) {
        Map<?, ?> all = answer == null ? null : (Map<?, ?>) Json.Default.parseToJsonElement(answer);
        if (all == null || all.containsKey("exceptionDetails") || !(all.get("result") instanceof Map<?, ?> result)) return "null";
        return result.get("value") instanceof JsonElement value ? value.toString() : "null";
    }

    @Override
    public void accept(String result, Throwable error) {
        if (callback == null) return;
        if (error == null) answer = value(result);
        handler.post(this);
    }

    @Override
    public void run() {
        callback.onReceiveValue(answer);
    }
}
