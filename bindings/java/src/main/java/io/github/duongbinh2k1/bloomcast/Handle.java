package io.github.duongbinh2k1.bloomcast;

import java.lang.ref.PhantomReference;
import java.lang.ref.Reference;
import java.lang.ref.ReferenceQueue;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * A native id released by {@link #close()} or, failing that, once its owner is garbage collected
 * (a phantom reference watched by a daemon thread; {@code java.lang.ref.Cleaner} needs Java 9).
 */
final class Handle {
    private static final ReferenceQueue<Object> QUEUE = new ReferenceQueue<>();
    private static final Set<Watch> WATCHED = Collections.synchronizedSet(
            Collections.newSetFromMap(new IdentityHashMap<Watch, Boolean>()));

    static {
        Thread reaper = new Thread(Handle::reap, "bloomcast-cleaner");
        reaper.setDaemon(true);
        reaper.start();
    }

    private final long id;
    private final AtomicBoolean closed = new AtomicBoolean();
    private final Watch watch;

    Handle(Object owner, long id) {
        this.id = id;
        this.watch = new Watch(owner, this);
        WATCHED.add(watch);
    }

    /** The id, or {@link IllegalStateException} once closed. */
    long id() {
        if (closed.get()) {
            throw new IllegalStateException("already closed");
        }
        return id;
    }

    /**
     * Keeps {@code owner} reachable up to this call, so it cannot be collected (and its id
     * released) while a native call made with its id runs; {@code Reference.reachabilityFence}
     * needs Java 9.
     */
    static void fence(Object owner) {
        sink = owner;
        sink = null;
    }

    @SuppressWarnings("unused")
    private static volatile Object sink;

    void close() {
        if (closed.compareAndSet(false, true)) {
            WATCHED.remove(watch);
            Native.release(id);
        }
    }

    private static void reap() {
        while (true) {
            try {
                Reference<?> ref = QUEUE.remove();
                ((Watch) ref).handle.close();
            } catch (InterruptedException e) {
                return;
            } catch (RuntimeException | LinkageError e) {
                // Keep reaping the others.
            }
        }
    }

    private static final class Watch extends PhantomReference<Object> {
        final Handle handle;

        Watch(Object owner, Handle handle) {
            super(owner, QUEUE);
            this.handle = handle;
        }
    }
}
