package mango.android;

import app.cash.quickjs.QuickJs;

/** A thread with a deep stack, for one script. */
public final class DeepScript extends Thread {
    /** Only what a script really uses of it takes memory. */
    private static final long STACK = 16L << 20;

    private final QuickJs engine;
    private final String script;
    private Object value;
    private Throwable failure;

    private DeepScript(QuickJs engine, String script) {
        super(null, null, "script", STACK);
        this.engine = engine;
        this.script = script;
        setDaemon(true);
    }

    public static Object run(QuickJs engine, String script) {
        DeepScript thread = new DeepScript(engine, script);
        thread.start();
        boolean interrupted = false;
        while (true) {
            try {
                thread.join();
                break;
            } catch (InterruptedException e) {
                // The engine cannot be taken back before the script is through; whoever asks hears of it then.
                interrupted = true;
            }
        }
        if (interrupted) Thread.currentThread().interrupt();
        if (thread.failure instanceof RuntimeException e) throw e;
        if (thread.failure instanceof Error e) throw e;
        return thread.value;
    }

    @Override
    public void run() {
        try {
            value = engine.evaluate(script);
        } catch (Throwable e) {
            failure = e;
        }
    }
}
