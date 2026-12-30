/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
package org.touchhle.android;

import java.io.File;
import java.io.RandomAccessFile;
import java.nio.file.Files;

/** Optional JVM check using a local copy of cbnkintroconv.mp4. */
public final class LegacyMp4vCheck {
    public static void main(String[] args) throws Exception {
        File original = new File(args[0]);
        LegacyMp4v video = LegacyMp4v.open(original);
        if (video == null) throw new AssertionError("Unexpected intro version");

        // An unrelated clip of the same size must stay on the native path.
        File unrelated = Files.createTempFile("movie-test", ".mp4").toFile();
        try {
            try (RandomAccessFile blank = new RandomAccessFile(unrelated, "rw")) {
                blank.setLength(original.length());
            }
            if (LegacyMp4v.open(unrelated) != null) throw new AssertionError("False match");
        } finally {
            Files.delete(unrelated.toPath());
        }

        int visible = 0;
        for (int i = 0; i < 447; i++) {
            if (video.decode() != i * 40L) throw new AssertionError("Bad timestamp at " + i);
            for (int pixel : video.pixels) {
                if ((pixel & 0x808080) != 0) {
                    visible++;
                    break;
                }
            }
        }
        if (visible < 300) throw new AssertionError("Unexpectedly dark output");
        if (video.decode() != -1) throw new AssertionError("Expected end of video");
        System.out.println("447 frames at 25 fps, " + visible + " with bright pixels");
    }
}
