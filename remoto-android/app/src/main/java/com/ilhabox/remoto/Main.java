package com.ilhabox.remoto;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * The PC list (a local page) and, once a PC is chosen, that PC's own Orquestra page, served by the
 * PC over Tailscale. Only those two kinds of address are ever loaded.
 */
public class Main extends Activity {
    static final String INICIO = "file:///android_asset/inicio.html";
    private static final int[] PORTAS = {47835, 47825};

    /** PC whose page is on screen right now (its alerts show inside the page instead). */
    static volatile String pcNaTela = null;

    private WebView web;
    private Pcs.Pc aberto = null;
    private boolean naFrente = false;
    private final Handler ui = new Handler(Looper.getMainLooper());

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        web = new WebView(this);
        web.setBackgroundColor(0xFF0B0B0F);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setSupportZoom(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        web.addJavascriptInterface(new Ponte(), "OrqRemoto");
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest req) {
                String u = req.getUrl().toString();
                return !(u.startsWith(INICIO) || (aberto != null && u.startsWith(aberto.origem() + "/")));
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest req, WebResourceError err) {
                if (!req.isForMainFrame() || aberto == null) return;
                String nome = aberto.nome;
                inicio("Não consegui falar com " + nome + ". Confira se o Tailscale está ligado neste celular e se o PC está ligado com a "
                        + (aberto.app.isEmpty() ? "Ilha" : aberto.app) + " aberta.");
            }
        });
        setContentView(web);
        pedirNotificacoes();
        Vigia.iniciar(this);
        tratar(getIntent());
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        tratar(i);
    }

    @Override
    protected void onResume() {
        super.onResume();
        naFrente = true;
        pcNaTela = aberto == null ? null : aberto.id;
    }

    @Override
    protected void onPause() {
        naFrente = false;
        pcNaTela = null;
        super.onPause();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (aberto == null) {
            moveTaskToBack(true);
            return;
        }
        web.evaluateJavascript("window.__voltar ? window.__voltar() : false", v -> {
            if (!"true".equals(v)) inicio(null);
        });
    }

    private void tratar(Intent i) {
        Pcs.Pc p = Pcs.achar(this, i == null ? null : i.getStringExtra("pc"));
        if (p != null) abrir(p, i.getStringExtra("cartao"));
        else if (aberto == null) inicio(null);
    }

    private void abrir(Pcs.Pc p, String cartao) {
        aberto = p;
        if (naFrente) pcNaTela = p.id;
        String hash = "#t=" + p.token + (cartao == null || cartao.isEmpty() ? "" : "&c=" + Uri.encode(cartao));
        web.loadUrl(p.origem() + "/" + hash);
    }

    private void inicio(String erro) {
        aberto = null;
        pcNaTela = null;
        web.loadUrl(INICIO + (erro == null ? "" : "#erro=" + Uri.encode(erro)));
    }

    private void pedirNotificacoes() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 1);
        }
    }

    private void js(String chamada) {
        ui.post(() -> web.evaluateJavascript(chamada, null));
    }

    private static String semBarra(String e) {
        String s = e.trim().replaceFirst("(?i)^https?://", "");
        while (s.endsWith("/")) s = s.substring(0, s.length() - 1);
        return s;
    }

    /** Finds the IlhaBox or the Ilha at the address (port given or tried), then trades the code for a token. */
    private JSONObject parear(String endereco, String codigo) throws Exception {
        String base = semBarra(endereco);
        if (base.isEmpty()) return new JSONObject().put("ok", false).put("erro", "Digite o endereço do PC no Tailscale.");
        List<String> tentar = new ArrayList<>();
        if (base.matches(".*:\\d+$")) tentar.add(base);
        else for (int porta : PORTAS) tentar.add(base + ":" + porta);
        String achado = null;
        for (String t : tentar) {
            try {
                Rede.Resposta r = Rede.pedir("http://" + t + "/remoto/info", "GET", null, 5000);
                if (r.status == 200 && r.json.has("app")) {
                    achado = t;
                    break;
                }
            } catch (Exception ignored) {
            }
        }
        if (achado == null) {
            return new JSONObject().put("ok", false).put("erro",
                    "Não encontrei a IlhaBox nem a Ilha em " + base + ". Confira o endereço, se o Tailscale está ligado nos dois aparelhos e se o controle pelo celular está ligado nos Ajustes do PC.");
        }
        JSONObject corpo = new JSONObject().put("codigo", codigo).put("aparelho", (Build.MANUFACTURER + " " + Build.MODEL).trim());
        Rede.Resposta r = Rede.pedir("http://" + achado + "/remoto/parear", "POST", corpo, 8000);
        if (r.status != 200 || !r.json.optBoolean("ok")) {
            return new JSONObject().put("ok", false).put("erro", r.json.optString("erro", "O PC recusou o código."));
        }
        Pcs.Pc p = new Pcs.Pc();
        p.id = UUID.randomUUID().toString();
        p.nome = r.json.optString("pc", "PC");
        p.app = r.json.optString("app", "");
        p.endereco = achado;
        p.token = r.json.getString("token");
        Pcs.adicionar(this, p);
        return new JSONObject().put("ok", true).put("id", p.id).put("nome", p.nome);
    }

    /** What the pages may ask of the app. */
    private class Ponte {
        @JavascriptInterface
        public String pcs() {
            JSONArray a = new JSONArray();
            try {
                for (Pcs.Pc p : Pcs.todos(Main.this)) {
                    String e = Vigia.ESTADO.get(p.id);
                    String r = Vigia.RESUMO.get(p.id);
                    a.put(p.publico().put("estado", e == null ? "conectando…" : e).put("resumo", r == null ? "" : r));
                }
            } catch (Exception ignored) {
            }
            return a.toString();
        }

        @JavascriptInterface
        public void parear(String endereco, String codigo) {
            new Thread(() -> {
                JSONObject r;
                try {
                    r = Main.this.parear(endereco, codigo);
                } catch (Exception e) {
                    r = new JSONObject();
                    try {
                        r.put("ok", false).put("erro", "Falhou: " + e.getMessage());
                    } catch (Exception ignored) {
                    }
                }
                if (r.optBoolean("ok")) ui.post(() -> Vigia.iniciar(Main.this));
                js("window.__pareado && window.__pareado(" + r + ")");
            }, "parear").start();
        }

        @JavascriptInterface
        public void abrir(String id) {
            ui.post(() -> {
                Pcs.Pc p = Pcs.achar(Main.this, id);
                if (p != null) Main.this.abrir(p, null);
            });
        }

        @JavascriptInterface
        public void remover(String id) {
            Pcs.remover(Main.this, id);
            ui.post(() -> Vigia.iniciar(Main.this));
        }

        @JavascriptInterface
        public void voltar() {
            ui.post(() -> inicio(null));
        }

        @JavascriptInterface
        public String permissoes() {
            boolean notif = getSystemService(NotificationManager.class).areNotificationsEnabled();
            boolean bateria = getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(getPackageName());
            try {
                return new JSONObject().put("notificacoes", notif).put("bateria", bateria).toString();
            } catch (Exception e) {
                return "{}";
            }
        }

        @JavascriptInterface
        public void pedirNotificacoes() {
            ui.post(() -> {
                if (Build.VERSION.SDK_INT >= 33 && shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)) {
                    Main.this.pedirNotificacoes();
                } else {
                    startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()));
                }
            });
        }

        @JavascriptInterface
        @SuppressLint("BatteryLife")
        public void pedirBateria() {
            ui.post(() -> {
                try {
                    startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
                } catch (Exception e) {
                    startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS));
                }
            });
        }

        @JavascriptInterface
        public String versao() {
            try {
                return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
            } catch (Exception e) {
                return "";
            }
        }
    }
}
