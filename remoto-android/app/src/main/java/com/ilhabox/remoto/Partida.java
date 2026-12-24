package com.ilhabox.remoto;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** After a reboot or an app update, the alerts come back by themselves. */
public class Partida extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        try {
            Vigia.iniciar(c);
        } catch (Exception ignored) {
        }
    }
}
