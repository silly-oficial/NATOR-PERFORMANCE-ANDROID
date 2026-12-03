package com.crias.gameturbo;

import android.app.NativeActivity;
import android.content.ComponentName;
import android.content.ServiceConnection;
import android.content.pm.PackageManager;
import android.os.IBinder;
import rikka.shizuku.Shizuku;

public final class NatorActivity extends NativeActivity {
    private static final int REQUEST = 901;
    private volatile INatorShell shell;
    private volatile boolean connecting;
    private volatile boolean denied;
    private volatile String error = "";
    private final Shizuku.UserServiceArgs args = new Shizuku.UserServiceArgs(
            new ComponentName("com.crias.gameturbo", NatorShell.class.getName()))
            .processNameSuffix("nator_shell").daemon(false).version(3);
    private final ServiceConnection connection = new ServiceConnection() {
        @Override public void onServiceConnected(ComponentName name, IBinder binder) {
            shell = INatorShell.Stub.asInterface(binder);
            connecting = false;
        }
        @Override public void onServiceDisconnected(ComponentName name) {
            shell = null;
            connecting = false;
        }
    };
    private final Shizuku.OnRequestPermissionResultListener permission = (id, result) -> {
        if (id != REQUEST || !connecting) return;
        if (result == PackageManager.PERMISSION_GRANTED) {
            bind();
        } else {
            denied = true;
            connecting = false;
        }
    };
    private final Shizuku.OnBinderDeadListener died = () -> {
        shell = null;
        connecting = false;
    };

    @Override protected void onCreate(android.os.Bundle state) {
        Shizuku.addRequestPermissionResultListener(permission);
        Shizuku.addBinderDeadListener(died);
        super.onCreate(state);
    }

    private void failed(Exception failure) {
        connecting = false;
        error = failure.getMessage() == null ? failure.toString() : failure.getMessage();
    }

    private void bind() {
        try {
            Shizuku.bindUserService(args, connection);
            new android.os.Handler(getMainLooper()).postDelayed(() -> {
                if (connecting && shell == null) {
                    connecting = false;
                    error = "O serviço Shizuku não respondeu. Tente conectar novamente.";
                }
            }, 12000);
        } catch (RuntimeException failure) {
            failed(failure);
        }
    }

    public void connectShizuku() {
        runOnUiThread(() -> {
            if (connecting || shizukuState() == 3) return;
            denied = false;
            error = "";
            if (!Shizuku.pingBinder()) return;
            connecting = true;
            try {
                if (Shizuku.getVersion() < 13) {
                    failed(new IllegalStateException("Atualize o Shizuku para a versão 13 ou superior."));
                    return;
                }
                if (Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) bind();
                else Shizuku.requestPermission(REQUEST);
            } catch (RuntimeException failure) {
                failed(failure);
            }
        });
    }

    public void reconnectShizuku() {
        runOnUiThread(() -> {
            if (connecting || shizukuState() == 3 || !Shizuku.pingBinder()) return;
            try {
                if (Shizuku.getVersion() >= 13
                        && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) {
                    error = "";
                    connecting = true;
                    bind();
                }
            } catch (RuntimeException failure) {
                failed(failure);
            }
        });
    }

    public int screenDensityDpi() {
        return getResources().getDisplayMetrics().densityDpi;
    }

    public int shizukuState() {
        if (!Shizuku.pingBinder()) return 0;
        INatorShell service = shell;
        try {
            if (service != null && service.asBinder().pingBinder()
                    && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED) return 3;
        } catch (RuntimeException failure) {
            return 0;
        }
        if (connecting) return 2;
        if (denied) return 4;
        if (!error.isEmpty()) return 5;
        return 1;
    }

    public String shizukuError() {
        return error;
    }

    public String[] runShizuku(String[] args) {
        INatorShell service = shell;
        if (service == null || shizukuState() != 3) {
            return new String[]{"1", "Conexão Shizuku encerrada."};
        }
        try {
            return service.execute(args);
        } catch (Exception failure) {
            return new String[]{"1", failure.toString()};
        }
    }

    public Object[] gameInfo(String packageName) {
        try {
            PackageManager manager = getPackageManager();
            android.content.pm.ApplicationInfo app = manager.getApplicationInfo(packageName, 0);
            android.graphics.drawable.Drawable icon = manager.getApplicationIcon(app);
            android.graphics.Bitmap bitmap = android.graphics.Bitmap.createBitmap(96, 96,
                    android.graphics.Bitmap.Config.ARGB_8888);
            try {
                icon.setBounds(0, 0, 96, 96);
                icon.draw(new android.graphics.Canvas(bitmap));
                java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
                bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, bytes);
                return new Object[]{manager.getApplicationLabel(app).toString(), bytes.toByteArray()};
            } finally {
                bitmap.recycle();
            }
        } catch (PackageManager.NameNotFoundException | RuntimeException unavailable) {
            return null;
        }
    }

    public int maximumRefreshCentihz() {
        android.view.Display display = getWindowManager().getDefaultDisplay();
        android.view.Display.Mode active = display.getMode();
        float max = 0;
        for (android.view.Display.Mode mode : display.getSupportedModes()) {
            if (mode.getPhysicalWidth() == active.getPhysicalWidth()
                    && mode.getPhysicalHeight() == active.getPhysicalHeight()) {
                max = Math.max(max, mode.getRefreshRate());
            }
        }
        return Math.round(max * 100);
    }

    public String[] deviceVitals() {
        android.content.Intent battery = registerReceiver(null,
                new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED));
        String temperature = "";
        String charge = "";
        if (battery != null && battery.getBooleanExtra(android.os.BatteryManager.EXTRA_PRESENT, false)) {
            int raw = battery.getIntExtra(android.os.BatteryManager.EXTRA_TEMPERATURE, Integer.MIN_VALUE);
            if (raw != Integer.MIN_VALUE) temperature = String.format(java.util.Locale.ROOT, "%.1f °C", raw / 10.0);
            int level = battery.getIntExtra(android.os.BatteryManager.EXTRA_LEVEL, -1);
            int scale = battery.getIntExtra(android.os.BatteryManager.EXTRA_SCALE, -1);
            if (level >= 0 && scale > 0) charge = Math.round(100f * level / scale) + "%";
        }
        android.view.Display display = getWindowManager().getDefaultDisplay();
        float hz = display.getRefreshRate();
        String refresh = hz > 0 ? Math.round(hz) + " Hz" : "";
        return new String[]{temperature, charge, refresh, android.os.Build.VERSION.RELEASE};
    }

    @Override protected void onDestroy() {
        Shizuku.removeRequestPermissionResultListener(permission);
        Shizuku.removeBinderDeadListener(died);
        if (shell != null && Shizuku.pingBinder()) {
            try {
                Shizuku.unbindUserService(args, connection, true);
            } catch (RuntimeException ignored) {
                // The server can stop during activity destruction.
            }
        }
        super.onDestroy();
    }
}
