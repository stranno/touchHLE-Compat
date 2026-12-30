/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
package org.touchhle.android;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

import org.jcodec.codecs.aac.AACUtils;
import org.jcodec.codecs.mpeg4.MPEG4Decoder;
import org.jcodec.common.io.ByteBufferSeekableByteChannel;
import org.jcodec.common.model.ColorSpace;
import org.jcodec.common.model.Packet;
import org.jcodec.common.model.Picture;
import org.jcodec.containers.mp4.demuxer.AbstractMP4DemuxerTrack;
import org.jcodec.containers.mp4.demuxer.MP4Demuxer;
import org.jcodec.scale.Yuv420pToRgb;

/** Software video for the known 480x320 MPEG-4 Visual intro in CBNK 3D 1.0.
 * Keep JCodec restricted to the exact tested bytes, including dimensions,
 * GOP structure and sample description. Other files stay on MediaPlayer.
 */
final class LegacyMp4v {
    static final int WIDTH = 480, HEIGHT = 320;
    private static final int LENGTH = 3233362;
    private static final String SHA256 =
            "ee9e36bd98a052deef68a1261202f990112e9b09f77f866af7eed8868f0f4a02";

    // Called on the SDL thread before posting the overlay to the UI thread.
    static LegacyMp4v open(File file) throws IOException {
        if (file.length() != LENGTH) return null;
        byte[] bytes = new byte[LENGTH];
        try (DataInputStream input = new DataInputStream(new FileInputStream(file))) {
            input.readFully(bytes);
        }
        byte[] hash;
        try {
            hash = MessageDigest.getInstance("SHA-256").digest(bytes);
        } catch (NoSuchAlgorithmException e) {
            throw new AssertionError(e);
        }
        for (int i = 0; i < hash.length; i++) {
            if ((hash[i] & 255) != Integer.parseInt(SHA256.substring(i * 2, i * 2 + 2), 16))
                return null;
        }
        return new LegacyMp4v(bytes);
    }

    private final AbstractMP4DemuxerTrack track;
    private final MPEG4Decoder decoder = new MPEG4Decoder();
    private final Yuv420pToRgb convert = new Yuv420pToRgb();
    private final Picture rgb = Picture.create(WIDTH, HEIGHT, ColorSpace.RGB);
    // The decoder keeps two reference pictures. Never overwrite either.
    private final byte[][][] planes = new byte[3][][];
    private int frame;
    final int[] pixels = new int[WIDTH * HEIGHT];

    private LegacyMp4v(byte[] bytes) throws IOException {
        ByteBufferSeekableByteChannel channel =
                ByteBufferSeekableByteChannel.readFromByteBuffer(ByteBuffer.wrap(bytes));
        track = (AbstractMP4DemuxerTrack) MP4Demuxer.createRawMP4Demuxer(channel).getVideoTrack();
        for (int i = 0; i < planes.length; i++)
            planes[i] = Picture.create(WIDTH, HEIGHT, ColorSpace.YUV420).getData();
    }

    // Returns presentation time in ms. Audio completion owns the end event.
    long decode() throws IOException {
        Packet packet = track.nextFrame();
        if (packet == null) return -1;
        ByteBuffer data = packet.getData();
        if (frame == 0) {
            // JCodec's ES descriptor helper works for mp4v as well as mp4a.
            ByteBuffer config = AACUtils.getCodecPrivate(track.getSampleEntries()[0]);
            ByteBuffer first = ByteBuffer.allocate(config.remaining() + data.remaining());
            first.put(config).put(data);
            first.flip();
            data = first;
        }
        Picture decoded = decoder.decodeFrame(data, planes[frame++ % planes.length]);
        if (decoded == null) throw new IOException("Missing MPEG-4 Visual picture");
        convert.transform(decoded, rgb);
        byte[] src = rgb.getPlaneData(0);
        for (int i = 0, j = 0; i < pixels.length; i++) {
            pixels[i] = 0xff000000 | ((src[j++] + 128) << 16)
                    | ((src[j++] + 128) << 8) | (src[j++] + 128);
        }
        return packet.getPts() * 1000 / packet.getTimescale();
    }
}
