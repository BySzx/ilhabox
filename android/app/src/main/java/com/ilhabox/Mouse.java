package com.ilhabox;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.FrameLayout;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

/**
 * The PC mouse in every other app on the phone (EasyPac, settings, anything). Inside the IlhaBox
 * panel the page itself handles the mouse; when another app is in front this service draws the
 * pointer over it and turns clicks into taps, drags into swipes, the wheel into scrolling, the
 * right button into Back and typing into text in the focused field. Events arrive from the PC over
 * the same low-latency stream the panel uses (127.0.0.1:8778 through the USB tunnel).
 * Turned on by the PC over adb (settings secure), never by another app.
 */
public class Mouse extends AccessibilityService {
    private static final String TAG = "IlhaBoxMouse";
    private final Handler ui = new Handler(Looper.getMainLooper());
    private FrameLayout layer;
    private Arrow arrow;
    private volatile boolean running;
    private Thread reader;

    private float x, y, downX, downY;
    private long downAt;
    private boolean pressed, moved, ours = true, shown;
    /** Package of the app in front, from window changes (the active window can't always be read). */
    private String front = "";
    private float wheel;
    private final Runnable flushWheel = this::flushWheel;

    @Override
    protected void onServiceConnected() {
        Log.i(TAG, "servico ligado pelo Android");
        try {
            addPointer();
        } catch (Throwable t) {
            Log.e(TAG, "ponteiro nao apareceu", t);
        }
        running = true;
        reader = new Thread(this::listen, "ilhabox-mouse");
        reader.start();
    }

    private void addPointer() {
        WindowManager wm = (WindowManager) getSystemService(WINDOW_SERVICE);
        layer = new FrameLayout(this);
        arrow = new Arrow(this);
        layer.addView(arrow, new FrameLayout.LayoutParams(dp(26), dp(26)));
        arrow.setVisibility(View.GONE);
        WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT,
                WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE | WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                        | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                PixelFormat.TRANSLUCENT);
        lp.gravity = Gravity.TOP | Gravity.START;
        if (Build.VERSION.SDK_INT >= 28) lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        wm.addView(layer, lp);
        Log.i(TAG, "ponteiro pronto");
    }

    @Override
    public void onDestroy() {
        running = false;
        if (reader != null) reader.interrupt();
        Log.i(TAG, "servico desligado");
        try {
            ((WindowManager) getSystemService(WINDOW_SERVICE)).removeView(layer);
        } catch (Exception ignored) {
        }
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent e) {
        if (e == null || e.getEventType() != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED || e.getPackageName() == null) return;
        String pkg = e.getPackageName().toString();
        // The keyboard and the status bar come and go over the app; they don't change who is in front.
        if (pkg.equals("com.android.systemui") || pkg.contains("inputmethod") || pkg.contains("keyboard")) return;
        front = pkg;
        ui.post(() -> {
            try {
                checkFront();
            } catch (Throwable t) {
                Log.e(TAG, "checkFront falhou", t);
            }
        });
    }

    @Override
    public void onInterrupt() {
    }

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    // ------------------------------------------------------------ stream from the PC

    private void listen() {
        String lastState = "";
        while (running) {
            String k = getSharedPreferences("ilhabox", MODE_PRIVATE).getString("k", "");
            HttpURLConnection c = null;
            try {
                c = (HttpURLConnection) new URL("http://127.0.0.1:8778/ponteiro?de=mouse&k=" + k).openConnection();
                c.setConnectTimeout(3000);
                c.setReadTimeout(40000);
                int code = c.getResponseCode();
                String state = "resposta " + code + (k.isEmpty() ? " (sem chave)" : "");
                if (!state.equals(lastState)) Log.i(TAG, "canal do mouse: " + state);
                lastState = state;
                if (code == 200) {
                    BufferedReader in = new BufferedReader(new InputStreamReader(c.getInputStream(), StandardCharsets.UTF_8));
                    String line;
                    while (running && (line = in.readLine()) != null) {
                        if (!line.startsWith("data: ")) continue;
                        JSONObject ev = new JSONObject(line.substring(6));
                        ui.post(() -> {
                            try {
                                handle(ev);
                            } catch (Throwable t) {
                                Log.e(TAG, "evento " + ev.optString("t") + " falhou", t);
                            }
                        });
                    }
                }
            } catch (Exception e) {
                String state = "erro " + e;
                if (!state.equals(lastState)) Log.w(TAG, "canal do mouse: " + state);
                lastState = state;
            } finally {
                if (c != null) c.disconnect();
            }
            try {
                Thread.sleep(1500);
            } catch (InterruptedException e) {
                return;
            }
        }
    }

    // ------------------------------------------------------------ pointer

    /** True when the IlhaBox panel is the app in front: then its page handles the mouse. */
    private void checkFront() {
        AccessibilityNodeInfo root = getRootInActiveWindow();
        CharSequence pkg = root == null ? null : root.getPackageName();
        String now = pkg != null ? pkg.toString() : front;
        ours = now.isEmpty() || now.equals(getPackageName());
        show(shown && !ours);
    }

    /** White blink after a screenshot taken by the PC, then the pointer comes back. */
    private void flash() {
        if (layer == null) return;
        View white = new View(this);
        white.setBackgroundColor(Color.WHITE);
        white.setAlpha(0.7f);
        layer.addView(white, new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
        white.animate().alpha(0f).setDuration(380).withEndAction(() -> layer.removeView(white)).start();
        checkFront();
    }

    private void show(boolean on) {
        if (arrow != null) arrow.setVisibility(on ? View.VISIBLE : View.GONE);
    }

    private void place(float nx, float ny) {
        DisplayMetrics m = new DisplayMetrics();
        ((WindowManager) getSystemService(WINDOW_SERVICE)).getDefaultDisplay().getRealMetrics(m);
        x = Math.max(0, Math.min(1, nx)) * m.widthPixels;
        y = Math.max(0, Math.min(1, ny)) * m.heightPixels;
        if (arrow != null) {
            arrow.setTranslationX(x - dp(3));
            arrow.setTranslationY(y - dp(2));
        }
        if (pressed && Math.hypot(x - downX, y - downY) > dp(8)) moved = true;
    }

    private void handle(JSONObject e) {
        String t = e.optString("t");
        switch (t) {
            case "on":
                shown = true;
                checkFront();
                place((float) e.optDouble("x"), (float) e.optDouble("y"));
                return;
            case "off":
                shown = false;
                pressed = false;
                show(false);
                return;
            case "move":
                place((float) e.optDouble("x"), (float) e.optDouble("y"));
                return;
            case "hide":
                show(false);
                return;
            case "flash":
                flash();
                return;
            default:
                break;
        }
        checkFront();
        if (ours) return;
        switch (t) {
            case "down":
                if (!"left".equals(e.optString("button"))) return;
                place((float) e.optDouble("x"), (float) e.optDouble("y"));
                pressed = true;
                moved = false;
                downX = x;
                downY = y;
                downAt = System.currentTimeMillis();
                return;
            case "up":
                if ("right".equals(e.optString("button"))) {
                    performGlobalAction(GLOBAL_ACTION_BACK);
                    return;
                }
                if (!pressed) return;
                pressed = false;
                long held = System.currentTimeMillis() - downAt;
                if (moved) stroke(downX, downY, x, y, Math.max(120, Math.min(1500, held)));
                else stroke(x, y, x, y, held > 500 ? Math.min(held, 1500) : 40);
                return;
            case "wheel":
                wheel += (float) e.optDouble("dy");
                ui.removeCallbacks(flushWheel);
                ui.postDelayed(flushWheel, 60);
                return;
            case "key":
                key(e.optString("key"));
                return;
            case "text":
                type(e.optString("text"));
                return;
            default:
                break;
        }
    }

    /** Wheel notches gathered for a moment become one finger swipe (wheel up = content down). */
    private void flushWheel() {
        float dist = Math.max(-dp(600), Math.min(dp(600), wheel / 120f * dp(110)));
        wheel = 0;
        if (Math.abs(dist) < 4) return;
        DisplayMetrics m = getResources().getDisplayMetrics();
        float from = Math.max(dp(40), Math.min(m.heightPixels - dp(40), y - dist / 2));
        float to = Math.max(1, Math.min(m.heightPixels - 1, from + dist));
        stroke(x, from, x, to, 160);
    }

    private void stroke(float x1, float y1, float x2, float y2, long ms) {
        if (Build.VERSION.SDK_INT < 24) return;
        Path p = new Path();
        p.moveTo(Math.max(0, x1), Math.max(0, y1));
        if (x1 != x2 || y1 != y2) p.lineTo(Math.max(0, x2), Math.max(0, y2));
        GestureDescription g = new GestureDescription.Builder().addStroke(new GestureDescription.StrokeDescription(p, 0, Math.max(1, ms))).build();
        dispatchGesture(g, null, null);
    }

    // ------------------------------------------------------------ keyboard

    private AccessibilityNodeInfo field() {
        AccessibilityNodeInfo root = getRootInActiveWindow();
        if (root == null) return null;
        AccessibilityNodeInfo f = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        return f != null && f.isEditable() ? f : null;
    }

    private String current(AccessibilityNodeInfo f) {
        if (Build.VERSION.SDK_INT >= 26 && f.isShowingHintText()) return "";
        CharSequence s = f.getText();
        return s == null ? "" : s.toString();
    }

    private void setText(AccessibilityNodeInfo f, String text, int cursor) {
        Bundle a = new Bundle();
        a.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text);
        f.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, a);
        Bundle sel = new Bundle();
        sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursor);
        sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursor);
        f.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, sel);
    }

    /** Inserts at the caret (replacing a selection), like typing. */
    private void type(String s) {
        AccessibilityNodeInfo f = field();
        if (f == null || s.isEmpty()) return;
        String cur = current(f);
        int a = clamp(f.getTextSelectionStart(), cur.length()), b = clamp(f.getTextSelectionEnd(), cur.length());
        int lo = Math.min(a, b), hi = Math.max(a, b);
        setText(f, cur.substring(0, lo) + s + cur.substring(hi), lo + s.length());
    }

    private static int clamp(int i, int len) {
        return i < 0 || i > len ? len : i;
    }

    private void key(String k) {
        if ("Escape".equals(k)) {
            performGlobalAction(GLOBAL_ACTION_BACK);
            return;
        }
        AccessibilityNodeInfo f = field();
        if (f == null) return;
        String cur = current(f);
        int a = clamp(f.getTextSelectionStart(), cur.length()), b = clamp(f.getTextSelectionEnd(), cur.length());
        int lo = Math.min(a, b), hi = Math.max(a, b);
        switch (k) {
            case "Backspace":
                if (lo != hi) setText(f, cur.substring(0, lo) + cur.substring(hi), lo);
                else if (lo > 0) setText(f, cur.substring(0, lo - 1) + cur.substring(lo), lo - 1);
                break;
            case "Delete":
                if (lo != hi) setText(f, cur.substring(0, lo) + cur.substring(hi), lo);
                else if (lo < cur.length()) setText(f, cur.substring(0, lo) + cur.substring(lo + 1), lo);
                break;
            case "ArrowLeft":
            case "ArrowRight": {
                int to = Math.max(0, Math.min(cur.length(), ("ArrowLeft".equals(k) ? lo - 1 : hi + 1)));
                Bundle sel = new Bundle();
                sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, to);
                sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, to);
                f.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, sel);
                break;
            }
            case "Enter":
                if (Build.VERSION.SDK_INT >= 30) f.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());
                else if (f.isMultiLine()) type("\n");
                break;
            default:
                break;
        }
    }

    /** Pointer arrow drawn over the other apps. */
    static class Arrow extends View {
        private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint edge = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        Arrow(Context c) {
            super(c);
            fill.setColor(Color.WHITE);
            edge.setColor(Color.BLACK);
            edge.setStyle(Paint.Style.STROKE);
            edge.setStrokeJoin(Paint.Join.ROUND);
        }

        @Override
        protected void onDraw(Canvas c) {
            float s = getWidth() / 26f;
            edge.setStrokeWidth(1.6f * s);
            path.reset();
            path.moveTo(3 * s, 2 * s);
            path.lineTo(3 * s, 21 * s);
            path.lineTo(8 * s, 16.5f * s);
            path.lineTo(11.5f * s, 24 * s);
            path.lineTo(15 * s, 22.5f * s);
            path.lineTo(11.5f * s, 15 * s);
            path.lineTo(18 * s, 15 * s);
            path.close();
            c.drawPath(path, fill);
            c.drawPath(path, edge);
        }
    }
}
