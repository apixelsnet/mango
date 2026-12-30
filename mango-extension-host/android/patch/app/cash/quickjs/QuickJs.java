package patch.app.cash.quickjs;

import mango.android.DeepScript;
import org.graalvm.polyglot.Context;

/** The engine for the scripts a source runs itself. */
public class QuickJs {
    private Context context;

    native Object was$evaluate(String script);

    /** The host's threads have small stacks, to spare memory, and some sites' scripts need a deep one. */
    public Object evaluate(String script) {
        if (Thread.currentThread() instanceof DeepScript) return was$evaluate(script);
        try {
            // The engine is with the thread that made it, and a second one may use it only after that has let go.
            context.leave();
        } catch (IllegalStateException elsewhere) {
            return was$evaluate(script);
        }
        try {
            return DeepScript.run((app.cash.quickjs.QuickJs) (Object) this, script);
        } finally {
            context.enter();
        }
    }
}
