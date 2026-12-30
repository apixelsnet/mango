package patch.xyz.nulldev.androidcompat.webkit;

import mango.android.LoadedFrame;
import org.cef.browser.CefBrowser;
import org.cef.browser.CefFrame;
import org.cef.handler.CefLoadHandler;
import org.cef.network.CefRequest;

/**
 * What a web view tells an extension about a page that loads. As on a phone, that is about the page itself, not about
 * the frames in it, and the page's address is there: the runtime read it later, when the browser had often let go of
 * the frame, and an extension that got null instead stopped there.
 */
class KcefWebViewProvider$LoadHandler {
    native void was$onLoadStart(CefBrowser browser, CefFrame frame, CefRequest.TransitionType type);

    native void was$onLoadEnd(CefBrowser browser, CefFrame frame, int status);

    native void was$onLoadError(CefBrowser browser, CefFrame frame, CefLoadHandler.ErrorCode code, String text, String url);

    public void onLoadStart(CefBrowser browser, CefFrame frame, CefRequest.TransitionType type) {
        if (frame.isMain()) was$onLoadStart(browser, LoadedFrame.of(frame, frame.getURL()), type);
    }

    public void onLoadEnd(CefBrowser browser, CefFrame frame, int status) {
        if (frame.isMain()) was$onLoadEnd(browser, frame, status);
    }

    public void onLoadError(CefBrowser browser, CefFrame frame, CefLoadHandler.ErrorCode code, String text, String url) {
        if (frame.isMain()) was$onLoadError(browser, LoadedFrame.of(frame, url), code, text, url);
    }
}
