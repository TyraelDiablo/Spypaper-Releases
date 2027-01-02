package io.github.tyraeldiablo.spypaper;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

/** Termux'taki komutların sonucu ve bildirimdeki Durdur düğmesi. Uygulama kapalıyken de çalışır. */
public final class Done extends BroadcastReceiver {
    private static final String BUTTON = "button", CHANNEL = "running";

    @Override
    public void onReceive(Context c, Intent i) {
        String kind = i.getAction();
        if (BUTTON.equals(kind)) {
            stop(c);
            return;
        }
        if (Termux.SERVE.equals(kind)) { // program kapandı
            c.getSystemService(NotificationManager.class).cancel(1);
        }
        Bundle r = i.getBundleExtra("result");
        if (Main.open != null) {
            Main.open.result(kind, r == null ? new Bundle() : r);
        }
    }

    static void stop(Context c) {
        try {
            Termux.stop(c);
            notify(c, R.string.stopping, false);
        } catch (RuntimeException e) { // izin geri alındı ya da Termux kaldırıldı
            c.getSystemService(NotificationManager.class).cancel(1);
        }
    }

    static void running(Context c) {
        notify(c, R.string.running, true);
    }

    private static void notify(Context c, int text, boolean button) {
        NotificationManager m = c.getSystemService(NotificationManager.class);
        NotificationChannel ch = new NotificationChannel(CHANNEL, "Spypaper", NotificationManager.IMPORTANCE_LOW);
        ch.setShowBadge(false);
        m.createNotificationChannel(ch);
        int fixed = PendingIntent.FLAG_IMMUTABLE;
        Notification.Builder b = new Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.eye)
                .setColor(c.getColor(R.color.accent)).setContentTitle(c.getString(text)).setOngoing(true).setShowWhen(false)
                .setContentIntent(PendingIntent.getActivity(c, 0, new Intent(c, Main.class), fixed));
        if (button) {
            Intent stop = new Intent(c, Done.class).setAction(BUTTON);
            b.addAction(new Notification.Action.Builder(null, c.getString(R.string.stop),
                    PendingIntent.getBroadcast(c, 0, stop, fixed)).build());
        }
        m.notify(1, b.build());
    }
}
