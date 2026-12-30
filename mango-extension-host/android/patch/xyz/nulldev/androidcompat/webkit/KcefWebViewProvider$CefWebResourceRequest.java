package patch.xyz.nulldev.androidcompat.webkit;

import org.cef.browser.CefFrame;
import org.cef.network.CefRequest;

/** A request of a web view, as an extension sees it. */
class KcefWebViewProvider$CefWebResourceRequest {
    private CefRequest request;
    private CefFrame frame;

    /** Only the page's own document is one for the main frame, as on a phone: not the scripts and pictures it loads. */
    public boolean isForMainFrame() {
        return frame != null && frame.isMain() && request != null && request.getResourceType() == CefRequest.ResourceType.RT_MAIN_FRAME;
    }
}
