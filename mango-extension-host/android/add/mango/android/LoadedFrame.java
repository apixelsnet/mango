package mango.android;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import org.cef.browser.CefFrame;

/** A frame of the browser that still knows its address after the browser has let go of it. */
public final class LoadedFrame implements InvocationHandler {
    private final CefFrame frame;
    private final String url;

    private LoadedFrame(CefFrame frame, String url) {
        this.frame = frame;
        this.url = url == null ? "" : url;
    }

    public static CefFrame of(CefFrame frame, String url) {
        return (CefFrame) Proxy.newProxyInstance(CefFrame.class.getClassLoader(), new Class<?>[] {CefFrame.class}, new LoadedFrame(frame, url));
    }

    @Override
    public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        if (method.getName().equals("getURL")) return url;
        try {
            return method.invoke(frame, args);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }
}
