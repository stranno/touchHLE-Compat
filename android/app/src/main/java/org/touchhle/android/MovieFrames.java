/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
package org.touchhle.android;

import android.content.Context;
import android.graphics.Bitmap;
import android.media.MediaPlayer;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.widget.ImageView;

import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Single-frame handoff. Only the UI thread touches the bitmap and MediaPlayer. */
final class MovieFrames extends ImageView {
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final LegacyMp4v video;
    private final Bitmap bitmap = Bitmap.createBitmap(
            LegacyMp4v.WIDTH, LegacyMp4v.HEIGHT, Bitmap.Config.ARGB_8888);
    private MediaPlayer clock;
    private boolean playing;
    private boolean started;
    private long lastShown = -200;

    MovieFrames(Context context, LegacyMp4v video) {
        super(context);
        this.video = video;
        setScaleType(ScaleType.FIT_CENTER);
        setImageBitmap(bitmap);
    }

    void play(MediaPlayer player) {
        playing = true;
        clock = player;
        if (!started) {
            started = true;
            requestFrame();
        }
    }

    void pauseFrames() {
        playing = false;
    }

    void close() {
        clock = null;
        worker.shutdownNow();
        ui.removeCallbacksAndMessages(null);
    }

    private void requestFrame() {
        worker.execute(() -> {
            try {
                long pts = video.decode();
                if (pts >= 0) ui.post(() -> present(pts));
            } catch (IOException | RuntimeException e) {
                Log.w("touchHLE", "MPEG-4 Visual decode failed; continuing audio", e);
            }
        });
    }

    private void present(long pts) {
        // Skip, replacement or Activity destruction can race a posted frame.
        if (clock == null) return;
        if (!playing) {
            ui.postDelayed(() -> present(pts), 50);
            return;
        }
        long wait;
        try {
            wait = pts - clock.getCurrentPosition();
        } catch (IllegalStateException e) {
            Log.w("touchHLE", "Movie clock unavailable", e);
            return;
        }
        if (wait > 0) {
            ui.postDelayed(() -> present(pts), Math.min(wait, 40));
            return;
        }
        // Decode every reference picture but avoid drawing a stale backlog.
        if (wait >= -80 || pts - lastShown >= 200) {
            lastShown = pts;
            bitmap.setPixels(video.pixels, 0, LegacyMp4v.WIDTH, 0, 0,
                    LegacyMp4v.WIDTH, LegacyMp4v.HEIGHT);
            invalidate();
        }
        requestFrame();
    }
}
