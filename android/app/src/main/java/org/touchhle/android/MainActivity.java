/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 *
 * Parts of this file are derived from SDL 2's Android project template, which
 * has a different license. Please see vendor/SDL/LICENSE.txt for details.
 */
package org.touchhle.android;

import android.graphics.Color;
import android.graphics.SurfaceTexture;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.os.Build;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.util.Log;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import org.libsdl.app.SDLActivity;

/**
 * A wrapper class over SDLActivity
 */

public class MainActivity extends SDLActivity {
    @Override
    protected String[] getLibraries() {
        return new String[]{
            "SDL2",
            "touchHLE"
        };
    }

    // Called from SDL's native thread. The system service handles the timer
    // and Android decides whether game vibrations are allowed.
    @SuppressWarnings("deprecation")
    public boolean nativeVibrate(long durationMs, int amplitude) {
        try {
            Vibrator vibrator = (Vibrator) getSystemService(VIBRATOR_SERVICE);
            if (vibrator == null || !vibrator.hasVibrator()) return false;
            AudioAttributes attributes = new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME).build();
            if (Build.VERSION.SDK_INT >= 26) {
                vibrator.vibrate(VibrationEffect.createOneShot(
                        durationMs, vibrator.hasAmplitudeControl() ? amplitude : VibrationEffect.DEFAULT_AMPLITUDE), attributes);
            } else {
                vibrator.vibrate(durationMs, attributes);
            }
            return true;
        } catch (RuntimeException e) {
            Log.w("touchHLE", "Unable to vibrate", e);
            return false;
        }
    }

    // SDL calls the public bridge methods from its native thread. All view and
    // MediaPlayer operations are posted to the Activity UI thread. Tokens prevent
    // late decoder callbacks from a previous movie affecting a replacement.
    private volatile long movieToken;
    private volatile int movieStatus;
    private long uiToken;
    private FrameLayout movieOverlay;
    private TextureView movieTexture;
    private MovieFrames movieFrames;
    private MediaPlayer moviePlayer;
    private Surface movieSurface;
    private boolean moviePrepared;
    private boolean movieWantsPlay;
    private boolean movieForeground = true;
    private int movieWidth, movieHeight;

    public boolean nativeMovieStart(String path, long token) {
        final LegacyMp4v softwareVideo = openSoftwareVideo(path);
        movieToken = token;
        movieStatus = 0;
        runOnUiThread(() -> {
            if (movieToken != token) return;
            clearMovieView();
            uiToken = token;
            movieWantsPlay = true;
            movieOverlay = new FrameLayout(this);
            movieOverlay.setBackgroundColor(Color.BLACK);
            movieOverlay.setClickable(true);
            if (softwareVideo == null) movieTexture = new TextureView(this);
            else {
                Log.i("touchHLE", "Using software MPEG-4 Visual video with MediaPlayer audio");
                movieFrames = new MovieFrames(this, softwareVideo);
            }
            movieOverlay.addView(movieTexture != null ? movieTexture : movieFrames, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT,
                    Gravity.CENTER));
            Button skip = new Button(this);
            skip.setText("Skip");
            FrameLayout.LayoutParams skipLayout = new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.TOP | Gravity.RIGHT);
            skip.setOnClickListener(v -> finishMovie(token, 4));
            movieOverlay.addView(skip, skipLayout);
            if (movieTexture != null) {
                movieOverlay.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or_, ob) ->
                        fitMovie());
                movieTexture.setSurfaceTextureListener(new TextureView.SurfaceTextureListener() {
                    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int w, int h) {
                        if (uiToken != token || movieToken != token) return;
                        prepareMovie(path, token, texture);
                    }
                    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture t, int w, int h) {}
                    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture t) {
                        if (uiToken == token && movieToken == token) finishMovie(token, -1);
                        return true;
                    }
                    @Override public void onSurfaceTextureUpdated(SurfaceTexture t) {}
                });
            }
            addContentView(movieOverlay, new ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
            if (movieFrames != null) prepareMovie(path, token, null);
        });
        return true;
    }

    private static LegacyMp4v openSoftwareVideo(String path) {
        try {
            return LegacyMp4v.open(new File(path));
        } catch (IOException | RuntimeException e) {
            Log.w("touchHLE", "Using native video after MPEG-4 probe failure", e);
            return null;
        }
    }

    private void prepareMovie(String path, long token, SurfaceTexture texture) {
        try {
            MediaPlayer player = new MediaPlayer();
            moviePlayer = player;
            // Without a surface MediaPlayer supplies audio, timing and completion only.
            if (texture != null) {
                movieSurface = new Surface(texture);
                player.setSurface(movieSurface);
            }
            // Pass an open descriptor rather than relying on the media
            // service's access to app-specific external storage.
            try (FileInputStream input = new FileInputStream(path)) {
                player.setDataSource(input.getFD());
            }
            player.setOnPreparedListener(mp -> {
                if (!isCurrentMovie(token, mp)) return;
                moviePrepared = true;
                movieWidth = mp.getVideoWidth();
                movieHeight = mp.getVideoHeight();
                fitMovie();
                updateMoviePlayState();
            });
            player.setOnVideoSizeChangedListener((mp, width, height) -> {
                if (!isCurrentMovie(token, mp)) return;
                movieWidth = width;
                movieHeight = height;
                fitMovie();
            });
            player.setOnCompletionListener(mp -> {
                if (isCurrentMovie(token, mp)) finishMovie(token, 3);
            });
            player.setOnErrorListener((mp, what, extra) -> {
                Log.w("touchHLE", "Native movie error: " + what + ", " + extra);
                if (isCurrentMovie(token, mp)) finishMovie(token, -1);
                return true;
            });
            player.prepareAsync();
        } catch (Exception e) {
            Log.w("touchHLE", "Native movie could not prepare", e);
            finishMovie(token, -1);
        }
    }

    private boolean isCurrentMovie(long token, MediaPlayer player) {
        return movieToken == token && uiToken == token && moviePlayer == player;
    }

    private void fitMovie() {
        if (movieTexture == null || movieOverlay == null || movieWidth <= 0 || movieHeight <= 0) return;
        int w = movieOverlay.getWidth(), h = movieOverlay.getHeight();
        if (w <= 0 || h <= 0) return;
        float scale = Math.min((float) w / movieWidth, (float) h / movieHeight);
        int width = Math.max(1, Math.round(movieWidth * scale));
        int height = Math.max(1, Math.round(movieHeight * scale));
        FrameLayout.LayoutParams layout = (FrameLayout.LayoutParams) movieTexture.getLayoutParams();
        if (layout.width != width || layout.height != height) {
            layout.width = width;
            layout.height = height;
            movieTexture.setLayoutParams(layout);
        }
    }

    private void updateMoviePlayState() {
        if (!moviePrepared || moviePlayer == null || uiToken != movieToken) return;
        try {
            if (movieWantsPlay && movieForeground) {
                moviePlayer.start();
                if (movieFrames != null) movieFrames.play(moviePlayer);
                movieStatus = 1;
            } else {
                if (movieFrames != null) movieFrames.pauseFrames();
                if (moviePlayer.isPlaying()) moviePlayer.pause();
                movieStatus = 2;
            }
        } catch (IllegalStateException e) {
            Log.w("touchHLE", "Native movie playback state failed", e);
            finishMovie(uiToken, -1);
        }
    }

    private void finishMovie(long token, int status) {
        if (movieToken != token || uiToken != token) return;
        movieStatus = status;
        clearMovieView();
    }

    private void clearMovieView() {
        // Clear identity before detaching the texture (which calls its listener).
        uiToken = 0;
        moviePrepared = false;
        movieWidth = movieHeight = 0;
        if (movieFrames != null) {
            movieFrames.close();
            movieFrames = null;
        }
        if (moviePlayer != null) {
            moviePlayer.release();
            moviePlayer = null;
        }
        if (movieSurface != null) {
            movieSurface.release();
            movieSurface = null;
        }
        if (movieOverlay != null) {
            if (movieOverlay.getParent() instanceof ViewGroup)
                ((ViewGroup) movieOverlay.getParent()).removeView(movieOverlay);
            movieOverlay = null;
        }
        movieTexture = null;
    }

    public int nativeMoviePoll(long token) {
        return movieToken == token ? movieStatus : -1;
    }

    public void nativeMoviePause(long token, boolean paused) {
        runOnUiThread(() -> {
            if (movieToken != token || uiToken != token) return;
            movieWantsPlay = !paused;
            updateMoviePlayState();
        });
    }

    public void nativeMovieStop(long token) {
        if (movieToken == token) movieToken = 0;
        // Deleting an already opened file is safe on Android. If preparation
        // has not begun, the token check above prevents opening it afterwards.
        runOnUiThread(() -> { if (uiToken == token) clearMovieView(); });
    }

    @Override public void onBackPressed() {
        if (uiToken != 0 && movieToken == uiToken) finishMovie(uiToken, 4);
        else super.onBackPressed();
    }

    @Override public void onPause() {
        movieForeground = false;
        updateMoviePlayState();
        super.onPause();
    }

    @Override public void onResume() {
        super.onResume();
        movieForeground = true;
        updateMoviePlayState();
    }

    @Override public void onDestroy() {
        movieToken = 0;
        clearMovieView();
        super.onDestroy();
    }
}
