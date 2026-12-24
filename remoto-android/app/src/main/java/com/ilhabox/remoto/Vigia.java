package com.ilhabox.remoto;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Keeps one event stream open per paired PC and turns its alerts into notifications: a card that
 * needs the user (approval, question) and a long task that finished. The fixed notification sums
 * up every PC.
 */
public class Vigia extends Service {
    static final String CANAL_ESPERA = "espera";
    static final String CANAL_FIM = "fim";
    static final String CANAL_SERVICO = "servico";
    private static final int FIXA = 1;

    /** PC id → "conectado" | "sem conexão" | "não pareado". Read by the PC list. */
    static final Map<String, String> ESTADO = new ConcurrentHashMap<>();
    /** PC id → short summary ("1 esperando você · 2 trabalhando"). */
    static final Map<String, String> RESUMO = new ConcurrentHashMap<>();
    /** PC id → cards waiting for the user (their notifications go away when they stop waiting). */
    private static final Map<String, Set<String>> ESPERANDO = new ConcurrentHashMap<>();
    private static volatile int geracao = 0;

    static void iniciar(Context c) {
        Intent i = new Intent(c, Vigia.class);
        if (Pcs.todos(c).isEmpty()) {
            c.stopService(i);
            return;
        }
        c.startForegroundService(i);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationManager nm = getSystemService(NotificationManager.class);
        NotificationChannel espera = new NotificationChannel(CANAL_ESPERA, "Precisa de você", NotificationManager.IMPORTANCE_HIGH);
        espera.setDescription("Um agente parou esperando sua aprovação ou resposta");
        NotificationChannel fim = new NotificationChannel(CANAL_FIM, "Terminou", NotificationManager.IMPORTANCE_DEFAULT);
        fim.setDescription("Um agente terminou uma tarefa demorada");
        NotificationChannel servico = new NotificationChannel(CANAL_SERVICO, "Conexão com os PCs", NotificationManager.IMPORTANCE_MIN);
        servico.setShowBadge(false);
        nm.createNotificationChannel(espera);
        nm.createNotificationChannel(fim);
        nm.createNotificationChannel(servico);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        Notification n = fixa();
        if (Build.VERSION.SDK_INT >= 34) startForeground(FIXA, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        else startForeground(FIXA, n);
        int g = ++geracao;
        List<Pcs.Pc> pcs = Pcs.todos(this);
        if (pcs.isEmpty()) {
            stopSelf();
            return START_NOT_STICKY;
        }
        Set<String> ids = new HashSet<>();
        for (Pcs.Pc p : pcs) ids.add(p.id);
        ESTADO.keySet().retainAll(ids);
        RESUMO.keySet().retainAll(ids);
        for (Pcs.Pc p : pcs) {
            Thread t = new Thread(() -> vigiar(p, g), "vigia-" + p.nome);
            t.setDaemon(true);
            t.start();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        geracao++;
        super.onDestroy();
    }

    private PendingIntent abrir(String pc, String cartao, int codigo) {
        Intent i = new Intent(this, Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (pc != null) i.putExtra("pc", pc);
        if (cartao != null) i.putExtra("cartao", cartao);
        return PendingIntent.getActivity(this, codigo, i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification fixa() {
        List<Pcs.Pc> pcs = Pcs.todos(this);
        List<String> partes = new ArrayList<>();
        for (Pcs.Pc p : pcs) {
            String e = ESTADO.get(p.id);
            String r = RESUMO.get(p.id);
            String s = "conectado".equals(e) ? (r == null || r.isEmpty() ? "tudo parado" : r) : (e == null ? "conectando…" : e);
            partes.add(p.nome + ": " + s);
        }
        return new Notification.Builder(this, CANAL_SERVICO)
                .setSmallIcon(R.drawable.notif)
                .setContentTitle(pcs.size() == 1 ? "Acompanhando a Orquestra" : "Acompanhando " + pcs.size() + " PCs")
                .setContentText(String.join(" · ", partes))
                .setStyle(new Notification.BigTextStyle().bigText(String.join("\n", partes)))
                .setOngoing(true)
                .setShowWhen(false)
                .setContentIntent(abrir(null, null, 0))
                .build();
    }

    private void atualizarFixa() {
        getSystemService(NotificationManager.class).notify(FIXA, fixa());
    }

    private static boolean dormir(long ms, int g) {
        long fim = System.currentTimeMillis() + ms;
        while (g == geracao && System.currentTimeMillis() < fim) {
            try {
                Thread.sleep(Math.min(1000, fim - System.currentTimeMillis()));
            } catch (InterruptedException e) {
                return false;
            }
        }
        return g == geracao;
    }

    private void marcar(Pcs.Pc p, String estado) {
        if (!estado.equals(ESTADO.put(p.id, estado))) atualizarFixa();
    }

    private void vigiar(Pcs.Pc p, int g) {
        long espera = 2000;
        while (g == geracao) {
            HttpURLConnection c = null;
            try {
                c = (HttpURLConnection) new URL(p.origem() + "/remoto/eventos?t=" + p.token).openConnection();
                c.setConnectTimeout(8000);
                c.setReadTimeout(45000);
                c.setRequestProperty("Accept", "text/event-stream");
                int st = c.getResponseCode();
                if (st == 401) {
                    marcar(p, "não pareado");
                    dormir(300_000, g);
                    continue;
                }
                if (st != 200) throw new IOException("HTTP " + st);
                marcar(p, "conectado");
                espera = 2000;
                BufferedReader r = new BufferedReader(new InputStreamReader(c.getInputStream(), StandardCharsets.UTF_8));
                String evento = null;
                StringBuilder dados = new StringBuilder();
                String linha;
                while (g == geracao && (linha = r.readLine()) != null) {
                    if (linha.isEmpty()) {
                        if (evento != null) tratar(p, evento, dados.toString());
                        evento = null;
                        dados.setLength(0);
                    } else if (linha.startsWith("event: ")) {
                        evento = linha.substring(7);
                    } else if (linha.startsWith("data: ")) {
                        dados.append(linha.substring(6));
                    }
                }
            } catch (Exception e) {
                if (g == geracao) marcar(p, "sem conexão");
            } finally {
                if (c != null) c.disconnect();
            }
            if (!dormir(espera, g)) return;
            espera = Math.min(espera * 2, 60_000);
        }
    }

    private static int idEspera(Pcs.Pc p, String cartao) {
        return ("espera|" + p.id + "|" + cartao).hashCode();
    }

    private void tratar(Pcs.Pc p, String evento, String dados) {
        try {
            JSONObject o = new JSONObject(dados);
            if ("estado".equals(evento)) resumir(p, o);
            else if ("aviso".equals(evento)) avisar(p, o);
        } catch (Exception ignored) {
        }
    }

    private void resumir(Pcs.Pc p, JSONObject o) {
        JSONArray cs = o.optJSONArray("cartoes");
        int espera = 0, trabalhando = 0;
        Set<String> agora = new HashSet<>();
        if (cs != null) {
            for (int i = 0; i < cs.length(); i++) {
                JSONObject c = cs.optJSONObject(i);
                if (c == null) continue;
                String f = c.optString("fase");
                if ("esperando".equals(f)) {
                    espera++;
                    agora.add(c.optString("id"));
                } else if ("trabalhando".equals(f)) {
                    trabalhando++;
                }
            }
        }
        Set<String> antes = ESPERANDO.put(p.id, agora);
        if (antes != null) {
            NotificationManager nm = getSystemService(NotificationManager.class);
            for (String id : antes) if (!agora.contains(id)) nm.cancel(idEspera(p, id));
        }
        List<String> partes = new ArrayList<>();
        if (espera > 0) partes.add(espera + " esperando você");
        if (trabalhando > 0) partes.add(trabalhando + " trabalhando");
        String r = String.join(" · ", partes);
        if (!r.equals(RESUMO.put(p.id, r))) atualizarFixa();
    }

    private void avisar(Pcs.Pc p, JSONObject a) {
        if (p.id.equals(Main.pcNaTela)) return;
        boolean espera = "esperando".equals(a.optString("tipo"));
        String cartao = a.optString("cartao", "");
        String chave = cartao.isEmpty() ? a.optString("sessao", "") : cartao;
        int id = espera ? idEspera(p, chave) : ("fim|" + p.id + "|" + chave).hashCode();
        Notification n = new Notification.Builder(this, espera ? CANAL_ESPERA : CANAL_FIM)
                .setSmallIcon(R.drawable.notif)
                .setContentTitle(a.optString("quem", "Claude"))
                .setContentText(a.optString("texto"))
                .setStyle(new Notification.BigTextStyle().bigText(a.optString("texto")))
                .setSubText(p.nome)
                .setCategory(espera ? Notification.CATEGORY_REMINDER : Notification.CATEGORY_STATUS)
                .setColor(0xFFD97757)
                .setAutoCancel(true)
                .setContentIntent(abrir(p.id, cartao.isEmpty() ? null : cartao, id))
                .build();
        getSystemService(NotificationManager.class).notify(id, n);
    }
}
