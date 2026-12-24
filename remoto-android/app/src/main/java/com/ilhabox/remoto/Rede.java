package com.ilhabox.remoto;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

/** Small JSON requests to a PC. */
final class Rede {
    static final class Resposta {
        int status;
        JSONObject json;
    }

    private Rede() {}

    static Resposta pedir(String url, String metodo, JSONObject corpo, int timeoutMs) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        try {
            c.setConnectTimeout(timeoutMs);
            c.setReadTimeout(timeoutMs);
            c.setRequestMethod(metodo);
            if (corpo != null) {
                c.setDoOutput(true);
                c.setRequestProperty("Content-Type", "application/json");
                try (OutputStream o = c.getOutputStream()) {
                    o.write(corpo.toString().getBytes(StandardCharsets.UTF_8));
                }
            }
            Resposta r = new Resposta();
            r.status = c.getResponseCode();
            InputStream in = r.status >= 400 ? c.getErrorStream() : c.getInputStream();
            String texto = "";
            if (in != null) {
                try (InputStream i = in) {
                    ByteArrayOutputStream b = new ByteArrayOutputStream();
                    byte[] buf = new byte[8192];
                    int n;
                    while ((n = i.read(buf)) > 0) b.write(buf, 0, n);
                    texto = b.toString("UTF-8");
                }
            }
            try {
                r.json = new JSONObject(texto);
            } catch (Exception e) {
                r.json = new JSONObject();
            }
            return r;
        } finally {
            c.disconnect();
        }
    }
}
