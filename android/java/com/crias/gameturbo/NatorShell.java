package com.crias.gameturbo;

import android.content.Context;
import android.os.Binder;
import android.os.Process;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Set;
import java.util.concurrent.TimeUnit;

/** The Shizuku SDK starts this Binder in its shell process. */
public final class NatorShell extends INatorShell.Stub {
    private static final Set<String> TOOLS = new java.util.HashSet<>(Arrays.asList(
            "cmd", "am", "monkey", "settings", "getprop", "dumpsys", "wm", "cat", "pidof", "logcat", "ps"));
    private final int ownerUid;

    public NatorShell(Context context) throws Exception {
        ownerUid = context.getPackageManager().getApplicationInfo("com.crias.gameturbo", 0).uid;
    }

    @Override public String[] execute(String[] args) {
        if (Binder.getCallingUid() != ownerUid) {
            throw new SecurityException("Solicitante não autorizado.");
        }
        if (args == null || args.length == 0 || args.length > 16 || !TOOLS.contains(args[0])) {
            throw new IllegalArgumentException("Comando inválido.");
        }
        String[] command = Arrays.copyOf(args, args.length);
        command[0] = "/system/bin/" + command[0];
        java.lang.Process child = null;
        try {
            child = new ProcessBuilder(command).redirectErrorStream(true).start();
            final InputStream input = child.getInputStream();
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            Thread reader = new Thread(() -> {
                try (InputStream stream = input) {
                    byte[] buffer = new byte[8192];
                    int count;
                    while ((count = stream.read(buffer)) != -1) {
                        int remaining = 192 * 1024 - output.size();
                        if (remaining > 0) output.write(buffer, 0, Math.min(count, remaining));
                    }
                } catch (java.io.IOException ignored) {
                    // The process was closed or reached the timeout.
                }
            }, "NatorShell-output");
            reader.setDaemon(true);
            reader.start();
            if (!child.waitFor(45, TimeUnit.SECONDS)) {
                return new String[]{"124", "O Android não respondeu a tempo."};
            }
            reader.join(1000);
            return new String[]{Integer.toString(child.exitValue()), output.toString(StandardCharsets.UTF_8.name())};
        } catch (Exception error) {
            return new String[]{"1", error.toString()};
        } finally {
            if (child != null && child.isAlive()) child.destroyForcibly();
        }
    }

    @Override public void destroy() {
        int caller = Binder.getCallingUid();
        if (caller == ownerUid || caller == Process.myUid() || caller == 0 || caller == 2000) {
            System.exit(0);
        }
    }
}
