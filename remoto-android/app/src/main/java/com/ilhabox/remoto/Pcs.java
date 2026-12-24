package com.ilhabox.remoto;

import android.content.Context;
import android.content.SharedPreferences;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/** The paired PCs (address on the Tailscale network + the token that PC gave this phone). */
final class Pcs {
    static final class Pc {
        String id, nome, app, endereco, token;

        String origem() {
            return "http://" + endereco;
        }

        JSONObject publico() throws Exception {
            return new JSONObject().put("id", id).put("nome", nome).put("app", app).put("endereco", endereco);
        }
    }

    private Pcs() {}

    private static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences("pcs", Context.MODE_PRIVATE);
    }

    static synchronized List<Pc> todos(Context c) {
        List<Pc> l = new ArrayList<>();
        try {
            JSONArray a = new JSONArray(prefs(c).getString("lista", "[]"));
            for (int i = 0; i < a.length(); i++) {
                JSONObject o = a.getJSONObject(i);
                Pc p = new Pc();
                p.id = o.getString("id");
                p.nome = o.optString("nome", "PC");
                p.app = o.optString("app", "");
                p.endereco = o.getString("endereco");
                p.token = o.getString("token");
                l.add(p);
            }
        } catch (Exception ignored) {
        }
        return l;
    }

    private static void gravar(Context c, List<Pc> l) {
        JSONArray a = new JSONArray();
        try {
            for (Pc p : l) a.put(p.publico().put("token", p.token));
        } catch (Exception ignored) {
        }
        prefs(c).edit().putString("lista", a.toString()).apply();
    }

    static synchronized Pc achar(Context c, String id) {
        if (id == null) return null;
        for (Pc p : todos(c)) if (p.id.equals(id)) return p;
        return null;
    }

    /** A new pairing with the same PC (same address) replaces the old one. */
    static synchronized void adicionar(Context c, Pc novo) {
        List<Pc> l = todos(c);
        l.removeIf(p -> p.endereco.equalsIgnoreCase(novo.endereco));
        l.add(novo);
        gravar(c, l);
    }

    static synchronized void remover(Context c, String id) {
        List<Pc> l = todos(c);
        l.removeIf(p -> p.id.equals(id));
        gravar(c, l);
    }
}
